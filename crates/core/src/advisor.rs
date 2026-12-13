//! "What you can do": setup ideas for this computer, after ewe is
//! installed, after every ewe update, and when asked ("check my setup").
//!
//! Pure rules over facts the daemon gathers (`daemon/advisor.rs`: ewe-game,
//! ewe-power, ewe-conf, hyprctl, /sys, the tools on PATH). Every source is
//! optional: a fact the daemon could not read is `None` (or empty), and a
//! rule that needs it says nothing. Each idea is one [`Advice`]: an id (the
//! user's "Don't suggest again" is kept per id), a title, one plain
//! sentence about *this* machine, and one [`Act`]:
//!
//! - `conf`: `ewe-conf set <key> <value>` (rule 1: ewe-conf is the only
//!   writer), with Undo to the old value;
//! - `settings`: ewe Settings on a page (`commands::SETTINGS_PAGES`);
//! - `command`: a shell command, offered as a proposal with Run / In
//!   terminal and checked by `shell::assess`, like any other;
//! - `call`: one catalog read or opener (`ADVICE_CALLS`), never a write.
//!
//! The Assistant (when the user turned it on) may phrase these ideas or add
//! its own (a command or a Settings page) through `mcp__shaun__suggest`;
//! it never changes a rule's action and never acts itself.

use serde::Serialize;
use serde_json::{Value, json};

// ── facts ───────────────────────────────────────────────────────────────────

/// One display, from `hyprctl -j monitors` (and `ewe-game status`'s
/// `displays` for variable refresh).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Display {
    pub name: String,
    pub description: String,
    pub width: u32,
    pub height: u32,
    /// Hz now
    pub refresh: f64,
    /// the highest refresh it offers at its current size, when known
    pub best_refresh: Option<f64>,
    pub vrr_capable: Option<bool>,
    pub external: Option<bool>,
}

impl Display {
    /// "LS27D60xU" from "Samsung Electric Company LS27D60xU HNBXC00938",
    /// else the connector.
    pub fn label(&self) -> String {
        let words: Vec<&str> = self.description.split_whitespace().collect();
        // the model is the last word, or the one before a serial number:
        // of the last two, the one with a digit in it, the earlier first
        let model = match words.as_slice() {
            [] => "",
            [.., last] if last.starts_with("0x") => "",
            [_, _, .., before, last] => {
                if before.chars().any(|c| c.is_ascii_digit()) {
                    before
                } else {
                    last
                }
            }
            [.., last] => last,
        };
        if model.is_empty() || model.starts_with("0x") {
            self.name.clone()
        } else {
            format!("{model} ({})", self.name)
        }
    }
}

/// `ewe-game status` (ewe 0.42+; the fields after `auto` from the gaming
/// wave). Missing fields stay `None`: an older ewe-game says less.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Game {
    pub level: String,
    /// present only where `level = auto` exists
    pub effective_level: Option<String>,
    pub auto: Option<bool>,
    /// `auto` or a connector
    pub display: Option<String>,
    pub displays: Vec<Display>,
    pub fullscreen: Option<bool>,
    /// `off`, `auto` or a number, as text (ewe-game says a number, or
    /// null for none: "off")
    pub fps_cap: Option<String>,
    pub fps_cap_ready: Option<bool>,
    pub laptop: Option<bool>,
    /// `ready.mangohud` (the cap and the counter need it)
    pub mangohud_ready: Option<bool>,
    /// `ready.ntsync` (the `ntsync-autoload` package loads it)
    pub ntsync_ready: Option<bool>,
}

impl Game {
    pub fn from_json(v: &Value) -> Option<Game> {
        if v.get("ok").and_then(Value::as_bool) == Some(false) {
            return None;
        }
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let b = |k: &str| v.get(k).and_then(Value::as_bool);
        let displays = v
            .get("displays")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|d| Display {
                        name: d["name"].as_str().unwrap_or("").to_string(),
                        description: d["description"].as_str().unwrap_or("").to_string(),
                        width: d["width"].as_u64().unwrap_or(0) as u32,
                        height: d["height"].as_u64().unwrap_or(0) as u32,
                        refresh: d["refresh"].as_f64().unwrap_or(0.0),
                        best_refresh: None,
                        vrr_capable: d["vrr_capable"].as_bool(),
                        external: d["external"].as_bool(),
                    })
                    .filter(|d| !d.name.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        // present and null is no cap ("off"); absent is an older ewe-game
        let fps_cap = match v.get("fps_cap") {
            Some(Value::String(x)) => Some(x.clone()),
            Some(Value::Number(n)) => Some(n.to_string()),
            Some(Value::Null) | Some(Value::Bool(false)) => Some("off".into()),
            _ => None,
        };
        let ready = |k: &str| {
            v.get("ready")
                .and_then(|r| r.get(k))
                .and_then(Value::as_bool)
        };
        Some(Game {
            level: s("level")?,
            effective_level: s("effective_level"),
            auto: b("auto"),
            display: s("display"),
            displays,
            fullscreen: b("fullscreen"),
            fps_cap,
            fps_cap_ready: b("fps_cap_ready"),
            laptop: b("laptop"),
            mangohud_ready: ready("mangohud"),
            ntsync_ready: ready("ntsync"),
        })
    }

