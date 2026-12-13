//! The store: `~/.local/state/ewe/companion/companion.db` (PLAN §6).
//!
//! SQLite in WAL mode, per machine, never synced. Migrations are numbered
//! files compiled in; `PRAGMA user_version` records the last one applied.
//! Logs never carry what is stored here, only ids and counts.

use std::path::Path;

use companion_core::id::now_s;
use companion_core::proto::{Card, Session};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

const MIGRATIONS: &[&str] = &[
    include_str!("store/migrations/001_init.sql"),
    include_str!("store/migrations/002_timers.sql"),
    include_str!("store/migrations/003_memory.sql"),
    include_str!("store/migrations/004_assistant.sql"),
    include_str!("store/migrations/005_advisor.sql"),
];

/// A routine the user made for the Assistant (004).
#[derive(Debug, Clone, PartialEq)]
pub struct Routine {
    pub id: String,
    /// what the island lists (the request, cut short)
    pub title: String,
    /// the request in the user's words ("list what I committed to")
    pub prompt: String,
    /// companion_core::assistant::Schedule as JSON
    pub schedule: String,
    /// epoch ms of the next run
    pub next_at: i64,
    pub last_at: Option<i64>,
    pub enabled: bool,
    pub created: i64,
}

/// One Assistant run (004).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunRow {
    pub id: String,
    /// brief · checkin · routine · task
    pub kind: String,
    pub title: String,
    pub routine: Option<String>,
    /// epoch ms
    pub started: i64,
    pub ended: Option<i64>,
    /// running · done · failed · stopped
    pub status: String,
    pub summary: String,
    /// JSON [{title, detail, urgent}]
    pub items: String,
    pub error: Option<String>,
}

/// A suggestion a run left (004).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemRow {
    pub id: String,
    pub run: Option<String>,
    pub title: String,
    pub detail: String,
    pub prompt: String,
    /// open · done · dismissed
    pub state: String,
    pub created: i64,
    /// a shell command the user runs with one click (005), instead of a
    /// task with `prompt`
    pub command: Option<String>,
}

/// A timer or a reminder waiting in the store.
#[derive(Debug, Clone, PartialEq)]
pub struct Timer {
    pub id: String,
    /// epoch milliseconds
    pub due: i64,
    pub created: i64,
    /// what a timer was set for; None for a reminder at a time of day
    pub seconds: Option<i64>,
    /// a reminder ("remind me in 5 minutes"), not a timer
    pub reminder: bool,
    /// the user's words ("call mum"); empty for a plain timer
    pub text: String,
}

/// Something the user asked Shaun to remember (003).
#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    pub id: String,
    /// the user's words ("my dentist is on friday")
    pub text: String,
    /// epoch milliseconds
    pub created: i64,
}

/// How long events and cards are kept (PLAN §6 retention; a setting later).
const KEEP_DAYS: i64 = 30;

pub struct Store {
    db: Connection,
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Store> {
        let db = Connection::open(path)?;
        Self::init(db)
    }

    #[cfg(test)]
    pub fn memory() -> Store {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(db: Connection) -> rusqlite::Result<Store> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        let have: usize =
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(have) {
            db.execute_batch(&format!(
                "BEGIN; {sql}; PRAGMA user_version = {}; COMMIT;",
                i + 1
            ))?;
        }
        let store = Store { db };
        store.prune();
        Ok(store)
    }

    fn prune(&self) {
        let cut = now_s() - KEEP_DAYS * 86_400;
        let _ = self
            .db
            .execute("DELETE FROM events WHERE ts < ?1", params![cut]);
        let _ = self
            .db
            .execute("DELETE FROM cards WHERE created < ?1", params![cut * 1000]);
        let _ = self.db.execute(
            "DELETE FROM session_edits WHERE ts < ?1",
            params![now_s() - 14 * 86_400],
        );
        // the Assistant's runs, suggestions and the gate's log (004)
        let cut_ms = cut * 1000;
        for sql in [
            "DELETE FROM assistant_runs WHERE started < ?1 AND status != 'running'",
            "DELETE FROM assistant_items WHERE created < ?1",
            "DELETE FROM assistant_audit WHERE ts < ?1",
        ] {
            let _ = self.db.execute(sql, params![cut_ms]);
        }
        // a run still "running" in the store at start-up died with the
        // daemon that drove it
        let _ = self.db.execute(
            "UPDATE assistant_runs SET status='stopped', ended=?1, error='Shaun restarted'
             WHERE status='running'",
            params![companion_core::id::now_ms() as i64],
        );
    }

