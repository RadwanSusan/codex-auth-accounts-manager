mod auth;
mod db;
mod environment;
mod external;
mod launch;
mod models;
mod profiles;
mod rate_limits;
mod state;
mod swap;

use std::process::Command;

use anyhow::Context;
use models::ActionResponse;
use models::BootstrapState;
use models::ExternalControlScope;
use models::ManagedSession;
use models::Profile;
use models::RateLimitSnapshotRecord;
use models::RuntimeKind;
use tauri::Manager;
use tauri::State;

use crate::state::AppState;

fn ok<T>(message: impl Into<String>, data: T) -> ActionResponse<T> {
    ActionResponse {
        message: message.into(),
        data,
    }
}

fn string_error(error: anyhow::Error) -> String {
    error.to_string()
}

fn start_chatgpt_login_for_profile(
    state: &AppState,
    profile_id: &str,
    runtime: RuntimeKind,
) -> Result<Option<ManagedSession>, anyhow::Error> {
    let profile = match runtime {
        RuntimeKind::WindowsCli | RuntimeKind::DesktopApp => {
            let profile = state.db.get_profile(profile_id)?;
            profiles::ensure_windows_file_storage(state, profile, true)?
        }
        RuntimeKind::WslCli => state.db.get_profile(profile_id)?,
    };
    let home = match runtime {
        RuntimeKind::WindowsCli | RuntimeKind::DesktopApp => {
            environment::manager_windows_home(&state.app_root, &profile.id)
        }
        RuntimeKind::WslCli => {
            environment::manager_wsl_home_windows_path(&state.app_root, &profile.id)
        }
    };

    let mut command = match runtime {
        RuntimeKind::WindowsCli | RuntimeKind::DesktopApp => {
            let executable = environment::detect_executables()?
                .into_iter()
                .find(|entry| entry.kind == "windowsCli" && entry.status == "detected")
                .and_then(|entry| entry.path)
                .ok_or_else(|| anyhow::anyhow!("Windows Codex CLI executable was not detected"))?;
            let mut command = environment::command_for_windows_launcher(&executable);
            command.env("CODEX_HOME", &home).arg("login");
            command
        }
        RuntimeKind::WslCli => {
            let session_home = environment::windows_path_to_wsl(&home).ok_or_else(|| {
                anyhow::anyhow!("Could not derive WSL path for the selected profile")
            })?;
            let mut command = Command::new("wsl.exe");
            command.args([
                "-e",
                "sh",
                "-lc",
                &format!(
                    "export CODEX_HOME='{}'; codex login",
                    session_home.replace('\'', "'\"'\"'")
                ),
            ]);
            command
        }
    };

    let child = command.spawn()?;
    state.db.record_activity(
        "login",
        &format!(
            "Started ChatGPT login flow for {} via {:?}.",
            profile.display_name, runtime
        ),
    )?;

    Ok(Some(ManagedSession {
        id: uuid::Uuid::new_v4().to_string(),
        profile_id: profile.id,
        runtime,
        executable: "codex login".to_string(),
        cwd: None,
        args: vec!["login".to_string()],
        pid: Some(child.id()),
        started_at: chrono::Utc::now().timestamp(),
        status: models::SessionStatus::Running,
        supports_hot_swap: false,
        session_codex_home: home.to_string_lossy().to_string(),
    }))
}

#[tauri::command]
fn bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapState, String> {
    profiles::refresh_all_auth_statuses(&state).map_err(string_error)?;
    state.bootstrap().map_err(string_error)
}

#[tauri::command]
fn profiles_import_existing(
    state: State<'_, AppState>,
) -> Result<ActionResponse<BootstrapState>, String> {
    let data = profiles::import_existing(&state).map_err(string_error)?;
    Ok(ok(
        "Imported existing Codex homes into manager-owned profiles.",
        data,
    ))
}

#[tauri::command]
fn profiles_create(
    state: State<'_, AppState>,
    display_name: String,
    workspace_id: Option<String>,
) -> Result<ActionResponse<Profile>, String> {
    let profile =
        profiles::create_profile(&state, display_name, workspace_id).map_err(string_error)?;
    Ok(ok("Created a manager-owned profile.", profile))
}

