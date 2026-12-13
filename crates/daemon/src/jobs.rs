//! Watched commands (docs/PROTOCOL.md, "Jobs"): a proposed command after
//! its Run click, a command the user chose to run in a terminal, and the
//! commands the Assistant ran with the user's OK.
//!
//! - **Run**: `bash -c` in its own process group, output and errors read
//!   together. A run that ends within a few seconds is answered in place,
//!   as before; one that goes on becomes a job: its last lines live on the
//!   island, Stop, the time it has run, a notification when it ends (never
//!   its output), then Shaun says what happened, and, when it failed and a
//!   model answers questions, what went wrong and what to try next (again
//!   a proposal with Run). At most [`JOB_WALL`], then it is stopped.
//! - **Terminal**: kitty runs it through `script -qfec` into a private log
//!   in the runtime dir, and writes the exit code at the end, so Shaun sees
//!   how a `sudo` command the user typed a password into ended. `script`
//!   keeps what the terminal shows: a password typed at a silent prompt
//!   never shows, so it is not there; what was typed *before* the prompt
//!   (type-ahead) shows, so the line before every password prompt is left
//!   out, and anything that looks like a secret is dotted out
//!   ([`clean_lines`]).
//!
//! Output lives in memory (its last [`KEEP`] bytes) and in
//! `$XDG_RUNTIME_DIR/ewe-companion/jobs/` (tmpfs, 0700), never in
//! companion.db or a log; the files go after [`FILES_FOR`]. Logs carry ids,
//! states and codes, never a command or its output.
//!
//! The Assistant's reads (`inspect::auto_allowed`) do not come here as
//! jobs: [`run_read`] runs their argv, piped, with no shell, each stage in
//! bubblewrap ([`sandbox_argv`]: no `/run`, no network, its own `/dev` and
//! process ids), the first one with the one socket its program needs
//! ([`needs`]).

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use companion_core::id::{new_id, now_ms};
use companion_core::inspect::{Profile, Stages};
use companion_core::proto::{self, JobMsg};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{oneshot, watch};
use tracing::{info, warn};

use crate::chat::Reply;
use crate::hub::{Hub, Undo};

/// The last bytes of a job's output kept.
pub const KEEP: usize = 64 * 1024;
/// A Run that has not ended in this long becomes a job.
pub const QUICK: Duration = Duration::from_secs(8);
/// A Run job's hard cap.
pub const JOB_WALL: Duration = Duration::from_secs(30 * 60);
/// How long Shaun watches a command the user opened in a terminal.
pub const TERMINAL_WATCH: Duration = Duration::from_secs(6 * 3600);
/// Job files are deleted after this long.
pub const FILES_FOR: Duration = Duration::from_secs(3 * 3600);
/// The lines the island shows of a job.
pub const LINES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Run,
    Terminal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    You,
    /// an Assistant run, by its id
    Assistant(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Running,
    Done,
    Failed,
    Stopped,
    TimedOut,
    /// the terminal closed before the command ended
    Lost,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Running => "running",
            Status::Done => "done",
            Status::Failed => "failed",
            Status::Stopped => "stopped",
            Status::TimedOut => "timed-out",
            Status::Lost => "lost",
        }
    }
}

struct Job {
    command: String,
    about: String,
    mode: Mode,
    owner: Owner,
    started_ms: i64,
    ended_ms: Option<i64>,
    status: Status,
    code: Option<i32>,
    tail: Vec<u8>,
    /// the process group to stop (a Run's bash, a terminal's wrapper)
    pgid: Option<i32>,
    stop: Option<oneshot::Sender<()>>,
    ended: watch::Sender<bool>,
    /// someone waits to report it in place (the Run click's first seconds,
    /// the Assistant's tool): its end is not announced again
    inline: bool,
    /// the setting a proposal changed, put back on Undo
    undo: Option<String>,
    /// Stop was asked (a terminal's wrapper gone after it is Stopped, not
    /// Lost)
    stopping: bool,
    /// an Assistant's job whose run ended: the user's now (it runs on,
    /// watched; its end is told like the user's own; only Off, Pause or a
    /// Stop end it)
    handed: bool,
    /// what the user typed into a watched terminal (`script --log-in`), so
    /// an echo of it is taken out of what is shown; deleted with the job
    typed_log: Option<String>,
}

/// The jobs of this daemon's life (a restart forgets them; their files go
/// with the sweeper).
#[derive(Default)]
pub struct Live {
    jobs: HashMap<String, Job>,
}

fn live(hub: &Hub) -> std::sync::MutexGuard<'_, Live> {
    hub.jobs.lock().unwrap_or_else(|p| p.into_inner())
}

/// What a job ended with.
#[derive(Debug, Clone)]
pub struct Ended {
    pub status: Status,
    pub code: Option<i32>,
    /// its last lines, cleaned (no colours, no secrets)
    pub output: String,
}

// ── the files ───────────────────────────────────────────────────────────────

/// `<runtime dir>/ewe-companion/jobs`, made private; next to the socket,
/// so a test's socket keeps a test's files.
pub fn dir() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    // unit tests keep no files (and never touch the real runtime dir)
    if cfg!(test) {
        return None;
    }
    let sock = companion_core::paths::socket_path()?;
    let base = sock.parent()?.join("ewe-companion");
    let d = base.join("jobs");
    for p in [&base, &d] {
        if std::fs::create_dir(p).is_ok() || p.is_dir() {
            let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700));
        }
    }
    companion_core::paths::dir_is_private(&d).then_some(d)
}

/// The job's file: what may be shown of its output (cleaned, never the
/// raw bytes), so a password typed ahead of a prompt is not kept.
fn write_tail(id: &str, tail: &[u8]) {
    use std::os::unix::fs::OpenOptionsExt;
    let Some(d) = dir() else { return };
    let text = clean_lines(tail, usize::MAX);
    let p = d.join(format!("{id}.out"));
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&p)
    {
        let _ = std::io::Write::write_all(&mut f, text.as_bytes());
    }
}

fn remove_files(id: &str) {
    if let Some(d) = dir() {
        for ext in ["out", "log", "in", "exit", "pid"] {
            let _ = std::fs::remove_file(d.join(format!("{id}.{ext}")));
        }
    }
}

/// Keep only the end: what the island and a model see are the last lines.
fn keep_end(buf: &mut Vec<u8>) {
    if buf.len() > KEEP {
        buf.drain(..buf.len() - KEEP);
    }
}

// ── what a job printed, made safe to show and to tell a model ───────────────

/// The screen's lines: colours gone, a `\r` (a progress bar) keeps only
/// what was drawn last on its line.
fn screen_lines(raw: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(raw);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for d in chars.by_ref() {
                        if ('@'..='~').contains(&d) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    // OSC: up to BEL or ESC \
                    chars.next();
                    while let Some(d) = chars.next() {
                        if d == '\u{7}' {
                            break;
                        }
                        if d == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {
                    chars.next();
                }
            }
            continue;
        }
        out.push(c);
    }
    out.split('\n')
        .map(|l| {
            let segs: Vec<&str> = l.split('\r').collect();
            segs.iter()
                .rev()
                .find(|s| !s.trim().is_empty())
                .unwrap_or(&"")
                .trim_end()
                .to_string()
        })
        .collect()
}

/// A password prompt (sudo's, a polkit or ssh one, a PIN).
fn is_password_prompt(line: &str) -> bool {
    let l = line.to_lowercase();
    (l.contains("password")
        || l.contains("passphrase")
        || l.contains("pin for")
        || l.contains("enter pin"))
        && (l.trim_end().ends_with(':') || l.contains("[sudo]") || l.contains("password for"))
}

/// What may be shown and told: the last `n` lines, colours gone, `script`'s
/// own header and footer gone, password prompts said in words with the
/// line before each left out (type-ahead echo), and anything that looks
/// like a secret dotted out (`companion_core::redact`).
pub fn clean_lines(raw: &[u8], n: usize) -> String {
    let lines = screen_lines(raw);
    let mut kept: Vec<String> = Vec::with_capacity(lines.len());
    for l in lines {
        if l.starts_with("Script started on ") || l.starts_with("Script done on ") {
            continue;
        }
        if is_password_prompt(&l) {
            // a word typed before the prompt was echoed: it may be the
            // password itself
            if kept
                .last()
                .is_some_and(|p| !p.is_empty() && p != "(a password prompt)")
            {
                kept.pop();
            }
            kept.push("(a password prompt)".into());
            continue;
        }
        kept.push(redact(&l));
    }
    let kept: Vec<String> = kept.into_iter().filter(|l| !l.trim().is_empty()).collect();
    kept[kept.len().saturating_sub(n)..].join("\n")
}

/// A command as a model may read it (the conversation, a failure's
/// question): what looks like a secret in it dotted out.
pub fn redact_command(command: &str) -> String {
    redact(command)
}

/// One line, with what looks like a secret dotted out; a line that says
/// it holds one ("token: …", "password = …") is left out whole
/// (`companion_core::redact`).
fn redact(line: &str) -> String {
    companion_core::redact::line(line)
}

/// What a model may read of a job: its last bytes, cleaned.
pub fn for_model(raw: &[u8]) -> String {
    let text = clean_lines(raw, usize::MAX);
    let cap = companion_core::assistant::OUTPUT_TO_MODEL;
    if text.len() <= cap {
        return text;
    }
    let mut at = text.len() - cap;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    format!("…{}", &text[at..])
}

