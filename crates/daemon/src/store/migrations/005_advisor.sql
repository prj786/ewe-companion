-- 005 ("What you can do", and the Assistant's commands; docs/PROTOCOL.md):
-- per machine, never synced.

-- the setup ideas: items (JSON, the list the island shows), checked_ms,
-- advised_version (the ewe Shaun last looked at)
CREATE TABLE advisor_kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);

-- "Don't suggest again", by the idea's id
CREATE TABLE advice_never(id TEXT PRIMARY KEY, created INTEGER NOT NULL);

-- a suggestion may be a command the user runs with one click (a run that
-- only reads turns a command into one); never its output
ALTER TABLE assistant_items ADD COLUMN command TEXT;
