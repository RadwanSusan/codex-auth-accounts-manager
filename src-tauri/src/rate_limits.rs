use std::fs;
use std::path::Path;

use anyhow::Result;
use rusqlite::Connection;
use serde_json::Value;

use crate::db::Database;
use crate::models::Profile;
use crate::models::RateLimitSnapshotRecord;
use crate::models::SnapshotSource;

pub fn refresh_profile_limits(
    database: &Database,
    profile: &Profile,
    windows_home: &Path,
    wsl_home_windows_path: &Path,
) -> Result<Vec<RateLimitSnapshotRecord>> {
    refresh_profile_limits_from_homes(
        database,
        profile,
        &[
            windows_home.to_path_buf(),
            wsl_home_windows_path.to_path_buf(),
        ],
    )
}

pub fn refresh_profile_limits_from_homes(
    database: &Database,
    profile: &Profile,
    homes: &[std::path::PathBuf],
) -> Result<Vec<RateLimitSnapshotRecord>> {
    let mut candidates = Vec::new();
    for home in homes {
        if let Some(snapshot) = read_from_sessions(&profile.id, home, SnapshotSource::SessionJsonl)?
        {
            candidates.push(snapshot);
        }
        if let Some(snapshot) = read_from_logs(&profile.id, home)? {
            candidates.push(snapshot);
        }
    }

    candidates.sort_by_key(|snapshot| snapshot.captured_at);
    candidates.reverse();

    if let Some(snapshot) = candidates.first() {
        database.upsert_snapshot(snapshot)?;
    }

    Ok(database.list_snapshots(Some(&profile.id))?)
}

fn read_from_sessions(
    profile_id: &str,
    codex_home: &Path,
    source: SnapshotSource,
) -> Result<Option<RateLimitSnapshotRecord>> {
    let sessions_root = codex_home.join("sessions");
    if !sessions_root.exists() {
        return Ok(None);
    }

    let newest_file = walkdir::WalkDir::new(&sessions_root)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_file())
        .filter(|entry| {
            entry
                .path()
                .extension()
                .and_then(|value| value.to_str())
                .map(|value| value.eq_ignore_ascii_case("jsonl"))
                .unwrap_or(false)
        })
        .max_by_key(|entry| {
            entry
                .metadata()
                .ok()
                .and_then(|metadata| metadata.modified().ok())
        });

    let Some(path) = newest_file.map(|entry| entry.path().to_path_buf()) else {
        return Ok(None);
    };

    let contents = fs::read_to_string(path)?;
    let mut found = None;
    for line in contents.lines().rev() {
        if let Ok(value) = serde_json::from_str::<Value>(line) {
            if let Some(record) = snapshot_from_event(profile_id, &value, source.clone()) {
                found = Some(record);
                break;
            }
        }
    }

    Ok(found)
}

