//! Versioned storage layout for the future SQLite backend (Этап 2).
//!
//! This is a **sketch**, not an executed migration: the offline prototype has
//! no SQLite dependency. Rules enforced when the real backend lands:
//! - `SCHEMA_VERSION` increases with every additive migration;
//! - migrations run in a transaction; downgrade is not supported (backup first);
//! - ephemeral profiles write to a separate, unjournaled store that is deleted
//!   on close (ТЗ §2.4).

/// Bump on every additive change to `SCHEMA_SQL`.
pub const SCHEMA_VERSION: u32 = 1;

/// Initial DDL sketch (SQLite dialect) — mirrors the in-memory stores.
pub const SCHEMA_SQL: &str = r#"
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE history (
    url        TEXT NOT NULL,
    title      TEXT NOT NULL DEFAULT '',
    visited_at INTEGER NOT NULL
);
CREATE INDEX idx_history_url ON history(url);
CREATE INDEX idx_history_time ON history(visited_at DESC);

CREATE TABLE bookmarks (
    id       INTEGER PRIMARY KEY,
    url      TEXT NOT NULL UNIQUE,
    title    TEXT NOT NULL DEFAULT '',
    added_at INTEGER NOT NULL
);

CREATE TABLE collections (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE collection_urls (
    collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    url           TEXT NOT NULL,
    position      INTEGER NOT NULL,
    PRIMARY KEY (collection_id, url)
);

CREATE TABLE reminders (
    id       INTEGER PRIMARY KEY,
    url      TEXT NOT NULL,
    note     TEXT NOT NULL DEFAULT '',
    due_at   INTEGER NOT NULL,
    state    TEXT NOT NULL CHECK (state IN ('scheduled','fired','done','cancelled')),
    updated_at INTEGER NOT NULL
);

CREATE TABLE downloads (
    id         INTEGER PRIMARY KEY,
    url        TEXT NOT NULL,
    filename   TEXT NOT NULL,
    save_path  TEXT NOT NULL,
    state      TEXT NOT NULL,
    received   INTEGER NOT NULL DEFAULT 0,
    total      INTEGER,
    updated_at INTEGER NOT NULL
);

-- NOTE: profiles/tabs live in the engine (CEF) context; only their metadata
-- is mirrored here when the runtime needs it. Ephemeral profiles MUST NOT
-- appear in this database (ТЗ §2.4) — enforced at the API boundary.
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_positive() {
        assert!(SCHEMA_VERSION >= 1);
    }

    #[test]
    fn ddl_declares_all_domain_tables() {
        for t in [
            "settings",
            "history",
            "bookmarks",
            "collections",
            "reminders",
            "downloads",
        ] {
            assert!(SCHEMA_SQL.contains(&format!("CREATE TABLE {t}")), "missing {t}");
        }
        // private-profile ban is documented in the schema itself
        assert!(SCHEMA_SQL.contains("MUST NOT"));
    }

    #[test]
    fn reminder_state_check_matches_machine() {
        assert!(SCHEMA_SQL
            .contains("('scheduled','fired','done','cancelled')"));
    }
}
