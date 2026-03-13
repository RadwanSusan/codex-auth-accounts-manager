use std::fs;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use keyring::Entry;
use serde::Deserialize;
use serde::Serialize;
use sha2::Digest;
use sha2::Sha256;

use crate::models::AuthPayload;
use crate::models::StorageMode;

const KEYRING_SERVICE: &str = "Codex Auth";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredTokens {
    id_token: Option<String>,
    access_token: Option<String>,
    refresh_token: Option<String>,
    account_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredAuth {
    auth_mode: Option<String>,
    #[serde(rename = "OPENAI_API_KEY")]
    openai_api_key: Option<String>,
    tokens: Option<StoredTokens>,
    last_refresh: Option<String>,
}

pub fn auth_file_path(codex_home: &Path) -> PathBuf {
    codex_home.join("auth.json")
}

pub fn compute_keyring_key(codex_home: &Path) -> String {
    let canonical = codex_home
        .canonicalize()
        .unwrap_or_else(|_| codex_home.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    let hex = format!("{digest:x}");
    let truncated = hex.get(..16).unwrap_or(&hex);
    format!("cli|{truncated}")
}

pub fn config_storage_mode(config_toml: &str) -> StorageMode {
    config_toml
        .lines()
        .find_map(|line| {
            let trimmed = line.trim();
            trimmed
                .strip_prefix("cli_auth_credentials_store")
                .and_then(|suffix| suffix.split('=').nth(1))
                .map(|value| StorageMode::from_config_value(value.trim()))
        })
        .unwrap_or(StorageMode::File)
}

pub fn workspace_id_from_config(config_toml: &str) -> Option<String> {
    config_toml.lines().find_map(|line| {
        let trimmed = line.trim();
        trimmed
            .strip_prefix("forced_chatgpt_workspace_id")
            .and_then(|suffix| suffix.split('=').nth(1))
            .map(|value| value.trim().trim_matches('"').to_string())
            .filter(|value| !value.is_empty())
    })
}

pub fn write_manager_config(
    codex_home: &Path,
    storage_mode: StorageMode,
    workspace_id: Option<&str>,
) -> Result<()> {
    fs::create_dir_all(codex_home)?;
    let mut config = String::from(
        "model = \"gpt-5.4\"\nplan_mode_reasoning_effort = \"high\"\npersonality = \"pragmatic\"\n",
    );
    if storage_mode != StorageMode::Unsupported {
        config.push_str(&format!(
            "cli_auth_credentials_store = \"{}\"\n",
            storage_mode.as_config_value()
        ));
    }
    if let Some(workspace_id) = workspace_id.filter(|value| !value.is_empty()) {
        config.push_str(&format!(
            "forced_chatgpt_workspace_id = \"{}\"\n",
            workspace_id
        ));
    }
    config.push_str(
        "\n[tui]\nstatus_line = [\"model-with-reasoning\", \"context-used\", \"five-hour-limit\", \"weekly-limit\"]\n",
    );

    fs::write(codex_home.join("config.toml"), config).context("write manager config.toml")?;
    Ok(())
}

fn replace_simple_top_level_key(
    config_toml: &str,
    key: &str,
    value: Option<&str>,
) -> String {
    let mut lines = Vec::new();
    let mut replaced = false;

    for line in config_toml.lines() {
        let trimmed = line.trim_start();
        let is_match = trimmed.starts_with(key)
            && trimmed[key.len()..].trim_start().starts_with('=');

        if is_match {
            if !replaced {
                if let Some(value) = value {
                    lines.push(format!("{key} = {value}"));
                }
                replaced = true;
            }
            continue;
        }

        lines.push(line.to_string());
    }

    if !replaced {
        if let Some(value) = value {
            let insert_at = lines
                .iter()
                .position(|line| line.trim_start().starts_with('['))
                .unwrap_or(lines.len());
            lines.insert(insert_at, format!("{key} = {value}"));
        }
    }

    let mut next = lines.join("\n");
    if !next.is_empty() {
        next.push('\n');
    }
    next
}

pub fn write_external_config(
    codex_home: &Path,
    storage_mode: StorageMode,
    workspace_id: Option<&str>,
) -> Result<()> {
    fs::create_dir_all(codex_home)?;
    let path = codex_home.join("config.toml");
    let current = fs::read_to_string(&path).unwrap_or_default();
    let current = replace_simple_top_level_key(
        &current,
        "cli_auth_credentials_store",
        Some(&format!("\"{}\"", storage_mode.as_config_value())),
    );
    let next = replace_simple_top_level_key(
        &current,
        "forced_chatgpt_workspace_id",
        workspace_id
            .filter(|value| !value.is_empty())
            .map(|value| format!("\"{}\"", value.replace('"', "\\\"")))
            .as_deref(),
    );

    fs::write(path, next).context("write external config.toml")?;
    Ok(())
}

pub fn read_auth(codex_home: &Path, storage_mode: StorageMode) -> Result<Option<AuthPayload>> {
    match storage_mode {
        StorageMode::File | StorageMode::Auto => {
            let path = auth_file_path(codex_home);
            if !path.exists() {
                return Ok(None);
            }
            let contents = fs::read_to_string(path)?;
            parse_auth_json(&contents)
        }
        StorageMode::Keyring => {
            let entry = Entry::new(KEYRING_SERVICE, &compute_keyring_key(codex_home))?;
            match entry.get_password() {
                Ok(value) => parse_auth_json(&value),
                Err(_) => Ok(None),
            }
        }
        StorageMode::Ephemeral | StorageMode::Unsupported => Ok(None),
    }
}

pub fn write_auth(
    codex_home: &Path,
    storage_mode: StorageMode,
    payload: &AuthPayload,
) -> Result<()> {
    fs::create_dir_all(codex_home)?;
    let serialized = serde_json::to_string_pretty(&StoredAuth::from(payload.clone()))?;
    match storage_mode {
        StorageMode::File | StorageMode::Auto => {
            fs::write(auth_file_path(codex_home), serialized)?;
        }
        StorageMode::Keyring => {
            let entry = Entry::new(KEYRING_SERVICE, &compute_keyring_key(codex_home))?;
            entry.set_password(&serialized)?;
            let path = auth_file_path(codex_home);
            if path.exists() {
                let _ = fs::remove_file(path);
            }
        }
        StorageMode::Ephemeral | StorageMode::Unsupported => {}
    }
    Ok(())
}

pub fn delete_auth(codex_home: &Path, storage_mode: StorageMode) -> Result<()> {
    match storage_mode {
        StorageMode::File | StorageMode::Auto => {
            let path = auth_file_path(codex_home);
            if path.exists() {
                fs::remove_file(path)?;
            }
        }
        StorageMode::Keyring => {
            let entry = Entry::new(KEYRING_SERVICE, &compute_keyring_key(codex_home))?;
            let _ = entry.delete_credential();
        }
        StorageMode::Ephemeral | StorageMode::Unsupported => {}
    }
    Ok(())
}

pub fn clone_auth_between_homes(
    source_home: &Path,
    source_mode: StorageMode,
    target_home: &Path,
    target_mode: StorageMode,
) -> Result<Option<AuthPayload>> {
    let payload = read_auth(source_home, source_mode)?;
    if let Some(payload) = payload.clone() {
        write_auth(target_home, target_mode, &payload)?;
    }
    Ok(payload)
}

pub fn parse_auth_json(raw: &str) -> Result<Option<AuthPayload>> {
    let stored: StoredAuth = serde_json::from_str(raw).context("parse auth payload")?;
    Ok(Some(AuthPayload::from(stored)))
}

impl From<AuthPayload> for StoredAuth {
    fn from(value: AuthPayload) -> Self {
        Self {
            auth_mode: value.auth_mode,
            openai_api_key: value.openai_api_key,
            tokens: Some(StoredTokens {
                id_token: value.id_token,
                access_token: value.access_token,
                refresh_token: value.refresh_token,
                account_id: value.account_id,
            }),
            last_refresh: value.last_refresh,
        }
    }
}

impl From<StoredAuth> for AuthPayload {
    fn from(value: StoredAuth) -> Self {
        Self {
            auth_mode: value.auth_mode,
            openai_api_key: value.openai_api_key,
            id_token: value
                .tokens
                .as_ref()
                .and_then(|tokens| tokens.id_token.clone()),
            access_token: value
                .tokens
                .as_ref()
                .and_then(|tokens| tokens.access_token.clone()),
            refresh_token: value
                .tokens
                .as_ref()
                .and_then(|tokens| tokens.refresh_token.clone()),
            account_id: value
                .tokens
                .as_ref()
                .and_then(|tokens| tokens.account_id.clone()),
            last_refresh: value.last_refresh,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::compute_keyring_key;
    use super::read_auth;
    use super::write_auth;
    use crate::models::AuthPayload;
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

    #[test]
    fn keyring_key_matches_cli_prefix_shape() {
        let key = compute_keyring_key(Path::new("C:\\Users\\danal\\.codex"));
        assert!(key.starts_with("cli|"));
        assert_eq!(key.len(), 20);
    }

    #[test]
    fn file_auth_roundtrip_preserves_tokens() {
        let dir = TempDir::new("auth-roundtrip");
        let payload = AuthPayload {
            auth_mode: Some("chatgpt".into()),
            openai_api_key: None,
            id_token: Some("id-token".into()),
            access_token: Some("access-token".into()),
            refresh_token: Some("refresh-token".into()),
            account_id: Some("acct-123".into()),
            last_refresh: Some("2026-03-13T00:00:00Z".into()),
        };

        write_auth(dir.path(), StorageMode::File, &payload).expect("write auth");
        let read = read_auth(dir.path(), StorageMode::File)
            .expect("read auth")
            .expect("auth exists");

        assert_eq!(read.auth_mode, payload.auth_mode);
        assert_eq!(read.id_token, payload.id_token);
        assert_eq!(read.access_token, payload.access_token);
        assert_eq!(read.refresh_token, payload.refresh_token);
        assert_eq!(read.account_id, payload.account_id);
        assert_eq!(read.last_refresh, payload.last_refresh);
    }
}