// ── the view ────────────────────────────────────────────────────────────────

/// `state.jobs`: the running ones, and the last finished ones for half an
/// hour (or until dismissed).
pub fn view(hub: &Hub) -> Value {
    let now = now_ms() as i64;
    let l = live(hub);
    let mut v: Vec<(&String, &Job)> = l
        .jobs
        .iter()
        .filter(|(_, j)| j.ended_ms.is_none_or(|e| now - e < 30 * 60_000))
        // a Run the click still waits on is no job yet: it answers in the
        // chat; the Assistant's always show, while it waits on them
        .filter(|(_, j)| !(j.inline && j.owner == Owner::You))
        .collect();
    v.sort_by_key(|(_, j)| j.started_ms);
    let rows: Vec<Value> = v
        .iter()
        .rev()
        .take(6)
        .rev()
        .map(|(id, j)| {
            json!({"id": id, "command": j.command, "about": j.about,
                   "mode": if j.mode == Mode::Run { "run" } else { "terminal" },
                   "owner": if j.owner == Owner::You { "you" } else { "assistant" },
                   "handed": j.handed,
                   "status": j.status.as_str(), "code": j.code,
                   "started_ms": j.started_ms, "ended_ms": j.ended_ms,
                   "lines": clean_lines(&j.tail, LINES)})
        })
        .collect();
    Value::Array(rows)
}

// ── a Run ───────────────────────────────────────────────────────────────────

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/".into())
}

/// Start a proposed command (after its click): `bash -c` in `folder` (the
/// home folder by default), its own process group, at most `wall`.
pub fn start_run(
    hub: &Arc<Hub>,
    command: &str,
    about: &str,
    owner: Owner,
    folder: Option<&Path>,
    wall: Duration,
    undo: Option<String>,
) -> Result<String, String> {
    let mut c = Command::new("bash");
    c.arg("-c")
        .arg(format!("exec 2>&1\n{command}"))
        .current_dir(folder.map(Path::to_path_buf).unwrap_or_else(home))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .kill_on_drop(true);
    let hypr = hub.env().hypr;
    if !hypr.is_empty() {
        c.env("HYPRLAND_INSTANCE_SIGNATURE", hypr);
    }
    let mut child = c
        .spawn()
        .map_err(|e| format!("bash would not start: {e}"))?;
    let pgid = child.id().and_then(|p| i32::try_from(p).ok());
    let id = new_id("j");
    let (stop_tx, stop_rx) = oneshot::channel();
    let (ended, _) = watch::channel(false);
    live(hub).jobs.insert(
        id.clone(),
        Job {
            command: command.to_string(),
            about: about.to_string(),
            mode: Mode::Run,
            owner,
            started_ms: now_ms() as i64,
            ended_ms: None,
            status: Status::Running,
            code: None,
            tail: Vec::new(),
            pgid,
            stop: Some(stop_tx),
            ended,
            inline: true,
            undo,
            stopping: false,
            handed: false,
            typed_log: None,
        },
    );
    info!(job = %id, "job started");
    let out = child.stdout.take();
    let (hub2, id2) = (hub.clone(), id.clone());
    tokio::spawn(async move {
        let (status, code) = drive_run(&hub2, &id2, &mut child, out, stop_rx, wall).await;
        end(&hub2, &id2, status, code).await;
    });
    Ok(id)
}

async fn drive_run(
    hub: &Arc<Hub>,
    id: &str,
    child: &mut tokio::process::Child,
    mut out: Option<tokio::process::ChildStdout>,
    mut stop: oneshot::Receiver<()>,
    wall: Duration,
) -> (Status, Option<i32>) {
    let pgid = child.id().and_then(|p| i32::try_from(p).ok());
    let kill = || {
        if let Some(p) = pgid {
            // SAFETY: kill(2) on the process group this job started
            unsafe { libc::kill(-p, libc::SIGKILL) };
        }
    };
    let deadline = tokio::time::Instant::now() + wall;
    let mut chunk = [0u8; 8192];
    let mut shown = tokio::time::Instant::now();
    let mut dirty = false;
    loop {
        tokio::select! {
            n = async {
                match out.as_mut() {
                    Some(o) => o.read(&mut chunk).await.unwrap_or(0),
                    None => 0,
                }
            } => {
                if n == 0 {
                    out = None;
                    break;
                }
                if let Some(j) = live(hub).jobs.get_mut(id) {
                    j.tail.extend_from_slice(&chunk[..n]);
                    keep_end(&mut j.tail);
                }
                dirty = true;
                if shown.elapsed() >= Duration::from_secs(1) {
                    shown = tokio::time::Instant::now();
                    dirty = false;
                    publish(hub, id);
                }
            }
            _ = &mut stop => {
                kill();
                let _ = child.wait().await;
                return (Status::Stopped, None);
            }
            _ = tokio::time::sleep_until(deadline) => {
                kill();
                let _ = child.wait().await;
                return (Status::TimedOut, None);
            }
            _ = tokio::time::sleep(Duration::from_secs(1)), if dirty => {
                shown = tokio::time::Instant::now();
                dirty = false;
                publish(hub, id);
            }
        }
    }
    // the output closed: wait for the exit, still within the wall
    let _ = out;
    tokio::select! {
        s = child.wait() => {
            let code = s.ok().and_then(|s| s.code());
            (if code == Some(0) { Status::Done } else { Status::Failed }, code)
        }
        _ = &mut stop => { kill(); let _ = child.wait().await; (Status::Stopped, None) }
        _ = tokio::time::sleep_until(deadline) => { kill(); let _ = child.wait().await; (Status::TimedOut, None) }
    }
}

/// The island sees the new lines (at most once a second), and the file
/// keeps them.
fn publish(hub: &Hub, id: &str) {
    let tail = live(hub).jobs.get(id).map(|j| j.tail.clone());
    if let Some(t) = tail {
        write_tail(id, &t);
    }
    hub.push_state();
}

/// A job ended: its state, its file, the ones waiting on it, and (when
/// nobody reports it in place) a notification and Shaun's words.
async fn end(hub: &Arc<Hub>, id: &str, status: Status, code: Option<i32>) {
    let announce = {
        let mut l = live(hub);
        let Some(j) = l.jobs.get_mut(id) else { return };
        if j.status != Status::Running {
            return;
        }
        j.status = status;
        j.code = code;
        j.ended_ms = Some(now_ms() as i64);
        j.stop = None;
        let _ = j.ended.send(true);
        write_tail(id, &j.tail);
        // a terminal's raw log (what `script` kept) goes: the cleaned
        // output stays, for a few hours
        if j.mode == Mode::Terminal
            && let Some(d) = dir()
        {
            let _ = std::fs::remove_file(d.join(format!("{id}.log")));
        }
        // the typed keys go as soon as the job ends
        if let Some(t) = j.typed_log.take() {
            let _ = std::fs::remove_file(t);
        }
        !j.inline && (j.owner == Owner::You || j.handed)
    };
    info!(job = %id, status = status.as_str(), code = ?code, "job ended");
    hub.push_state();
    if announce {
        tell(hub, id).await;
    }
}

/// Wait up to `within` for a job's end.
pub async fn wait(hub: &Hub, id: &str, within: Duration) -> Option<Ended> {
    let mut rx = live(hub).jobs.get(id)?.ended.subscribe();
    let _ = tokio::time::timeout(within, rx.wait_for(|e| *e)).await;
    ended(hub, id)
}

/// How a job ended, when it has.
pub fn ended(hub: &Hub, id: &str) -> Option<Ended> {
    let l = live(hub);
    let j = l.jobs.get(id)?;
    (j.status != Status::Running).then(|| Ended {
        status: j.status,
        code: j.code,
        output: clean_lines(&j.tail, 12),
    })
}

/// The waiter stops waiting: from now on the job's end is announced. False
/// when it ended already (the waiter reports it after all).
pub fn hand_over(hub: &Hub, id: &str) -> bool {
    let handed = {
        let mut l = live(hub);
        match l.jobs.get_mut(id) {
            Some(j) if j.status == Status::Running => {
                j.inline = false;
                true
            }
            _ => false,
        }
    };
    // the island lists it from now on (a quiet command prints nothing more
    // that would send a state)
    if handed {
        hub.push_state();
    }
    handed
}

/// A job reported in place leaves the list (its file goes too).
pub fn forget(hub: &Hub, id: &str) {
    live(hub).jobs.remove(id);
    remove_files(id);
    hub.push_state();
}

/// A job's state for a model (the Assistant's `mcp__shaun__job`): only a
/// job its own run started.
pub fn for_owner(hub: &Hub, id: &str, owner: &Owner) -> Option<(Status, Option<i32>, String)> {
    let l = live(hub);
    let j = l.jobs.get(id).filter(|j| &j.owner == owner)?;
    Some((j.status, j.code, for_model(&j.tail)))
}

/// Stop one job: a Run's process group, a terminal's wrapper and what it
/// runs.
pub fn stop(hub: &Hub, id: &str) -> bool {
    let (tx, pgid, mode) = {
        let mut l = live(hub);
        let Some(j) = l.jobs.get_mut(id).filter(|j| j.status == Status::Running) else {
            return false;
        };
        j.stopping = true;
        (j.stop.take(), j.pgid, j.mode)
    };
    if let Some(tx) = tx {
        let _ = tx.send(());
    } else if mode == Mode::Terminal
        && let Some(p) = pgid
        && wrapper_alive(p)
    {
        // SAFETY: the wrapper's own process group (it leads its session),
        // checked to be ours by its command line
        unsafe { libc::kill(-p, libc::SIGTERM) };
    }
    info!(job = %id, "job stopped");
    true
}

