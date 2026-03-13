use std::path::Path;

use anyhow::Context;
use anyhow::Result;
use uuid::Uuid;

use crate::auth;
use crate::environment;
use crate::models::AuthPayload;
use crate::models::BootstrapState;
use crate::models::Profile;
use crate::models::StorageMode;
use crate::state::AppState;

const PROVISIONAL_PROFILE_NAME: &str = "Pending account";
const WINDOWS_MANAGER_STORAGE_MODE: StorageMode = StorageMode::File;

pub fn create_profile(
    state: &AppState,
    display_name: String,
    workspace_id: Option<String>,
) -> Result<Profile> {
    let id = Uuid::new_v4().to_string();
    let profile = Profile {
        id,
        display_name,
        chatgpt_account_id: None,
        plan_type: None,
        windows_codex_home: String::new(),
        wsl_codex_home: String::new(),
        windows_storage_mode: WINDOWS_MANAGER_STORAGE_MODE,
        wsl_storage_mode: StorageMode::File,
        workspace_id,
        is_limited: false,
        last_snapshot_at: None,
        is_active: state.db.list_profiles()?.is_empty(),
    };
    let profile = rewrite_profile_paths(state, profile);
    ensure_profile_homes(state, &profile)?;
    state.db.upsert_profile(&profile)?;
    state.db.record_activity(
        "profile",
        &format!("Created profile {}", profile.display_name),
    )?;
    Ok(profile)
}

pub fn create_pending_login_profile(
    state: &AppState,
    workspace_id: Option<String>,
) -> Result<Profile> {
    let id = Uuid::new_v4().to_string();
    let profile = Profile {
        id,
        display_name: PROVISIONAL_PROFILE_NAME.to_string(),
        chatgpt_account_id: None,
        plan_type: None,
        windows_codex_home: String::new(),
        wsl_codex_home: String::new(),
        windows_storage_mode: WINDOWS_MANAGER_STORAGE_MODE,
        wsl_storage_mode: StorageMode::File,
        workspace_id,
        is_limited: false,
        last_snapshot_at: None,
        is_active: state.db.list_profiles()?.is_empty(),
    };
    let profile = rewrite_profile_paths(state, profile);
    ensure_profile_homes(state, &profile)?;
    state.db.upsert_profile(&profile)?;
    state.db.record_activity(
        "profile",
        &format!("Created pending login profile {}", profile.id),
    )?;
    Ok(profile)
}

fn rewrite_profile_paths(state: &AppState, mut profile: Profile) -> Profile {
    profile.windows_codex_home = environment::manager_windows_home(&state.app_root, &profile.id)
        .to_string_lossy()
        .to_string();
    profile.wsl_codex_home = environment::windows_path_to_wsl(
        &environment::manager_wsl_home_windows_path(&state.app_root, &profile.id),
    )
    .unwrap_or_else(|| "/mnt/c".to_string());
    profile
}

pub fn ensure_profile_homes(state: &AppState, profile: &Profile) -> Result<()> {
    let windows_home = environment::manager_windows_home(&state.app_root, &profile.id);
    let wsl_home = environment::manager_wsl_home_windows_path(&state.app_root, &profile.id);
    std::fs::create_dir_all(&windows_home)?;
    std::fs::create_dir_all(&wsl_home)?;
    auth::write_manager_config(
        &windows_home,
        profile.windows_storage_mode.clone(),
        profile.workspace_id.as_deref(),
    )?;
    auth::write_manager_config(
        &wsl_home,
        profile.wsl_storage_mode.clone(),
        profile.workspace_id.as_deref(),
    )?;
    Ok(())
}

pub fn import_existing(state: &AppState) -> Result<BootstrapState> {
    let existing = state.db.list_profiles()?;
    let mut by_account: Vec<Profile> = existing.clone();

    if let Some(home) = environment::windows_default_codex_home() {
        import_windows_source(state, &home, &mut by_account)?;
    }

    if let Some(wsl_home) = environment::detect_wsl_default_codex_home()? {
        import_wsl_source(state, &wsl_home, &mut by_account)?;
    }

    state.db.record_activity(
        "import",
        "Imported existing Windows and WSL Codex homes into manager-owned profiles.",
    )?;
    state.bootstrap()
}