    /// The display games go to: the one `display` names (ewe-game resolves
    /// it to a connector), else the external one, else the first.
    pub fn game_display(&self) -> Option<&Display> {
        match self.display.as_deref() {
            Some(n) if n != "auto" && !n.is_empty() => self.displays.iter().find(|d| d.name == n),
            _ => self
                .displays
                .iter()
                .find(|d| d.external == Some(true))
                .or_else(|| self.displays.first()),
        }
    }
}

/// `ewe-power status`: the processor's power limits per profile.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Power {
    pub supported: bool,
    /// ewe holds a lower limit right now (false on Performance, under
    /// thermald, with locked zones … even when the choice is auto)
    pub on: bool,
    /// the choice in effect: `auto` or `off` (`None` from an ewe-power that
    /// does not say)
    pub mode: Option<String>,
    pub pl1_w: Option<f64>,
    /// the firmware's own sustained limit: what it draws in every mode
    pub firmware_pl1_w: Option<f64>,
    /// the processor's base power: what Balanced holds with limits on
    pub base_w: Option<f64>,
    pub laptop: Option<bool>,
}

impl Power {
    pub fn from_json(v: &Value) -> Option<Power> {
        if v.get("ok").and_then(Value::as_bool) == Some(false) {
            return None;
        }
        let num = |k: &str| v.get(k).and_then(Value::as_f64);
        Some(Power {
            supported: v.get("supported")?.as_bool()?,
            on: v.get("on").and_then(Value::as_bool).unwrap_or(false),
            mode: v.get("mode").and_then(Value::as_str).map(str::to_string),
            pl1_w: num("pl1_w"),
            firmware_pl1_w: num("firmware_pl1_w"),
            base_w: num("base_w"),
            laptop: v.get("laptop").and_then(Value::as_bool),
        })
    }
}

/// A disk, as the glance reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Disk {
    pub path: String,
    pub used_pct: u64,
    pub free_gb: u64,
}

/// What the daemon could read about this computer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    /// the ewe deployed for this user (`~/.local/share/ewe/VERSION`)
    pub ewe_version: String,
    /// a battery that is the computer's own
    pub laptop: Option<bool>,
    pub game: Option<Game>,
    pub power: Option<Power>,
    pub steam: bool,
    pub mangohud: bool,
    /// (the kernel has the module, it is loaded); `None`: unknown
    pub ntsync: Option<(bool, bool)>,
    /// the battery's charge ceiling in %, when it has one
    pub charge_limit: Option<u32>,
    pub displays: Vec<Display>,
    pub disks: Vec<Disk>,
    pub updates: Option<u64>,
    /// devices with a firmware update (fwupd)
    pub firmware: Option<u32>,
    /// ewe Safe is installed: is a safe set up?
    pub safe_set_up: Option<bool>,
    /// ewe Sync is installed: is an account set up?
    pub sync_on: Option<bool>,
}

impl Facts {
    pub fn is_laptop(&self) -> bool {
        self.game
            .as_ref()
            .and_then(|g| g.laptop)
            .or(self.power.as_ref().and_then(|p| p.laptop))
            .or(self.laptop)
            .unwrap_or(false)
    }

    /// A few non-secret lines for the Assistant's setup run (its
    /// `mcp__shaun__facts`): never paths, names of files or anything of
    /// the user's own.
    pub fn summary(&self) -> String {
        let mut l = vec![format!(
            "ewe {}; {}",
            if self.ewe_version.is_empty() {
                "(version unknown)"
            } else {
                &self.ewe_version
            },
            if self.is_laptop() {
                "a laptop"
            } else {
                "not a laptop"
            }
        )];
        if let Some(g) = &self.game {
            l.push(format!(
                "game mode: level {}{}, start with games {}, full screen {}, frame cap {}{}",
                g.level,
                g.effective_level
                    .as_deref()
                    .map(|e| format!(" (now {e})"))
                    .unwrap_or_default(),
                yes_no(g.auto),
                yes_no(g.fullscreen),
                g.fps_cap.as_deref().unwrap_or("unknown"),
                match g.fps_cap_ready {
                    Some(false) => " (not ready)",
                    _ => "",
                }
            ));
        }
        if let Some(p) = &self.power {
            l.push(format!(
                "power limits: {}{}{}",
                if !p.supported {
                    "not supported".to_string()
                } else {
                    format!(
                        "chosen {}, {}",
                        p.mode.as_deref().unwrap_or("unknown"),
                        if p.on {
                            "holding now"
                        } else {
                            "not holding now"
                        }
                    )
                },
                p.firmware_pl1_w
                    .map(|w| format!(", firmware PL1 {w:.0} W"))
                    .unwrap_or_default(),
                p.base_w
                    .map(|w| format!(", base {w:.0} W"))
                    .unwrap_or_default()
            ));
        }
        l.push(format!(
            "Steam {}, MangoHud {}{}",
            if self.steam {
                "installed"
            } else {
                "not installed"
            },
            if self.mangohud {
                "installed"
            } else {
                "not installed"
            },
            match self.ntsync {
                Some((true, true)) => ", ntsync loaded",
                Some((true, false)) => ", ntsync available but not loaded",
                Some((false, _)) => ", no ntsync in this kernel",
                None => "",
            }
        ));
        for d in &self.displays {
            l.push(format!(
                "display {}: {}x{} at {:.0} Hz{}{}{}",
                d.label(),
                d.width,
                d.height,
                d.refresh,
                d.best_refresh
                    .filter(|b| *b > d.refresh + 1.0)
                    .map(|b| format!(" (can do {b:.0} Hz)"))
                    .unwrap_or_default(),
                match d.vrr_capable {
                    Some(true) => ", variable refresh",
                    Some(false) => ", no variable refresh",
                    None => "",
                },
                match d.external {
                    Some(true) => ", external",
                    _ => "",
                }
            ));
        }
        if let Some(c) = self.charge_limit {
            l.push(format!("battery charge limit {c} %"));
        }
        for d in &self.disks {
            l.push(format!(
                "disk {} {} % used, {} GB free",
                d.path, d.used_pct, d.free_gb
            ));
        }
        if let Some(u) = self.updates {
            l.push(format!("updates waiting: {u}"));
        }
        if let Some(f) = self.firmware {
            l.push(format!("devices with firmware updates: {f}"));
        }
        if let Some(s) = self.safe_set_up {
            l.push(format!("ewe Safe set up: {}", if s { "yes" } else { "no" }));
        }
        if let Some(s) = self.sync_on {
            l.push(format!(
                "ewe Sync signed in: {}",
                if s { "yes" } else { "no" }
            ));
        }
        l.join("\n")
    }
}