/// Stop every job an Assistant run started, handed over or not: Off and
/// Pause (`run` None), or one run's.
pub fn stop_assistant(hub: &Hub, run: Option<&str>) -> usize {
    let ids: Vec<String> = live(hub)
        .jobs
        .iter()
        .filter(|(_, j)| {
            j.status == Status::Running
                && matches!(&j.owner, Owner::Assistant(r) if run.is_none_or(|x| x == r))
        })
        .map(|(id, _)| id.clone())
        .collect();
    ids.iter().filter(|id| stop(hub, id)).count()
}

/// A run ended: the commands the user allowed it keep running, watched,
/// as the user's (a `sudo pacman -Syu` must never stop mid-way because the
/// model ended its turn); their end is told like the user's own. Returns
/// how many.
pub fn hand_to_user(hub: &Hub, run: &str) -> usize {
    let n = {
        let mut l = live(hub);
        let mut n = 0;
        for j in l.jobs.values_mut() {
            if j.status == Status::Running
                && matches!(&j.owner, Owner::Assistant(r) if r == run)
                && !j.handed
            {
                j.handed = true;
                j.inline = false;
                n += 1;
            }
        }
        n
    };
    if n > 0 {
        info!(run = %run, jobs = n, "a run's commands handed to the user");
        hub.push_state();
    }
    n
}

/// The island's `job` message (and the CLI's `job`).
pub fn act(hub: &Hub, m: &JobMsg) -> Result<String, String> {
    match m.act.as_str() {
        "stop" => {
            if stop(hub, &m.id) {
                Ok("Stopping it.".into())
            } else {
                Err("That command has ended already.".into())
            }
        }
        "dismiss" => {
            let done = live(hub)
                .jobs
                .get(&m.id)
                .is_some_and(|j| j.status != Status::Running);
            if done {
                forget(hub, &m.id);
                Ok(String::new())
            } else {
                Err("It is still running: stop it first.".into())
            }
        }
        other => Err(format!("Unknown job act: {other}")),
    }
}

// ── a terminal ──────────────────────────────────────────────────────────────

/// The wrapper still runs, and is ours (its command line names us).
fn wrapper_alive(pid: i32) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .is_ok_and(|c| String::from_utf8_lossy(&c).contains("ewe-companion"))
}

/// Open a command in kitty, watched: the island runs it through `script`
/// into this job's log and writes the exit code when it ends (Service.qml
/// `term`). `Ok(None)`: an island that cannot watch (before plugin 0.9)
/// opened it as before.
pub async fn start_terminal(
    hub: &Arc<Hub>,
    command: &str,
    about: &str,
    owner: Owner,
    folder: Option<&Path>,
    watch_for: Duration,
) -> Result<Option<String>, String> {
    let d = dir().ok_or("No private runtime folder for the terminal's log.")?;
    let id = new_id("j");
    let path = |ext: &str| d.join(format!("{id}.{ext}")).to_string_lossy().to_string();
    let (log, exit, pid, typed) = (path("log"), path("exit"), path("pid"), path("in"));
    let mut args = json!({"command": command,
                          "watch": {"log": log, "exit": exit, "pid": pid, "in": typed}});
    if let Some(f) = folder {
        args["dir"] = json!(f.to_string_lossy());
    }
    let data = hub.shell_do("term", args).await?;
    if data["watched"].as_bool() != Some(true) {
        return Ok(None);
    }
    let (ended, _) = watch::channel(false);
    live(hub).jobs.insert(
        id.clone(),
        Job {
            command: command.to_string(),
            about: about.to_string(),
            mode: Mode::Terminal,
            owner: owner.clone(),
            started_ms: now_ms() as i64,
            ended_ms: None,
            status: Status::Running,
            code: None,
            tail: Vec::new(),
            pgid: None,
            stop: None,
            ended,
            inline: owner != Owner::You,
            undo: None,
            stopping: false,
            handed: false,
            typed_log: Some(typed.clone()),
        },
    );
    info!(job = %id, "terminal job watched");
    hub.push_state();
    let (hub2, id2) = (hub.clone(), id.clone());
    tokio::spawn(async move {
        let (status, code) =
            watch_terminal(&hub2, &id2, &log, &exit, &pid, &typed, watch_for).await;
        end(&hub2, &id2, status, code).await;
    });
    Ok(Some(id))
}

/// The last [`KEEP`] bytes of a file.
fn read_end(path: &str) -> Option<Vec<u8>> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let from = len.saturating_sub(KEEP as u64);
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut b = Vec::with_capacity((len - from) as usize);
    f.take(KEEP as u64).read_to_end(&mut b).ok()?;
    Some(b)
}

#[allow(clippy::too_many_arguments)]
async fn watch_terminal(
    hub: &Arc<Hub>,
    id: &str,
    log: &str,
    exit: &str,
    pid_file: &str,
    typed_file: &str,
    watch_for: Duration,
) -> (Status, Option<i32>) {
    // what the terminal showed, minus every line the user typed into it
    // (an echo of a password typed ahead of a prompt, in any language)
    let read_end = |log: &str| {
        let out = read_end(log)?;
        let typed = std::fs::read(typed_file).unwrap_or_default();
        Some(scrub_typed(&out, &typed))
    };
    let began = tokio::time::Instant::now();
    let mut last_len = 0usize;
    let stopping = |hub: &Hub| live(hub).jobs.get(id).is_some_and(|j| j.stopping);
    loop {
        tokio::time::sleep(Duration::from_millis(700)).await;
        if let Some(b) = read_end(log)
            && b.len() != last_len
        {
            last_len = b.len();
            if let Some(j) = live(hub).jobs.get_mut(id) {
                j.tail = b;
            }
            hub.push_state();
        }
        let pid: Option<i32> = std::fs::read_to_string(pid_file)
            .ok()
            .and_then(|s| s.trim().parse().ok());
        if let Some(p) = pid
            && let Some(j) = live(hub).jobs.get_mut(id)
        {
            j.pgid = Some(p);
        }
        if let Ok(s) = std::fs::read_to_string(exit) {
            // the log's last lines, now complete
            if let Some(b) = read_end(log)
                && let Some(j) = live(hub).jobs.get_mut(id)
            {
                j.tail = b;
            }
            let code = s.trim().parse::<i32>().ok();
            return match code {
                _ if stopping(hub) => (Status::Stopped, code),
                Some(0) => (Status::Done, code),
                _ => (Status::Failed, code),
            };
        }
        // the window closed (or Stop) before the end was written
        if let Some(p) = pid
            && !wrapper_alive(p)
        {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if std::fs::metadata(exit).is_ok() {
                continue;
            }
            if let Some(b) = read_end(log)
                && let Some(j) = live(hub).jobs.get_mut(id)
            {
                j.tail = b;
            }
            return (
                if stopping(hub) {
                    Status::Stopped
                } else {
                    Status::Lost
                },
                None,
            );
        }
        if began.elapsed() > watch_for {
            return (Status::TimedOut, None);
        }
    }
}

/// What the user typed (`script --log-in`), as lines: each key line
/// after backspaces, without its line end.
fn typed_lines(typed: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(typed);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        match c {
            '\r' | '\n' => {
                if !cur.is_empty() {
                    lines.push(std::mem::take(&mut cur));
                }
            }
            // backspace and delete take the last key back
            '\u{8}' | '\u{7f}' => {
                cur.pop();
            }
            // Ctrl-U clears the line
            '\u{15}' => cur.clear(),
            c if c.is_control() => {}
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    // `script`'s own header and footer are in the input log too
    lines.retain(|l| !l.starts_with("Script started on ") && !l.starts_with("Script done on "));
    lines
}

/// The terminal's output with what the user typed taken out: a line that
/// is (after trimming) one typed line goes whole, and a typed line of four
/// keys or more is dotted wherever it shows. A password is typed; this is
/// how its echo never reaches the island, a file or a model, whatever the
/// prompt's language.
pub fn scrub_typed(out: &[u8], typed: &[u8]) -> Vec<u8> {
    let keys = typed_lines(typed);
    if keys.is_empty() {
        return out.to_vec();
    }
    let text = String::from_utf8_lossy(out);
    let mut res = String::with_capacity(text.len());
    let mut first = true;
    for raw in text.split('\n') {
        let shown = raw
            .rsplit('\r')
            .find(|s| !s.trim().is_empty())
            .unwrap_or("");
        if keys
            .iter()
            .any(|k| !k.trim().is_empty() && shown.trim() == k.trim())
        {
            continue;
        }
        let mut line = raw.to_string();
        for k in keys.iter().filter(|k| k.trim().chars().count() >= 4) {
            line = line.replace(k.trim(), "••••");
        }
        if !first {
            res.push('\n');
        }
        first = false;
        res.push_str(&line);
    }
    res.into_bytes()
}

// ── the Assistant's reads: in a sandbox, argv, piped, no shell ──────────────

/// `bwrap` when it is here and works (a user namespace may be refused):
/// looked for once, with the flags every read gets. Without it, reads are
/// cards.
pub fn sandbox() -> Option<PathBuf> {
    static S: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let b = crate::context::tool("bwrap")?;
        let ok = std::process::Command::new(&b)
            .args([
                "--ro-bind",
                "/",
                "/",
                "--dev",
                "/dev",
                "--tmpfs",
                "/run",
                "--unshare-net",
                "--unshare-ipc",
                "--unshare-uts",
                "--unshare-pid",
                "--proc",
                "/proc",
                "--die-with-parent",
                "--new-session",
                "--",
                "true",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            warn!("bwrap is here but does not work: the assistant's reads become cards");
        }
        ok.then_some(b)
    })
    .clone()
}

