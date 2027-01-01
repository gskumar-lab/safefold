use crate::error::DaemonError;
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use sync_core::ConflictCopyInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderHealth {
    Synced,
    Syncing,
    Paused,
    NeedsAttention,
}

impl FolderHealth {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Synced => "synced",
            Self::Syncing => "syncing",
            Self::Paused => "paused",
            Self::NeedsAttention => "needs_attention",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "syncing" => Self::Syncing,
            "paused" => Self::Paused,
            "needs_attention" => Self::NeedsAttention,
            _ => Self::Synced,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoRuntimeState {
    pub folder_id: String,
    pub health: FolderHealth,
    pub last_synced_utc: Option<String>,
    pub last_etag: Option<String>,
    pub last_remote_sha: Option<String>,
    pub last_error: Option<String>,
    pub consecutive_failures: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredConflict {
    pub id: i64,
    pub folder_id: String,
    pub original_path: String,
    pub conflict_copy_path: String,
    pub source_device: String,
    pub created_at_utc: String,
    pub is_binary: bool,
    pub resolved: bool,
}

pub struct StateStore {
    conn: Connection,
}

impl StateStore {
    pub fn open(path: &Path) -> Result<Self, DaemonError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS repo_state (
                folder_id TEXT PRIMARY KEY,
                health TEXT NOT NULL,
                last_synced_utc TEXT,
                last_etag TEXT,
                last_remote_sha TEXT,
                last_error TEXT,
                consecutive_failures INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS conflicts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                folder_id TEXT NOT NULL,
                original_path TEXT NOT NULL,
                conflict_copy_path TEXT NOT NULL,
                source_device TEXT NOT NULL,
                created_at_utc TEXT NOT NULL,
                is_binary INTEGER NOT NULL DEFAULT 0,
                resolved INTEGER NOT NULL DEFAULT 0
            );
            ",
        )?;
        Ok(Self { conn })
    }

