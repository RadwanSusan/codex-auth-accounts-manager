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
        windows_storage_mode: StorageMode::Keyring,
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
    profile.windows_storage_mode = storage_mode.clone();
    ensure_profile_homes(state, &profile)?;

    if !matches!(storage_mode, StorageMode::Unsupported) {
        auth::write_auth(
            &environment::manager_windows_home(&state.app_root, &profile.id),
            storage_mode,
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
            windows_storage_mode: StorageMode::Keyring,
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
    let mut profile = state.db.get_profile(profile_id)?;
    let windows_home = environment::manager_windows_home(&state.app_root, &profile.id);
    let wsl_home = environment::manager_wsl_home_windows_path(&state.app_root, &profile.id);
    let windows_payload =
        auth::read_auth(&windows_home, profile.windows_storage_mode.clone()).unwrap_or(None);
    let wsl_payload = auth::read_auth(&wsl_home, StorageMode::File).unwrap_or(None);
    let payload = windows_payload.or(wsl_payload);
    if let Some(payload) = payload {
        profile.chatgpt_account_id = payload.account_id;
    }
    state.db.upsert_profile(&profile)?;
    state.db.record_activity(
        "auth",
        &format!("Refreshed auth status for {}.", profile.display_name),
    )?;
    Ok(profile)
}

pub fn sync_profile_copy_from_canonical(state: &AppState, profile: &Profile) -> Result<()> {
    ensure_profile_homes(state, profile)?;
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

pub fn import_auth_payload(
    state: &AppState,
    profile_id: &str,
    payload: AuthPayload,
    target_windows: bool,
    storage_mode: StorageMode,
) -> Result<Profile> {
    let mut profile = state.db.get_profile(profile_id)?;
    let home = if target_windows {
        profile.windows_storage_mode = storage_mode.clone();
        environment::manager_windows_home(&state.app_root, &profile.id)
    } else {
        profile.wsl_storage_mode = StorageMode::File;
        environment::manager_wsl_home_windows_path(&state.app_root, &profile.id)
    };
    auth::write_manager_config(
        &home,
        if target_windows {
            profile.windows_storage_mode.clone()
        } else {
            profile.wsl_storage_mode.clone()
        },
        profile.workspace_id.as_deref(),
    )?;
    auth::write_auth(
        &home,
        if target_windows {
            profile.windows_storage_mode.clone()
        } else {
            profile.wsl_storage_mode.clone()
        },
        &payload,
    )?;
    profile.chatgpt_account_id = payload.account_id.clone();
    state.db.upsert_profile(&profile)?;
    sync_profile_copy_from_canonical(state, &profile)?;
    state.db.record_activity(
        "auth",
        &format!("Imported auth payload into {}.", profile.display_name),
    )?;
    Ok(profile)
}

fn _copy_text_file_if_present(source: &Path, target: &Path) -> Result<()> {
    if source.exists() {
        let raw = std::fs::read_to_string(source)
            .with_context(|| format!("read {}", source.display()))?;
        std::fs::write(target, raw).with_context(|| format!("write {}", target.display()))?;
    }
    Ok(())
}