fn import_windows_source(
    state: &AppState,
    source_home: &Path,
    known_profiles: &mut Vec<Profile>,
) -> Result<()> {
    let config = std::fs::read_to_string(source_home.join("config.toml")).unwrap_or_default();
    let storage_mode = auth::config_storage_mode(&config);
    let payload = auth::read_auth(source_home, storage_mode.clone())?;

    if payload.is_none() {
        return Ok(());
    }

    let workspace_id = auth::workspace_id_from_config(&config);
    let payload = payload.unwrap_or_default();
    let mut profile = find_or_create_profile(state, known_profiles, &payload, workspace_id);
    profile.windows_storage_mode = WINDOWS_MANAGER_STORAGE_MODE;
    ensure_profile_homes(state, &profile)?;

    if !matches!(storage_mode, StorageMode::Unsupported) {
        auth::write_auth(
            &environment::manager_windows_home(&state.app_root, &profile.id),
            WINDOWS_MANAGER_STORAGE_MODE,
            &payload,
        )?;
    }

    state.db.upsert_profile(&profile)?;
    sync_profile_copy_from_canonical(state, &profile)?;
    upsert_known_profile(known_profiles, profile);
    Ok(())
}

fn import_wsl_source(
    state: &AppState,
    source_home: &str,
    known_profiles: &mut Vec<Profile>,
) -> Result<()> {
    let config =
        environment::read_wsl_file(&format!("{source_home}/config.toml"))?.unwrap_or_default();
    let storage_mode = auth::config_storage_mode(&config);

    if matches!(storage_mode, StorageMode::Keyring) {
        state.db.record_activity(
            "warning",
            "Detected WSL Codex home configured for keyring storage. Import falls back to manager-owned file storage because Linux keyring access is not available from the Windows host.",
        )?;
    }

    let payload = environment::read_wsl_file(&format!("{source_home}/auth.json"))?
        .and_then(|raw| auth::parse_auth_json(&raw).ok().flatten());
    if payload.is_none() {
        return Ok(());
    }

    let payload = payload.unwrap_or_default();
    let workspace_id = auth::workspace_id_from_config(&config);
    let mut profile = find_or_create_profile(state, known_profiles, &payload, workspace_id);
    profile.wsl_storage_mode = StorageMode::File;
    ensure_profile_homes(state, &profile)?;
    auth::write_auth(
        &environment::manager_wsl_home_windows_path(&state.app_root, &profile.id),
        StorageMode::File,
        &payload,
    )?;
    state.db.upsert_profile(&profile)?;
    sync_profile_copy_from_canonical(state, &profile)?;
    upsert_known_profile(known_profiles, profile);
    Ok(())
}

fn find_or_create_profile(
    state: &AppState,
    known_profiles: &[Profile],
    payload: &AuthPayload,
    workspace_id: Option<String>,
) -> Profile {
    if let Some(account_id) = payload.account_id.as_ref() {
        if let Some(existing) = known_profiles
            .iter()
            .find(|profile| profile.chatgpt_account_id.as_ref() == Some(account_id))
        {
            return existing.clone();
        }
    }

    rewrite_profile_paths(
        state,
        Profile {
            id: Uuid::new_v4().to_string(),
            display_name: payload
                .account_id
                .as_ref()
                .map(|account_id| format!("Imported {}", &account_id[..account_id.len().min(8)]))
                .unwrap_or_else(|| "Imported Codex Account".to_string()),
            chatgpt_account_id: payload.account_id.clone(),
            plan_type: None,
            windows_codex_home: String::new(),
            wsl_codex_home: String::new(),
            windows_storage_mode: WINDOWS_MANAGER_STORAGE_MODE,
            wsl_storage_mode: StorageMode::File,
            workspace_id,
            is_limited: false,
            last_snapshot_at: None,
            is_active: known_profiles.is_empty(),
        },
    )
}

fn upsert_known_profile(known_profiles: &mut Vec<Profile>, profile: Profile) {
    if let Some(existing) = known_profiles
        .iter_mut()
        .find(|existing| existing.id == profile.id)
    {
        *existing = profile;
        return;
    }

    known_profiles.push(profile);
}

pub fn switch_active(state: &AppState, profile_id: &str) -> Result<BootstrapState> {
    state.db.set_active_profile(profile_id)?;
    let profile = state.db.get_profile(profile_id)?;
    state.db.record_activity(
        "profile",
        &format!("Set {} as the active profile.", profile.display_name),
    )?;
    state.bootstrap()
}

pub fn refresh_auth_status(state: &AppState, profile_id: &str) -> Result<Profile> {
    let profile = state.db.get_profile(profile_id)?;
    let profile = finalize_profile_from_auth(state, profile, true)?;
    Ok(profile)
}

