//! "What you can do": setup ideas for this computer (docs/PROTOCOL.md,
//! `state.advice`), from `companion_core::advisor`'s rules over the facts
//! read here.
//!
//! When: a couple of minutes after the desktop starts for the first time
//! with this ewe (the version ewe-setup deployed, `$EWE_HOME/VERSION` or
//! `~/.local/share/ewe/VERSION`, against the one Shaun last looked at, kept
//! in companion.db), so it never lands on top of first-boot screens; then
//! after every ewe update; and when asked ("check my setup", the panel's
//! button). An install or an update ends in a notification with a count
//! only ("Shaun has 4 ideas for this computer"); when the Assistant is on,
//! a read-only setup run may phrase them better or add its own.
//!
//! Every fact is optional: a tool that is missing or slow makes its rules
//! silent. Nothing here writes ewe.conf but `ewe-conf set` on the user's
//! Do it click, and only the keys `advisor::ADVICE_KEYS` names; its Undo
//! puts the old value back.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use companion_core::advisor::{self as core, Act, Advice, Facts};
use companion_core::assistant::Kind;
use companion_core::commands::Call;
use companion_core::id::now_ms;
use companion_core::proto::{AdviceMsg, Peek};
use serde_json::{Value, json};
use tokio::process::Command;
use tracing::{info, warn};

use crate::chat::Reply;
use crate::hub::{Hub, Undo};

/// How long after the daemon starts the first look waits (first-boot
/// screens first). `EWE_COMPANION_ADVISE_DELAY_MS` in a debug daemon
/// (tests).
const FIRST_DELAY: Duration = Duration::from_secs(120);
/// Then a look at the version every ten minutes.
const EVERY: Duration = Duration::from_secs(600);
/// What one fact may take.
const BUDGET: Duration = Duration::from_secs(5);

/// What the island draws, and the facts last read.
#[derive(Default)]
pub struct Live {
    checking: bool,
    facts: Option<Facts>,
}

fn live(hub: &Hub) -> std::sync::MutexGuard<'_, Live> {
    hub.advisor.lock().unwrap_or_else(|p| p.into_inner())
}

// ── the version ─────────────────────────────────────────────────────────────

/// The ewe deployed for this user: ewe-setup's DEST/VERSION.
pub fn deployed_version() -> String {
    let dest = std::env::var_os("EWE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/ewe")));
    dest.and_then(|d| std::fs::read_to_string(d.join("VERSION")).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

// ── the facts ───────────────────────────────────────────────────────────────

/// A prefix for /sys, /dev, /proc and /usr/lib/modules: tests give a fake
/// tree; empty is the real one.
fn root() -> String {
    std::env::var("EWE_COMPANION_ROOT").unwrap_or_default()
}

/// One tool's JSON (ewe's tools print one object and exit 0).
async fn json_of(name: &str, args: &[&str], hypr: &str, budget: Duration) -> Option<Value> {
    let mut c = Command::new(crate::context::tool(name)?);
    c.args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    if !hypr.is_empty() {
        c.env("HYPRLAND_INSTANCE_SIGNATURE", hypr);
    }
    let out = tokio::time::timeout(budget, c.output()).await.ok()?.ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(text.trim())
        .ok()
        .or_else(|| crate::browser::last_json(&text))
}

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(format!("{}{path}", root()))
        .ok()
        .map(|s| s.trim().to_string())
}

/// (the kernel has ntsync, it is loaded)
fn ntsync() -> Option<(bool, bool)> {
    let r = root();
    let rel = read("/proc/sys/kernel/osrelease")?;
    let base = format!("{r}/usr/lib/modules/{rel}");
    let built_in = std::fs::read_to_string(format!("{base}/modules.builtin"))
        .is_ok_and(|t| t.lines().any(|l| l.ends_with("/ntsync.ko")));
    let module = ["", ".zst", ".xz", ".gz"].iter().any(|x| {
        std::path::Path::new(&format!("{base}/kernel/drivers/misc/ntsync.ko{x}")).exists()
    });
    let loaded = std::path::Path::new(&format!("{r}/dev/ntsync")).exists()
        || std::path::Path::new(&format!("{r}/sys/module/ntsync")).exists();
    Some((built_in || module || loaded, loaded || built_in))
}

