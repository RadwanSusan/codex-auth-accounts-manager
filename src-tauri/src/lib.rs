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

use std::path::Path;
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
use crate::state::LoginProcess;

fn ok<T>(message: impl Into<String>, data: T) -> ActionResponse<T> {
    ActionResponse {
        message: message.into(),
        data,
    }
}

fn string_error(error: anyhow::Error) -> String {
    error.to_string()
}

fn stop_managed_sessions_for_profile(
    state: &AppState,
    profile_id: &str,
) -> Result<(), anyhow::Error> {
    let managed = {
        let mut sessions = state.sessions.lock().expect("lock sessions");
        let to_remove: Vec<String> = sessions
            .iter()
            .filter(|(_, managed)| managed.session.profile_id == profile_id)
            .map(|(id, _)| id.clone())
            .collect();

        to_remove
            .into_iter()
            .filter_map(|id| sessions.remove(&id))
            .collect::<Vec<_>>()
    };

    for mut session in managed {
        crate::state::terminate_child_process(&mut session.child).with_context(|| {
            format!(
                "terminate managed session {} for profile {}",
                session.session.id, profile_id
            )
        })?;
        crate::launch::remove_session_home(&session.spec.session_home_windows_path).with_context(
            || {
                format!(
                    "remove managed session home {} for profile {}",
                    session.spec.session_home_windows_path.display(),
                    profile_id
                )
            },
        )?;
    }

    Ok(())
}

fn remove_profile_home(path: &Path) -> Result<(), anyhow::Error> {
    if !path.exists() {
        return Ok(());
    }

    std::fs::remove_dir_all(path).with_context(|| format!("remove {}", path.display()))
}

fn delete_profile_with_cleanup(
    state: &AppState,
    profile_id: &str,
) -> Result<BootstrapState, anyhow::Error> {
    let profile = state.db.get_profile(profile_id)?;

    state
        .terminate_login_process(profile_id)
        .with_context(|| format!("terminate login flow for {}", profile.display_name))?;
    stop_managed_sessions_for_profile(state, profile_id)?;
    crate::launch::remove_stale_session_homes_for_profile(&state.app_root, profile_id)?;

    let windows_home = environment::manager_windows_home(&state.app_root, profile_id);
    let wsl_home = environment::manager_wsl_home_windows_path(&state.app_root, profile_id);
    remove_profile_home(&windows_home)?;
    remove_profile_home(&wsl_home)?;

    state.db.delete_profile(profile_id)?;
    state.db.record_activity(
        "import",
        &format!("Deleted profile {}.", profile.display_name),
    )?;

    state.bootstrap()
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
    let session = ManagedSession {
        id: uuid::Uuid::new_v4().to_string(),
        profile_id: profile.id.clone(),
        runtime: runtime.clone(),
        executable: "codex login".to_string(),
        cwd: None,
        args: vec!["login".to_string()],
        pid: Some(child.id()),
        started_at: chrono::Utc::now().timestamp(),
        status: models::SessionStatus::Running,
        supports_hot_swap: false,
        session_codex_home: home.to_string_lossy().to_string(),
    };

    state.register_login_process(profile.id.clone(), LoginProcess { child })?;
    state.db.record_activity(
        "login",
        &format!(
            "Started ChatGPT login flow for {} via {:?}.",
            profile.display_name, runtime
        ),
    )?;

    Ok(Some(session))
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
) -> Result<ActionResponse<models::BeginChatgptLoginResult>, String> {
    let profile =
        profiles::create_pending_login_profile(&state, workspace_id).map_err(string_error)?;

    let (message, login_started) = match start_chatgpt_login_for_profile(
        &state,
        &profile.id,
        runtime,
    ) {
        Ok(_) => (
            "Created a pending profile and started ChatGPT login.".to_string(),
            true,
        ),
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
            (
                "Created a pending profile, but login did not start. You can retry from the profile."
                    .to_string(),
                false,
            )
        }
    };

    Ok(ok(
        message,
        models::BeginChatgptLoginResult {
            profile,
            login_started,
        },
    ))
}

