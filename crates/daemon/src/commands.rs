//! Running a [`Call`] from the catalog (`companion_core::commands`).
//!
//! Every command here is a read (T0: it shows what it found, as rows the
//! island draws) or a desktop action (T1, decision 6): it runs at once,
//! says in one line what it did, and offers Undo where there is a way
//! back. Commands go through argv only, never a shell, with a short
//! budget. The ones only the shell can do (Do not disturb, opening apps,
//! screenshots, the browser) are sent to the island as `do` messages, so an
//! app the companion opens belongs to the desktop, not to this daemon's
//! unit, and survives a daemon restart.
//!
//! ewe browser, Safe and the finder have their own modules
//! ([`crate::browser`], [`crate::safe`], [`crate::finder`]), and so do the
//! clock and dates ([`crate::clock`]), this computer's state
//! ([`crate::system`]), windows and workspaces ([`crate::windows`]) and
//! what the user asked Shaun to remember ([`crate::memory`]).
//!
//! What a command found may go to a model as [`Outcome::facts`]: numbers,
//! generic app names, sizes; never a name of the user's (a file, a window's
//! title, a network, an address).

use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use companion_core::commands::{self as catalog, Call};
use serde_json::{Value, json};
use tokio::process::Command;

use crate::hub::Hub;
use crate::{
    browser, clock, desktop, finder, lookup, media, memory, notes, places, safe, system, timers,
    windows,
};

const BUDGET: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Outcome {
    pub ok: bool,
    pub line: String,
    pub undo: Option<Call>,
    /// an Undo that is not a catalog command (a note Shaun wrote is
    /// deleted): never reachable from a model's ACTION
    pub undo_with: Option<crate::hub::Undo>,
    /// ewe browser's own Undo: the argv lists its reply carried
    pub undo_browser: Vec<Vec<String>>,
    /// the words named nothing here (no such app, no such folder): when
    /// they came from the offline matcher, the chat treats them as a
    /// question instead ("open the pod bay doors")
    pub miss: bool,
    /// what it found, as rows the island draws (`chat.reply` `rows`):
    /// `{title, detail, icon, actions: [{label, command, args} | {label, copy}]}`
    pub rows: Vec<Value>,
    /// a button under the line ("Unlock Safe")
    pub action: Option<(String, Call)>,
    /// what the conversation keeps instead of `line`, so a model sees
    /// "done" or a count, never a name (Safe's logins, found files, the
    /// browser's pages). Set, the line is shown on the island only
    pub private: Option<String>,
    /// a command that must be confirmed first (ewe browser's tier 2): the
    /// exact command line, offered with Run like any proposal
    pub propose: Option<(String, String)>,
    /// what puts the proposal back once it ran: offered as Undo after the
    /// Run click (a setting's old value)
    pub propose_undo: Option<String>,
    /// what it found, safe to hand to a model: numbers, generic app names
    /// ("chrome"), category sizes, the time, a sum. Never a name of the
    /// user's (a file under Downloads, a window's title, a network's name,
    /// an address): those stay in rows, with a `private` line
    pub facts: Option<String>,
}

pub(crate) fn done(line: impl Into<String>, undo: Option<Call>) -> Outcome {
    Outcome {
        ok: true,
        line: line.into(),
        undo,
        ..Default::default()
    }
}

pub(crate) fn failed(line: impl Into<String>) -> Outcome {
    Outcome {
        line: line.into(),
        ..Default::default()
    }
}

pub(crate) fn missed(line: impl Into<String>) -> Outcome {
    Outcome {
        miss: true,
        ..failed(line)
    }
}

impl Outcome {
    /// The same outcome, with what a model may see of it.
    pub(crate) fn private(mut self, line: impl Into<String>) -> Outcome {
        self.private = Some(line.into());
        self
    }

    /// The same outcome, with the facts a model may be handed.
    pub(crate) fn facts(mut self, facts: impl Into<String>) -> Outcome {
        self.facts = Some(facts.into());
        self
    }

    /// The facts are the line itself (a time, a sum, a conversion).
    pub(crate) fn line_is_facts(self) -> Outcome {
        let f = self.line.clone();
        self.facts(f)
    }
}

// ── one-time tokens: a button that acts only when clicked ──────────────────