    pub fn upsert_repo_state(&self, state: &RepoRuntimeState) -> Result<(), DaemonError> {
        self.conn.execute(
            "
            INSERT INTO repo_state (
                folder_id, health, last_synced_utc, last_etag, last_remote_sha, last_error, consecutive_failures
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            ON CONFLICT(folder_id) DO UPDATE SET
                health = excluded.health,
                last_synced_utc = excluded.last_synced_utc,
                last_etag = excluded.last_etag,
                last_remote_sha = excluded.last_remote_sha,
                last_error = excluded.last_error,
                consecutive_failures = excluded.consecutive_failures
            ",
            params![
                state.folder_id,
                state.health.as_str(),
                state.last_synced_utc,
                state.last_etag,
                state.last_remote_sha,
                state.last_error,
                state.consecutive_failures,
            ],
        )?;
        Ok(())
    }

    pub fn get_repo_state(&self, folder_id: &str) -> Result<Option<RepoRuntimeState>, DaemonError> {
        let row = self
            .conn
            .query_row(
                "SELECT folder_id, health, last_synced_utc, last_etag, last_remote_sha, last_error, consecutive_failures
                 FROM repo_state WHERE folder_id = ?1",
                params![folder_id],
                |r| {
                    let health_str: String = r.get(1)?;
                    Ok(RepoRuntimeState {
                        folder_id: r.get(0)?,
                        health: FolderHealth::from_str(&health_str),
                        last_synced_utc: r.get(2)?,
                        last_etag: r.get(3)?,
                        last_remote_sha: r.get(4)?,
                        last_error: r.get(5)?,
                        consecutive_failures: r.get(6)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_repo_states(&self) -> Result<Vec<RepoRuntimeState>, DaemonError> {
        let mut stmt = self.conn.prepare(
            "SELECT folder_id, health, last_synced_utc, last_etag, last_remote_sha, last_error, consecutive_failures
             FROM repo_state",
        )?;
        let rows = stmt.query_map([], |r| {
            let health_str: String = r.get(1)?;
            Ok(RepoRuntimeState {
                folder_id: r.get(0)?,
                health: FolderHealth::from_str(&health_str),
                last_synced_utc: r.get(2)?,
                last_etag: r.get(3)?,
                last_remote_sha: r.get(4)?,
                last_error: r.get(5)?,
                consecutive_failures: r.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn record_conflict(&self, folder_id: &str, info: &ConflictCopyInfo) -> Result<(), DaemonError> {
        self.conn.execute(
            "INSERT INTO conflicts (folder_id, original_path, conflict_copy_path, source_device, created_at_utc, is_binary, resolved)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
            params![
                folder_id,
                info.original_path,
                info.conflict_copy_path,
                info.source_device,
                info.created_at_utc.to_rfc3339(),
                if info.is_binary { 1 } else { 0 },
            ],
        )?;
        Ok(())
    }

    pub fn list_unresolved_conflicts(&self, folder_id: Option<&str>) -> Result<Vec<StoredConflict>, DaemonError> {
        let sql = match folder_id {
            Some(_) => "SELECT id, folder_id, original_path, conflict_copy_path, source_device, created_at_utc, is_binary, resolved FROM conflicts WHERE resolved = 0 AND folder_id = ?1",
            None => "SELECT id, folder_id, original_path, conflict_copy_path, source_device, created_at_utc, is_binary, resolved FROM conflicts WHERE resolved = 0",
        };
        let mut stmt = self.conn.prepare(sql)?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<StoredConflict> {
            let bin: i64 = r.get(6)?;
            let res: i64 = r.get(7)?;
            Ok(StoredConflict {
                id: r.get(0)?,
                folder_id: r.get(1)?,
                original_path: r.get(2)?,
                conflict_copy_path: r.get(3)?,
                source_device: r.get(4)?,
                created_at_utc: r.get(5)?,
                is_binary: bin != 0,
                resolved: res != 0,
            })
        };
        let mut out = Vec::new();
        if let Some(fid) = folder_id {
            for row in stmt.query_map(params![fid], map_row)? {
                out.push(row?);
            }
        } else {
            for row in stmt.query_map([], map_row)? {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn mark_conflict_resolved(&self, id: i64) -> Result<(), DaemonError> {
        self.conn
            .execute("UPDATE conflicts SET resolved = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn now_utc_string() -> String {
        let now: DateTime<Utc> = Utc::now();
        now.to_rfc3339()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn persists_repo_state_and_conflicts() {
        let dir = tempdir().unwrap();
        let store = StateStore::open(&dir.path().join("state.db")).unwrap();

        let st = RepoRuntimeState {
            folder_id: "notes-1".into(),
            health: FolderHealth::Synced,
            last_synced_utc: Some(StateStore::now_utc_string()),
            last_etag: Some("\"etag-123\"".into()),
            last_remote_sha: Some("abc123".into()),
            last_error: None,
            consecutive_failures: 0,
        };
        store.upsert_repo_state(&st).unwrap();

        let loaded = store.get_repo_state("notes-1").unwrap().unwrap();
        assert_eq!(loaded.health, FolderHealth::Synced);
        assert_eq!(loaded.last_etag.as_deref(), Some("\"etag-123\""));

        let info = ConflictCopyInfo {
            original_path: "todo.md".into(),
            conflict_copy_path: "todo (Copy from Phone - 2027-01-01 10-00-00).md".into(),
            source_device: "Phone".into(),
            created_at_utc: Utc::now(),
            is_binary: false,
        };
        store.record_conflict("notes-1", &info).unwrap();
        let unresolved = store.list_unresolved_conflicts(Some("notes-1")).unwrap();
        assert_eq!(unresolved.len(), 1);
        store.mark_conflict_resolved(unresolved[0].id).unwrap();
        assert!(store
            .list_unresolved_conflicts(Some("notes-1"))
            .unwrap()
            .is_empty());
    }
}
