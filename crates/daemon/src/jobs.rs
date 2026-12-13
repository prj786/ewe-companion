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
//! jobs: [`run_argv_stages`] runs their argv, piped, with no shell.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use companion_core::id::{new_id, now_ms};
use companion_core::inspect::Stages;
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
        for ext in ["out", "log", "exit", "pid"] {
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
        !j.inline && j.owner == Owner::You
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

/// Stop every job an Assistant run started (Off, Pause, the run's end);
/// `run` None: every run's.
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
    watch_for: Duration,
) -> Result<Option<String>, String> {
    let d = dir().ok_or("No private runtime folder for the terminal's log.")?;
    let id = new_id("j");
    let path = |ext: &str| d.join(format!("{id}.{ext}")).to_string_lossy().to_string();
    let (log, exit, pid) = (path("log"), path("exit"), path("pid"));
    let data = hub
        .shell_do(
            "term",
            json!({"command": command, "watch": {"log": log, "exit": exit, "pid": pid}}),
        )
        .await?;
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
        },
    );
    info!(job = %id, "terminal job watched");
    hub.push_state();
    let (hub2, id2) = (hub.clone(), id.clone());
    tokio::spawn(async move {
        let (status, code) = watch_terminal(&hub2, &id2, &log, &exit, &pid, watch_for).await;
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

async fn watch_terminal(
    hub: &Arc<Hub>,
    id: &str,
    log: &str,
    exit: &str,
    pid_file: &str,
    watch_for: Duration,
) -> (Status, Option<i32>) {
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

// ── the Assistant's reads: argv, piped, no shell ────────────────────────────

/// Run a read's stages (from `inspect::auto_allowed`), piping each into the
/// next, in the home folder, within `wall`. Output and errors together;
/// the last [`KEEP`] bytes.
pub async fn run_argv_stages(hub: &Hub, stages: &Stages, wall: Duration) -> (Option<i32>, Vec<u8>) {
    let hypr = hub.env().hypr;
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
            .current_dir(home())
            .stdin(prev.take().unwrap_or_else(Stdio::null))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if !hypr.is_empty() {
            c.env("HYPRLAND_INSTANCE_SIGNATURE", &hypr);
        }
        // a pager or a colour would not help a model
        c.env("PAGER", "cat")
            .env("SYSTEMD_PAGER", "")
            .env("NO_COLOR", "1");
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
    async fn reads_run_as_argv_piped_without_a_shell() {
        let h = hub();
        let stages = companion_core::inspect::read_only(
            "cat /proc/meminfo | grep MemTotal | wc -l",
            "/home/x",
        )
        .unwrap();
        let (code, out) = run_argv_stages(&h, &stages, Duration::from_secs(5)).await;
        assert_eq!(code, Some(0));
        assert_eq!(String::from_utf8_lossy(&out).trim(), "1");
        // a word is a word: nothing expands
        let stages: Stages = vec![vec!["echo".into(), "$HOME;`id`".into()]];
        let (_, out) = run_argv_stages(&h, &stages, Duration::from_secs(5)).await;
        assert_eq!(String::from_utf8_lossy(&out).trim(), "$HOME;`id`");
    }
}
