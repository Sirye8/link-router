//! Routing history in `%LOCALAPPDATA%\LinkRouter\history.sqlite`.
//!
//! Only redacted links are stored (no query values or tokens), or only the
//! site name, as the `history` setting says. Links from private windows and
//! private rules are never written. History never leaves this PC.

use std::path::{Path, PathBuf};

use linkrouter_core::ipc::HistoryEntry;
use rusqlite::{Connection, params};

pub struct History {
    db: Connection,
}

/// What one routed link left behind.
pub struct Record<'a> {
    pub at: u64,
    pub link: &'a str,
    pub source: &'a str,
    pub rule: Option<&'a str>,
    pub app: Option<&'a str>,
    pub category: Option<&'a str>,
    pub destination: &'a str,
    pub ok: bool,
    pub detail: &'a str,
}

pub fn path() -> PathBuf {
    linkrouter_windows::paths::log_dir().parent().map(Path::to_path_buf).unwrap_or_default().join("history.sqlite")
}

impl History {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let db = Connection::open(path).map_err(|e| e.to_string())?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS history (
                 id INTEGER PRIMARY KEY,
                 at INTEGER NOT NULL,
                 link TEXT NOT NULL,
                 source TEXT NOT NULL,
                 rule TEXT,
                 app TEXT,
                 category TEXT,
                 destination TEXT NOT NULL,
                 ok INTEGER NOT NULL,
                 detail TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS history_at ON history(at);",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self { db })
    }

    pub fn add(&self, r: &Record) -> Result<i64, String> {
        self.db
            .execute(
                "INSERT INTO history (at, link, source, rule, app, category, destination, ok, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![r.at as i64, r.link, r.source, r.rule, r.app, r.category, r.destination, r.ok, r.detail],
            )
            .map_err(|e| e.to_string())?;
        Ok(self.db.last_insert_rowid())
    }

    /// Newest first. `search` matches the link, rule, app or destination.
    pub fn list(&self, search: &str, limit: u32) -> Result<Vec<HistoryEntry>, String> {
        let pattern = format!("%{}%", search.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut q = self
            .db
            .prepare(
                "SELECT id, at, link, source, rule, app, category, destination, ok, detail FROM history
                 WHERE ?1 = '%%' OR link LIKE ?1 ESCAPE '\\' OR rule LIKE ?1 ESCAPE '\\' OR app LIKE ?1 ESCAPE '\\' OR destination LIKE ?1 ESCAPE '\\'
                 ORDER BY id DESC LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = q
            .query_map(params![pattern, limit], |row| {
                Ok(HistoryEntry {
                    id: row.get(0)?,
                    at: row.get::<_, i64>(1)? as u64,
                    link: row.get(2)?,
                    source: row.get(3)?,
                    rule: row.get(4)?,
                    app: row.get(5)?,
                    category: row.get(6)?,
                    destination: row.get(7)?,
                    ok: row.get(8)?,
                    detail: row.get(9)?,
                    can_open: false,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }

    /// Removes entries older than `days`.
    pub fn purge(&self, now: u64, days: u32) -> Result<usize, String> {
        let cutoff = now.saturating_sub(u64::from(days) * 86_400) as i64;
        self.db.execute("DELETE FROM history WHERE at < ?1", params![cutoff]).map_err(|e| e.to_string())
    }

    pub fn clear(&self) -> Result<(), String> {
        self.db.execute_batch("DELETE FROM history; VACUUM;").map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(at: u64, link: &str) -> Record<'_> {
        Record {
            at,
            link,
            source: "windows",
            rule: Some("Spotify \u{203a} Tracks"),
            app: Some("Spotify"),
            category: Some("track"),
            destination: "Spotify",
            ok: true,
            detail: "Sent to Spotify.",
        }
    }

    #[test]
    fn stores_searches_purges_and_clears() {
        let h = History::open(Path::new(":memory:")).unwrap();
        h.add(&record(100, "https://open.spotify.com/track/abc")).unwrap();
        h.add(&record(1_000_000, "https://store.steampowered.com/app/1")).unwrap();
        assert_eq!(h.list("", 10).unwrap().len(), 2);
        assert_eq!(h.list("steam", 10).unwrap().len(), 1);
        assert_eq!(h.list("100%", 10).unwrap().len(), 0);
        assert_eq!(h.list("", 10).unwrap()[0].link, "https://store.steampowered.com/app/1");
        assert_eq!(h.purge(1_000_000, 1).unwrap(), 1);
        h.clear().unwrap();
        assert!(h.list("", 10).unwrap().is_empty());
    }
}