fn yes_no(b: Option<bool>) -> &'static str {
    match b {
        Some(true) => "on",
        Some(false) => "off",
        None => "unknown",
    }
}

// ── ideas ───────────────────────────────────────────────────────────────────

/// What Do it does.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Act {
    /// `ewe-conf set key value`; Undo puts the old value back
    Conf {
        label: String,
        key: String,
        value: Value,
    },
    /// ewe Settings on this page
    Settings { label: String, page: String },
    /// a shell command, offered with Run (and In terminal); `undo` puts it
    /// back after it ran
    Command {
        label: String,
        command: String,
        terminal: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        undo: Option<String>,
    },
    /// one catalog command from [`ADVICE_CALLS`]
    Call {
        label: String,
        command: String,
        args: Value,
    },
}

impl Act {
    pub fn label(&self) -> &str {
        match self {
            Act::Conf { label, .. }
            | Act::Settings { label, .. }
            | Act::Command { label, .. }
            | Act::Call { label, .. } => label,
        }
    }
}

/// The catalog commands an idea may run: openers and reads, never a write.
pub const ADVICE_CALLS: &[&str] = &["open", "launch_app", "disk_usage", "system_info"];

/// The `ewe.conf` keys an idea may set (and its Undo may put back): only
/// these, so a mistake in a rule can never reach another key.
pub const ADVICE_KEYS: &[&str] = &[
    "desktop.game.level",
    "desktop.game.fps_cap",
    "desktop.game.fullscreen",
    "desktop.game.auto",
];

/// One idea for this computer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Advice {
    /// stable per rule (and per display for the refresh rule): "Don't
    /// suggest again" is kept by it
    pub id: String,
    pub title: String,
    /// one plain sentence about this machine
    pub why: String,
    pub action: Act,
    /// `rule` (Shaun's own) or `assistant` (the Assistant's own idea)
    pub source: String,
    /// the Assistant said a rule's idea in its own words (its action stays
    /// Shaun's); the island marks it like the Assistant's own
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reworded: bool,
}

fn idea(id: &str, title: &str, why: String, action: Act) -> Advice {
    Advice {
        id: id.into(),
        title: title.into(),
        why,
        action,
        source: "rule".into(),
        reworded: false,
    }
}

fn conf(label: &str, key: &str, value: Value) -> Act {
    Act::Conf {
        label: label.into(),
        key: key.into(),
        value,
    }
}

fn hz(f: f64) -> String {
    // 99.95 → "100", 59.95 → "60", 143.9 → "144"
    format!("{:.0}", f.round())
}

/// Ultra on a laptop: the Performance profile, and loud fans.
fn game_level(f: &Facts) -> Option<Advice> {
    let g = f.game.as_ref()?;
    if g.level != "ultra" || !f.is_laptop() {
        return None;
    }
    // an ewe-game that knows `auto` says what auto picks (effective_level)
    let (value, word) = if g.effective_level.is_some() {
        ("auto", "Auto")
    } else {
        ("balanced", "Balanced")
    };
    Some(idea(
        "game-level-quiet",
        "A quieter game mode",
        "Game mode is set to Ultra, which puts this laptop on the Performance power profile: its fans run loud while you play.".into(),
        conf(&format!("Set it to {word}"), "desktop.game.level", json!(value)),
    ))
}

/// A display without variable refresh, games uncapped: tearing and uneven
/// frames; ewe's cap keeps them even.
fn fps_cap(f: &Facts) -> Option<Advice> {
    let g = f.game.as_ref()?;
    if !f.steam || g.fps_cap.as_deref() != Some("off") || g.fps_cap_ready == Some(false) {
        return None;
    }
    let d = g.game_display()?;
    if d.vrr_capable != Some(false) {
        return None;
    }
    Some(idea(
        "game-fps-cap",
        "Even frames in games",
        format!(
            "{} has no variable refresh, so a game running faster than its {} Hz tears and stutters; a frame cap keeps it even.",
            d.label(),
            hz(d.refresh)
        ),
        conf("Turn on the cap", "desktop.game.fps_cap", json!("auto")),
    ))
}

