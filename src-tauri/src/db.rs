use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use chrono::Utc;
use rusqlite::params;
use rusqlite::Connection;
use uuid::Uuid;

use crate::models::ActivityEntry;
use crate::models::DetectedExecutable;
use crate::models::Profile;
use crate::models::RateLimitSnapshotRecord;
use crate::models::SnapshotSource;
use crate::models::StorageMode;

#[derive(Debug, Clone)]
pub struct Database {
    path: PathBuf,
}

impl Database {
    pub fn new(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let database = Self { path };
        database.init_schema()?;
        Ok(database)
    }

    fn open(&self) -> Result<Connection> {
        Connection::open(&self.path).context("open manager database")
    }

    fn init_schema(&self) -> Result<()> {
        let connection = self.open()?;
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                chatgpt_account_id TEXT,
                plan_type TEXT,
                windows_codex_home TEXT NOT NULL,
                wsl_codex_home TEXT NOT NULL,
                windows_storage_mode TEXT NOT NULL,
                wsl_storage_mode TEXT NOT NULL,
                workspace_id TEXT,
                is_limited INTEGER NOT NULL DEFAULT 0,
                last_snapshot_at INTEGER,
                is_active INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS current_rate_limits (
                profile_id TEXT NOT NULL,
                limit_id TEXT NOT NULL,
                plan_type TEXT,
                primary_used_percent REAL,
                primary_window_mins INTEGER,
                primary_resets_at INTEGER,
                secondary_used_percent REAL,
                secondary_window_mins INTEGER,
                secondary_resets_at INTEGER,
                source TEXT NOT NULL,
                captured_at INTEGER NOT NULL,
                PRIMARY KEY (profile_id, limit_id)
            );

            CREATE TABLE IF NOT EXISTS activities (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                message TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS detected_executables (
                kind TEXT PRIMARY KEY,
                path TEXT,
                status TEXT NOT NULL,
                note TEXT NOT NULL,
                detected_at INTEGER NOT NULL
            );
            "#,
        )?;
        Ok(())
    }

    pub fn list_profiles(&self) -> Result<Vec<Profile>> {
        let connection = self.open()?;
        let mut statement = connection.prepare(
            r#"
            SELECT
                id,
                display_name,
                chatgpt_account_id,
                plan_type,
                windows_codex_home,
                wsl_codex_home,
                windows_storage_mode,
                wsl_storage_mode,
                workspace_id,
                is_limited,
                last_snapshot_at,
                is_active
            FROM profiles
            ORDER BY is_active DESC, display_name COLLATE NOCASE ASC
            "#,
        )?;

        let rows = statement.query_map([], |row| {
            Ok(Profile {
                id: row.get(0)?,
                display_name: row.get(1)?,
                chatgpt_account_id: row.get(2)?,
                plan_type: row.get(3)?,
                windows_codex_home: row.get(4)?,
                wsl_codex_home: row.get(5)?,
                windows_storage_mode: StorageMode::from_config_value(&row.get::<_, String>(6)?),
                wsl_storage_mode: StorageMode::from_config_value(&row.get::<_, String>(7)?),
                workspace_id: row.get(8)?,
                is_limited: row.get::<_, i64>(9)? != 0,
                last_snapshot_at: row.get(10)?,
                is_active: row.get::<_, i64>(11)? != 0,
            })
        })?;

        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("list profiles")
    }

    pub fn get_profile(&self, profile_id: &str) -> Result<Profile> {
        self.list_profiles()?
            .into_iter()
            .find(|profile| profile.id == profile_id)
            .with_context(|| format!("profile {profile_id} not found"))
    }