#[tauri::command]
fn profiles_begin_chatgpt_login(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    runtime: RuntimeKind,
) -> Result<ActionResponse<Profile>, String> {
    let profile =
        profiles::create_pending_login_profile(&state, workspace_id).map_err(string_error)?;

    let message = match start_chatgpt_login_for_profile(&state, &profile.id, runtime) {
        Ok(_) => "Created a pending profile and started ChatGPT login.".to_string(),
        Err(error) => {
            state
                .db
                .record_activity(
                    "warning",
                    &format!(
                        "Created pending profile {}, but could not start login: {}",
                        profile.id, error
                    ),
                )
                .map_err(string_error)?;
            "Created a pending profile, but login did not start. You can retry from the profile."
                .to_string()
        }
    };

    Ok(ok(message, profile))
}

#[tauri::command]
fn profiles_switch_active(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ActionResponse<BootstrapState>, String> {
    let data = profiles::switch_active(&state, &profile_id).map_err(string_error)?;
    Ok(ok("Updated the active profile.", data))
}

#[tauri::command]
fn auth_refresh_status(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ActionResponse<Profile>, String> {
    let profile = profiles::refresh_auth_status(&state, &profile_id).map_err(string_error)?;
    Ok(ok(
        "Refreshed auth status for the selected profile.",
        profile,
    ))
}

#[tauri::command]
fn auth_login_chatgpt(
    state: State<'_, AppState>,
    profile_id: String,
    runtime: RuntimeKind,
) -> Result<ActionResponse<Option<ManagedSession>>, String> {
    let session =
        start_chatgpt_login_for_profile(&state, &profile_id, runtime).map_err(string_error)?;
    Ok(ok(
        "Started the Codex-managed ChatGPT login flow in a separate process.",
        session,
    ))
}

#[tauri::command]
fn limits_refresh(
    state: State<'_, AppState>,
    profile_id: Option<String>,
) -> Result<ActionResponse<Vec<RateLimitSnapshotRecord>>, String> {
    let profiles = state.db.list_profiles().map_err(string_error)?;
    let environment = environment::capture_environment(&state.db).map_err(string_error)?;
    let external_state =
        external::collect_external_state(&state, &profiles, &environment).map_err(string_error)?;
    let profile_ids = if let Some(profile_id) = profile_id {
        vec![profile_id]
    } else {
        profiles.into_iter().map(|profile| profile.id).collect()
    };

    let mut snapshots = Vec::new();
    for profile_id in profile_ids {
        let profile = state.db.get_profile(&profile_id).map_err(string_error)?;
        let mut homes = vec![
            environment::manager_windows_home(&state.app_root, &profile.id),
            environment::manager_wsl_home_windows_path(&state.app_root, &profile.id),
        ];
        {
            let sessions = state.sessions.lock().expect("lock sessions");
            homes.extend(
                sessions
                    .values()
                    .filter(|session| session.session.profile_id == profile.id)
                    .map(|session| session.spec.session_home_windows_path.clone()),
            );
        }
        let external_homes = external::external_home_paths_for_profile(
            &external_state.control_scopes,
            &profile.id,
        )
        .map_err(string_error)?;
        homes.extend(external_homes);
        let mut refreshed =
            rate_limits::refresh_profile_limits_from_homes(&state.db, &profile, &homes)
                .map_err(string_error)?;
        snapshots.append(&mut refreshed);
    }

    state
        .db
        .record_activity(
            "limits",
            "Refreshed rate-limit snapshots from managed homes.",
        )
        .map_err(string_error)?;
    Ok(ok("Refreshed rate-limit snapshots.", snapshots))
}

#[tauri::command]
fn limits_subscribe(
    state: State<'_, AppState>,
    profile_id: Option<String>,
) -> Result<ActionResponse<Vec<RateLimitSnapshotRecord>>, String> {
    let snapshots = state
        .db
        .list_snapshots(profile_id.as_deref())
        .map_err(string_error)?;
    Ok(ok(
        "Loaded the latest cached rate-limit snapshots.",
        snapshots,
    ))
}

#[tauri::command]
fn launch_start_windows_cli(
    state: State<'_, AppState>,
    profile_id: String,
    prompt: Option<String>,
    working_dir: Option<String>,
) -> Result<ActionResponse<ManagedSession>, String> {
    let profile = state.db.get_profile(&profile_id).map_err(string_error)?;
    let session =
        launch::start_windows_cli(&state, &profile, prompt, working_dir).map_err(string_error)?;
    Ok(ok(
        "Started a manager-owned Windows Codex CLI session.",
        session,
    ))
}

#[tauri::command]
fn launch_start_wsl_cli(
    state: State<'_, AppState>,
    profile_id: String,
    prompt: Option<String>,
    working_dir: Option<String>,
    distro: Option<String>,
) -> Result<ActionResponse<ManagedSession>, String> {
    let profile = state.db.get_profile(&profile_id).map_err(string_error)?;
    let session = launch::start_wsl_cli(&state, &profile, prompt, working_dir, distro)
        .map_err(string_error)?;
    Ok(ok(
        "Started a manager-owned WSL Codex CLI session.",
        session,
    ))
}

#[tauri::command]
fn launch_start_desktop_app(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ActionResponse<ManagedSession>, String> {
    let profile = state.db.get_profile(&profile_id).map_err(string_error)?;
    let session = launch::start_desktop_app(&state, &profile).map_err(string_error)?;
    Ok(ok(
        "Started the Codex desktop app under a manager-owned wrapper.",
        session,
    ))
}

#[tauri::command]
fn swap_experimental_hot_swap(
    state: State<'_, AppState>,
    session_id: String,
    target_profile_id: String,
) -> Result<ActionResponse<ManagedSession>, String> {
    let profile = state
        .db
        .get_profile(&target_profile_id)
        .map_err(string_error)?;
    let session =
        swap::experimental_hot_swap(&state, &session_id, &profile).map_err(string_error)?;
    Ok(ok(
        "Completed the experimental hot-swap path. The manager fell back to relaunch if live validation was not possible.",
        session,
    ))
}

#[tauri::command]
fn swap_force_relaunch(
    state: State<'_, AppState>,
    session_id: String,
    target_profile_id: String,
) -> Result<ActionResponse<ManagedSession>, String> {
    let profile = state
        .db
        .get_profile(&target_profile_id)
        .map_err(string_error)?;
    let session = swap::force_relaunch(&state, &session_id, &profile).map_err(string_error)?;
    Ok(ok(
        "Force relaunched the managed session under the target profile.",
        session,
    ))
}

#[tauri::command]
fn external_apply_profile(
    state: State<'_, AppState>,
    control_scope_id: String,
    target_profile_id: String,
) -> Result<ActionResponse<ExternalControlScope>, String> {
    let profile = state
        .db
        .get_profile(&target_profile_id)
        .map_err(string_error)?;
    let scope =
        external::apply_profile_to_scope(&state, &control_scope_id, &profile).map_err(string_error)?;
    Ok(ok(
        "Applied the selected profile to the external Codex runtime scope. Running Codex surfaces may need a manual restart to pick up the new auth.",
        scope,
    ))
}

#[tauri::command]
fn wsl_detect_distros(state: State<'_, AppState>) -> Result<ActionResponse<Vec<String>>, String> {
    let distros = environment::detect_wsl_distros().map_err(string_error)?;
    state
        .db
        .record_activity("wsl", "Refreshed the available WSL distro list.")
        .map_err(string_error)?;
    Ok(ok("Detected the available WSL distros.", distros))
}

#[tauri::command]
fn wsl_sync_profile_homes(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ActionResponse<Profile>, String> {
    let profile = profiles::sync_profile_homes(&state, &profile_id).map_err(string_error)?;
    Ok(ok(
        "Synced auth and config between the profile's Windows and WSL homes.",
        profile,
    ))
}

pub fn run() {
    let state = AppState::new().expect("initialize application state");
    tauri::Builder::default()
        .manage(state)
        .setup(|app| {
            let state = app.state::<AppState>();
            let _ = state.db.record_activity(
                "startup",
                "Opened Codex Multi-Profile Manager and initialized the control-plane state.",
            );
            let _ = app
                .get_webview_window("main")
                .context("main window")
                .map(|window| window.set_title("Codex Multi-Profile Manager"));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap_state,
            profiles_import_existing,
            profiles_create,
            profiles_begin_chatgpt_login,
            profiles_switch_active,
            auth_refresh_status,
            auth_login_chatgpt,
            limits_refresh,
            limits_subscribe,
            launch_start_windows_cli,
            launch_start_wsl_cli,
            launch_start_desktop_app,
            swap_experimental_hot_swap,
            swap_force_relaunch,
            external_apply_profile,
            wsl_detect_distros,
            wsl_sync_profile_homes
        ])
        .run(tauri::generate_context!())
        .expect("run tauri application");
}