/// Games that open in a window: ewe can put them full screen.
fn game_fullscreen(f: &Facts) -> Option<Advice> {
    let g = f.game.as_ref()?;
    if !f.steam || g.fullscreen != Some(false) {
        return None;
    }
    let on = g
        .game_display()
        .map(|d| format!(" on {}", d.label()))
        .unwrap_or_default();
    Some(idea(
        "game-fullscreen",
        "Games full screen",
        format!(
            "Some games open in a window; ewe can put each one full screen{on} when it starts."
        ),
        conf("Turn it on", "desktop.game.fullscreen", json!(true)),
    ))
}

/// Steam is here, and game mode starts only by hand.
fn game_auto(f: &Facts) -> Option<Advice> {
    let g = f.game.as_ref()?;
    if !f.steam || g.auto != Some(false) {
        return None;
    }
    Some(idea(
        "game-auto",
        "Game mode with every game",
        "Steam is installed, but game mode only starts when you turn it on; ewe can start it when a game opens and end it when it closes.".into(),
        conf("Turn it on", "desktop.game.auto", json!(true)),
    ))
}

/// Quiet power limits are off (the choice, `mode`, not whether they hold
/// right now: `on` is false on Performance, under thermald, with locked
/// zones, while the service starts …). For a computer updated to this
/// feature they start off (the owner, 2026-12-13), so this is how they get
/// turned on. Undo puts the choice back to off.
fn power_limits(f: &Facts) -> Option<Advice> {
    let p = f.power.as_ref()?;
    if !p.supported || p.mode.as_deref() != Some("off") {
        return None;
    }
    let draw = p
        .firmware_pl1_w
        .or(p.pl1_w)
        .map(|w| format!("up to {w:.0} W"))
        .unwrap_or_else(|| "its full power".into());
    let hold = p
        .base_w
        .map(|w| format!("hold Balanced at {w:.0} W, like Windows"))
        .unwrap_or_else(|| "let Balanced and Power saver use less, like Windows".into());
    Some(idea(
        "power-limits",
        "Quieter power modes",
        format!("Your laptop runs at {draw} in every power mode. Quiet power limits {hold}."),
        Act::Command {
            label: "Turn them on".into(),
            command: "ewe-power set auto".into(),
            terminal: false,
            undo: Some("ewe-power set off".into()),
        },
    ))
}

/// The frame cap and the frame counter need MangoHud.
fn mangohud(f: &Facts) -> Option<Advice> {
    // ewe-game's own word first (ready.mangohud), else the tool on PATH
    let missing = f
        .game
        .as_ref()
        .and_then(|g| g.mangohud_ready)
        .map(|r| !r)
        .unwrap_or(!f.mangohud);
    if !f.steam || !missing {
        return None;
    }
    Some(idea(
        "mangohud",
        "Get MangoHud",
        "ewe's frame cap and frame counter for games use MangoHud, which is not installed.".into(),
        Act::Command {
            label: "Install it".into(),
            command: "sudo pacman -S --needed mangohud lib32-mangohud".into(),
            terminal: true,
            undo: None,
        },
    ))
}

/// Proton runs Windows games faster with the kernel's ntsync.
fn ntsync(f: &Facts) -> Option<Advice> {
    // ewe-game's own word (ready.ntsync), else /dev and the kernel's
    // modules; never when this kernel has no ntsync at all
    let missing = match f.game.as_ref().and_then(|g| g.ntsync_ready) {
        Some(ready) => !ready && f.ntsync.is_none_or(|(has, _)| has),
        None => f.ntsync == Some((true, false)),
    };
    if !f.steam || !missing {
        return None;
    }
    Some(idea(
        "ntsync",
        "Faster Windows games",
        "Proton runs Windows games faster with the kernel's ntsync driver, which is not loaded here.".into(),
        Act::Command {
            label: "Load it".into(),
            // ewe's package loads it at every start; modprobe, now
            command: "sudo pacman -S --needed ntsync-autoload && sudo modprobe ntsync".into(),
            terminal: true,
            undo: None,
        },
    ))
}

/// A battery that always charges to the top.
fn charge_limit(f: &Facts) -> Option<Advice> {
    if f.charge_limit? < 100 {
        return None;
    }
    Some(idea(
        "charge-limit",
        "A longer-lived battery",
        "This battery charges to 100 % every time; stopping at 80 % when the laptop stays plugged in makes it last longer.".into(),
        Act::Settings {
            label: "Open Settings → Power".into(),
            page: "power".into(),
        },
    ))
}

/// A display below its best refresh at its size (one idea per display).
fn refresh(f: &Facts) -> Vec<Advice> {
    f.displays
        .iter()
        .filter_map(|d| {
            let best = d.best_refresh?;
            (d.refresh > 0.0 && best >= d.refresh + 1.5).then(|| {
                idea(
                    &format!("display-refresh:{}", d.name),
                    "Use the full refresh rate",
                    format!(
                        "{} runs at {} Hz, and it can do {} Hz at {}×{}.",
                        d.label(),
                        hz(d.refresh),
                        hz(best),
                        d.width,
                        d.height
                    ),
                    Act::Settings {
                        label: "Open Settings → Displays".into(),
                        page: "displays".into(),
                    },
                )
            })
        })
        .collect()
}

/// A disk at 90 % or more.
fn disk_full(f: &Facts) -> Option<Advice> {
    let d = f.disks.iter().max_by_key(|d| d.used_pct)?;
    if d.used_pct < 90 {
        return None;
    }
    let what = if d.path == "/" {
        "The system disk"
    } else {
        "Your home disk"
    };
    Some(idea(
        "disk-full",
        "Free some disk space",
        format!("{what} is {} % full, {} GB left.", d.used_pct, d.free_gb),
        Act::Call {
            label: "See what takes space".into(),
            command: "disk_usage".into(),
            args: json!({}),
        },
    ))
}