pub fn ensure_windows_file_storage(
    state: &AppState,
    mut profile: Profile,
    record_activity: bool,
) -> Result<Profile> {
    if matches!(profile.windows_storage_mode, StorageMode::File) {
        return Ok(profile);
    }

    let windows_home = environment::manager_windows_home(&state.app_root, &profile.id);
    let existing_payload = auth::read_auth(&windows_home, profile.windows_storage_mode.clone())?;
    let previous_mode = profile.windows_storage_mode.clone();

    profile.windows_storage_mode = WINDOWS_MANAGER_STORAGE_MODE;
    ensure_profile_homes(state, &profile)?;

    if let Some(payload) = existing_payload {
        auth::write_auth(&windows_home, WINDOWS_MANAGER_STORAGE_MODE, &payload)?;
    }

    if matches!(previous_mode, StorageMode::Keyring) {
        let _ = auth::delete_auth(&windows_home, previous_mode);
    }

    state.db.upsert_profile(&profile)?;

    if record_activity {
        state.db.record_activity(
            "warning",
            &format!(
                "Switched {} to file-backed Windows auth storage because the Windows credential store cannot reliably persist larger login payloads.",
                profile.display_name
            ),
        )?;
    }

    Ok(profile)
}

pub fn sync_profile_copy_from_canonical(state: &AppState, profile: &Profile) -> Result<()> {
    let profile = ensure_windows_file_storage(state, profile.clone(), false)?;
    ensure_profile_homes(state, &profile)?;
    let windows_home = environment::manager_windows_home(&state.app_root, &profile.id);
    let wsl_home = environment::manager_wsl_home_windows_path(&state.app_root, &profile.id);
    let windows_payload = auth::read_auth(&windows_home, profile.windows_storage_mode.clone())?;
    let wsl_payload = auth::read_auth(&wsl_home, StorageMode::File)?;

    if windows_payload.is_some() && wsl_payload.is_none() {
        auth::clone_auth_between_homes(
            &windows_home,
            profile.windows_storage_mode.clone(),
            &wsl_home,
            StorageMode::File,
        )?;
    } else if wsl_payload.is_some() && windows_payload.is_none() {
        auth::clone_auth_between_homes(
            &wsl_home,
            StorageMode::File,
            &windows_home,
            profile.windows_storage_mode.clone(),
        )?;
    }
    Ok(())
}

pub fn sync_profile_homes(state: &AppState, profile_id: &str) -> Result<Profile> {
    let profile = state.db.get_profile(profile_id)?;
    sync_profile_copy_from_canonical(state, &profile)?;
    state.db.record_activity(
        "sync",
        &format!("Synced Windows and WSL homes for {}.", profile.display_name),
    )?;
    refresh_auth_status(state, profile_id)
}

pub fn refresh_all_auth_statuses(state: &AppState) -> Result<()> {
    for profile in state.db.list_profiles()? {
        let _ = finalize_profile_from_auth(state, profile, false)?;
    }
    Ok(())
}

fn finalize_profile_from_auth(
    state: &AppState,
    mut profile: Profile,
    record_activity: bool,
) -> Result<Profile> {
    profile = ensure_windows_file_storage(state, profile, false)?;
    let windows_home = environment::manager_windows_home(&state.app_root, &profile.id);
    let wsl_home = environment::manager_wsl_home_windows_path(&state.app_root, &profile.id);
    let windows_payload = auth::read_auth(&windows_home, profile.windows_storage_mode.clone())?;
    let wsl_payload = auth::read_auth(&wsl_home, StorageMode::File)?;
    let payload = windows_payload.or(wsl_payload);

    if let Some(payload) = payload {
        sync_payload_to_managed_homes(state, &profile, &payload)?;
        profile.chatgpt_account_id = payload.account_id.clone();
        if should_autoname(&profile) {
            profile.display_name = derive_profile_name(&profile, &payload);
        }
    }

    state.db.upsert_profile(&profile)?;
    if record_activity {
        state.db.record_activity(
            "auth",
            &format!("Refreshed auth status for {}.", profile.display_name),
        )?;
    }
    Ok(profile)
}

fn should_autoname(profile: &Profile) -> bool {
    profile.display_name == PROVISIONAL_PROFILE_NAME || profile.display_name.starts_with("Account ")
}

fn derive_profile_name(profile: &Profile, payload: &AuthPayload) -> String {
    if let Some(workspace_id) = profile
        .workspace_id
        .as_ref()
        .filter(|value| !value.is_empty())
    {
        return workspace_id.clone();
    }

    if let Some(account_id) = payload
        .account_id
        .as_ref()
        .filter(|value| !value.is_empty())
    {
        let short = &account_id[..account_id.len().min(8)];
        return format!("Account {short}");
    }

    profile.display_name.clone()
}