    /// One history line; returns its id. The same `key` within a day
    /// updates the line instead of adding another (and returns "").
    pub fn event(
        &self,
        source: &str,
        kind: &str,
        title: &str,
        body: &str,
        urgency: &str,
        key: &str,
    ) -> String {
        let ts = now_s();
        if !key.is_empty() {
            let n = self
                .db
                .execute(
                    "UPDATE events SET ts=?1, title=?2, body=?3, urgency=?4 WHERE key=?5 AND ts > ?6",
                    params![ts, title, body, urgency, key, ts - 86_400],
                )
                .unwrap_or(0);
            if n > 0 {
                return String::new();
            }
        }
        let id = companion_core::id::new_id("e");
        let _ = self.db.execute(
            "INSERT INTO events(id, ts, source, kind, title, body, urgency, key) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![id, ts, source, kind, title, body, urgency, (!key.is_empty()).then_some(key)],
        );
        id
    }

    pub fn history(&self, limit: u64) -> Vec<Value> {
        let mut st = match self
            .db
            .prepare("SELECT id, ts, source, kind, title, body, urgency FROM events ORDER BY ts DESC, rowid DESC LIMIT ?1")
        {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        st.query_map(params![limit.min(500) as i64], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "ts": r.get::<_, i64>(1)?, "source": r.get::<_, String>(2)?,
                "kind": r.get::<_, String>(3)?, "title": r.get::<_, String>(4)?, "body": r.get::<_, String>(5)?,
                "urgency": r.get::<_, String>(6)?,
            }))
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    pub fn card_opened(&self, c: &Card) {
        let _ = self.db.execute(
            "INSERT OR REPLACE INTO cards(id, kind, source, created, payload) VALUES(?1,?2,?3,?4,?5)",
            params![c.id, c.kind, c.source, c.created_ms as i64, json!({"title": c.title, "project": c.project}).to_string()],
        );
    }

    pub fn card_closed(&self, id: &str, action: Option<&str>, reason: &str) {
        let _ = self.db.execute(
            "UPDATE cards SET answered=?1, action=?2, reason=?3 WHERE id=?4",
            params![companion_core::id::now_ms() as i64, action, reason, id],
        );
    }

    pub fn session_put(&self, s: &Session, ended: bool) {
        let _ = self.db.execute(
            "INSERT INTO sessions(id, agent, cwd, started, ended, state, term, files_changed, last_event, last)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(id) DO UPDATE SET cwd=excluded.cwd, ended=excluded.ended, state=excluded.state,
               term=excluded.term, files_changed=excluded.files_changed, last_event=excluded.last_event,
               last=excluded.last",
            params![
                s.id, s.agent, s.cwd, s.started, ended.then_some(s.updated), s.state, s.term.to_string(),
                s.files_changed, s.updated, s.last
            ],
        );
    }

    pub fn session_edit(&self, session: &str, file: &str, tool: &str) {
        let _ = self.db.execute(
            "INSERT INTO session_edits(session, ts, file, tool) VALUES(?1,?2,?3,?4)",
            params![session, now_s(), file, tool],
        );
    }

    /// Sessions that were live within `hours`, for a daemon restart.
    pub fn recent_sessions(&self, hours: i64) -> Vec<(Session, Vec<String>)> {
        let cut = now_s() - hours * 3600;
        let Ok(mut st) = self.db.prepare(
            "SELECT id, agent, cwd, started, state, term, files_changed, last_event, last FROM sessions
             WHERE ended IS NULL AND last_event > ?1 ORDER BY last_event DESC LIMIT 32",
        ) else {
            return vec![];
        };
        let rows: Vec<Session> = st
            .query_map(params![cut], |r| {
                let cwd: String = r.get::<_, Option<String>>(2)?.unwrap_or_default();
                Ok(Session {
                    id: r.get(0)?,
                    agent: r.get(1)?,
                    project: companion_core::paths::project_name(&cwd),
                    cwd,
                    started: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    state: r
                        .get::<_, Option<String>>(4)?
                        .unwrap_or_else(|| "idle".into()),
                    term: r
                        .get::<_, Option<String>>(5)?
                        .and_then(|t| serde_json::from_str(&t).ok())
                        .unwrap_or(Value::Null),
                    files_changed: r.get::<_, i64>(6)? as u32,
                    updated: r.get::<_, Option<i64>>(7)?.unwrap_or(0),
                    last: r.get::<_, Option<String>>(8)?.unwrap_or_default(),
                    steps: Vec::new(),
                })
            })
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default();
        rows.into_iter()
            .map(|s| {
                let files = self
                    .db
                    .prepare("SELECT DISTINCT file FROM session_edits WHERE session=?1")
                    .and_then(|mut st| {
                        st.query_map(params![s.id], |r| r.get::<_, String>(0))
                            .map(|r| r.flatten().collect())
                    })
                    .unwrap_or_default();
                (s, files)
            })
            .collect()
    }