/// (a battery of the computer's own, its charge ceiling)
fn battery() -> (Option<bool>, Option<u32>) {
    let dir = format!("{}/sys/class/power_supply", root());
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return (None, None);
    };
    let mut laptop = false;
    let mut limit = None;
    for e in rd.flatten() {
        let p = e.path();
        let get = |f: &str| {
            std::fs::read_to_string(p.join(f))
                .ok()
                .map(|s| s.trim().to_string())
        };
        // a mouse's or a phone's battery says scope Device
        if get("type").as_deref() == Some("Battery") && get("scope").as_deref() != Some("Device") {
            laptop = true;
            if limit.is_none() {
                limit = get("charge_control_end_threshold").and_then(|v| v.parse().ok());
            }
        }
    }
    (Some(laptop), limit)
}

/// Devices with a firmware update (fwupd's own cache; no download).
async fn firmware() -> Option<u32> {
    let v = json_of(
        "fwupdmgr",
        &["get-updates", "--json"],
        "",
        Duration::from_secs(10),
    )
    .await?;
    let n = v["Devices"]
        .as_array()?
        .iter()
        .filter(|d| d["Releases"].as_array().is_some_and(|r| !r.is_empty()))
        .count();
    Some(n as u32)
}

/// ewe Sync installed: signed in (`sync.enabled`)?
async fn sync_on() -> Option<bool> {
    crate::context::tool("ewe-sync")?;
    let out = crate::commands::run_argv("ewe-conf", &["get", "sync.enabled"], "").await;
    Some(matches!(out.as_deref(), Ok("true")))
}