#[tauri::command]
fn profiles_delete(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ActionResponse<BootstrapState>, String> {
    let data = delete_profile_with_cleanup(&state, &profile_id).map_err(string_error)?;
    Ok(ok("Profile deleted.", data))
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
        let external_homes =
            external::external_home_paths_for_profile(&external_state.control_scopes, &profile.id)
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
    let scope = external::apply_profile_to_scope(&state, &control_scope_id, &profile)
        .map_err(string_error)?;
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
            profiles_delete,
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

#[cfg(test)]
mod tests {
    use super::delete_profile_with_cleanup;
    use crate::db::Database;
    use crate::environment;
    use crate::launch::SESSION_HOME_MANIFEST_FILENAME;
    use crate::models::ManagedSession;
    use crate::models::RuntimeKind;
    use crate::models::SessionStatus;
    use crate::models::StorageMode;
    use crate::profiles::create_pending_login_profile;
    use crate::state::AppState;
    use crate::state::LaunchSpec;
    use crate::state::LoginProcess;
    use crate::state::ManagedProcess;
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Mutex;
    use std::time::Duration;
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

    #[cfg(windows)]
    fn spawn_delayed_marker_writer(marker_path: &Path) -> std::process::Child {
        Command::new("cmd.exe")
            .args([
                "/C",
                &format!(
                    "ping -n 3 127.0.0.1 >NUL && echo alive>\"{}\"",
                    marker_path.display()
                ),
            ])
            .spawn()
            .expect("spawn delayed marker writer")
    }

    #[cfg(not(windows))]
    fn spawn_delayed_marker_writer(marker_path: &Path) -> std::process::Child {
        Command::new("sh")
            .args([
                "-lc",
                &format!("sleep 2 && printf alive > '{}'", marker_path.display()),
            ])
            .spawn()
            .expect("spawn delayed marker writer")
    }

    #[test]
    fn delete_profile_with_cleanup_stops_login_flow_before_removing_profile() {
        let temp = TempDir::new("delete-profile");
        let state = test_state(temp.path());
        let profile =
            create_pending_login_profile(&state, Some("workspace-a".into())).expect("profile");
        let marker_path = temp.path().join("login-marker.txt");
        let child = spawn_delayed_marker_writer(&marker_path);

        state
            .register_login_process(profile.id.clone(), LoginProcess { child })
            .expect("register login process");

        delete_profile_with_cleanup(&state, &profile.id).expect("delete profile");
        std::thread::sleep(Duration::from_secs(4));

        let windows_home = Path::new(&profile.windows_codex_home);
        let wsl_home = environment::manager_wsl_home_windows_path(temp.path(), &profile.id);

        assert!(state.db.get_profile(&profile.id).is_err());
        assert!(!windows_home.exists());
        assert!(!wsl_home.exists());
        assert!(!marker_path.exists());
        assert!(!state
            .login_processes
            .lock()
            .expect("login processes")
            .contains_key(&profile.id));
    }

    #[test]
    fn delete_profile_with_cleanup_removes_managed_session_homes() {
        let temp = TempDir::new("delete-profile-session-home");
        let state = test_state(temp.path());
        let profile =
            create_pending_login_profile(&state, Some("workspace-a".into())).expect("profile");
        let marker_path = temp.path().join("session-marker.txt");
        let child = spawn_delayed_marker_writer(&marker_path);
        let pid = child.id();
        let session_home = environment::manager_windows_home_for_session(temp.path(), "session-1");

        fs::create_dir_all(&session_home).expect("create session home");
        fs::write(session_home.join("auth.json"), "{}").expect("write session auth");

        state.sessions.lock().expect("sessions").insert(
            "session-1".into(),
            ManagedProcess {
                session: ManagedSession {
                    id: "session-1".into(),
                    profile_id: profile.id.clone(),
                    runtime: RuntimeKind::WindowsCli,
                    executable: "codex".into(),
                    cwd: None,
                    args: Vec::new(),
                    pid: Some(pid),
                    started_at: 0,
                    status: SessionStatus::Running,
                    supports_hot_swap: true,
                    session_codex_home: session_home.to_string_lossy().to_string(),
                },
                child,
                spec: LaunchSpec {
                    runtime: RuntimeKind::WindowsCli,
                    executable: "codex".into(),
                    args: Vec::new(),
                    cwd: None,
                    distro: None,
                    session_home_windows_path: session_home.clone(),
                    storage_mode: StorageMode::File,
                },
            },
        );

        delete_profile_with_cleanup(&state, &profile.id).expect("delete profile");
        std::thread::sleep(Duration::from_secs(4));

        assert!(!session_home.exists());
        assert!(!marker_path.exists());
        assert!(state
            .sessions
            .lock()
            .expect("sessions")
            .get("session-1")
            .is_none());
    }

    #[test]
    fn delete_profile_with_cleanup_removes_stale_session_homes_not_in_memory() {
        let temp = TempDir::new("delete-profile-stale-session-home");
        let state = test_state(temp.path());
        let profile =
            create_pending_login_profile(&state, Some("workspace-a".into())).expect("profile");

        let stale_windows_home = temp
            .path()
            .join("sessions")
            .join("windows")
            .join("stale-windows")
            .join("codex-home");
        let stale_wsl_home = temp
            .path()
            .join("sessions")
            .join("wsl")
            .join("stale-wsl")
            .join("codex-home");

        for session_home in [&stale_windows_home, &stale_wsl_home] {
            fs::create_dir_all(session_home).expect("create stale session home");
            fs::write(
                session_home.join(SESSION_HOME_MANIFEST_FILENAME),
                format!(r#"{{"profileId":"{}"}}"#, profile.id),
            )
            .expect("write stale session manifest");
            fs::write(session_home.join("auth.json"), "{}").expect("write stale session auth");
        }

        delete_profile_with_cleanup(&state, &profile.id).expect("delete profile");

        assert!(!stale_windows_home.exists());
        assert!(!stale_wsl_home.exists());
    }
}