    // ── timers and reminders (002) ───────────────────────────────────────

    pub fn timer_add(&self, t: &Timer) -> bool {
        self.db
            .execute(
                "INSERT INTO timers(id, due, created, seconds, kind, text) VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    t.id,
                    t.due,
                    t.created,
                    t.seconds,
                    if t.reminder { "reminder" } else { "timer" },
                    t.text
                ],
            )
            .is_ok()
    }

    pub fn timer_remove(&self, id: &str) -> bool {
        self.db
            .execute("DELETE FROM timers WHERE id=?1", params![id])
            .is_ok_and(|n| n > 0)
    }

    fn timers_where(&self, sql: &str, arg: i64) -> Vec<Timer> {
        let Ok(mut st) = self.db.prepare(&format!(
            "SELECT id, due, created, seconds, kind, text FROM timers {sql} ORDER BY due"
        )) else {
            return vec![];
        };
        st.query_map(params![arg], |r| {
            Ok(Timer {
                id: r.get(0)?,
                due: r.get(1)?,
                created: r.get(2)?,
                seconds: r.get(3)?,
                reminder: r.get::<_, String>(4)? == "reminder",
                text: r.get(5)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Every timer waiting, soonest first.
    pub fn timers(&self) -> Vec<Timer> {
        self.timers_where("WHERE ?1 = ?1", 0)
    }

    /// The timers due by `now_ms`.
    pub fn timers_due(&self, now_ms: i64) -> Vec<Timer> {
        self.timers_where("WHERE due <= ?1", now_ms)
    }

    // ── memories (003) ───────────────────────────────────────────────────

    pub fn memory_add(&self, m: &Memory) -> bool {
        self.db
            .execute(
                "INSERT INTO memories(id, text, created) VALUES(?1,?2,?3)",
                params![m.id, m.text, m.created],
            )
            .is_ok()
    }

    pub fn memory_remove(&self, id: &str) -> bool {
        self.db
            .execute("DELETE FROM memories WHERE id=?1", params![id])
            .is_ok_and(|n| n > 0)
    }

    /// Every memory, newest first.
    pub fn memories(&self) -> Vec<Memory> {
        let Ok(mut st) = self
            .db
            .prepare("SELECT id, text, created FROM memories ORDER BY created DESC, rowid DESC")
        else {
            return vec![];
        };
        st.query_map([], |r| {
            Ok(Memory {
                id: r.get(0)?,
                text: r.get(1)?,
                created: r.get(2)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Forget them all; how many there were.
    pub fn memory_clear(&self) -> usize {
        self.db.execute("DELETE FROM memories", []).unwrap_or(0)
    }

    // ── the Assistant (004) ──────────────────────────────────────────────

    pub fn kv_get(&self, key: &str) -> Option<String> {
        self.db
            .query_row(
                "SELECT value FROM assistant_kv WHERE key=?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn kv_set(&self, key: &str, value: &str) -> bool {
        self.db
            .execute(
                "INSERT INTO assistant_kv(key, value) VALUES(?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, value],
            )
            .is_ok()
    }

    pub fn routine_add(&self, r: &Routine) -> bool {
        self.db
            .execute(
                "INSERT INTO assistant_routines(id, title, prompt, schedule, next_at, last_at, enabled, created)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![r.id, r.title, r.prompt, r.schedule, r.next_at, r.last_at, r.enabled, r.created],
            )
            .is_ok()
    }

    /// Every routine, the soonest first.
    pub fn routines(&self) -> Vec<Routine> {
        let Ok(mut st) = self.db.prepare(
            "SELECT id, title, prompt, schedule, next_at, last_at, enabled, created
             FROM assistant_routines ORDER BY next_at, created",
        ) else {
            return vec![];
        };
        st.query_map([], |r| {
            Ok(Routine {
                id: r.get(0)?,
                title: r.get(1)?,
                prompt: r.get(2)?,
                schedule: r.get(3)?,
                next_at: r.get(4)?,
                last_at: r.get(5)?,
                enabled: r.get(6)?,
                created: r.get(7)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    pub fn routine_ran(&self, id: &str, at: i64, next_at: i64) -> bool {
        self.db
            .execute(
                "UPDATE assistant_routines SET last_at=?1, next_at=?2 WHERE id=?3",
                params![at, next_at, id],
            )
            .is_ok_and(|n| n > 0)
    }

    pub fn routine_enable(&self, id: &str, on: bool, next_at: i64) -> bool {
        self.db
            .execute(
                "UPDATE assistant_routines SET enabled=?1, next_at=?2 WHERE id=?3",
                params![on, next_at, id],
            )
            .is_ok_and(|n| n > 0)
    }

    pub fn routine_remove(&self, id: &str) -> bool {
        self.db
            .execute("DELETE FROM assistant_routines WHERE id=?1", params![id])
            .is_ok_and(|n| n > 0)
    }

    pub fn run_add(&self, r: &RunRow) -> bool {
        self.db
            .execute(
                "INSERT INTO assistant_runs(id, kind, title, routine, started, status) VALUES(?1,?2,?3,?4,?5,'running')",
                params![r.id, r.kind, r.title, r.routine, r.started],
            )
            .is_ok()
    }

    pub fn run_end(&self, id: &str, status: &str, summary: &str, items: &str, error: Option<&str>) {
        let _ = self.db.execute(
            "UPDATE assistant_runs SET ended=?1, status=?2, summary=?3, items=?4, error=?5 WHERE id=?6",
            params![companion_core::id::now_ms() as i64, status, summary, items, error, id],
        );
    }

    fn runs_where(&self, sql: &str, a: i64, limit: i64) -> Vec<RunRow> {
        let Ok(mut st) = self.db.prepare(&format!(
            "SELECT id, kind, title, routine, started, ended, status, summary, items, error
             FROM assistant_runs {sql} ORDER BY started DESC, rowid DESC LIMIT ?2"
        )) else {
            return vec![];
        };
        st.query_map(params![a, limit], |r| {
            Ok(RunRow {
                id: r.get(0)?,
                kind: r.get(1)?,
                title: r.get(2)?,
                routine: r.get(3)?,
                started: r.get(4)?,
                ended: r.get(5)?,
                status: r.get(6)?,
                summary: r.get(7)?,
                items: r.get(8)?,
                error: r.get(9)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Runs started since `since_ms`, newest first.
    pub fn runs_since(&self, since_ms: i64) -> Vec<RunRow> {
        self.runs_where("WHERE started >= ?1", since_ms, 500)
    }

    /// The newest runs, newest first.
    pub fn runs_recent(&self, limit: i64) -> Vec<RunRow> {
        self.runs_where("WHERE ?1 = ?1", 0, limit)
    }

    pub fn item_add(&self, i: &ItemRow) -> bool {
        self.db
            .execute(
                "INSERT INTO assistant_items(id, run, title, detail, prompt, state, created, command) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![i.id, i.run, i.title, i.detail, i.prompt, i.state, i.created, i.command],
            )
            .is_ok()
    }

    /// Open suggestions, newest first.
    pub fn items_open(&self) -> Vec<ItemRow> {
        let Ok(mut st) = self.db.prepare(
            "SELECT id, run, title, detail, prompt, state, created, command FROM assistant_items
             WHERE state='open' ORDER BY created DESC, rowid DESC LIMIT 20",
        ) else {
            return vec![];
        };
        st.query_map([], |r| {
            Ok(ItemRow {
                id: r.get(0)?,
                run: r.get(1)?,
                title: r.get(2)?,
                detail: r.get(3)?,
                prompt: r.get(4)?,
                state: r.get(5)?,
                created: r.get(6)?,
                command: r.get(7)?,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Close an open suggestion (`done` or `dismissed`); it is returned
    /// once, so a second click does nothing.
    pub fn item_close(&self, id: &str, state: &str) -> Option<ItemRow> {
        let item = self.items_open().into_iter().find(|i| i.id == id)?;
        self.db
            .execute(
                "UPDATE assistant_items SET state=?1 WHERE id=?2 AND state='open'",
                params![state, id],
            )
            .ok()
            .filter(|n| *n > 0)?;
        Some(item)
    }

    pub fn rule_add(&self, tool: &str) -> bool {
        self.db
            .execute(
                "INSERT OR IGNORE INTO assistant_rules(tool, created) VALUES(?1, ?2)",
                params![tool, companion_core::id::now_ms() as i64],
            )
            .is_ok()
    }

    pub fn rules(&self) -> Vec<String> {
        let Ok(mut st) = self
            .db
            .prepare("SELECT tool FROM assistant_rules ORDER BY created")
        else {
            return vec![];
        };
        st.query_map([], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn rule_remove(&self, tool: &str) -> bool {
        self.db
            .execute("DELETE FROM assistant_rules WHERE tool=?1", params![tool])
            .is_ok_and(|n| n > 0)
    }

    /// One line of the gate's log: never the input, only what was decided.
    pub fn audit(&self, run: &str, tool: &str, class: &str, decision: &str) {
        let _ = self.db.execute(
            "INSERT INTO assistant_audit(ts, run, tool, class, decision) VALUES(?1,?2,?3,?4,?5)",
            params![
                companion_core::id::now_ms() as i64,
                run,
                tool,
                class,
                decision
            ],
        );
    }

    /// The gate's log, newest first: (ts, run, tool, class, decision).
    pub fn audit_log(&self, limit: i64) -> Vec<(i64, String, String, String, String)> {
        let Ok(mut st) = self.db.prepare(
            "SELECT ts, run, tool, class, decision FROM assistant_audit ORDER BY ts DESC, rowid DESC LIMIT ?1",
        ) else {
            return vec![];
        };
        st.query_map(params![limit], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// "Forget the assistant's history": the runs that ended, the
    /// suggestions and the gate's log. Routines and rules stay (they are
    /// settings, not history). Returns how many rows went.
    pub fn assistant_forget(&self) -> usize {
        let mut n = 0;
        for sql in [
            "DELETE FROM assistant_runs WHERE status != 'running'",
            "DELETE FROM assistant_items",
            "DELETE FROM assistant_audit",
        ] {
            n += self.db.execute(sql, []).unwrap_or(0);
        }
        n
    }

    // ── "What you can do" (005) ──────────────────────────────────────────

    pub fn advice_get(&self, key: &str) -> Option<String> {
        self.db
            .query_row(
                "SELECT value FROM advisor_kv WHERE key=?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn advice_set(&self, key: &str, value: &str) -> bool {
        self.db
            .execute(
                "INSERT INTO advisor_kv(key, value) VALUES(?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, value],
            )
            .is_ok()
    }

    /// The ideas the user said not to suggest again.
    pub fn advice_never(&self) -> Vec<String> {
        let Ok(mut st) = self
            .db
            .prepare("SELECT id FROM advice_never ORDER BY created")
        else {
            return vec![];
        };
        st.query_map([], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn advice_never_add(&self, id: &str) -> bool {
        self.db
            .execute(
                "INSERT OR IGNORE INTO advice_never(id, created) VALUES(?1, ?2)",
                params![id, companion_core::id::now_ms() as i64],
            )
            .is_ok()
    }

    /// "suggest everything again": how many hidden ideas may come back.
    pub fn advice_never_clear(&self) -> usize {
        self.db.execute("DELETE FROM advice_never", []).unwrap_or(0)
    }

    pub fn count(&self, table: &str) -> i64 {
        // table names come from our own code, never from a client
        self.db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_once() {
        let s = Store::memory();
        let v: i64 =
            s.db.pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        assert_eq!(s.count("events"), 0);
    }

    #[test]
    fn keyed_events_update_in_place() {
        let s = Store::memory();
        s.event("cli", "say", "one", "", "info", "k");
        s.event("cli", "say", "two", "", "info", "k");
        s.event("cli", "say", "three", "", "info", "");
        let h = s.history(10);
        assert_eq!(h.len(), 2);
        assert!(h.iter().any(|e| e["title"] == "two"));
    }

    #[test]
    fn timers_wait_in_the_store() {
        let s = Store::memory();
        let t = |id: &str, due: i64| Timer {
            id: id.into(),
            due,
            created: 1,
            seconds: Some(60),
            reminder: false,
            text: String::new(),
        };
        assert!(s.timer_add(&t("t2", 2_000)));
        assert!(s.timer_add(&Timer {
            text: "call mum".into(),
            seconds: None,
            ..t("t1", 1_000)
        }));
        assert_eq!(
            s.timers().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["t1", "t2"]
        );
        assert_eq!(s.timers()[0].text, "call mum");
        assert_eq!(s.timers_due(1_500).len(), 1);
        assert!(s.timer_remove("t1"));
        assert!(!s.timer_remove("t1"));
        assert_eq!(s.timers().len(), 1);
    }

    #[test]
    fn memories_are_kept_newest_first() {
        let s = Store::memory();
        let m = |id: &str, text: &str, created: i64| Memory {
            id: id.into(),
            text: text.into(),
            created,
        };
        assert!(s.memory_add(&m("m1", "my dentist is on friday", 1)));
        assert!(s.memory_add(&m("m2", "i like dark mode", 2)));
        assert!(!s.memory_add(&m("m2", "again", 3)), "ids are unique");
        assert_eq!(
            s.memories()
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            ["m2", "m1"]
        );
        assert!(s.memory_remove("m1"));
        assert!(!s.memory_remove("m1"));
        assert_eq!(s.memory_clear(), 1);
        assert!(s.memories().is_empty());
    }

    #[test]
    fn the_assistant_keeps_its_rows() {
        let s = Store::memory();
        assert_eq!(s.kv_get("on"), None);
        assert!(s.kv_set("on", "1"));
        assert!(s.kv_set("on", "0"));
        assert_eq!(s.kv_get("on").as_deref(), Some("0"));
        let r = Routine {
            id: "o1".into(),
            title: "list what I committed to".into(),
            prompt: "list what I committed to".into(),
            schedule: r#"{"every":"week","dow":5,"h":15,"m":0}"#.into(),
            next_at: 2_000,
            last_at: None,
            enabled: true,
            created: 1,
        };
        assert!(s.routine_add(&r));
        assert!(s.routine_ran("o1", 2_000, 9_000));
        assert_eq!(s.routines()[0].next_at, 9_000);
        assert!(s.routine_enable("o1", false, 9_000));
        assert!(!s.routines()[0].enabled);
        let run = RunRow {
            id: "r1".into(),
            kind: "task".into(),
            title: "find flights".into(),
            started: 5_000,
            ..Default::default()
        };
        assert!(s.run_add(&run));
        assert_eq!(s.runs_since(4_000)[0].status, "running");
        s.run_end("r1", "done", "Two flights.", "[]", None);
        assert_eq!(s.runs_recent(5)[0].summary, "Two flights.");
        let it = ItemRow {
            id: "i1".into(),
            run: Some("r1".into()),
            title: "Reply to Ana".into(),
            detail: String::new(),
            prompt: "draft a reply to Ana".into(),
            state: "open".into(),
            created: 6_000,
            command: None,
        };
        assert!(s.item_add(&it));
        assert_eq!(s.items_open().len(), 1);
        assert_eq!(
            s.item_close("i1", "done").unwrap().prompt,
            "draft a reply to Ana"
        );
        assert!(
            s.item_close("i1", "done").is_none(),
            "a second click does nothing"
        );
        assert!(s.rule_add("mcp__claude_ai_Gmail__create_draft"));
        assert!(s.rule_add("mcp__claude_ai_Gmail__create_draft"));
        assert_eq!(s.rules().len(), 1);
        assert!(s.rule_remove("mcp__claude_ai_Gmail__create_draft"));
        s.audit(
            "r1",
            "mcp__claude_ai_Gmail__send_message",
            "outward",
            "asked-denied",
        );
        assert_eq!(s.audit_log(5)[0].4, "asked-denied");
        assert!(s.assistant_forget() >= 3);
        assert!(s.audit_log(5).is_empty() && s.runs_recent(5).is_empty());
        assert!(s.routine_remove("o1"));
    }

    #[test]
    fn sessions_survive_a_restart() {
        let s = Store::memory();
        let sess = Session {
            id: "s1".into(),
            agent: "claude".into(),
            cwd: "/w/ewe".into(),
            project: "ewe".into(),
            state: "working".into(),
            updated: now_s(),
            started: now_s(),
            ..Default::default()
        };
        s.session_put(&sess, false);
        s.session_edit("s1", "/w/ewe/a.qml", "Edit");
        let back = s.recent_sessions(12);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].0.project, "ewe");
        assert_eq!(back[0].1, vec!["/w/ewe/a.qml".to_string()]);
        s.session_put(&sess, true);
        assert!(s.recent_sessions(12).is_empty());
    }
}