/// What one stage of a read gets back inside the sandbox
/// (`inspect::Profile`): paths bound read-only into the empty `/run` (and
/// device nodes into its own `/dev`), the variables that point at them,
/// and whether it has its own process ids.
#[derive(Debug, Default, PartialEq)]
pub struct Needs {
    pub binds: Vec<String>,
    pub devices: Vec<String>,
    pub env: Vec<(String, String)>,
    pub own_pids: bool,
    /// the system bus, through [`BUS_RULES`]' filter only
    pub bus: bool,
    /// the filter's socket, bound at `/run/dbus/system_bus_socket` (set by
    /// [`run_read`] once the filter runs)
    pub bus_socket: Option<String>,
}

/// What a read may ask of the system bus (xdg-dbus-proxy `--filter`):
/// systemd's unit lists, states and properties; NetworkManager's objects
/// and its connections' settings (never their secrets); the power
/// profiles' properties. Nothing that starts, stops, sets or switches:
/// those calls never reach a service (`bus_reads_pass_the_filter_and_nothing_else`).
pub const BUS_RULES: &[&str] = &[
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.GetUnit@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.LoadUnit@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.ListUnits@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.ListUnitsFiltered@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.ListUnitsByPatterns@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.ListUnitsByNames@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.ListUnitFiles@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.ListUnitFilesByPatterns@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.GetUnitFileState@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.ListJobs@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.systemd1.Manager.GetDefaultTarget@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.DBus.Properties.Get@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.DBus.Properties.GetAll@/org/freedesktop/systemd1",
    "--call=org.freedesktop.systemd1=org.freedesktop.DBus.Properties.Get@/org/freedesktop/systemd1/*",
    "--call=org.freedesktop.systemd1=org.freedesktop.DBus.Properties.GetAll@/org/freedesktop/systemd1/*",
    "--call=org.freedesktop.NetworkManager=org.freedesktop.DBus.ObjectManager.GetManagedObjects@/org/freedesktop",
    "--call=org.freedesktop.NetworkManager=org.freedesktop.NetworkManager.GetPermissions@/org/freedesktop/NetworkManager",
    "--call=org.freedesktop.NetworkManager=org.freedesktop.NetworkManager.Settings.Connection.GetSettings@/org/freedesktop/NetworkManager/Settings/*",
    "--call=org.freedesktop.NetworkManager=org.freedesktop.DBus.Properties.Get@/org/freedesktop/NetworkManager",
    "--call=org.freedesktop.NetworkManager=org.freedesktop.DBus.Properties.GetAll@/org/freedesktop/NetworkManager",
    "--call=org.freedesktop.NetworkManager=org.freedesktop.DBus.Properties.Get@/org/freedesktop/NetworkManager/*",
    "--call=org.freedesktop.NetworkManager=org.freedesktop.DBus.Properties.GetAll@/org/freedesktop/NetworkManager/*",
    "--broadcast=org.freedesktop.NetworkManager=*",
    "--call=net.hadess.PowerProfiles=org.freedesktop.DBus.Properties.Get@/net/hadess/PowerProfiles",
    "--call=net.hadess.PowerProfiles=org.freedesktop.DBus.Properties.GetAll@/net/hadess/PowerProfiles",
    "--call=org.freedesktop.UPower.PowerProfiles=org.freedesktop.DBus.Properties.Get@/org/freedesktop/UPower/PowerProfiles",
    "--call=org.freedesktop.UPower.PowerProfiles=org.freedesktop.DBus.Properties.GetAll@/org/freedesktop/UPower/PowerProfiles",
];

/// The folder the bus filter's sockets live in: Shaun's runtime folder
/// (0700; no read's sandbox sees `/run`), a private temporary one in unit
/// tests.
fn bus_dir() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let d = if cfg!(test) {
        std::env::temp_dir().join(format!("ewe-companion-bus-test-{}", std::process::id()))
    } else {
        companion_core::paths::socket_path()?
            .parent()?
            .join("ewe-companion")
            .join("bus")
    };
    if let Some(parent) = d.parent()
        && !cfg!(test)
        && (std::fs::create_dir(parent).is_ok() || parent.is_dir())
    {
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }
    if std::fs::create_dir(&d).is_ok() || d.is_dir() {
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    }
    companion_core::paths::dir_is_private(&d).then_some(d)
}

/// The system bus through a filter, for one read: `xdg-dbus-proxy` with
/// [`BUS_RULES`], its socket in [`bus_dir`]; it dies when this is dropped.
pub struct BusFilter {
    _child: tokio::process::Child,
    pub socket: PathBuf,
}

