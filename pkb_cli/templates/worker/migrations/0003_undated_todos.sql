-- The phone lists every open TODO, so due_at may now be NULL (never pushed). SQLite
-- can't drop NOT NULL in place, so the table is rebuilt.
CREATE TABLE reminders_new (
  id        TEXT PRIMARY KEY,
  due_at    INTEGER,
  priority  INTEGER NOT NULL DEFAULT 2,
  last_sent INTEGER,
  gen       INTEGER NOT NULL,
  title     TEXT
);
INSERT INTO reminders_new (id, due_at, priority, last_sent, gen, title)
  SELECT id, due_at, priority, last_sent, gen, title FROM reminders;
DROP TABLE reminders;
ALTER TABLE reminders_new RENAME TO reminders;
CREATE INDEX reminders_due ON reminders (due_at);