    pub fn upsert_profile(&self, profile: &Profile) -> Result<()> {
        let connection = self.open()?;
        connection.execute(
            r#"
            INSERT INTO profiles (
                id,
                display_name,
                chatgpt_account_id,
                plan_type,
                windows_codex_home,
                wsl_codex_home,
                windows_storage_mode,
                wsl_storage_mode,
                workspace_id,
                is_limited,
                last_snapshot_at,
                is_active
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            ON CONFLICT(id) DO UPDATE SET
                display_name = excluded.display_name,
                chatgpt_account_id = excluded.chatgpt_account_id,
                plan_type = excluded.plan_type,
                windows_codex_home = excluded.windows_codex_home,
                wsl_codex_home = excluded.wsl_codex_home,
                windows_storage_mode = excluded.windows_storage_mode,
                wsl_storage_mode = excluded.wsl_storage_mode,
                workspace_id = excluded.workspace_id,
                is_limited = excluded.is_limited,
                last_snapshot_at = excluded.last_snapshot_at,
                is_active = excluded.is_active
            "#,
            params![
                profile.id,
                profile.display_name,
                profile.chatgpt_account_id,
                profile.plan_type,
                profile.windows_codex_home,
                profile.wsl_codex_home,
                profile.windows_storage_mode.as_config_value(),
                profile.wsl_storage_mode.as_config_value(),
                profile.workspace_id,
                profile.is_limited as i64,
                profile.last_snapshot_at,
                profile.is_active as i64,
            ],
        )?;
        Ok(())
    }

    pub fn set_active_profile(&self, profile_id: &str) -> Result<()> {
        let connection = self.open()?;
        connection.execute("UPDATE profiles SET is_active = 0", [])?;
        connection.execute(
            "UPDATE profiles SET is_active = 1 WHERE id = ?1",
            params![profile_id],
        )?;
        Ok(())
    }

    pub fn upsert_snapshot(&self, snapshot: &RateLimitSnapshotRecord) -> Result<()> {
        let connection = self.open()?;
        connection.execute(
            r#"
            INSERT INTO current_rate_limits (
                profile_id,
                limit_id,
                plan_type,
                primary_used_percent,
                primary_window_mins,
                primary_resets_at,
                secondary_used_percent,
                secondary_window_mins,
                secondary_resets_at,
                source,
                captured_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(profile_id, limit_id) DO UPDATE SET
                plan_type = excluded.plan_type,
                primary_used_percent = excluded.primary_used_percent,
                primary_window_mins = excluded.primary_window_mins,
                primary_resets_at = excluded.primary_resets_at,
                secondary_used_percent = excluded.secondary_used_percent,
                secondary_window_mins = excluded.secondary_window_mins,
                secondary_resets_at = excluded.secondary_resets_at,
                source = excluded.source,
                captured_at = excluded.captured_at
            "#,
            params![
                snapshot.profile_id,
                snapshot.limit_id,
                snapshot.plan_type,
                snapshot.primary_used_percent,
                snapshot.primary_window_mins,
                snapshot.primary_resets_at,
                snapshot.secondary_used_percent,
                snapshot.secondary_window_mins,
                snapshot.secondary_resets_at,
                match snapshot.source {
                    SnapshotSource::AppServer => "appServer",
                    SnapshotSource::SessionJsonl => "sessionJsonl",
                    SnapshotSource::LogsSqlite => "logsSqlite",
                    SnapshotSource::Manual => "manual",
                },
                snapshot.captured_at,
            ],
        )?;

        let is_limited = snapshot
            .primary_used_percent
            .map(|value| value >= 100.0)
            .unwrap_or(false)
            || snapshot
                .secondary_used_percent
                .map(|value| value >= 100.0)
                .unwrap_or(false);

        connection.execute(
            "UPDATE profiles SET is_limited = ?1, last_snapshot_at = ?2, plan_type = COALESCE(?3, plan_type) WHERE id = ?4",
            params![
                is_limited as i64,
                snapshot.captured_at,
                snapshot.plan_type,
                snapshot.profile_id,
            ],
        )?;
        Ok(())
    }

    pub fn list_snapshots(&self, profile_id: Option<&str>) -> Result<Vec<RateLimitSnapshotRecord>> {
        let connection = self.open()?;
        let sql = if profile_id.is_some() {
            "SELECT profile_id, limit_id, plan_type, primary_used_percent, primary_window_mins, primary_resets_at, secondary_used_percent, secondary_window_mins, secondary_resets_at, source, captured_at FROM current_rate_limits WHERE profile_id = ?1 ORDER BY captured_at DESC"
        } else {
            "SELECT profile_id, limit_id, plan_type, primary_used_percent, primary_window_mins, primary_resets_at, secondary_used_percent, secondary_window_mins, secondary_resets_at, source, captured_at FROM current_rate_limits ORDER BY captured_at DESC"
        };
        let mut statement = connection.prepare(sql)?;
        let mapped = if let Some(profile_id) = profile_id {
            statement.query_map(params![profile_id], map_snapshot_row)?
        } else {
            statement.query_map([], map_snapshot_row)?
        };

        mapped
            .collect::<std::result::Result<Vec<_>, _>>()
            .context("list snapshots")
    }

    pub fn record_activity(&self, kind: &str, message: &str) -> Result<ActivityEntry> {
        let entry = ActivityEntry {
            id: Uuid::new_v4().to_string(),
            kind: kind.to_string(),
            message: message.to_string(),
            created_at: Utc::now().timestamp(),
        };
        let connection = self.open()?;
        connection.execute(
            "INSERT INTO activities (id, kind, message, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![entry.id, entry.kind, entry.message, entry.created_at],
        )?;
        Ok(entry)
    }

    pub fn list_activities(&self, limit: usize) -> Result<Vec<ActivityEntry>> {
        let connection = self.open()?;
        let mut statement = connection.prepare(
            "SELECT id, kind, message, created_at FROM activities ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit as i64], |row| {
            Ok(ActivityEntry {
                id: row.get(0)?,
                kind: row.get(1)?,
                message: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;

        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("list activities")
    }

    pub fn upsert_executable(&self, executable: &DetectedExecutable) -> Result<()> {
        let connection = self.open()?;
        connection.execute(
            r#"
            INSERT INTO detected_executables (kind, path, status, note, detected_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(kind) DO UPDATE SET
                path = excluded.path,
                status = excluded.status,
                note = excluded.note,
                detected_at = excluded.detected_at
            "#,
            params![
                executable.kind,
                executable.path,
                executable.status,
                executable.note,
                executable.detected_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_executables(&self) -> Result<Vec<DetectedExecutable>> {
        let connection = self.open()?;
        let mut statement = connection.prepare(
            "SELECT kind, path, status, note, detected_at FROM detected_executables ORDER BY kind ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(DetectedExecutable {
                kind: row.get(0)?,
                path: row.get(1)?,
                status: row.get(2)?,
                note: row.get(3)?,
                detected_at: row.get(4)?,
            })
        })?;

        rows.collect::<std::result::Result<Vec<_>, _>>()
            .context("list executables")
    }
}

fn map_snapshot_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RateLimitSnapshotRecord> {
    Ok(RateLimitSnapshotRecord {
        profile_id: row.get(0)?,
        limit_id: row.get(1)?,
        plan_type: row.get(2)?,
        primary_used_percent: row.get(3)?,
        primary_window_mins: row.get(4)?,
        primary_resets_at: row.get(5)?,
        secondary_used_percent: row.get(6)?,
        secondary_window_mins: row.get(7)?,
        secondary_resets_at: row.get(8)?,
        source: match row.get::<_, String>(9)?.as_str() {
            "appServer" => SnapshotSource::AppServer,
            "logsSqlite" => SnapshotSource::LogsSqlite,
            "manual" => SnapshotSource::Manual,
            _ => SnapshotSource::SessionJsonl,
        },
        captured_at: row.get(10)?,
    })
}