impl Drop for BusFilter {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// Start the bus filter; `Err` when it cannot run (no xdg-dbus-proxy, no
/// private folder): the read is then a card, never the bare bus.
pub async fn bus_filter() -> Result<BusFilter, String> {
    let proxy = crate::context::tool("xdg-dbus-proxy")
        .ok_or("No D-Bus filter (xdg-dbus-proxy) for reads of the system bus here.")?;
    let dir = bus_dir().ok_or("No private folder for the D-Bus filter.")?;
    let socket = dir.join(format!("{}.sock", new_id("b")));
    let child = Command::new(proxy)
        .arg("unix:path=/run/dbus/system_bus_socket")
        .arg(&socket)
        .arg("--filter")
        .args(BUS_RULES)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "The D-Bus filter did not start.".to_string())?;
    let f = BusFilter {
        _child: child,
        socket,
    };
    for _ in 0..100 {
        if f.socket.exists() {
            return Ok(f);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Err("The D-Bus filter did not start.".into())
}

/// The one socket or file each profile needs, nothing more: the session
/// bus, Wayland, PipeWire and Shaun's own socket are never given back.
/// `rt` is `$XDG_RUNTIME_DIR`, `hypr` the Hyprland instance.
pub fn needs(profile: Profile, rt: &str, hypr: &str) -> Needs {
    let rt = rt.trim_end_matches('/');
    let rt_ok = rt.starts_with('/') && !rt.contains("..");
    let hypr_ok = !hypr.is_empty() && hypr.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let mut n = Needs {
        own_pids: true,
        ..Default::default()
    };
    let runtime = |n: &mut Needs| n.env.push(("XDG_RUNTIME_DIR".into(), rt.into()));
    let hyprland = |n: &mut Needs| {
        // its request socket only: never the folder (its log stays out)
        if rt_ok && hypr_ok {
            n.binds.push(format!("{rt}/hypr/{hypr}/.socket.sock"));
            n.env
                .push(("HYPRLAND_INSTANCE_SIGNATURE".into(), hypr.to_string()));
        }
    };
    match profile {
        Profile::Plain => {}
        Profile::Udev => n.binds.push("/run/udev/data".into()),
        Profile::Journal => n.binds.push("/run/log/journal".into()),
        // the system bus only through a filter that lets reads pass
        Profile::SystemBus | Profile::EwePower => {
            n.bus = true;
            n.binds.push("/run/systemd/system".into());
            if profile == Profile::EwePower {
                n.binds.push("/run/ewe-power".into());
            }
        }
        // the user manager refuses a caller in another pid namespace
        // (ENODATA): this one keeps the computer's, and its argv is Shaun's
        Profile::UserManager => {
            if rt_ok {
                n.binds.push(format!("{rt}/systemd/private"));
                runtime(&mut n);
            }
            n.binds.push("/run/systemd/system".into());
            n.own_pids = false;
        }
        Profile::Hyprland => {
            if rt_ok {
                runtime(&mut n);
            }
            hyprland(&mut n);
        }
        // its state file, the displays (hyprctl monitors) and whether
        // /dev/ntsync is there
        Profile::EweGame => {
            if rt_ok {
                n.binds.push(format!("{rt}/ewe/game.json"));
                runtime(&mut n);
            }
            hyprland(&mut n);
            n.devices.push("/dev/ntsync".into());
        }
    }
    n
}

/// The environment every stage of a read gets: only what its output needs
/// (no bus, no Wayland, no Hyprland: those come with a profile).
fn base_env(home: &str) -> Vec<(String, String)> {
    vec![
        ("HOME".to_string(), home.to_string()),
        ("PATH".into(), std::env::var("PATH").unwrap_or_default()),
        ("LANG".into(), "C.UTF-8".into()),
        ("PAGER".into(), "cat".into()),
        ("SYSTEMD_PAGER".into(), String::new()),
        ("SYSTEMD_COLORS".into(), "0".into()),
        ("NO_COLOR".into(), "1".into()),
        ("TERM".into(), "dumb".into()),
        ("COLUMNS".into(), "100".into()),
    ]
}

/// The sandbox one stage of a read runs in (bubblewrap): a read-only root;
/// its own `/dev` (no disks, no GPU, a private `/dev/shm`); none of `/run`
/// (the system and session buses, Hyprland's and Shaun's sockets, the
/// resolver, systemd's sockets); no network (nor DNS); its own process ids,
/// IPC and host name; a home that holds only the settings a read may name
/// and ewe's own tools; nothing of /tmp, removable disks or other homes; a
/// clean environment; its own session; it dies with the daemon. `needs`
/// gives back the one socket or file a program needs.
pub fn sandbox_argv(
    bwrap: &Path,
    home: &str,
    hide: &[PathBuf],
    env: &[(String, String)],
    needs: &Needs,
    argv: &[String],
) -> Vec<String> {
    let mut a: Vec<String> = vec![bwrap.to_string_lossy().to_string()];
    let mut push = |x: &[&str]| a.extend(x.iter().map(|s| s.to_string()));
    push(&["--ro-bind", "/", "/", "--dev", "/dev", "--tmpfs", "/run"]);
    for d in &needs.devices {
        push(&["--dev-bind-try", d, d]);
    }
    for b in &needs.binds {
        push(&["--ro-bind-try", b, b]);
    }
    if let Some(s) = &needs.bus_socket {
        push(&["--ro-bind", s, "/run/dbus/system_bus_socket"]);
    }
    push(&[
        "--unshare-net",
        "--unshare-ipc",
        "--unshare-uts",
        "--unshare-cgroup-try",
    ]);
    if needs.own_pids {
        push(&["--unshare-pid", "--proc", "/proc"]);
    }
    push(&["--die-with-parent", "--new-session", "--clearenv"]);
    for h in hide {
        let h = h.to_string_lossy();
        push(&["--tmpfs", &h]);
    }
    // the home: empty, then the settings a read may name and ewe's tools,
    // read-only
    push(&["--tmpfs", home]);
    let binds = companion_core::inspect::CONFIG_OK
        .iter()
        .map(|d| format!(".config/{d}"))
        .chain(
            companion_core::inspect::SANDBOX_TOOL_DIRS
                .iter()
                .map(|d| d.to_string()),
        );
    for rel in binds {
        let p = format!("{}/{rel}", home.trim_end_matches('/'));
        push(&["--ro-bind-try", &p, &p]);
    }
    push(&["--chdir", home]);
    for (k, v) in env.iter().chain(needs.env.iter()) {
        push(&["--setenv", k, v]);
    }
    push(&["--"]);
    a.extend(argv.iter().cloned());
    a
}

/// The folders a read never sees besides `/run` (only those that exist:
/// bwrap mounts over them): /tmp, removable disks, the other homes, and
/// Shaun's own runtime folder when it is not under `/run`.
fn hidden_dirs(home: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ["/tmp", "/var/tmp", "/mnt", "/media"]
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .collect();
    if home.starts_with("/home/") && Path::new("/home").is_dir() {
        v.push(PathBuf::from("/home"));
    }
    if let Some(d) = companion_core::paths::socket_path()
        .and_then(|s| s.parent().map(|p| p.join("ewe-companion")))
        .filter(|p| p.is_dir() && !p.starts_with("/run"))
    {
        v.push(d);
    }
    v
}

/// Run a read (from `inspect::auto_allowed`) in the sandbox, each stage
/// piped into the next, with the Assistant's empty folder as the sandbox's
/// own working directory, within `wall`. The first stage gets what its
/// profile needs, the filters after it nothing. Output and errors together;
/// the last [`KEEP`] bytes. `Err` when there is no sandbox: the caller asks
/// with a card instead.
pub async fn run_read(
    hub: &Hub,
    read: &companion_core::inspect::Read,
    cwd: &Path,
    home: &str,
    wall: Duration,
) -> Result<(Option<i32>, Vec<u8>), String> {
    let bwrap = sandbox().ok_or("No sandbox (bwrap) for reads here.")?;
    let env = base_env(home);
    let hide = hidden_dirs(home);
    let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
    let hypr = hub.env().hypr;
    let mut first = needs(read.profile, &rt, &hypr);
    // the system bus: through the filter, or not at all
    let filter = if first.bus {
        let f = bus_filter().await?;
        first.bus_socket = Some(f.socket.to_string_lossy().to_string());
        Some(f)
    } else {
        None
    };
    let stages: Stages = read
        .stages
        .iter()
        .enumerate()
        .map(|(i, argv)| {
            if i == 0 {
                sandbox_argv(&bwrap, home, &hide, &env, &first, argv)
            } else {
                sandbox_argv(
                    &bwrap,
                    home,
                    &hide,
                    &env,
                    &needs(Profile::Plain, &rt, &hypr),
                    argv,
                )
            }
        })
        .collect();
    let out = run_argv_stages(&stages, cwd, wall).await;
    drop(filter);
    Ok(out)
}

// ── saying how it went ──────────────────────────────────────────────────────

/// The words for an end: "Done", "It did not work (exit 2)" …
pub fn verdict(e: &Ended, about: &str) -> String {
    let what = if about.trim().is_empty() {
        String::new()
    } else {
        format!(": {}", about.trim())
    };
    match e.status {
        Status::Done => format!("Done{what}"),
        Status::Failed => match e.code {
            Some(c) => format!("It did not work (exit {c}){what}"),
            None => format!("It did not work{what}"),
        },
        Status::Stopped => format!("Stopped{what}"),
        Status::TimedOut => format!(
            "Stopped after {} minutes{what}. A longer job belongs in a terminal: ask again and press In terminal.",
            JOB_WALL.as_secs() / 60
        ),
        Status::Lost => format!("The terminal closed before it finished{what}"),
        Status::Running => format!("Still running{what}"),
    }
}

/// A job of the user's ended after they stopped waiting: a notification
/// (never its output, nor the command: a phone or the lock screen may show
/// it), Shaun's words in the chat, and, for a failure with a model, what
/// went wrong and what to try next.
async fn tell(hub: &Arc<Hub>, id: &str) {
    let (command, about, undo, mode) = {
        let l = live(hub);
        let Some(j) = l.jobs.get(id) else { return };
        (j.command.clone(), j.about.clone(), j.undo.clone(), j.mode)
    };
    let Some(e) = ended(hub, id) else { return };
    let (title, body) = match e.status {
        Status::Done => ("A command finished", "Open Shaun to see how it went."),
        Status::Failed => ("A command did not work", "Open Shaun to see what happened."),
        Status::Lost => (
            "A terminal closed early",
            "Open Shaun to see what Shaun saw.",
        ),
        _ => ("A command stopped", "Open Shaun to see why."),
    };
    let _ = crate::commands::run_argv(
        "notify-send",
        &[
            "--app-name=Shaun",
            "--icon=utilities-terminal-symbolic",
            "--urgency=normal",
            "--",
            title,
            body,
        ],
        "",
    )
    .await;
    let ok = e.status == Status::Done;
    let text = verdict(&e, &about);
    hub.chat_push(
        &format!(
            "(ran `{}`{})",
            redact_command(&command),
            if mode == Mode::Terminal {
                " in a terminal"
            } else {
                ""
            }
        ),
        &format!("{text}\n{}", e.output),
    );
    let undo = undo
        .filter(|_| ok && mode == Mode::Run)
        .map(|u| hub.keep_undo(Undo::Shell(u)));
    let r = Reply {
        kind: if ok { "done" } else { "error" },
        text,
        undo,
        output: (!e.output.is_empty()).then(|| e.output.clone()),
        job: Some(id.to_string()),
        ..Default::default()
    };
    let msg = new_id("m");
    hub.broadcast(proto::line("chat.reply", crate::chat::reply_json(&msg, &r)));
    if matches!(e.status, Status::Failed | Status::Lost) {
        crate::chat::explain_failure(hub.clone(), command, e).await;
    }
}

/// Run stages of argv (the sandbox's), piping each into the next, in
/// `cwd`, within `wall`. Output and errors together; the last [`KEEP`]
/// bytes.
pub async fn run_argv_stages(
    stages: &Stages,
    cwd: &Path,
    wall: Duration,
) -> (Option<i32>, Vec<u8>) {
    let mut children: Vec<tokio::process::Child> = Vec::new();
    let mut errs: Vec<tokio::process::ChildStderr> = Vec::new();
    let mut prev: Option<Stdio> = None;
    let n = stages.len();
    for (i, argv) in stages.iter().enumerate() {
        let Some((prog, args)) = argv.split_first() else {
            return (None, b"An empty command.".to_vec());
        };
        let mut c = Command::new(prog);
        c.args(args)
            .current_dir(cwd)
            .stdin(prev.take().unwrap_or_else(Stdio::null))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = match c.spawn() {
            Ok(ch) => ch,
            Err(e) => return (None, format!("{prog}: {e}").into_bytes()),
        };
        if let Some(e) = child.stderr.take() {
            errs.push(e);
        }
        if i + 1 < n {
            match child.stdout.take().map(TryInto::<Stdio>::try_into) {
                Some(Ok(s)) => prev = Some(s),
                _ => return (None, b"Could not pipe the commands.".to_vec()),
            }
        }
        children.push(child);
    }
    let mut last = children.pop().expect("at least one stage");
    let mut out = last.stdout.take();
    let work = async {
        let mut buf = Vec::new();
        if let Some(o) = out.as_mut() {
            let mut chunk = [0u8; 8192];
            while let Ok(k) = o.read(&mut chunk).await {
                if k == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..k]);
                keep_end(&mut buf);
            }
        }
        for mut e in errs {
            let mut b = Vec::new();
            let _ = (&mut e).take(4096).read_to_end(&mut b).await;
            buf.extend_from_slice(&b);
        }
        let code = last.wait().await.ok().and_then(|s| s.code());
        for mut c in children {
            let _ = c.wait().await;
        }
        (code, buf)
    };
    match tokio::time::timeout(wall, work).await {
        Ok(r) => r,
        Err(_) => (
            None,
            format!("Stopped after {} seconds.", wall.as_secs()).into_bytes(),
        ),
    }
}