/// 96 random bits as hex: a token no model can guess. A button's call
/// carries it to the island and back; the conversation never holds it.
pub(crate) fn secret_token() -> String {
    use std::io::Read;
    let mut b = [0u8; 12];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .is_err()
    {
        // no /dev/urandom: still one-time, only easier to guess
        return companion_core::id::new_id("k");
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// How long a button that asks first stays good.
const OFFER_TTL: Duration = Duration::from_secs(120);

/// What each one-time token stands for (the windows a Close button
/// closes), for [`OFFER_TTL`], the last few only. A call without a token
/// that is here only ever offers the button again.
pub(crate) struct Offers<T> {
    list: Mutex<Vec<(String, T, Instant)>>,
}

impl<T> Offers<T> {
    pub(crate) const fn new() -> Offers<T> {
        Offers {
            list: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn keep(&self, v: T) -> String {
        let token = secret_token();
        let mut l = self.list.lock().unwrap_or_else(|p| p.into_inner());
        l.retain(|(_, _, t)| t.elapsed() < OFFER_TTL);
        l.push((token.clone(), v, Instant::now()));
        let over = l.len().saturating_sub(8);
        l.drain(..over);
        token
    }

    /// The token's value, once, while it is good.
    pub(crate) fn take(&self, token: &str) -> Option<T> {
        let mut l = self.list.lock().unwrap_or_else(|p| p.into_inner());
        let i = l.iter().position(|(t, _, _)| t == token)?;
        let (_, v, made) = l.remove(i);
        (made.elapsed() < OFFER_TTL).then_some(v)
    }
}

/// What the island answers when no app goes by that name.
const NOT_FOUND: &str = "not-found";

pub(crate) async fn run_argv(cmd: &str, args: &[&str], hypr: &str) -> Result<String, String> {
    run_argv_within(cmd, args, hypr, BUDGET).await
}

/// `run_argv` with its own time limit, for a tool that does several things
/// in one call (ewe-game stops a service and starts GameMode).
pub(crate) async fn run_argv_within(
    cmd: &str,
    args: &[&str],
    hypr: &str,
    budget: Duration,
) -> Result<String, String> {
    let mut c = Command::new(cmd);
    c.args(args).stdin(Stdio::null()).kill_on_drop(true);
    if !hypr.is_empty() {
        c.env("HYPRLAND_INSTANCE_SIGNATURE", hypr);
    }
    match tokio::time::timeout(budget, c.output()).await {
        Ok(Ok(o)) if o.status.success() => {
            Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
        }
        Ok(Ok(o)) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Ok(Err(_)) => Err(format!("{cmd} is not installed")),
        Err(_) => Err(format!("{cmd} did not answer")),
    }
}

// ── sound (PipeWire's wpctl) ───────────────────────────────────────────────

const SINK: &str = "@DEFAULT_AUDIO_SINK@";

/// (percent, muted) from `Volume: 0.40 [MUTED]`
pub(crate) async fn volume() -> Option<(i64, bool)> {
    let out = run_argv("wpctl", &["get-volume", SINK], "").await.ok()?;
    let frac: f64 = out.split_whitespace().nth(1)?.parse().ok()?;
    Some(((frac * 100.0).round() as i64, out.contains("MUTED")))
}

async fn volume_line() -> String {
    match volume().await {
        Some((_, true)) => "Muted".into(),
        Some((p, false)) => format!("Volume {p} %"),
        None => "Volume changed".into(),
    }
}

// ── brightness (brightnessctl) ─────────────────────────────────────────────

/// the percent from `intel_backlight,backlight,240,25%,960`
pub(crate) async fn brightness() -> Option<i64> {
    let out = run_argv("brightnessctl", &["-m"], "").await.ok()?;
    out.lines()
        .next()?
        .split(',')
        .nth(3)?
        .trim_end_matches('%')
        .parse()
        .ok()
}

/// What an `open` says it did. ewe Settings (0.18 to 0.22) opens on
/// Appearance whatever page is asked for, so the line names the page to
/// pick.
fn open_line(what: &str, page: &str) -> String {
    let label = catalog::page_label(what, page);
    match (what, label) {
        ("settings", Some("Appearance") | None) => "Opened ewe Settings".into(),
        ("settings", Some(l)) => format!("Opened ewe Settings → {l}"),
        ("komble", Some(l)) if page.starts_with("search=") => {
            format!("Opened Komble's {l}, searching for {}", &page[7..])
        }
        ("komble", Some(l)) => format!("Opened {l} in Komble"),
        ("komble", None) => "Opened Komble".into(),
        ("quicksettings", Some("Quick settings") | None) => "Opened Quick settings".into(),
        ("quicksettings", Some(l)) => format!("Opened {l} in Quick settings"),
        ("overview", _) => "Opened the Overview".into(),
        ("sync", _) => "Opened ewe Sync".into(),
        ("terminal", _) => "Opened a terminal".into(),
        _ => "Opened Files".into(),
    }
}

pub async fn run(hub: &Arc<Hub>, call: &Call) -> Outcome {
    if let Err(e) = catalog::validate(call) {
        return failed(e);
    }
    let a = &call.args;
    let hypr = hub.env().hypr;
    match call.command.as_str() {
        "volume_set" | "volume_change" => {
            let before = volume().await;
            let arg = if call.command == "volume_set" {
                format!("{:.2}", a["percent"].as_i64().unwrap_or(0) as f64 / 100.0)
            } else {
                let d = a["delta"].as_i64().unwrap_or(0);
                format!("{}%{}", d.abs(), if d >= 0 { "+" } else { "-" })
            };
            match run_argv("wpctl", &["set-volume", "-l", "1.5", SINK, &arg], "").await {
                Ok(_) => {
                    // turning it up while muted means "I want to hear it"
                    if before.is_some_and(|(_, m)| m) && call.command == "volume_set" {
                        let _ = run_argv("wpctl", &["set-mute", SINK, "0"], "").await;
                    }
                    done(
                        volume_line().await,
                        before.map(|(p, _)| Call::new("volume_set", json!({"percent": p}))),
                    )
                }
                Err(_) => failed("Could not change the volume (wpctl)."),
            }
        }
        "mute" => {
            let state = match a.get("on").and_then(Value::as_bool) {
                Some(true) => "1",
                Some(false) => "0",
                None => "toggle",
            };
            match run_argv("wpctl", &["set-mute", SINK, state], "").await {
                Ok(_) => {
                    let muted = volume().await.is_some_and(|(_, m)| m);
                    done(
                        if muted { "Muted" } else { "Sound on" },
                        Some(Call::new("mute", json!({"on": !muted}))),
                    )
                }
                Err(_) => failed("Could not mute (wpctl)."),
            }
        }
        "brightness_set" | "brightness_change" => {
            let before = brightness().await;
            let arg = if call.command == "brightness_set" {
                format!("{}%", a["percent"].as_i64().unwrap_or(50))
            } else {
                let d = a["delta"].as_i64().unwrap_or(0);
                format!("{}%{}", d.abs(), if d >= 0 { "+" } else { "-" })
            };
            match run_argv("brightnessctl", &["-q", "set", &arg], "").await {
                Ok(_) => {
                    let now = brightness()
                        .await
                        .map(|p| format!("Brightness {p} %"))
                        .unwrap_or("Brightness changed".into());
                    done(
                        now,
                        before.map(|p| Call::new("brightness_set", json!({"percent": p.max(1)}))),
                    )
                }
                Err(_) => {
                    failed("This screen's brightness cannot be changed here (brightnessctl).")
                }
            }
        }
        "media" => {
            let verb = match a["action"].as_str().unwrap_or("") {
                "next" => "next",
                "previous" => "previous",
                _ => "play-pause",
            };
            match run_argv("playerctl", &[verb], "").await {
                Ok(_) if verb == "play-pause" => {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    let st = run_argv("playerctl", &["status"], "")
                        .await
                        .unwrap_or_default();
                    done(
                        if st == "Playing" { "Playing" } else { "Paused" },
                        Some(call.clone()),
                    )
                }
                Ok(_) => done(
                    if verb == "next" {
                        "Next track"
                    } else {
                        "Previous track"
                    },
                    None,
                ),
                Err(_) => failed("Nothing is playing."),
            }
        }
        "dnd" => {
            let on = a["on"].as_bool().unwrap_or(true);
            let was = hub.env().dnd;
            match hub.shell_do("dnd", json!({"on": on})).await {
                Ok(_) => done(
                    if on {
                        "Do not disturb on"
                    } else {
                        "Do not disturb off"
                    },
                    (was != on).then(|| Call::new("dnd", json!({"on": was}))),
                ),
                Err(e) => failed(e),
            }
        }
        "game_mode" => game_mode(hub, a["on"].as_bool().unwrap_or(true), &hypr).await,
        "screenshot" => {
            let mode = match a["mode"].as_str().unwrap_or("region") {
                "window" => "activewindow",
                m => m,
            };
            match hub.shell_do("screenshot", json!({"mode": mode})).await {
                Ok(_) => done("Screenshot", None),
                Err(e) => failed(e),
            }
        }
        "lock" => match run_argv("loginctl", &["lock-session"], "").await {
            Ok(_) => done("Locked", None),
            Err(_) => failed("Could not lock the screen."),
        },
        "open" => {
            let what = a["what"].as_str().unwrap_or("");
            let page = a.get("page").and_then(Value::as_str).unwrap_or("");
            match hub
                .shell_do("open", json!({"what": what, "page": page}))
                .await
            {
                Ok(_) => done(open_line(what, page), None),
                Err(e) => failed(e),
            }
        }
        // ewe browser's own command line when it has one, else the page
        // opened as before (the island's `browse`)
        "web_search" => {
            let q = a["query"].as_str().unwrap_or("").trim();
            let site = a.get("site").and_then(Value::as_str).map(str::trim);
            match (browser::cli().await, site) {
                (Some(cli), Some(site)) if !site.is_empty() => {
                    browser::site_search(hub, &cli, q, site).await
                }
                (Some(cli), _) => browser::search(hub, &cli, q).await,
                (None, _) => browse(hub, call).await,
            }
        }
        "play_music" => {
            let q = a["query"].as_str().unwrap_or("").trim();
            match browser::cli().await {
                Some(cli) => browser::play(hub, &cli, q).await,
                None => browse(hub, call).await,
            }
        }
        "open_url" => {
            browser::open_url(
                hub,
                a["url"].as_str().unwrap_or(""),
                a.get("workspace").and_then(Value::as_str),
            )
            .await
        }
        "browser_bookmark" => browser::bookmark(hub).await,
        "browser_bookmarks" => {
            browser::bookmarks(hub, a.get("query").and_then(Value::as_str).unwrap_or("")).await
        }
        "browser_nav" => browser::nav(hub, a["action"].as_str().unwrap_or("")).await,
        "browser_tab_do" => {
            browser::tab_do(
                hub,
                a["action"].as_str().unwrap_or(""),
                a.get("id").and_then(Value::as_str),
                a.get("words").and_then(Value::as_str).unwrap_or(""),
            )
            .await
        }
        "browser_workspace" => {
            browser::workspace(
                hub,
                a["action"].as_str().unwrap_or(""),
                a.get("name").and_then(Value::as_str),
            )
            .await
        }
        "browser_downloads" => browser::downloads(hub).await,
        "browser_download" => {
            // `path` is the island's to show; the file opened is the one
            // ewe browser's own list names for the id
            browser::download(
                hub,
                a["id"].as_str().unwrap_or(""),
                a["action"].as_str().unwrap_or(""),
            )
            .await
        }
        "browser_page" => browser::page_open(hub, a["page"].as_str().unwrap_or("")).await,
        "browser_history" => {
            browser::history(hub, a.get("query").and_then(Value::as_str).unwrap_or("")).await
        }
        "browser_tabs" => browser::tabs(hub).await,
        "browser_tab" => {
            browser::tab(
                hub,
                a.get("id").and_then(Value::as_str),
                a.get("words").and_then(Value::as_str).unwrap_or(""),
            )
            .await
        }
        "find_files" => finder::run(a).await,
        "open_file" => open_file(hub, a["path"].as_str().unwrap_or("").trim()).await,
        "safe_copy" => safe::copy(hub, a).await,
        "safe_login" => safe::login(hub, a["query"].as_str().unwrap_or("")).await,
        "safe_lock" => safe::lock(hub).await,
        "safe_unlock" => safe::unlock(hub, a.get("then")).await,
        "safe_status" => safe::status(hub).await,
        "launch_app" => {
            let app = a["app"].as_str().unwrap_or("").trim().to_string();
            let words = a
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            // "open kitty in documents", or the other way round: "open
            // documents in nemo"
            let (app, path) = if words.is_empty() {
                (app, None)
            } else if let Some(p) = places::resolve(&words) {
                (app, Some(p))
            } else if let Some(p) = places::resolve(&app) {
                (words, Some(p))
            } else {
                return missed(format!("I can't find a folder called {words}."));
            };
            let id = places::default_app(&app)
                .await
                .unwrap_or_else(|| app.clone());
            // a terminal starts in a folder, so a file gives its folder
            let dir = path.as_ref().map(|p| {
                if p.is_dir() {
                    p.clone()
                } else {
                    p.parent().unwrap_or(p).to_path_buf()
                }
            });
            let args = json!({
                "app": id,
                "path": path.as_ref().map(|p| p.to_string_lossy().to_string()),
                "dir": dir.as_ref().map(|p| p.to_string_lossy().to_string()),
            });
            match hub.shell_do("launch", args).await {
                Ok(r) => {
                    let name = r
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or(&app)
                        .to_string();
                    done(
                        match &path {
                            Some(p) => format!("Opened {name} in {}", places::show(p)),
                            None => format!("Opened {name}"),
                        },
                        None,
                    )
                }
                Err(e) if e == NOT_FOUND => missed(format!("There is no app called {app} here.")),
                Err(e) => failed(e),
            }
        }
        "open_folder" => {
            let words = a["path"].as_str().unwrap_or("").trim();
            // a folder by its words, else the finder's best folder of that
            // name anywhere under home ("open the ewe-safe folder")
            let p = match places::resolve(words) {
                Some(p) => p,
                None => match finder::best_folder(words).await {
                    Some(p) => p,
                    None => return missed(format!("I can't find a folder called {words}.")),
                },
            };
            show_folder(hub, &p).await
        }
        "timer" => timers::set(hub, a),
        "timers" => timers::list(hub),
        "timer_cancel" => timers::cancel(hub, a.get("id").and_then(Value::as_str)),
        "calc" => {
            let e = a["expr"].as_str().unwrap_or("").trim();
            match companion_core::calc::eval(e) {
                Some(v) => {
                    done(format!("{e} = {}", companion_core::calc::show(v)), None).line_is_facts()
                }
                None => failed("That is not a sum I can work out."),
            }
        }
        "convert" => {
            let v = a["value"].as_f64().unwrap_or(0.0);
            let (from, to) = (
                a["from"].as_str().unwrap_or(""),
                a["to"].as_str().unwrap_or(""),
            );
            match companion_core::units::line(v, from, to) {
                Some(l) => done(l, None).line_is_facts(),
                None => failed("Those are not units I can convert (and never currencies)."),
            }
        }
        "clock" => clock::now(a.get("place").and_then(Value::as_str)).await,
        "date_math" => clock::date_math(a),
        "system_info" => system::info(hub, a).await,
        "disk_usage" => system::disk_usage().await,
        "workspace" => windows::workspace(a, &hypr).await,
        "window" => windows::window(a, &hypr).await,
        "remember" => memory::remember(hub, a),
        "memories" => memory::list(hub, a),
        "forget" => memory::forget(hub, a),
        "wifi" => desktop::wifi(a["on"].as_bool().unwrap_or(true)).await,
        "bluetooth" => desktop::bluetooth(a["on"].as_bool().unwrap_or(true)).await,
        "bluetooth_device" => desktop::bluetooth_device(a).await,
        "airplane_mode" => desktop::airplane(a).await,
        "keep_awake" => desktop::keep_awake(a["on"].as_bool().unwrap_or(true)).await,
        // T2/T3: shown with Run, never run from here
        "theme_mode" | "power" | "empty_trash" => desktop::proposal(call).await,
        // the 2026-11-21 wave: knowledge beyond the pack, media, languages,
        // settings by text
        "whats_new" => lookup::whats_new(hub, a),
        "learn" => notes::learn(a),
        "notes" => notes::list(a),
        "wiki" => lookup::wiki(a["query"].as_str().unwrap_or("")).await,
        "man_page" => {
            lookup::man_page(
                a["name"].as_str().unwrap_or(""),
                a.get("query").and_then(Value::as_str).unwrap_or(""),
            )
            .await
        }
        "play_local" => media::play_local(hub, a).await,
        "play_link" => media::play_link(hub, a).await,
        "now_playing" => media::now_playing().await,
        "why_no_play" => media::why_no_play(hub, a).await,
        "show_file" => media::show_file(hub, a["path"].as_str().unwrap_or("")).await,
        "open_with" => media::open_with(hub, a["path"].as_str().unwrap_or("")).await,
        "keyboard_layout" => desktop::keyboard_layout(a, &hypr).await,
        "typing_add" => desktop::typing_add(hub, a).await,
        "dock_display" => desktop::dock_display(a).await,
        "bar_fold" => desktop::bar_fold(a).await,
        "force_quit" => windows::force_quit(a, &hypr).await,
        // never from here: a proposal waits for its Run click (chat.rs)
        "run_shell" => failed("A shell command runs from its Run button in the chat."),
        other => failed(format!("No command called {other}.")),
    }
}

/// A page opened the old way, for a browser without its own command line:
/// the island's `browse` (ewe browser when installed, else the default
/// browser).
pub(crate) async fn browse(hub: &Arc<Hub>, call: &Call) -> Outcome {
    let a = &call.args;
    let q = a.get("query").and_then(Value::as_str).unwrap_or("").trim();
    // a site's own search needs ewe browser's command line: the whole
    // phrase goes to the web instead
    let whole;
    let q = match a.get("site").and_then(Value::as_str).map(str::trim) {
        Some(site) if !site.is_empty() && call.command == "web_search" => {
            whole = format!("{q} on {site}");
            whole.as_str()
        }
        _ => q,
    };
    let (url, line) = match call.command.as_str() {
        "web_search" => (catalog::search_url(q), format!("Searching the web for {q}")),
        "play_music" => (
            catalog::music_url(q),
            format!("Looking up {q} in YouTube Music"),
        ),
        _ => (
            a["url"].as_str().unwrap_or("").to_string(),
            "Opened the page".to_string(),
        ),
    };
    match hub.shell_do("browse", json!({"url": url})).await {
        Ok(r) => {
            // ewe-browser when it is installed, else the default browser;
            // the protocol value stays the command, the line says its name
            let via = match r.get("via").and_then(Value::as_str).unwrap_or("") {
                "ewe-browser" => "ewe Browser",
                v => v,
            };
            done(
                if via.is_empty() {
                    line
                } else {
                    format!("{line} · {via}")
                },
                None,
            )
        }
        Err(e) => failed(e),
    }
}

/// A folder in the file manager; a file shows in its folder. The file
/// manager is the one Settings → Default apps chose, else ewe Files
/// (Super+E since ewe 0.44), else Nemo.
pub(crate) async fn show_folder(hub: &Arc<Hub>, p: &std::path::Path) -> Outcome {
    let dir = if p.is_dir() {
        p.to_path_buf()
    } else {
        p.parent().unwrap_or(p).to_path_buf()
    };
    // ewe Files since ewe 0.44 (Super+E), Nemo before
    let fm = match places::default_app("file manager").await {
        Some(fm) => fm,
        None if crate::context::tool("ewe-files-app").is_some() => "ewe-files-app".into(),
        None => "nemo".into(),
    };
    let d = dir.to_string_lossy().to_string();
    match hub
        .shell_do("launch", json!({"app": fm, "path": d, "dir": d}))
        .await
    {
        Ok(_) => done(format!("Opened {}", places::show(&dir)), None),
        Err(e) if e == NOT_FOUND => failed("There is no file manager here."),
        Err(e) => failed(e),
    }
}

/// A file in its default app (Settings → Default apps, through xdg-mime);
/// a folder in the file manager.
pub(crate) async fn open_file(hub: &Arc<Hub>, words: &str) -> Outcome {
    let Some(p) = places::resolve(words) else {
        return failed("That file is not there any more.");
    };
    if p.is_dir() {
        return show_folder(hub, &p).await;
    }
    let Some(app) = places::app_for_file(&p).await else {
        return failed("No app opens this kind of file. Pick one in ewe Settings → Default apps.");
    };
    let dir = p.parent().unwrap_or(&p).to_string_lossy().to_string();
    let path = p.to_string_lossy().to_string();
    match hub
        .shell_do("launch", json!({"app": app, "path": path, "dir": dir}))
        .await
    {
        Ok(r) => {
            let name = r.get("name").and_then(Value::as_str).unwrap_or(&app);
            let file = p.file_name().map(|n| n.to_string_lossy().to_string());
            done(
                format!("Opened {} in {name}", file.unwrap_or_default()),
                None,
            )
            .private("Opened the file.")
        }
        Err(e) if e == NOT_FOUND => failed("The app for this kind of file is not installed."),
        Err(e) => failed(e),
    }
}

/// Game mode. From ewe 0.42 it belongs to the desktop: `ewe-game` owns it
/// (the Quick settings tile, ewe Settings → Power → Gaming and GameMode's
/// own hooks use it too), at the level the user chose — Balanced, or Ultra
/// with the Performance power profile and ewe's background apps closed. One
/// game mode, one state; Shaun only asks.
///
/// On an older ewe (no `ewe-game`), Shaun's own: Do not disturb, Hyprland's
/// animations and blur off (at runtime only; `hyprctl reload` puts your
/// config back), and Feral GameMode's CPU boost held while it is on.
async fn game_mode(hub: &Arc<Hub>, on: bool, hypr: &str) -> Outcome {
    let verb = if on { "on" } else { "off" };
    match run_argv_within("ewe-game", &[verb], hypr, Duration::from_secs(30)).await {
        Ok(out) => return game_mode_ewe(hub, on, &out),
        Err(e) if e != "ewe-game is not installed" => return failed(e),
        Err(_) => {}
    }
    if on == hub.game_mode_on() {
        return done(
            if on {
                "Game mode is already on"
            } else {
                "Game mode is already off"
            },
            None,
        );
    }
    if on {
        let was_dnd = hub.env().dnd;
        let _ = hub.shell_do("dnd", json!({"on": true})).await;
        let quiet = r#"hl.config({ animations = { enabled = false }, decoration = { blur = { enabled = false } } })"#;
        let hypr_ok = run_argv("hyprctl", &["eval", quiet], hypr).await.is_ok();
        let boost = Command::new("gamemoded")
            .arg("-r")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok();
        let mut parts = vec!["notifications quiet"];
        if hypr_ok {
            parts.push("no animations or blur");
        }
        if boost.is_some() {
            parts.push("CPU boost");
        }
        hub.set_game_mode(Some((was_dnd, boost)));
        done(
            format!("Game mode on · {}", parts.join(", ")),
            Some(Call::new("game_mode", json!({"on": false}))),
        )
    } else {
        let was_dnd = hub.set_game_mode(None);
        let _ = run_argv("hyprctl", &["reload", "config-only"], hypr).await;
        let _ = hub.shell_do("dnd", json!({"on": was_dnd})).await;
        done("Game mode off", None)
    }
}

/// What `ewe-game on|off` answered (one JSON object) as Shaun's reply. The
/// desktop keeps banners quiet itself, so Do not disturb is not touched.
fn game_mode_ewe(hub: &Arc<Hub>, on: bool, out: &str) -> Outcome {
    let v: Value = serde_json::from_str(out).unwrap_or(Value::Null);
    if v.get("ok") == Some(&Value::Bool(false)) {
        return failed(
            v.get("error")
                .and_then(Value::as_str)
                .unwrap_or("Game mode did not start.")
                .to_string(),
        );
    }
    let now_on = v.get("on").and_then(Value::as_bool).unwrap_or(on);
    hub.set_game_mode(if now_on {
        Some((hub.env().dnd, None))
    } else {
        None
    });
    if !now_on {
        return done("Game mode off · everything is back as it was", None);
    }
    // what runs now: with `level = auto` a laptop runs balanced, so the
    // configured level would say Ultra wrongly (ewe-game's effective_level)
    let level = match v
        .get("effective_level")
        .or_else(|| v.get("level"))
        .and_then(Value::as_str)
    {
        Some("balanced") => "Balanced",
        _ => "Ultra",
    };
    // say what could not be done (no GameMode, no power profiles), in its words
    let skipped: Vec<&str> = v
        .get("steps")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|s| s.get("ok") == Some(&Value::Bool(false)))
                .filter_map(|s| s.get("note").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    let msg = if skipped.is_empty() {
        format!("Game mode on · {level}")
    } else {
        format!("Game mode on · {level} ({})", skipped.join("; "))
    };
    done(msg, Some(Call::new("game_mode", json!({"on": false}))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn hub() -> Arc<Hub> {
        Arc::new(Hub::new(Store::memory(), false))
    }

    #[test]
    fn a_token_is_good_once() {
        let offers: Offers<u32> = Offers::new();
        let t = offers.keep(7);
        assert_eq!(t.len(), 24);
        assert!(
            companion_core::commands::validate(&Call::new(
                "window",
                json!({"action": "close", "token": t})
            ))
            .is_ok()
        );
        assert_eq!(offers.take("nope"), None);
        assert_eq!(offers.take(&t), Some(7));
        assert_eq!(offers.take(&t), None, "once");
        assert_ne!(secret_token(), secret_token());
    }

    #[test]
    fn sums_and_units_hand_their_line_to_a_model() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let h = hub();
        let o = rt.block_on(run(&h, &Call::new("calc", json!({"expr": "sqrt 144"}))));
        assert_eq!(o.line, "sqrt 144 = 12");
        assert_eq!(o.facts.as_deref(), Some("sqrt 144 = 12"));
        let o = rt.block_on(run(
            &h,
            &Call::new(
                "convert",
                json!({"value": 20, "from": "c", "to": "fahrenheit"}),
            ),
        ));
        assert_eq!(o.line, "20 °C = 68 °F");
        assert!(o.ok && o.facts.is_some());
        let o = rt.block_on(run(
            &h,
            &Call::new("convert", json!({"value": 100, "from": "usd", "to": "eur"})),
        ));
        assert!(!o.ok);
    }

    #[test]
    fn ewe_game_on_names_the_level_and_offers_undo() {
        let out = r#"{"ok": true, "on": true, "level": "ultra", "steps": [{"id": "boost", "ok": true, "note": "GameMode on"}]}"#;
        let o = game_mode_ewe(&hub(), true, out);
        assert!(o.ok);
        assert_eq!(o.line, "Game mode on · Ultra");
        assert_eq!(o.undo.map(|c| c.command), Some("game_mode".to_string()));
    }

    #[test]
    fn ewe_game_names_the_level_that_runs() {
        // level auto on a laptop runs balanced: say Balanced, never Ultra
        let out = r#"{"ok": true, "on": true, "level": "auto", "effective_level": "balanced", "steps": []}"#;
        assert_eq!(
            game_mode_ewe(&hub(), true, out).line,
            "Game mode on · Balanced"
        );
        let out = r#"{"ok": true, "on": true, "level": "ultra", "effective_level": "ultra", "steps": []}"#;
        assert_eq!(
            game_mode_ewe(&hub(), true, out).line,
            "Game mode on · Ultra"
        );
    }

    #[test]
    fn ewe_game_says_what_it_could_not_do() {
        let out = r#"{"ok": true, "on": true, "level": "balanced", "steps": [{"id": "boost", "ok": false, "note": "GameMode is not installed (Komble → gamemode)"}]}"#;
        let o = game_mode_ewe(&hub(), true, out);
        assert_eq!(
            o.line,
            "Game mode on · Balanced (GameMode is not installed (Komble → gamemode))"
        );
    }

    #[test]
    fn ewe_game_off_and_failures() {
        let o = game_mode_ewe(&hub(), false, r#"{"ok": true, "on": false}"#);
        assert!(o.ok && o.undo.is_none());
        assert!(o.line.starts_with("Game mode off"));
        let o = game_mode_ewe(
            &hub(),
            true,
            r#"{"ok": false, "error": "no Hyprland", "code": "failed"}"#,
        );
        assert!(!o.ok);
        assert_eq!(o.line, "no Hyprland");
    }
}