/// Everything the rules look at; each part optional.
pub async fn gather(hub: &Arc<Hub>) -> Facts {
    let hypr = hub.env().hypr;
    let (game, power, mons, fw, safe, sync) = tokio::join!(
        json_of("ewe-game", &["status"], &hypr, BUDGET),
        json_of("ewe-power", &["status"], "", BUDGET),
        json_of("hyprctl", &["-j", "monitors"], &hypr, BUDGET),
        firmware(),
        crate::safe::set_up(hub),
        sync_on(),
    );
    let game = game.as_ref().and_then(core::Game::from_json);
    let mut displays = mons.as_ref().map(core::displays_of).unwrap_or_default();
    // variable refresh, as ewe-game knows it
    if let Some(g) = &game {
        for d in &mut displays {
            if let Some(gd) = g.displays.iter().find(|x| x.name == d.name) {
                d.vrr_capable = gd.vrr_capable;
                d.external = gd.external.or(d.external);
            }
        }
    }
    let (laptop, charge_limit) = battery();
    let g = crate::glance::read();
    let disks = g["disks"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|d| core::Disk {
                    path: d["path"].as_str().unwrap_or("").to_string(),
                    used_pct: d["used_pct"].as_u64().unwrap_or(0),
                    free_gb: d["free_gb"].as_u64().unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
    Facts {
        ewe_version: deployed_version(),
        laptop,
        game,
        power: power.as_ref().and_then(core::Power::from_json),
        steam: crate::context::tool("steam").is_some(),
        mangohud: crate::context::tool("mangohud").is_some(),
        ntsync: ntsync(),
        charge_limit,
        displays,
        disks,
        updates: g["updates"]["total"].as_u64(),
        firmware: fw,
        safe_set_up: safe,
        sync_on: sync,
    }
}

// ── the list ────────────────────────────────────────────────────────────────

fn items(hub: &Hub) -> Vec<Advice> {
    hub.store()
        .advice_get("items")
        .and_then(|v| serde_json::from_str::<Vec<Value>>(&v).ok())
        .map(|a| a.iter().filter_map(advice_of).collect())
        .unwrap_or_default()
}

fn advice_of(v: &Value) -> Option<Advice> {
    let a = &v["action"];
    let label = a["label"].as_str()?.to_string();
    let action = match a["kind"].as_str()? {
        "conf" => Act::Conf {
            label,
            key: a["key"].as_str()?.to_string(),
            value: a["value"].clone(),
        },
        "settings" => Act::Settings {
            label,
            page: a["page"].as_str()?.to_string(),
        },
        "command" => Act::Command {
            label,
            command: a["command"].as_str()?.to_string(),
            terminal: a["terminal"].as_bool().unwrap_or(false),
            undo: a["undo"].as_str().map(str::to_string),
        },
        "call" => Act::Call {
            label,
            command: a["command"].as_str()?.to_string(),
            args: a["args"].clone(),
        },
        _ => return None,
    };
    Some(Advice {
        id: v["id"].as_str()?.to_string(),
        title: v["title"].as_str()?.to_string(),
        why: v["why"].as_str().unwrap_or("").to_string(),
        action,
        source: v["source"].as_str().unwrap_or("rule").to_string(),
        reworded: v["reworded"].as_bool().unwrap_or(false),
    })
}

fn save(hub: &Hub, list: &[Advice]) {
    let v = serde_json::to_string(list).unwrap_or_else(|_| "[]".into());
    hub.store().advice_set("items", &v);
}

/// `state.advice`.
pub fn view(hub: &Hub) -> Value {
    let list = items(hub);
    let (checking, version) = {
        let l = live(hub);
        (l.checking, l.facts.as_ref().map(|f| f.ewe_version.clone()))
    };
    let st = hub.store();
    json!({
        "items": list,
        "checking": checking,
        "checked_ms": st.advice_get("checked_ms").and_then(|v| v.parse::<i64>().ok()),
        "version": version.or_else(|| st.advice_get("advised_version")),
        "hidden": st.advice_never().len(),
    })
}

fn refresh(hub: &Hub) {
    hub.push_state();
}

// ── a look ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// the first time with this ewe on this account
    Install,
    /// a newer (or another) ewe than the one last looked at
    Update,
    /// "check my setup", the panel's button
    Asked,
}

/// Read the facts, keep the ideas the user did not turn away, and (after
/// an install or an update) say how many there are and start the
/// Assistant's setup run when it is on. Returns the list.
pub async fn check(hub: &Arc<Hub>, why: Why) -> Vec<Advice> {
    {
        let mut l = live(hub);
        if l.checking {
            drop(l);
            return items(hub);
        }
        l.checking = true;
    }
    refresh(hub);
    let facts = gather(hub).await;
    let never = hub.store().advice_never();
    let list: Vec<Advice> = core::ideas(&facts)
        .into_iter()
        .filter(|a| !never.contains(&a.id))
        .collect();
    save(hub, &list);
    {
        let st = hub.store();
        st.advice_set("checked_ms", &(now_ms() as i64).to_string());
        if why != Why::Asked && !facts.ewe_version.is_empty() {
            st.advice_set("advised_version", &facts.ewe_version);
        }
    }
    info!(ideas = list.len(), why = ?why, "setup ideas");
    let version = facts.ewe_version.clone();
    {
        let mut l = live(hub);
        l.checking = false;
        l.facts = Some(facts);
    }
    refresh(hub);
    if why != Why::Asked && !list.is_empty() {
        announce(hub, list.len()).await;
        setup_run(hub, &version);
    }
    list
}

/// A count, never what: a phone or the lock screen may show it.
async fn announce(hub: &Arc<Hub>, n: usize) {
    let line = if n == 1 {
        "Shaun has an idea for this computer".to_string()
    } else {
        format!("Shaun has {n} ideas for this computer")
    };
    let _ = crate::commands::run_argv(
        "notify-send",
        &[
            "--app-name=Shaun",
            "--icon=dialog-information-symbolic",
            "--urgency=low",
            "--",
            &line,
            "Open Shaun to see them.",
        ],
        "",
    )
    .await;
    hub.peek(Peek {
        key: "advice".into(),
        line,
        level: "info".into(),
        actions: vec![],
        ttl_ms: 0,
    });
}

/// The Assistant's read-only setup run, when the user turned it on.
fn setup_run(hub: &Arc<Hub>, version: &str) {
    let s = crate::assistant::settings(hub);
    // off, paused, or the plan's week at 90 %: like every scheduled run
    if !s.on || s.paused || crate::assistant::plan_full(hub) {
        return;
    }
    match crate::assistant::start(hub, Kind::Setup, "Setup check".into(), version.into(), None) {
        Ok(id) => info!(run = %id, "assistant setup run started"),
        Err(e) => warn!("the setup run did not start: {e}"),
    }
}

/// The scheduler: the first look a couple of minutes after start, then a
/// look at the version every ten minutes.
pub async fn run(hub: Arc<Hub>) {
    let first = std::env::var("EWE_COMPANION_ADVISE_DELAY_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|_| hub.debug)
        .map(Duration::from_millis)
        .unwrap_or(FIRST_DELAY);
    tokio::time::sleep(first).await;
    loop {
        let deployed = deployed_version();
        let advised = hub.store().advice_get("advised_version");
        if !deployed.is_empty() && advised.as_deref() != Some(deployed.as_str()) {
            let why = if advised.is_none() {
                Why::Install
            } else {
                Why::Update
            };
            check(&hub, why).await;
        }
        tokio::select! {
            _ = tokio::time::sleep(EVERY) => {}
            _ = hub.advisor_wake.notified() => {}
        }
    }
}

/// The non-secret setup part of `mcp__shaun__facts`, for a setup run: the
/// machine's facts in a few lines and Shaun's ideas by id.
pub fn facts_for_model(hub: &Hub) -> String {
    let facts = live(hub)
        .facts
        .as_ref()
        .map(Facts::summary)
        .unwrap_or_default();
    let ideas: Vec<String> = items(hub)
        .iter()
        .map(|a| {
            format!(
                "- {}: {} — {} (Do it: {})",
                a.id,
                a.title,
                a.why,
                a.action.label()
            )
        })
        .collect();
    format!(
        "Setup (this computer, nothing private):\n{}\nShaun's ideas:\n{}",
        if facts.is_empty() {
            "(not read yet)".into()
        } else {
            facts
        },
        if ideas.is_empty() {
            "(none)".to_string()
        } else {
            ideas.join("\n")
        }
    )
}

/// The Assistant's `mcp__shaun__suggest` in a setup run: say one of
/// Shaun's ideas better (`advice`: only its title and words; never its
/// action), or add its own with a command (checked like any proposal) or a
/// Settings page. Text that looks like a secret is refused by the caller.
pub fn suggest(
    hub: &Hub,
    title: &str,
    detail: &str,
    advice: &str,
    command: &str,
    page: &str,
) -> Result<String, String> {
    let mut list = items(hub);
    if !advice.is_empty() {
        let Some(a) = list.iter_mut().find(|a| a.id == advice) else {
            return Err(format!(
                "No idea called {advice}: use an id from the facts."
            ));
        };
        if !title.is_empty() {
            a.title = companion_core::trim::cut(title, 80);
        }
        if !detail.is_empty() {
            a.why = companion_core::trim::cut(detail, 300);
        }
        // the island marks it as the Assistant's words
        a.reworded = true;
        save(hub, &list);
        refresh(hub);
        return Ok("Saved: the user sees your words with Shaun's Do it.".into());
    }
    let action = if !command.is_empty() {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        if let Some(why) = crate::assistant::refused_anywhere(command, std::path::Path::new(&home))
        {
            return Err(why);
        }
        if crate::assistant::looks_like_it_holds_a_secret(command) {
            return Err(
                "That command looks like it holds a secret (a token, a password). Leave it out."
                    .into(),
            );
        }
        let a = companion_core::shell::assess(command);
        Act::Command {
            label: if a.terminal {
                "Run in a terminal"
            } else {
                "Run it"
            }
            .into(),
            command: companion_core::trim::cut(command.trim(), 2000),
            terminal: a.terminal,
            undo: None,
        }
    } else if !page.is_empty() {
        if !companion_core::commands::SETTINGS_PAGES
            .iter()
            .any(|(p, _)| *p == page)
        {
            return Err(format!("No ewe Settings page called {page}."));
        }
        Act::Settings {
            label: format!(
                "Open Settings → {}",
                companion_core::commands::page_label("settings", page).unwrap_or(page)
            ),
            page: page.into(),
        }
    } else {
        return Err("In a setup check, give a command, a Settings page, or the id of one of Shaun's ideas as advice.".into());
    };
    if list.iter().filter(|a| a.source == "assistant").count() >= 5 {
        return Err("That is enough ideas for one check.".into());
    }
    let n = list.iter().filter(|a| a.source == "assistant").count() + 1;
    list.push(Advice {
        id: format!("assistant-{}-{n}", now_ms() % 100_000),
        title: companion_core::trim::cut(title, 80),
        why: companion_core::trim::cut(detail, 300),
        action,
        source: "assistant".into(),
        reworded: false,
    });
    save(hub, &list);
    refresh(hub);
    Ok("Saved: the user sees it with a Do it button.".into())
}

// ── Do it, Not now, Don't suggest again ─────────────────────────────────────

fn take(hub: &Hub, id: &str) -> Option<Advice> {
    let mut list = items(hub);
    let i = list.iter().position(|a| a.id == id)?;
    let a = list.remove(i);
    save(hub, &list);
    Some(a)
}

/// The value as `ewe-conf set` takes it: a string as it is, the rest as
/// JSON.
fn conf_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Do it: the idea's one action. A setting changes through ewe-conf with
/// Undo; a page opens; a command becomes a proposal with Run.
pub async fn do_it(hub: &Arc<Hub>, id: &str) -> Reply {
    let Some(a) = items(hub).into_iter().find(|a| a.id == id) else {
        return Reply::info("That idea is gone. Ask \"check my setup\" to look again.");
    };
    let title = a.title.clone();
    let r = match &a.action {
        Act::Conf { key, value, .. } => {
            if !core::ADVICE_KEYS.contains(&key.as_str()) {
                return Reply::info("That setting is not one Shaun changes.");
            }
            let old = crate::commands::run_argv("ewe-conf", &["get", key], "")
                .await
                .ok();
            match crate::commands::run_argv("ewe-conf", &["set", key, &conf_text(value)], "").await
            {
                Ok(_) => {
                    info!(idea = %id, "setup idea done (a setting)");
                    Reply {
                        kind: "done",
                        text: format!("Done: {title}"),
                        undo: Some(hub.keep_undo(Undo::Conf(key.clone(), old))),
                        ..Default::default()
                    }
                }
                Err(e) => Reply {
                    kind: "error",
                    text: if e.is_empty() {
                        "ewe-conf could not change it.".into()
                    } else {
                        companion_core::trim::cut(&e, 200)
                    },
                    ..Default::default()
                },
            }
        }
        Act::Settings { page, .. } => {
            let call = Call::new("open", json!({"what": "settings", "page": page}));
            let out = crate::commands::run(hub, &call).await;
            crate::chat::reply_of(hub, &call, out)
        }
        Act::Call { command, args, .. } => {
            if !core::ADVICE_CALLS.contains(&command.as_str()) {
                return Reply::info("That is not something an idea may do.");
            }
            let call = Call::new(command, args.clone());
            let out = crate::commands::run(hub, &call).await;
            crate::chat::reply_of(hub, &call, out)
        }
        Act::Command {
            command,
            terminal,
            undo,
            ..
        } => match (a.source == "assistant")
            .then(|| {
                // the Assistant's: judged again at the click (a symlink may
                // point somewhere else by now)
                let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
                crate::assistant::refused_anywhere(command, std::path::Path::new(&home))
            })
            .flatten()
            .map(Err)
            .unwrap_or_else(|| {
                crate::chat::propose_with_undo(hub, command, &title, *terminal, undo.clone())
            }) {
            Ok(c) => Reply {
                kind: "answer",
                text: format!("{title}: this command does it. Run it when you are ready."),
                confirm: Some(c),
                ..Default::default()
            },
            Err(e) => Reply {
                kind: "error",
                text: e,
                ..Default::default()
            },
        },
    };
    if r.kind != "error" {
        take(hub, id);
        refresh(hub);
    }
    r
}

/// The island's (or a row's, or the CLI's) act. The answer is a chat
/// reply for `do`, a line otherwise.
pub async fn act(hub: &Arc<Hub>, m: &AdviceMsg) -> Result<Reply, String> {
    match m.act.as_str() {
        "check" => {
            let n = check(hub, Why::Asked).await.len();
            Ok(Reply::info(match n {
                0 => "Nothing to suggest: this computer is set up well.".to_string(),
                1 => "One idea for this computer, in Shaun's panel.".to_string(),
                n => format!("{n} ideas for this computer, in Shaun's panel."),
            }))
        }
        "do" => Ok(do_it(hub, &m.id).await),
        "later" => {
            take(hub, &m.id).ok_or("That idea is gone.")?;
            refresh(hub);
            Ok(Reply::info("Not now: it may come back at the next check."))
        }
        "never" => {
            let a = take(hub, &m.id).ok_or("That idea is gone.")?;
            hub.store().advice_never_add(&a.id);
            refresh(hub);
            Ok(Reply::info(format!(
                "I won't suggest “{}” again. Say \"suggest everything again\" to undo that.",
                a.title
            )))
        }
        "reset" => {
            let n = hub.store().advice_never_clear();
            refresh(hub);
            Ok(Reply::info(match n {
                0 => "Nothing was hidden.".to_string(),
                n => format!("{n} hidden idea(s) may come back at the next check."),
            }))
        }
        "state" => Ok(Reply::info(String::new())),
        other => Err(format!("Unknown advice act: {other}")),
    }
}

/// The island's `advice` message: Do it answers in the chat (with Undo);
/// the others say a line on the notch.
pub async fn from_island(hub: Arc<Hub>, m: AdviceMsg) {
    match act(&hub, &m).await {
        Ok(r) if m.act == "do" => {
            let id = companion_core::id::new_id("m");
            hub.broadcast(companion_core::proto::line(
                "chat.reply",
                crate::chat::reply_json(&id, &r),
            ));
        }
        Ok(r) if !r.text.is_empty() && m.act != "later" => hub.peek(Peek {
            key: "advice".into(),
            line: r.text,
            level: "info".into(),
            actions: vec![],
            ttl_ms: 0,
        }),
        Ok(_) => {}
        Err(e) => hub.peek(Peek {
            key: "advice".into(),
            line: e,
            level: "warning".into(),
            actions: vec![],
            ttl_ms: 0,
        }),
    }
}

/// The CLI verb `advice {act, id}`: JSON with the line and the state.
pub async fn cli(hub: &Arc<Hub>, args: &Value) -> Value {
    let m: AdviceMsg = match serde_json::from_value(args.clone()) {
        Ok(m) => m,
        Err(_) => return json!({"ok": false, "error": "advice needs an act"}),
    };
    match act(hub, &m).await {
        Ok(r) => {
            let mut v = crate::chat::reply_json("", &r);
            v["ok"] = Value::Bool(r.kind != "error");
            v["advice"] = view(hub);
            v
        }
        Err(e) => json!({"ok": false, "error": e}),
    }
}

/// "What can I do", "check my setup": a look now, the ideas as rows (Do
/// it on a click; Not now and Don't suggest again as small buttons).
pub async fn chat(hub: &Arc<Hub>) -> Reply {
    let list = check(hub, Why::Asked).await;
    let rows: Vec<Value> = list
        .iter()
        .map(|a| {
            json!({"title": a.title, "detail": a.why, "icon": "idea",
            "actions": [
                {"label": a.action.label(), "command": "advice.do", "args": {"id": a.id}},
                {"label": "Not now", "command": "advice.later", "args": {"id": a.id}},
                {"label": "Don't suggest again", "command": "advice.never", "args": {"id": a.id}}
            ]})
        })
        .collect();
    Reply {
        kind: "answer",
        text: match rows.len() {
            0 => "Nothing to suggest: this computer is set up well.".into(),
            1 => "One idea for this computer:".into(),
            n => format!("{n} ideas for this computer:"),
        },
        rows,
        private: Some(format!("(listed {} setup ideas)", list.len())),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn hub() -> Arc<Hub> {
        Arc::new(Hub::new(Store::memory(), false))
    }

    fn some_ideas(h: &Hub) {
        let f = Facts {
            steam: true,
            ntsync: Some((true, false)),
            charge_limit: Some(100),
            ..Default::default()
        };
        save(h, &core::ideas(&f));
    }

    #[tokio::test]
    async fn not_now_and_never_and_reset() {
        let h = hub();
        some_ideas(&h);
        let ids = |h: &Hub| items(h).into_iter().map(|a| a.id).collect::<Vec<_>>();
        assert_eq!(ids(&h), ["mangohud", "ntsync", "charge-limit"]);
        act(
            &h,
            &AdviceMsg {
                act: "later".into(),
                id: "mangohud".into(),
            },
        )
        .await
        .unwrap();
        act(
            &h,
            &AdviceMsg {
                act: "never".into(),
                id: "ntsync".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(ids(&h), ["charge-limit"]);
        assert_eq!(h.store().advice_never(), ["ntsync"]);
        assert!(
            act(
                &h,
                &AdviceMsg {
                    act: "never".into(),
                    id: "ntsync".into()
                }
            )
            .await
            .is_err()
        );
        act(
            &h,
            &AdviceMsg {
                act: "reset".into(),
                id: String::new(),
            },
        )
        .await
        .unwrap();
        assert!(h.store().advice_never().is_empty());
        // the list survives a round trip through the store as it was
        let v = view(&h);
        assert_eq!(v["items"][0]["action"]["kind"], "settings");
        assert_eq!(v["items"][0]["action"]["page"], "power");
    }

    #[tokio::test]
    async fn a_command_idea_is_a_proposal_never_a_run() {
        let h = hub();
        some_ideas(&h);
        let r = do_it(&h, "ntsync").await;
        let c = r.confirm.expect("a proposal");
        assert_eq!(c["terminal"], true);
        assert!(c["command"].as_str().unwrap().contains("modprobe ntsync"));
        assert_eq!(c["risk"], "danger");
        assert!(
            items(&h).iter().all(|a| a.id != "ntsync"),
            "done: off the list"
        );
    }

    #[test]
    fn the_assistant_phrases_but_never_changes_an_action() {
        let h = hub();
        some_ideas(&h);
        suggest(
            &h,
            "Keep the battery at 80 %",
            "You charge overnight, every night.",
            "charge-limit",
            "",
            "",
        )
        .unwrap();
        let a = items(&h)
            .into_iter()
            .find(|a| a.id == "charge-limit")
            .unwrap();
        assert_eq!(a.why, "You charge overnight, every night.");
        assert!(
            a.reworded,
            "said in the Assistant's words: the island stars it"
        );
        assert_eq!(
            a.action,
            Act::Settings {
                label: "Open Settings → Power".into(),
                page: "power".into()
            }
        );
        // its own: a command checked like any proposal, a page that exists
        assert!(suggest(&h, "x", "y", "", "rm -rf ~", "").is_err());
        assert!(suggest(&h, "x", "y", "", "ewe-companion assistant on", "").is_err());
        assert!(suggest(&h, "x", "y", "", "", "nope").is_err());
        assert!(suggest(&h, "x", "y", "no-such-idea", "", "").is_err());
        // a command with a token or a password in it is refused
        assert!(
            suggest(
                &h,
                "x",
                "y",
                "",
                "gh auth login --with-token ghp_x8K2aZ9qL4mN7pR1sT3uV5wY",
                ""
            )
            .is_err()
        );
        assert!(suggest(&h, "x", "y", "", "export PGPASSWORD=hunter22 && psql", "").is_err());
        suggest(
            &h,
            "Use zram",
            "Swap in memory helps with 16 GB.",
            "",
            "sudo pacman -S zram-generator",
            "",
        )
        .unwrap();
        let mine = items(&h)
            .into_iter()
            .find(|a| a.source == "assistant")
            .unwrap();
        assert!(matches!(mine.action, Act::Command { terminal: true, .. }));
    }

    #[test]
    fn the_deployed_version_is_ewe_setups() {
        let d = std::env::temp_dir().join(format!("ewe-advisor-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("VERSION"), "0.57.0-beta\n").unwrap();
        // SAFETY: this test's own variable; no other test reads EWE_HOME
        unsafe { std::env::set_var("EWE_HOME", &d) };
        assert_eq!(deployed_version(), "0.57.0-beta");
        unsafe { std::env::remove_var("EWE_HOME") };
        let _ = std::fs::remove_dir_all(&d);
    }
}