fn sync_payload_to_managed_homes(
    state: &AppState,
    profile: &Profile,
    payload: &AuthPayload,
) -> Result<()> {
    let windows_home = environment::manager_windows_home(&state.app_root, &profile.id);
    let wsl_home = environment::manager_wsl_home_windows_path(&state.app_root, &profile.id);
    auth::write_auth(&windows_home, profile.windows_storage_mode.clone(), payload)?;
    auth::write_auth(&wsl_home, StorageMode::File, payload)?;
    Ok(())
}

fn _copy_text_file_if_present(source: &Path, target: &Path) -> Result<()> {
    if source.exists() {
        let raw = std::fs::read_to_string(source)
            .with_context(|| format!("read {}", source.display()))?;
        std::fs::write(target, raw).with_context(|| format!("write {}", target.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::create_pending_login_profile;
    use super::ensure_windows_file_storage;
    use super::refresh_auth_status;
    use crate::auth::read_auth;
    use crate::auth::write_auth;
    use crate::db::Database;
    use crate::models::AuthPayload;
    use crate::models::StorageMode;
    use crate::state::AppState;
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;
    use std::sync::Mutex;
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

    fn test_state(root: &Path) -> AppState {
        AppState {
            app_root: root.to_path_buf(),
            db: Database::new(root.join("manager.sqlite3")).expect("db"),
            sessions: Mutex::new(HashMap::new()),
            login_processes: Mutex::new(HashMap::new()),
            allow_store_only_hot_swap: false,
        }
    }

    #[test]
    fn pending_login_profile_starts_unauthenticated() {
        let temp = TempDir::new("pending-login");
        let state = test_state(temp.path());
        let profile =
            create_pending_login_profile(&state, Some("workspace-a".into())).expect("profile");

        assert_eq!(profile.display_name, "Pending account");
        assert!(profile.chatgpt_account_id.is_none());
        assert!(Path::new(&profile.windows_codex_home).exists());
        assert_eq!(profile.windows_storage_mode, StorageMode::File);
    }

    #[test]
    fn ensure_windows_file_storage_migrates_existing_profile_mode() {
        let temp = TempDir::new("windows-storage-migration");
        let state = test_state(temp.path());
        let profile =
            create_pending_login_profile(&state, Some("workspace-a".into())).expect("profile");

        let mut stored = state.db.get_profile(&profile.id).expect("stored profile");
        stored.windows_storage_mode = StorageMode::Keyring;
        state
            .db
            .upsert_profile(&stored)
            .expect("persist legacy mode");

        let updated = ensure_windows_file_storage(&state, stored, false).expect("migrate profile");
        let config =
            std::fs::read_to_string(Path::new(&updated.windows_codex_home).join("config.toml"))
                .expect("read config");

        assert_eq!(updated.windows_storage_mode, StorageMode::File);
        assert!(config.contains("cli_auth_credentials_store = \"file\""));
    }

    #[test]
    fn refresh_auth_status_syncs_homes_and_autonames_pending_profile() {
        let temp = TempDir::new("profile-refresh");
        let state = test_state(temp.path());
        let profile =
            create_pending_login_profile(&state, Some("workspace-a".into())).expect("profile");
        let payload = AuthPayload {
            auth_mode: Some("chatgpt".into()),
            openai_api_key: None,
            id_token: Some("id".into()),
            access_token: Some("access".into()),
            refresh_token: Some("refresh".into()),
            account_id: Some("acct-import".into()),
            last_refresh: Some("2026-03-13T00:00:00Z".into()),
        };
        write_auth(
            Path::new(&profile.windows_codex_home),
            StorageMode::File,
            &payload,
        )
        .expect("write auth");

        let updated = {
            let mut profile = state.db.get_profile(&profile.id).expect("stored profile");
            profile.windows_storage_mode = StorageMode::File;
            state
                .db
                .upsert_profile(&profile)
                .expect("persist storage mode");
            refresh_auth_status(&state, &profile.id).expect("refresh")
        };

        let windows = read_auth(Path::new(&updated.windows_codex_home), StorageMode::File)
            .expect("read windows auth")
            .expect("windows auth exists");
        let wsl_windows_path = state
            .app_root
            .join("profiles")
            .join("wsl")
            .join(&updated.id)
            .join("codex-home");
        let wsl = read_auth(&wsl_windows_path, StorageMode::File)
            .expect("read wsl auth")
            .expect("wsl auth exists");

        assert_eq!(updated.chatgpt_account_id.as_deref(), Some("acct-import"));
        assert_eq!(updated.display_name, "workspace-a");
        assert_eq!(windows.account_id.as_deref(), Some("acct-import"));
        assert_eq!(wsl.account_id.as_deref(), Some("acct-import"));
        assert_eq!(windows.access_token, payload.access_token);
        assert_eq!(wsl.refresh_token, payload.refresh_token);
    }
}