fn read_from_logs(profile_id: &str, codex_home: &Path) -> Result<Option<RateLimitSnapshotRecord>> {
    let candidates = [
        codex_home.join("logs_1.sqlite"),
        codex_home.join("sqlite").join("logs_1.sqlite"),
        codex_home.join("state_5.sqlite"),
    ];

    for candidate in candidates {
        if !candidate.exists() {
            continue;
        }

        if let Ok(connection) = Connection::open(&candidate) {
            let sql = "SELECT message FROM logs WHERE message LIKE '%codex.rate_limits%' ORDER BY ts DESC LIMIT 25";
            if let Ok(mut statement) = connection.prepare(sql) {
                let rows = statement.query_map([], |row| row.get::<_, String>(0));
                if let Ok(rows) = rows {
                    for row in rows.flatten() {
                        if let Some(json_start) = row.find('{') {
                            if let Ok(value) = serde_json::from_str::<Value>(&row[json_start..]) {
                                if let Some(record) = snapshot_from_rate_limit_payload(
                                    profile_id,
                                    &value,
                                    SnapshotSource::LogsSqlite,
                                ) {
                                    return Ok(Some(record));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(None)
}

fn snapshot_from_event(
    profile_id: &str,
    root: &Value,
    source: SnapshotSource,
) -> Option<RateLimitSnapshotRecord> {
    let payload = root.get("payload")?;
    if payload.get("type").and_then(Value::as_str) == Some("token_count") {
        return payload
            .get("info")
            .and_then(|info| info.get("rate_limits"))
            .and_then(|value| snapshot_from_rate_limit_payload(profile_id, value, source));
    }

    if payload.get("type").and_then(Value::as_str) == Some("web_search_call") {
        return None;
    }

    None
}

fn snapshot_from_rate_limit_payload(
    profile_id: &str,
    value: &Value,
    source: SnapshotSource,
) -> Option<RateLimitSnapshotRecord> {
    let object = value.as_object()?;
    let scope = object
        .get("rate_limits")
        .and_then(Value::as_object)
        .unwrap_or(object);
    let limit_id = string_field(
        object,
        &["limitId", "limit_id", "metered_limit_name", "limit_name"],
    )
    .unwrap_or_else(|| "codex".to_string());
    let primary = scope
        .get("primary")
        .or_else(|| object.get("primary_window"))
        .or_else(|| scope.get("primary_window"))
        .cloned()
        .unwrap_or(Value::Null);
    let secondary = scope
        .get("secondary")
        .or_else(|| object.get("secondary_window"))
        .or_else(|| scope.get("secondary_window"))
        .cloned()
        .unwrap_or(Value::Null);
    let captured_at = integer_field(object, &["capturedAt", "captured_at"])
        .or_else(|| integer_field(object, &["reset_at"]))
        .unwrap_or_else(|| chrono::Utc::now().timestamp());

    Some(RateLimitSnapshotRecord {
        profile_id: profile_id.to_string(),
        limit_id,
        plan_type: string_field(object, &["planType", "plan_type"]),
        primary_used_percent: number_field(&primary, &["usedPercent", "used_percent"]),
        primary_window_mins: window_minutes(&primary),
        primary_resets_at: reset_at(&primary, captured_at),
        secondary_used_percent: number_field(&secondary, &["usedPercent", "used_percent"]),
        secondary_window_mins: window_minutes(&secondary),
        secondary_resets_at: reset_at(&secondary, captured_at),
        source,
        captured_at,
    })
}

fn string_field(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| map.get(*key)?.as_str().map(ToOwned::to_owned))
}

fn integer_field(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| map.get(*key).and_then(Value::as_i64))
}

fn integer_field_from_nested(value: &Value, keys: &[&str]) -> Option<i64> {
    let object = value.as_object()?;
    integer_field(object, keys)
}

fn number_field(value: &Value, keys: &[&str]) -> Option<f64> {
    let object = value.as_object()?;
    keys.iter()
        .find_map(|key| object.get(*key).and_then(Value::as_f64))
}

fn window_minutes(value: &Value) -> Option<i64> {
    let object = value.as_object()?;
    integer_field(object, &["windowDurationMins", "window_minutes"])
        .or_else(|| integer_field(object, &["limit_window_seconds"]).map(|seconds| seconds / 60))
}

fn reset_at(value: &Value, captured_at: i64) -> Option<i64> {
    let object = value.as_object()?;
    integer_field(object, &["resetsAt", "reset_at"]).or_else(|| {
        integer_field(object, &["resetAfterSeconds", "reset_after_seconds"])
            .map(|seconds| captured_at + seconds)
    })
}

#[cfg(test)]
mod tests {
    use super::refresh_profile_limits_from_homes;
    use super::snapshot_from_rate_limit_payload;
    use crate::db::Database;
    use crate::models::Profile;
    use crate::models::SnapshotSource;
    use crate::models::StorageMode;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;
    use uuid::Uuid;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("cmam-{label}-{}", Uuid::new_v4()));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn test_profile(base: &Path) -> Profile {
        Profile {
            id: "profile-a".into(),
            display_name: "Profile A".into(),
            chatgpt_account_id: Some("acct-a".into()),
            plan_type: Some("team".into()),
            windows_codex_home: base.join("windows").to_string_lossy().to_string(),
            wsl_codex_home: "/home/test/.codex/profile-a".into(),
            windows_storage_mode: StorageMode::File,
            wsl_storage_mode: StorageMode::File,
            workspace_id: None,
            is_limited: false,
            last_snapshot_at: None,
            is_active: true,
        }
    }

    #[test]
    fn parses_local_rate_limit_shape() {
        let value = serde_json::json!({
            "limit_id": "codex",
            "plan_type": "team",
            "primary": {
                "used_percent": 28.0,
                "window_minutes": 300,
                "reset_at": 1772882645
            },
            "secondary": {
                "used_percent": 18.0,
                "window_minutes": 10080,
                "reset_at": 1773208857
            }
        });

        let parsed =
            snapshot_from_rate_limit_payload("profile-a", &value, SnapshotSource::SessionJsonl)
                .expect("snapshot");
        assert_eq!(parsed.limit_id, "codex");
        assert_eq!(parsed.primary_window_mins, Some(300));
        assert_eq!(parsed.secondary_window_mins, Some(10080));
    }

    #[test]
    fn refresh_from_session_jsonl_marks_profile_limited_and_tracks_windows() {
        let temp = TempDir::new("rate-session");
        let db = Database::new(temp.path().join("manager.sqlite3")).expect("db");
        let profile = test_profile(temp.path());
        db.upsert_profile(&profile).expect("insert profile");

        let sessions_dir = temp.path().join("windows").join("sessions");
        fs::create_dir_all(&sessions_dir).expect("create sessions dir");
        let payload = serde_json::json!({
            "payload": {
                "type": "token_count",
                "info": {
                    "rate_limits": {
                        "limit_id": "codex",
                        "plan_type": "team",
                        "primary": {
                            "used_percent": 100.0,
                            "window_minutes": 300,
                            "reset_at": 1772882645
                        },
                        "secondary": {
                            "used_percent": 74.0,
                            "window_minutes": 10080,
                            "reset_at": 1773208857
                        }
                    }
                }
            }
        });
        fs::write(sessions_dir.join("rollout.jsonl"), format!("{}\n", payload))
            .expect("write jsonl");

        let refreshed =
            refresh_profile_limits_from_homes(&db, &profile, &[temp.path().join("windows")])
                .expect("refresh limits");

        assert_eq!(refreshed.len(), 1);
        assert_eq!(refreshed[0].primary_window_mins, Some(300));
        assert_eq!(refreshed[0].secondary_window_mins, Some(10080));
        assert_eq!(
            db.get_profile(&profile.id).expect("profile").is_limited,
            true
        );
    }

    #[test]
    fn refresh_from_logs_sqlite_falls_back_when_no_session_file() {
        let temp = TempDir::new("rate-logs");
        let db = Database::new(temp.path().join("manager.sqlite3")).expect("db");
        let profile = test_profile(temp.path());
        db.upsert_profile(&profile).expect("insert profile");

        let home = temp.path().join("windows");
        fs::create_dir_all(&home).expect("create home");
        let logs = rusqlite::Connection::open(home.join("logs_1.sqlite")).expect("logs");
        logs.execute(
            "CREATE TABLE logs (id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, message TEXT)",
            [],
        )
        .expect("create logs schema");
        let payload = serde_json::json!({
            "type": "codex.rate_limits",
            "plan_type": "pro",
            "rate_limits": {
                "primary": {
                    "used_percent": 42.0,
                    "window_minutes": 300,
                    "reset_at": 1772882645
                },
                "secondary": {
                    "used_percent": 18.0,
                    "window_minutes": 10080,
                    "reset_at": 1773208857
                }
            }
        });
        logs.execute(
            "INSERT INTO logs (ts, message) VALUES (?1, ?2)",
            rusqlite::params![1772866969_i64, format!("websocket event: {}", payload)],
        )
        .expect("insert log");

        let refreshed = refresh_profile_limits_from_homes(&db, &profile, &[home]).expect("refresh");

        assert_eq!(refreshed.len(), 1);
        assert_eq!(refreshed[0].plan_type.as_deref(), Some("pro"));
        assert_eq!(refreshed[0].primary_used_percent, Some(42.0));
        assert_eq!(refreshed[0].secondary_used_percent, Some(18.0));
    }
}
