-- 004 (Shaun's Assistant, docs/ASSISTANT.md): per machine, never synced.
-- What runs find (summaries, items) is the user's own mail and messages in
-- short: kept 30 days (store.rs prune), shown on the island only, never
-- logged. The gate's log keeps the tool and the decision, never the input.

-- settings: on, paused, brief_at ("08:00"), checkin_hours, day_end,
-- model, connectors (JSON [{name, on}]), brief_day ("2026-12-12"),
-- last_checkin (epoch ms)
CREATE TABLE assistant_kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);

-- routines the user made in the chat ("every friday at 3 pm, …");
-- schedule is companion_core::assistant::Schedule as JSON; times epoch ms
CREATE TABLE assistant_routines(
    id TEXT PRIMARY KEY, title TEXT NOT NULL, prompt TEXT NOT NULL,
    schedule TEXT NOT NULL, next_at INTEGER NOT NULL, last_at INTEGER,
    enabled INTEGER NOT NULL DEFAULT 1, created INTEGER NOT NULL);

-- one row per run: kind brief|checkin|routine|task; status running|done|
-- failed|stopped; items is JSON [{title, detail, urgent}]
CREATE TABLE assistant_runs(
    id TEXT PRIMARY KEY, kind TEXT NOT NULL, title TEXT NOT NULL,
    routine TEXT, started INTEGER NOT NULL, ended INTEGER,
    status TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '',
    items TEXT NOT NULL DEFAULT '[]', error TEXT);
CREATE INDEX assistant_runs_started ON assistant_runs(started);

-- what a run suggested (mcp__shaun__suggest): state open|done|dismissed
CREATE TABLE assistant_items(
    id TEXT PRIMARY KEY, run TEXT, title TEXT NOT NULL,
    detail TEXT NOT NULL DEFAULT '', prompt TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'open', created INTEGER NOT NULL);

-- Always allow, for private writes only (a draft, a label)
CREATE TABLE assistant_rules(tool TEXT PRIMARY KEY, created INTEGER NOT NULL);

-- the gate's log: which tool, what kind of call, what was decided
-- (allowed · refused · asked-allowed · asked-always · asked-denied ·
-- asked-timeout); never the input
CREATE TABLE assistant_audit(
    ts INTEGER NOT NULL, run TEXT NOT NULL, tool TEXT NOT NULL,
    class TEXT NOT NULL, decision TEXT NOT NULL);
CREATE INDEX assistant_audit_ts ON assistant_audit(ts);