fn updates(f: &Facts) -> Option<Advice> {
    let n = f.updates.filter(|n| *n > 0)?;
    Some(idea(
        "updates",
        "Updates are waiting",
        if n == 1 {
            "One update is waiting to be installed.".to_string()
        } else {
            format!("{n} updates are waiting to be installed.")
        },
        Act::Call {
            label: "Open Komble → Updates".into(),
            command: "open".into(),
            args: json!({"what": "komble", "page": "updates"}),
        },
    ))
}

fn firmware(f: &Facts) -> Option<Advice> {
    let n = f.firmware.filter(|n| *n > 0)?;
    Some(idea(
        "firmware",
        "Firmware updates",
        if n == 1 {
            "One device in this computer has a firmware update (fwupd).".to_string()
        } else {
            format!("{n} devices in this computer have firmware updates (fwupd).")
        },
        Act::Command {
            label: "Update in a terminal".into(),
            command: "fwupdmgr update".into(),
            terminal: true,
            undo: None,
        },
    ))
}

fn safe_setup(f: &Facts) -> Option<Advice> {
    if f.safe_set_up != Some(false) {
        return None;
    }
    Some(idea(
        "safe-setup",
        "Set up ewe Safe",
        "ewe Safe keeps your passwords, passkeys and SSH keys; it is installed but has no safe yet.".into(),
        Act::Call {
            label: "Open ewe Safe".into(),
            command: "launch_app".into(),
            args: json!({"app": "ewe Safe"}),
        },
    ))
}

fn sync_setup(f: &Facts) -> Option<Advice> {
    if f.sync_on != Some(false) {
        return None;
    }
    Some(idea(
        "sync-setup",
        "Sign in to ewe Sync",
        "Your settings, passwords and files can follow you to your other computers through your own Nextcloud.".into(),
        Act::Call {
            label: "Open ewe Sync".into(),
            command: "open".into(),
            args: json!({"what": "sync"}),
        },
    ))
}

/// Every idea that fits these facts, the gaming ones first, then the
/// machine's, then the apps'. At most one per id.
pub fn ideas(f: &Facts) -> Vec<Advice> {
    let mut out: Vec<Advice> = [
        game_level(f),
        fps_cap(f),
        game_fullscreen(f),
        game_auto(f),
        power_limits(f),
        mangohud(f),
        ntsync(f),
        charge_limit(f),
    ]
    .into_iter()
    .flatten()
    .collect();
    out.extend(refresh(f));
    out.extend(
        [
            disk_full(f),
            updates(f),
            firmware(f),
            safe_setup(f),
            sync_setup(f),
        ]
        .into_iter()
        .flatten(),
    );
    out
}

/// The ids every rule can produce (the refresh rule's carry a display).
pub const RULE_IDS: &[&str] = &[
    "game-level-quiet",
    "game-fps-cap",
    "game-fullscreen",
    "game-auto",
    "power-limits",
    "mangohud",
    "ntsync",
    "charge-limit",
    "display-refresh:",
    "disk-full",
    "updates",
    "firmware",
    "safe-setup",
    "sync-setup",
];