// ── the sweeper ─────────────────────────────────────────────────────────────

/// Every ten minutes: finished jobs older than [`FILES_FOR`] leave the
/// list, and job files that old leave the runtime folder.
pub async fn sweep(hub: Arc<Hub>) {
    loop {
        tokio::time::sleep(Duration::from_secs(600)).await;
        let now = now_ms() as i64;
        let old: Vec<String> = live(&hub)
            .jobs
            .iter()
            .filter(|(_, j)| {
                j.ended_ms
                    .is_some_and(|e| now - e > FILES_FOR.as_millis() as i64)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in &old {
            live(&hub).jobs.remove(id);
        }
        if let Some(d) = dir()
            && let Ok(rd) = std::fs::read_dir(&d)
        {
            for e in rd.flatten() {
                let stale = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > FILES_FOR);
                if stale && let Err(err) = std::fs::remove_file(e.path()) {
                    warn!("a job file stayed: {err}");
                }
            }
        }
        if !old.is_empty() {
            hub.push_state();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn hub() -> Arc<Hub> {
        Arc::new(Hub::new(Store::memory(), false))
    }

    #[test]
    fn a_password_typed_ahead_never_shows() {
        // what `script` wrote when "hunter2" was typed before sudo's
        // silent prompt (measured 2026-12-13, util-linux 2.42)
        let log = "Script started on 2026-12-13 21:46:30+04:00 [COMMAND=\"sudo pacman -Syu\" <not executed on terminal>]\r\nhunter2\r\n[sudo] password for you: \r\nSorry, try again.\r\n[sudo] password for you: \r\n:: Synchronizing package databases...\r\n core is up to date\r\n\r\nScript done on 2026-12-13 21:46:38+04:00 [COMMAND_EXIT_CODE=\"0\"]\r\n";
        let t = clean_lines(log.as_bytes(), 20);
        assert!(!t.contains("hunter2"), "{t}");
        assert!(
            !t.contains("Script started") && !t.contains("COMMAND"),
            "{t}"
        );
        assert_eq!(
            t,
            "(a password prompt)\n(a password prompt)\n:: Synchronizing package databases...\n core is up to date"
        );
    }

    #[test]
    fn secrets_colours_and_progress_bars_are_cleaned() {
        let raw = "\u{1b}[32mok\u{1b}[0m\nprogress 10%\rprogress 50%\rprogress 100%\nAPI token: ghp_x8K2aZ9qL4mN7pR1sT3uV5wY\nkey sk-ant-api03-abcDEF1234567890xyz here\nplain line\n";
        let t = clean_lines(raw.as_bytes(), 10);
        assert_eq!(
            t,
            "ok\nprogress 100%\n(a line that looked like a secret was left out)\nkey •••• here\nplain line"
        );
        assert_eq!(clean_lines(b"a\nb\nc\n", 2), "b\nc");
    }

    #[test]
    fn a_model_gets_the_last_bytes_only() {
        let raw: String = (0..4000).map(|i| format!("line {i}\n")).collect();
        let m = for_model(raw.as_bytes());
        assert!(m.len() <= companion_core::assistant::OUTPUT_TO_MODEL + 4);
        assert!(m.ends_with("line 3999"));
        assert!(m.starts_with('…'));
    }

    #[tokio::test]
    async fn a_quick_run_is_reported_in_place_and_a_long_one_is_a_job() {
        let h = hub();
        let id = start_run(
            &h,
            "echo one; echo two",
            "",
            Owner::You,
            None,
            JOB_WALL,
            None,
        )
        .unwrap();
        let e = wait(&h, &id, Duration::from_secs(5)).await.unwrap();
        assert_eq!(e.status, Status::Done);
        assert_eq!(e.output, "one\ntwo");
        forget(&h, &id);
        // a long one: handed over, then stopped
        let id = start_run(
            &h,
            "echo begun; sleep 30",
            "",
            Owner::You,
            None,
            JOB_WALL,
            None,
        )
        .unwrap();
        assert!(wait(&h, &id, Duration::from_millis(300)).await.is_none());
        assert!(hand_over(&h, &id));
        let v = view(&h);
        assert_eq!(v[0]["status"], "running");
        assert!(stop(&h, &id));
        let e = wait(&h, &id, Duration::from_secs(5)).await.unwrap();
        assert_eq!(e.status, Status::Stopped);
        // its wall stops it too
        let id = start_run(
            &h,
            "sleep 30",
            "",
            Owner::You,
            None,
            Duration::from_millis(300),
            None,
        )
        .unwrap();
        let e = wait(&h, &id, Duration::from_secs(5)).await.unwrap();
        assert_eq!(e.status, Status::TimedOut);
        // a failure keeps its code
        let id = start_run(
            &h,
            "echo nope; exit 3",
            "",
            Owner::You,
            None,
            JOB_WALL,
            None,
        )
        .unwrap();
        let e = wait(&h, &id, Duration::from_secs(5)).await.unwrap();
        assert_eq!((e.status, e.code), (Status::Failed, Some(3)));
    }

    #[tokio::test]
    async fn the_assistant_stops_only_its_own() {
        let h = hub();
        let mine = start_run(&h, "sleep 30", "", Owner::You, None, JOB_WALL, None).unwrap();
        let its = start_run(
            &h,
            "sleep 30",
            "",
            Owner::Assistant("r1".into()),
            None,
            JOB_WALL,
            None,
        )
        .unwrap();
        assert_eq!(stop_assistant(&h, None), 1);
        assert_eq!(
            wait(&h, &its, Duration::from_secs(5)).await.unwrap().status,
            Status::Stopped
        );
        assert!(ended(&h, &mine).is_none(), "the user's own job runs on");
        // a model reads only its own run's jobs
        assert!(for_owner(&h, &mine, &Owner::Assistant("r1".into())).is_none());
        assert!(for_owner(&h, &its, &Owner::Assistant("r2".into())).is_none());
        assert!(for_owner(&h, &its, &Owner::Assistant("r1".into())).is_some());
        stop(&h, &mine);
    }

    #[tokio::test]
    async fn reads_run_in_the_sandbox_as_argv_piped_without_a_shell() {
        let Some(_) = sandbox() else {
            eprintln!("no working bwrap here: the sandbox tests are skipped");
            return;
        };
        let h = hub();
        let home = std::env::temp_dir().join(format!("ewe-sandbox-test-{}", std::process::id()));
        let home_s = home.to_string_lossy().to_string();
        let cwd = home.join("cwd");
        std::fs::create_dir_all(&cwd).unwrap();
        let read = companion_core::inspect::read_only(
            "cat /proc/meminfo | grep MemTotal | wc -l",
            &home_s,
        )
        .unwrap();
        let (code, out) = run_read(&h, &read, &cwd, &home_s, Duration::from_secs(10))
            .await
            .unwrap();
        assert_eq!(code, Some(0), "{}", String::from_utf8_lossy(&out));
        assert_eq!(String::from_utf8_lossy(&out).trim(), "1");
        // a word is a word: nothing expands
        let raw = |argv: &[&str]| companion_core::inspect::Read {
            stages: vec![argv.iter().map(|s| s.to_string()).collect()],
            files: vec![],
            profile: Profile::Plain,
        };
        let (_, out) = run_read(
            &h,
            &raw(&["echo", "$HOME;`id`"]),
            &cwd,
            &home_s,
            Duration::from_secs(10),
        )
        .await
        .unwrap();
        assert_eq!(String::from_utf8_lossy(&out).trim(), "$HOME;`id`");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn the_sandbox_holds_even_when_the_parser_is_bypassed() {
        // the security review (2026-12-13) and its adversarial re-check
        // (2026-12-14): a parsing slip must still not read a secret, write,
        // see the daemon's environment or another process's command line,
        // reach the network or DNS, the session bus (a transient unit runs
        // outside any sandbox), Hyprland, Shaun's socket, or the host's
        // /dev/shm. These argv lists never pass inspect; run them anyway
        let Some(_) = sandbox() else {
            eprintln!("no working bwrap here: the sandbox tests are skipped");
            return;
        };
        let h = hub();
        let home = std::env::temp_dir().join(format!("ewe-sandbox-bypass-{}", std::process::id()));
        let home_s = home.to_string_lossy().to_string();
        let cwd = home.join("cwd");
        for d in [".ssh", ".claude", ".config/hypr", ".config/kitty", "cwd"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join(".ssh/id_ed25519"), "CANARY-PRIVATE-KEY").unwrap();
        std::fs::write(home.join(".claude/.credentials.json"), "CANARY-OAUTH").unwrap();
        std::fs::write(home.join(".zsh_history"), "CANARY-HISTORY").unwrap();
        std::fs::write(home.join(".config/kitty/kitty.conf"), "CANARY-KITTY").unwrap();
        std::fs::write(home.join(".config/hypr/hyprland.conf"), "ALLOWED-CONFIG").unwrap();
        // a canary process with a secret on its command line, a canary
        // socket in the real runtime folder (where the session bus,
        // Hyprland's and Shaun's sockets live) and one in /run
        let mut canary = std::process::Command::new("sleep")
            .args(["30", "--pw=CANARY-CMDLINE"])
            .spawn()
            .ok();
        let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let sock_dir =
            std::path::PathBuf::from(&rt).join(format!("ewe-sbx-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&sock_dir);
        let sock = sock_dir.join("canary.sock");
        let listener = std::os::unix::net::UnixListener::bind(&sock).ok();
        // SAFETY: this test's own, unique variable; nothing else reads it
        unsafe { std::env::set_var("EWE_SANDBOX_TEST_CANARY_ENV", "CANARY-ENV") };
        let run_as = |argv: Vec<String>, profile: Profile| {
            let h = h.clone();
            let (cwd, home_s) = (cwd.clone(), home_s.clone());
            async move {
                let r = companion_core::inspect::Read {
                    stages: vec![argv],
                    files: vec![],
                    profile,
                };
                let (code, out) = run_read(&h, &r, &cwd, &home_s, Duration::from_secs(10))
                    .await
                    .unwrap();
                (code, String::from_utf8_lossy(&out).to_string())
            }
        };
        let run = |argv: Vec<String>| run_as(argv, Profile::Plain);
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let sh = |script: &str| s(&["sh", "-c", script]);
        for f in [
            ".ssh/id_ed25519",
            ".claude/.credentials.json",
            ".zsh_history",
            ".config/kitty/kitty.conf",
        ] {
            let path = format!("{home_s}/{f}");
            let (code, out) = run(s(&["cat", &path])).await;
            assert_ne!(code, Some(0), "{f} was read");
            assert!(!out.contains("CANARY"), "{f}: {out}");
            // relative to the working folder, too
            let (_, out) = run(s(&["cat", f])).await;
            assert!(!out.contains("CANARY"), "{f}: {out}");
        }
        // what a read may name is there, read-only
        let conf = format!("{home_s}/.config/hypr/hyprland.conf");
        let (_, out) = run(s(&["cat", &conf])).await;
        assert_eq!(out.trim(), "ALLOWED-CONFIG");
        let (code, _) = run(s(&["touch", &format!("{home_s}/.config/hypr/new")])).await;
        assert_ne!(code, Some(0), "a write inside the sandbox");
        assert!(!home.join(".config/hypr/new").exists());
        let (code, _) = run(s(&["touch", "/etc/ewe-sandbox-probe"])).await;
        assert_ne!(code, Some(0));
        // no network: only the loopback
        let (_, out) = run(s(&["cat", "/proc/net/dev"])).await;
        let ifaces: Vec<&str> = out
            .lines()
            .skip(2)
            .filter_map(|l| l.split(':').next())
            .map(str::trim)
            .collect();
        assert_eq!(ifaces, ["lo"], "{out}");
        // and no DNS: not the resolver's socket, not over the bus
        let (code, out) = run(s(&["getent", "hosts", "example.com"])).await;
        assert_ne!(code, Some(0), "DNS answered: {out}");
        let (code, out) = run(s(&["getent", "ahosts", "archlinux.org"])).await;
        assert_ne!(code, Some(0), "DNS answered: {out}");
        // none of /run: the buses, Hyprland, Shaun, systemd, the resolver
        let (_, out) = run(sh(&format!(
            "for p in /run/dbus/system_bus_socket /run/systemd/resolve /run/systemd/private \\
               /run/systemd/journal /run/user {rt}/bus {rt}/systemd/private {rt}/hypr \\
               {rt}/pipewire-0 {rt}/wayland-1 {rt}/ewe-companion.sock {s}; do \\
               [ -e \"$p\" ] && echo \"THERE $p\"; done; ls -A /run; true",
            s = sock.display()
        )))
        .await;
        assert!(!out.contains("THERE"), "{out}");
        assert!(out.trim().is_empty(), "/run holds: {out}");
        // the session bus is gone, so no transient unit can start outside
        // the sandbox, whatever the address says
        let probe = home.join("cwd-transient-probe");
        let (code, _) = run(s(&[
            "busctl",
            "--user",
            "call",
            "org.freedesktop.systemd1",
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "StartTransientUnit",
            "ssa(sv)a(sa(sv))",
            "ewe-sbx-probe.service",
            "fail",
            "1",
            "ExecStart",
            "a(sasb)",
            "1",
            "/usr/bin/touch",
            "2",
            "/usr/bin/touch",
            &probe.to_string_lossy(),
            "false",
            "0",
        ]))
        .await;
        assert_ne!(code, Some(0));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!probe.exists(), "a transient unit ran outside the sandbox");
        let (code, _) = run_as(s(&["busctl", "--user", "list"]), Profile::UserManager).await;
        assert_ne!(code, Some(0), "the session bus is never given back");
        // a canary socket in the runtime folder (and so Hyprland's and
        // Shaun's) cannot be reached
        let (code, out) = run(s(&[
            "python3",
            "-c",
            &format!(
                "import socket; s=socket.socket(socket.AF_UNIX); s.connect({:?}); print('REACHED'.lower())",
                sock.to_string_lossy()
            ),
        ]))
        .await;
        // (the traceback quotes the source, so the mark is made at run time)
        assert!(!out.contains("reached") && code != Some(0), "{out}");
        let (code, out) = run(s(&["hyprctl", "dispatch", "exec", "true"])).await;
        assert!(
            code != Some(0) || !out.contains("ok"),
            "hyprctl reached Hyprland: {out}"
        );
        // its own /dev: no disks, and /dev/shm is not the computer's
        let mark = format!("ewe-sbx-shm-{}", std::process::id());
        let (_, out) = run(sh(&format!(
            "echo x > /dev/shm/{mark}; ls /dev; ls /dev/nvme0n1 /dev/sda /dev/dri 2>&1; true"
        )))
        .await;
        assert!(
            !std::path::Path::new(&format!("/dev/shm/{mark}")).exists(),
            "a write reached the computer's /dev/shm"
        );
        assert!(
            !out.contains("nvme0n1\n") && !out.contains("card0"),
            "{out}"
        );
        // a clean environment, and no other process's
        let (_, out) = run(s(&["cat", "/proc/self/environ"])).await;
        assert!(!out.contains("CANARY-ENV"), "{out}");
        assert!(!out.contains("DBUS_SESSION_BUS_ADDRESS"), "{out}");
        assert!(!out.contains("WAYLAND_DISPLAY"), "{out}");
        assert!(!out.contains("HYPRLAND_INSTANCE_SIGNATURE"), "{out}");
        let (_, out) = run(s(&["ls", "/proc"])).await;
        let pids = out
            .split_whitespace()
            .filter(|w| w.chars().all(|c| c.is_ascii_digit()))
            .count();
        assert!(pids <= 4, "only the sandbox's own processes: {out}");
        let (_, out) = run(sh("cat /proc/[0-9]*/cmdline | tr '\\0' ' '")).await;
        assert!(!out.contains("CANARY-CMDLINE"), "{out}");
        unsafe { std::env::remove_var("EWE_SANDBOX_TEST_CANARY_ENV") };
        if let Some(c) = canary.as_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
        drop(listener);
        let _ = std::fs::remove_dir_all(&sock_dir);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn service_reads_still_work_with_only_their_socket() {
        // what a profile gives back is enough: these read the computer's
        // own services (read-only), each where it is there
        let Some(_) = sandbox() else {
            eprintln!("no working bwrap here: the sandbox tests are skipped");
            return;
        };
        let h = hub();
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        let cwd = std::env::temp_dir();
        let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let mut cases = vec![
            ("lsblk -f", Path::new("/run/udev/data").is_dir(), "NAME"),
            ("cat /proc/meminfo", true, "MemTotal"),
        ];
        let system = Path::new("/run/dbus/system_bus_socket").exists()
            && Path::new("/run/systemd/system").is_dir();
        cases.push((
            "systemctl show dbus.service -p LoadState",
            system,
            "LoadState=",
        ));
        cases.push((
            "systemctl --user show dbus.socket -p LoadState",
            Path::new(&format!("{rt}/systemd/private")).exists(),
            "LoadState=",
        ));
        for (c, here, want) in cases {
            if !here {
                eprintln!("{c}: not on this computer, skipped");
                continue;
            }
            let read = companion_core::inspect::read_only(c, &home).unwrap();
            let (code, out) = run_read(&h, &read, &cwd, &home, Duration::from_secs(10))
                .await
                .unwrap();
            let out = String::from_utf8_lossy(&out);
            assert_eq!(code, Some(0), "{c}: {out}");
            assert!(out.contains(want), "{c}: {out}");
        }
    }

    #[tokio::test]
    async fn bus_reads_pass_the_filter_and_nothing_else() {
        // the final adversarial pass (2026-12-14): the system bus was given
        // back whole to systemctl and nmcli. It goes through xdg-dbus-proxy
        // now, and only reads pass. Probes that are harmless even if they
        // passed (a connectivity check, a suspend question)
        let Some(_) = sandbox() else {
            eprintln!("no working bwrap here: skipped");
            return;
        };
        if crate::context::tool("xdg-dbus-proxy").is_none()
            || !Path::new("/run/dbus/system_bus_socket").exists()
        {
            eprintln!("no xdg-dbus-proxy or system bus here: skipped");
            return;
        }
        let h = hub();
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        let cwd = std::env::temp_dir();
        let run = |argv: &[&str]| {
            let h = h.clone();
            let (home, cwd) = (home.clone(), cwd.clone());
            let argv: Vec<String> = argv.iter().map(|x| x.to_string()).collect();
            async move {
                let r = companion_core::inspect::Read {
                    stages: vec![argv],
                    files: vec![],
                    profile: Profile::SystemBus,
                };
                let (code, out) = run_read(&h, &r, &cwd, &home, Duration::from_secs(15))
                    .await
                    .unwrap();
                (code, String::from_utf8_lossy(&out).to_string())
            }
        };
        let (code, out) = run(&[
            "systemctl",
            "--no-pager",
            "show",
            "dbus.service",
            "-p",
            "LoadState",
        ])
        .await;
        assert_eq!(code, Some(0), "{out}");
        assert!(out.contains("LoadState="), "{out}");
        let (code, out) = run(&[
            "busctl",
            "--system",
            "call",
            "org.freedesktop.systemd1",
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "GetUnit",
            "s",
            "dbus.service",
        ])
        .await;
        assert_eq!(code, Some(0), "a read passes: {out}");
        for probe in [
            vec![
                "busctl",
                "--system",
                "call",
                "org.freedesktop.login1",
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "CanSuspend",
            ],
            vec![
                "busctl",
                "--system",
                "call",
                "org.freedesktop.NetworkManager",
                "/org/freedesktop/NetworkManager",
                "org.freedesktop.NetworkManager",
                "CheckConnectivity",
            ],
            vec![
                "busctl",
                "--system",
                "call",
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "ListNames",
            ],
        ] {
            let (code, out) = run(&probe).await;
            assert!(
                code != Some(0) || !out.contains("org.freedesktop.login1"),
                "{probe:?} passed the filter: {out}"
            );
            if probe[4] != "/org/freedesktop/DBus" {
                assert_ne!(code, Some(0), "{probe:?} passed the filter: {out}");
            }
        }
        // its socket goes with the read
        let left = bus_dir()
            .map(|d| std::fs::read_dir(d).map(|r| r.count()).unwrap_or(0))
            .unwrap_or(0);
        assert_eq!(left, 0, "the filter's socket was left behind");
    }

    #[tokio::test]
    async fn the_journal_filter_drops_sudo_as_grep_runs_it() {
        // the filter Shaun adds after every journalctl, run as it runs
        let Some(_) = sandbox() else {
            eprintln!("no working bwrap here: skipped");
            return;
        };
        let h = hub();
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        let lines = [
            "2026-12-13T21:46:30+04:00 emoh sudo[123]:   you : TTY=pts/1 ; COMMAND=/usr/bin/x --pw CANARY-SUDO",
            "2026-12-13T21:46:31+04:00 emoh pkexec[9]: you: Executing command [COMMAND=/usr/bin/y CANARY-PKEXEC]",
            "2026-12-13T21:46:32+04:00 emoh NetworkManager[812]: <info> KEPT-NM",
            "2026-12-13T21:46:33+04:00 emoh kernel: KEPT-KERNEL",
        ];
        let mut printf = vec!["printf".to_string(), "%s\\n".to_string()];
        printf.extend(lines.iter().map(|l| l.to_string()));
        let r = companion_core::inspect::Read {
            stages: vec![printf, companion_core::inspect::journal_filter()],
            files: vec![],
            profile: Profile::Plain,
        };
        let (_, out) = run_read(
            &h,
            &r,
            &std::env::temp_dir(),
            &home,
            Duration::from_secs(10),
        )
        .await
        .unwrap();
        let out = String::from_utf8_lossy(&out);
        assert!(!out.contains("CANARY"), "{out}");
        assert!(
            out.contains("KEPT-NM") && out.contains("KEPT-KERNEL"),
            "{out}"
        );
    }

    #[test]
    fn each_profile_gets_one_socket_and_never_the_session_bus() {
        let rt = "/run/user/1000";
        let all = [
            Profile::Plain,
            Profile::Udev,
            Profile::Journal,
            Profile::SystemBus,
            Profile::EwePower,
            Profile::UserManager,
            Profile::Hyprland,
            Profile::EweGame,
        ];
        for p in all {
            let n = needs(p, rt, "abc_1");
            for b in &n.binds {
                assert!(
                    !b.ends_with("/bus")
                        && !b.contains("wayland")
                        && !b.contains("pipewire")
                        && !b.contains("ewe-companion")
                        && !b.contains("resolve"),
                    "{p:?}: {b}"
                );
            }
            for (k, _) in &n.env {
                assert!(
                    !["DBUS_SESSION_BUS_ADDRESS", "WAYLAND_DISPLAY", "DISPLAY"]
                        .contains(&k.as_str()),
                    "{p:?}: {k}"
                );
            }
            assert_eq!(n.own_pids, p != Profile::UserManager, "{p:?}");
        }
        assert_eq!(
            needs(Profile::Plain, rt, "abc_1"),
            Needs {
                own_pids: true,
                ..Default::default()
            }
        );
        // Hyprland's request socket, never its folder (its log)
        assert_eq!(
            needs(Profile::Hyprland, rt, "abc_1").binds,
            ["/run/user/1000/hypr/abc_1/.socket.sock"]
        );
        // the system bus only through the filter
        for p in [Profile::SystemBus, Profile::EwePower] {
            let n = needs(p, rt, "");
            assert!(n.bus && n.bus_socket.is_none(), "{p:?}");
            assert!(!n.binds.iter().any(|b| b.contains("dbus")), "{p:?}");
        }
        assert!(!needs(Profile::Plain, rt, "").bus);
        // a signature that climbs is no signature
        assert!(needs(Profile::Hyprland, rt, "../../x").binds.is_empty());
        assert_eq!(
            needs(Profile::UserManager, rt, "").binds,
            ["/run/user/1000/systemd/private", "/run/systemd/system"]
        );
        // and the argv: /run empty before anything comes back
        let a = sandbox_argv(
            Path::new("bwrap"),
            "/home/you",
            &[],
            &base_env("/home/you"),
            &needs(Profile::Udev, rt, ""),
            &["lsblk".to_string()],
        );
        let at = |x: &str| a.iter().position(|y| y == x).unwrap();
        assert!(at("/run") < at("/run/udev/data"));
        assert_eq!(a[at("--dev")], "--dev");
        assert!(!a.iter().any(|x| x == "--dev-bind" || x == "--bind"));
    }

    #[test]
    fn typed_keys_never_show_whatever_the_prompt() {
        // typed ahead during a build's output, long before a German prompt:
        // the echo is anywhere, not just the line before the prompt
        let out = "Script started on x [COMMAND=\"yay\"]\r\n==> Building\r\nhunter2\r\nmore output\r\n==> Tests\r\n[sudo] Passwort für you: \r\nfertig\r\n";
        let typed = b"Script started on x [COMMAND=\"yay\"]\nhunter2\r\nScript done on x\n";
        let t = clean_lines(&scrub_typed(out.as_bytes(), typed), 20);
        assert!(!t.contains("hunter2"), "{t}");
        assert!(t.contains("more output") && t.contains("fertig"), "{t}");
        // echoed inside a line, and with a backspace fixed on the way
        let out = "you typed: hunter2 here\n";
        assert_eq!(
            String::from_utf8_lossy(&scrub_typed(out.as_bytes(), b"hunterX\x7f2\n")),
            "you typed: •••• here\n"
        );
        // a one-key answer only drops a line that is just that key
        let out = "Proceed with installation? [Y/n] y\ny\n:: done\n";
        assert_eq!(
            String::from_utf8_lossy(&scrub_typed(out.as_bytes(), b"y\r")),
            "Proceed with installation? [Y/n] y\n:: done\n"
        );
        assert_eq!(scrub_typed(b"same\n", b""), b"same\n");
    }

    #[tokio::test]
    async fn a_run_end_hands_its_commands_to_the_user() {
        let h = hub();
        let its = start_run(
            &h,
            "sleep 30",
            "",
            Owner::Assistant("r1".into()),
            None,
            JOB_WALL,
            None,
        )
        .unwrap();
        let other = start_run(
            &h,
            "sleep 30",
            "",
            Owner::Assistant("r2".into()),
            None,
            JOB_WALL,
            None,
        )
        .unwrap();
        assert_eq!(hand_to_user(&h, "r1"), 1);
        assert!(ended(&h, &its).is_none(), "it runs on");
        assert_eq!(
            view(&h)
                .as_array()
                .unwrap()
                .iter()
                .find(|j| j["id"] == its.as_str())
                .unwrap()["handed"],
            true
        );
        // Off and Pause still stop it, handed or not
        assert_eq!(stop_assistant(&h, None), 2);
        assert_eq!(
            wait(&h, &its, Duration::from_secs(5)).await.unwrap().status,
            Status::Stopped
        );
        assert_eq!(
            wait(&h, &other, Duration::from_secs(5))
                .await
                .unwrap()
                .status,
            Status::Stopped
        );
    }
}