/// Parse `hyprctl -j monitors` into displays (their best refresh at their
/// current size from `availableModes`, "2560x1440@99.95Hz").
pub fn displays_of(monitors: &Value) -> Vec<Display> {
    monitors
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|m| m["disabled"].as_bool() != Some(true))
                .map(|m| {
                    let (w, h) = (
                        m["width"].as_u64().unwrap_or(0) as u32,
                        m["height"].as_u64().unwrap_or(0) as u32,
                    );
                    let best = m["availableModes"].as_array().and_then(|modes| {
                        modes
                            .iter()
                            .filter_map(|x| {
                                let s = x.as_str()?;
                                let (size, rate) = s.split_once('@')?;
                                let (mw, mh) = size.split_once('x')?;
                                (mw.parse::<u32>().ok()? == w && mh.parse::<u32>().ok()? == h)
                                    .then_some(())?;
                                rate.trim_end_matches("Hz").parse::<f64>().ok()
                            })
                            .reduce(f64::max)
                    });
                    let name = m["name"].as_str().unwrap_or("").to_string();
                    Display {
                        external: Some(
                            !(name.starts_with("eDP")
                                || name.starts_with("LVDS")
                                || name.starts_with("DSI")),
                        ),
                        name,
                        description: m["description"].as_str().unwrap_or("").to_string(),
                        width: w,
                        height: h,
                        refresh: m["refreshRate"].as_f64().unwrap_or(0.0),
                        best_refresh: best,
                        vrr_capable: None,
                    }
                })
                .filter(|d| !d.name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The user asking for ideas in the chat ("what can I do", "check my
/// setup", "suggest settings"). The user's own words only: none of this is
/// in the command catalog a model may call.
pub fn asks_for_ideas(text: &str) -> bool {
    let t = text
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .trim()
        .to_lowercase()
        .replace('’', "'");
    const EXACT: &[&str] = &[
        "what can i do",
        "what can i do here",
        "what can i do with this computer",
        "what can i do on this computer",
        "what should i set up",
        "what should i change",
        "check my setup",
        "check my settings",
        "check the setup",
        "check setup",
        "check this computer",
        "suggest settings",
        "suggest some settings",
        "any suggestions",
        "any ideas",
        "any ideas for this computer",
        "ideas for this computer",
        "setup ideas",
        "setup suggestions",
        "what can you suggest",
        "what would you change",
        "optimise my setup",
        "optimize my setup",
        "improve my setup",
    ];
    EXACT.contains(&t.as_str())
}

/// "suggest everything again": the ideas turned away may come back.
pub fn asks_to_reset(text: &str) -> bool {
    let t = text
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .trim()
        .to_lowercase();
    [
        "suggest everything again",
        "show every idea again",
        "show all ideas again",
        "bring back the ideas",
        "forget what i turned down",
    ]
    .contains(&t.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(level: &str) -> Game {
        Game {
            level: level.into(),
            ..Default::default()
        }
    }

    fn ids(f: &Facts) -> Vec<String> {
        ideas(f).into_iter().map(|a| a.id).collect()
    }

    fn owner_box() -> Facts {
        // the owner's laptop as measured on 2026-12-13: ultra, an external
        // display without variable refresh, Steam and MangoHud, ntsync loaded
        let ext = Display {
            name: "DP-1".into(),
            description: "Samsung Electric Company LS27D60xU HNBXC00938".into(),
            width: 2560,
            height: 1440,
            refresh: 99.946,
            best_refresh: Some(99.95),
            vrr_capable: Some(false),
            external: Some(true),
        };
        Facts {
            ewe_version: "0.57.0-beta".into(),
            laptop: Some(true),
            game: Some(Game {
                level: "ultra".into(),
                effective_level: Some("ultra".into()),
                auto: Some(true),
                display: Some("auto".into()),
                displays: vec![
                    Display {
                        name: "eDP-1".into(),
                        vrr_capable: Some(true),
                        external: Some(false),
                        refresh: 120.0,
                        ..Default::default()
                    },
                    ext.clone(),
                ],
                fullscreen: Some(false),
                fps_cap: Some("off".into()),
                fps_cap_ready: Some(true),
                laptop: Some(true),
                mangohud_ready: Some(true),
                ntsync_ready: Some(true),
            }),
            power: Some(Power {
                supported: true,
                on: false,
                mode: Some("off".into()),
                pl1_w: Some(37.0),
                firmware_pl1_w: Some(37.0),
                base_w: Some(17.0),
                laptop: Some(true),
            }),
            steam: true,
            mangohud: true,
            ntsync: Some((true, true)),
            charge_limit: Some(100),
            displays: vec![ext],
            disks: vec![Disk {
                path: "/".into(),
                used_pct: 61,
                free_gb: 300,
            }],
            updates: Some(0),
            firmware: Some(0),
            safe_set_up: Some(true),
            sync_on: Some(true),
        }
    }

    #[test]
    fn the_owners_laptop_gets_the_gaming_ideas() {
        let f = owner_box();
        assert_eq!(
            ids(&f),
            [
                "game-level-quiet",
                "game-fps-cap",
                "game-fullscreen",
                "power-limits",
                "charge-limit"
            ]
        );
        let all = ideas(&f);
        // auto exists in this ewe-game: it is what is offered
        assert_eq!(
            all[0].action,
            conf("Set it to Auto", "desktop.game.level", json!("auto"))
        );
        assert!(
            all[1]
                .why
                .starts_with("LS27D60xU (DP-1) has no variable refresh")
                && all[1].why.contains("100 Hz"),
            "{}",
            all[1].why
        );
        assert_eq!(
            all[3].why,
            "Your laptop runs at up to 37 W in every power mode. Quiet power limits hold Balanced at 17 W, like Windows."
        );
        match &all[3].action {
            Act::Command { command, undo, .. } => {
                assert_eq!(command, "ewe-power set auto");
                assert_eq!(undo.as_deref(), Some("ewe-power set off"));
            }
            a => panic!("{a:?}"),
        }
    }

    #[test]
    fn nothing_is_known_nothing_is_said() {
        assert!(ideas(&Facts::default()).is_empty());
    }

    #[test]
    fn ultra_only_bothers_a_laptop_and_an_older_ewe_game_gets_balanced() {
        let mut f = Facts {
            game: Some(game("ultra")),
            ..Default::default()
        };
        assert!(ids(&f).is_empty(), "a desktop may stay on ultra");
        f.laptop = Some(true);
        let a = ideas(&f);
        assert_eq!(a[0].id, "game-level-quiet");
        assert_eq!(
            a[0].action,
            conf(
                "Set it to Balanced",
                "desktop.game.level",
                json!("balanced")
            )
        );
        f.game = Some(game("balanced"));
        assert!(ids(&f).is_empty());
    }

    #[test]
    fn the_cap_needs_steam_an_uncapped_game_and_a_fixed_refresh_display() {
        let mut f = owner_box();
        f.game.as_mut().unwrap().fps_cap = Some("auto".into());
        assert!(!ids(&f).contains(&"game-fps-cap".to_string()));
        let mut f = owner_box();
        f.steam = false;
        assert!(!ids(&f).iter().any(|i| i.starts_with("game-fps")));
        // the game display named: the laptop's own, which has VRR
        let mut f = owner_box();
        f.game.as_mut().unwrap().display = Some("eDP-1".into());
        assert!(!ids(&f).contains(&"game-fps-cap".to_string()));
        // the cap not ready: MangoHud's idea comes instead
        let mut f = owner_box();
        f.mangohud = false;
        f.game.as_mut().unwrap().fps_cap_ready = Some(false);
        f.game.as_mut().unwrap().mangohud_ready = Some(false);
        let i = ids(&f);
        assert!(!i.contains(&"game-fps-cap".to_string()));
        assert!(i.contains(&"mangohud".to_string()));
        // an ewe-game without fps_cap says nothing about it
        let mut f = owner_box();
        f.game.as_mut().unwrap().fps_cap = None;
        assert!(!ids(&f).contains(&"game-fps-cap".to_string()));
        // ewe-game's ready.mangohud and ready.ntsync come first
        let mut f = owner_box();
        f.game.as_mut().unwrap().mangohud_ready = Some(false);
        f.game.as_mut().unwrap().ntsync_ready = Some(false);
        let i = ids(&f);
        assert!(
            i.contains(&"mangohud".to_string()) && i.contains(&"ntsync".to_string()),
            "{i:?}"
        );
        // …but no ntsync idea for a kernel that has none
        f.ntsync = Some((false, false));
        assert!(!ids(&f).contains(&"ntsync".to_string()));
    }

    #[test]
    fn mangohud_and_ntsync_only_with_steam() {
        let mut f = Facts {
            mangohud: false,
            ntsync: Some((true, false)),
            ..Default::default()
        };
        assert!(ids(&f).is_empty());
        f.steam = true;
        assert_eq!(ids(&f), ["mangohud", "ntsync"]);
        for a in ideas(&f) {
            match a.action {
                Act::Command {
                    command, terminal, ..
                } => {
                    assert!(terminal, "sudo needs a person: {command}");
                    // the house guard never refuses what an idea offers
                    let v = crate::shell::assess(&command);
                    assert!(
                        !matches!(v.verdict, crate::shell::Verdict::Refused(_)),
                        "{command}"
                    );
                    assert!(v.terminal, "{command}");
                }
                x => panic!("{x:?}"),
            }
        }
        // no module in this kernel, or loaded already: nothing to say
        f.ntsync = Some((false, false));
        assert_eq!(ids(&f), ["mangohud"]);
        f.ntsync = Some((true, true));
        f.mangohud = true;
        assert!(ids(&f).is_empty());
    }

    #[test]
    fn power_limits_only_when_supported_and_off() {
        let mut f = Facts {
            power: Some(Power {
                supported: false,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(ids(&f).is_empty());
        f.power = Some(Power {
            supported: true,
            on: true,
            mode: Some("auto".into()),
            ..Default::default()
        });
        assert!(ids(&f).is_empty());
        // chosen auto but not holding (Performance, thermald, locked zones,
        // the service starting): turning it "on" again would change nothing
        f.power.as_mut().unwrap().on = false;
        assert!(ids(&f).is_empty(), "mode auto is on, whatever holds now");
        // an ewe-power that does not say its mode: nothing to say
        f.power.as_mut().unwrap().mode = None;
        assert!(ids(&f).is_empty());
        f.power.as_mut().unwrap().mode = Some("off".into());
        assert_eq!(ids(&f), ["power-limits"]);
        assert_eq!(
            ideas(&f)[0].why,
            "Your laptop runs at its full power in every power mode. Quiet power limits let Balanced and Power saver use less, like Windows."
        );
        // the real ewe-power's status (ewe ad61954), updated machine
        let p = Power::from_json(&json!({"ok": true, "supported": true, "reason": "Off: turn it on in Settings.",
            "on": false, "mode": "off", "mechanism": "firmware", "profile": "balanced", "base_w": 17,
            "pl1_w": 37, "pl2_w": 40, "firmware_pl1_w": 37, "firmware_pl2_w": 40, "laptop": true,
            "zones": [], "errors": []})).unwrap();
        assert_eq!(
            (p.mode.as_deref(), p.base_w, p.firmware_pl1_w),
            (Some("off"), Some(17.0), Some(37.0))
        );
    }

    #[test]
    fn refresh_disk_updates_firmware_and_apps() {
        let f = Facts {
            displays: displays_of(&json!([
                {"name": "DP-1", "description": "Dell Inc. DELL S2721DGF 7QX0", "width": 2560, "height": 1440,
                 "refreshRate": 59.95, "availableModes": ["2560x1440@59.95Hz", "2560x1440@164.80Hz", "1920x1080@240.00Hz"]},
                {"name": "eDP-1", "description": "BOE 0x0BCA", "width": 1920, "height": 1080, "refreshRate": 60.0,
                 "availableModes": ["1920x1080@60.00Hz", "1920x1080@48.00Hz"]},
                {"name": "HDMI-A-1", "disabled": true, "width": 1, "height": 1, "refreshRate": 30.0,
                 "availableModes": ["1x1@60Hz"]}
            ])),
            disks: vec![
                Disk {
                    path: "/".into(),
                    used_pct: 40,
                    free_gb: 300,
                },
                Disk {
                    path: "~".into(),
                    used_pct: 94,
                    free_gb: 12,
                },
            ],
            updates: Some(3),
            firmware: Some(1),
            safe_set_up: Some(false),
            sync_on: Some(false),
            ..Default::default()
        };
        assert_eq!(f.displays.len(), 2, "a disabled output is not a display");
        assert_eq!(f.displays[1].external, Some(false));
        assert_eq!(
            ids(&f),
            [
                "display-refresh:DP-1",
                "disk-full",
                "updates",
                "firmware",
                "safe-setup",
                "sync-setup"
            ]
        );
        let a = ideas(&f);
        assert_eq!(
            a[0].why,
            "S2721DGF (DP-1) runs at 60 Hz, and it can do 165 Hz at 2560×1440."
        );
        assert_eq!(a[1].why, "Your home disk is 94 % full, 12 GB left.");
        assert_eq!(a[2].why, "3 updates are waiting to be installed.");
        // every call is one an idea may make, and a valid catalog call
        for x in &a {
            if let Act::Call { command, args, .. } = &x.action {
                assert!(ADVICE_CALLS.contains(&command.as_str()), "{command}");
                crate::commands::validate(&crate::commands::Call::new(command, args.clone()))
                    .unwrap_or_else(|e| panic!("{command}: {e}"));
            }
            if let Act::Settings { page, .. } = &x.action {
                assert!(
                    crate::commands::SETTINGS_PAGES
                        .iter()
                        .any(|(p, _)| p == page),
                    "{page}"
                );
            }
        }
    }

    #[test]
    fn every_conf_idea_sets_a_known_key() {
        let mut f = owner_box();
        f.game.as_mut().unwrap().auto = Some(false);
        let all = ideas(&f);
        assert!(all.iter().any(|a| a.id == "game-auto"));
        for a in all {
            if let Act::Conf { key, .. } = &a.action {
                assert!(ADVICE_KEYS.contains(&key.as_str()), "{key}");
            }
            assert!(
                RULE_IDS
                    .iter()
                    .any(|r| a.id == *r || (r.ends_with(':') && a.id.starts_with(r))),
                "{}",
                a.id
            );
            // plain and short: one sentence, about this machine
            assert!(a.why.len() < 200 && a.why.ends_with('.'), "{}", a.why);
        }
    }

    #[test]
    fn ewe_game_status_parses_old_and_new() {
        // ewe 0.56's ewe-game: no display fields, no cap
        let old = Game::from_json(
            &json!({"ok": true, "on": false, "level": "ultra", "auto": true,
            "close_apps": true, "ready": {"gamemode": true}}),
        )
        .unwrap();
        assert_eq!(old.level, "ultra");
        assert_eq!(old.fps_cap, None);
        assert_eq!(old.effective_level, None);
        assert!(old.game_display().is_none());
        // the gaming wave's
        let new = Game::from_json(&json!({"ok": true, "level": "auto", "effective_level": "balanced",
            "display": "eDP-1", "fullscreen": true, "fps_cap": 90, "fps_cap_ready": true, "laptop": true,
            "ready": {"gamemode": true, "mangohud": true, "ntsync": false},
            "displays": [{"name": "eDP-1", "description": "BOE", "width": 1920, "height": 1080,
                          "refresh": 60.0, "scale": 1.0, "vrr_capable": true, "vrr": false, "external": false}]}))
        .unwrap();
        assert_eq!(new.fps_cap.as_deref(), Some("90"));
        assert_eq!(
            (new.mangohud_ready, new.ntsync_ready),
            (Some(true), Some(false))
        );
        // null is no cap
        let none =
            Game::from_json(&json!({"ok": true, "level": "ultra", "fps_cap": null})).unwrap();
        assert_eq!(none.fps_cap.as_deref(), Some("off"));
        assert_eq!(new.game_display().unwrap().name, "eDP-1");
        assert!(Game::from_json(&json!({"ok": false, "error": "x"})).is_none());
        assert!(
            Power::from_json(&json!({"ok": true})).is_none(),
            "no `supported`: unknown"
        );
    }

    #[test]
    fn the_summary_says_nothing_of_the_users_own() {
        let s = owner_box().summary();
        assert!(s.contains("ewe 0.57.0-beta; a laptop"), "{s}");
        assert!(
            s.contains("power limits: chosen off, not holding now, firmware PL1 37 W, base 17 W"),
            "{s}"
        );
        assert!(
            s.contains("display LS27D60xU (DP-1): 2560x1440 at 100 Hz"),
            "{s}"
        );
        assert!(!s.contains("HNBXC00938"), "no serial numbers: {s}");
    }

    #[test]
    fn the_users_words_for_ideas() {
        for t in [
            "What can I do?",
            "check my setup",
            "Suggest settings.",
            "any ideas for this computer",
        ] {
            assert!(asks_for_ideas(t), "{t}");
        }
        for t in [
            "what can I do about the noise",
            "check my mail",
            "settings",
            "volume 60",
        ] {
            assert!(!asks_for_ideas(t), "{t}");
        }
        assert!(asks_to_reset("Suggest everything again."));
        assert!(!asks_to_reset("suggest a film"));
    }

    #[test]
    fn a_model_can_never_reach_the_advisor() {
        // the island's row buttons send `advice.do`; a model's ACTION goes
        // through the catalog, which has nothing of the sort
        for c in ["advice.do", "advice", "advice_do", "advice.reset"] {
            let call = crate::commands::Call::new(c, json!({"id": "game-level-quiet"}));
            assert!(crate::commands::validate(&call).is_err(), "{c}");
        }
        assert!(
            crate::commands::CATALOG
                .iter()
                .all(|c| !c.name.contains("advice") && !c.name.contains("job"))
        );
    }
}
