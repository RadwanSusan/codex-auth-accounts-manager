use anyhow::anyhow;
use anyhow::Context;
use anyhow::Result;

use crate::auth;
use crate::environment;
use crate::launch;
use crate::models::ManagedSession;
use crate::models::Profile;
use crate::models::RuntimeKind;
use crate::models::SessionStatus;
use crate::state::AppState;

pub fn experimental_hot_swap(
    state: &AppState,
    session_id: &str,
    target_profile: &Profile,
) -> Result<ManagedSession> {
    let payload =
        target_auth_for_runtime(state, target_profile, session_runtime(state, session_id)?)?
            .ok_or_else(|| {
                anyhow!("Target profile does not have auth to apply for this runtime")
            })?;

    {
        let mut sessions = state.sessions.lock().expect("lock sessions");
        let process = sessions
            .get_mut(session_id)
            .with_context(|| format!("Managed session {session_id} was not found"))?;
        process.session.status = SessionStatus::Paused;
        auth::write_auth(
            &process.spec.session_home_windows_path,
            process.spec.storage_mode.clone(),
            &payload,
        )?;

        if state.allow_store_only_hot_swap {
            process.session.profile_id = target_profile.id.clone();
            process.session.status = SessionStatus::Running;
            state.db.record_activity(
                "hotSwap",
                &format!(
                    "Store-only hot swap succeeded for session {} onto {}.",
                    session_id, target_profile.display_name
                ),
            )?;
            return Ok(process.session.clone());
        }
    }

    state.db.record_activity(
        "hotSwap",
        &format!(
            "Hot swap for session {} could not be validated live. Falling back to controlled relaunch onto {}.",
            session_id, target_profile.display_name
        ),
    )?;
    force_relaunch(state, session_id, target_profile)
}

pub fn force_relaunch(
    state: &AppState,
    session_id: &str,
    target_profile: &Profile,
) -> Result<ManagedSession> {
    state.db.record_activity(
        "relaunch",
        &format!(
            "Relaunching session {} under profile {}.",
            session_id, target_profile.display_name
        ),
    )?;
    launch::relaunch_managed_session(state, session_id, target_profile)
}

fn session_runtime(state: &AppState, session_id: &str) -> Result<RuntimeKind> {
    let sessions = state.sessions.lock().expect("lock sessions");
    let process = sessions
        .get(session_id)
        .with_context(|| format!("Managed session {session_id} was not found"))?;
    Ok(process.spec.runtime.clone())
}

fn target_auth_for_runtime(
    state: &AppState,
    target_profile: &Profile,
    runtime: RuntimeKind,
) -> Result<Option<crate::models::AuthPayload>> {
    match runtime {
        RuntimeKind::WindowsCli | RuntimeKind::DesktopApp => auth::read_auth(
            &environment::manager_windows_home(&state.app_root, &target_profile.id),
            target_profile.windows_storage_mode.clone(),
        ),
        RuntimeKind::WslCli => auth::read_auth(
            &environment::manager_wsl_home_windows_path(&state.app_root, &target_profile.id),
            target_profile.wsl_storage_mode.clone(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::experimental_hot_swap;
    use crate::auth::read_auth;
    use crate::auth::write_auth;
    use crate::db::Database;
    use crate::environment;
    use crate::launch::clone_codex_home;
    use crate::models::AuthPayload;
    use crate::models::ManagedSession;
    use crate::models::Profile;
    use crate::models::RuntimeKind;
    use crate::models::SessionStatus;
    use crate::models::StorageMode;
    use crate::state::AppState;
    use crate::state::LaunchSpec;
    use crate::state::ManagedProcess;
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;
    use std::process::Command;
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

    fn test_state(root: &Path, allow_store_only_hot_swap: bool) -> AppState {
        AppState {
            app_root: root.to_path_buf(),
            db: Database::new(root.join("manager.sqlite3")).expect("db"),
            sessions: Mutex::new(HashMap::new()),
            allow_store_only_hot_swap,
        }
    }

    fn profile(root: &Path, id: &str, name: &str) -> Profile {
        Profile {
            id: id.into(),
            display_name: name.into(),
            chatgpt_account_id: Some(format!("acct-{id}")),
            plan_type: Some("pro".into()),
            windows_codex_home: environment::manager_windows_home(root, id)
                .to_string_lossy()
                .to_string(),
            wsl_codex_home: "/home/test/.codex".into(),
            windows_storage_mode: StorageMode::File,
            wsl_storage_mode: StorageMode::File,
            workspace_id: None,
            is_limited: false,
            last_snapshot_at: None,
            is_active: id == "profile-a",
        }
    }

    fn auth(account: &str) -> AuthPayload {
        AuthPayload {
            auth_mode: Some("chatgpt".into()),
            openai_api_key: None,
            id_token: Some(format!("id-{account}")),
            access_token: Some(format!("access-{account}")),
            refresh_token: Some(format!("refresh-{account}")),
            account_id: Some(account.into()),
            last_refresh: Some("2026-03-13T00:00:00Z".into()),
        }
    }

    fn sleeper() -> std::process::Child {
        Command::new("cmd.exe")
            .args(["/C", "ping", "-n", "5", "127.0.0.1"])
            .spawn()
            .expect("spawn sleeper")
    }

    #[test]
    fn store_only_hot_swap_rewrites_session_auth_and_profile() {
        let temp = TempDir::new("swap-store-only");
        let state = test_state(temp.path(), true);
        let source_profile = profile(temp.path(), "profile-a", "Profile A");
        let target_profile = profile(temp.path(), "profile-b", "Profile B");
        state.db.upsert_profile(&source_profile).expect("profile a");
        state.db.upsert_profile(&target_profile).expect("profile b");

        let target_home = environment::manager_windows_home(temp.path(), &target_profile.id);
        fs::create_dir_all(&target_home).expect("target home");
        write_auth(&target_home, StorageMode::File, &auth("acct-b")).expect("target auth");

        let session_home = environment::manager_windows_home_for_session(temp.path(), "session-1");
        fs::create_dir_all(&session_home).expect("session home");
        write_auth(&session_home, StorageMode::File, &auth("acct-a")).expect("session auth");

        let child = sleeper();
        let pid = child.id();
        state.sessions.lock().expect("sessions").insert(
            "session-1".into(),
            ManagedProcess {
                session: ManagedSession {
                    id: "session-1".into(),
                    profile_id: source_profile.id.clone(),
                    runtime: RuntimeKind::WindowsCli,
                    executable: "cmd.exe".into(),
                    cwd: None,
                    args: vec!["/C".into(), "exit".into()],
                    pid: Some(pid),
                    started_at: 1772866969,
                    status: SessionStatus::Running,
                    supports_hot_swap: true,
                    session_codex_home: session_home.to_string_lossy().to_string(),
                },
                child,
                spec: LaunchSpec {
                    runtime: RuntimeKind::WindowsCli,
                    executable: "cmd.exe".into(),
                    args: vec!["/C".into(), "exit".into()],
                    cwd: None,
                    distro: None,
                    session_home_windows_path: session_home.clone(),
                    session_home_display: session_home.to_string_lossy().to_string(),
                    storage_mode: StorageMode::File,
                },
            },
        );

        let updated =
            experimental_hot_swap(&state, "session-1", &target_profile).expect("hot swap");

        assert_eq!(updated.profile_id, target_profile.id);
        assert_eq!(updated.status, SessionStatus::Running);
        let session_auth = read_auth(&session_home, StorageMode::File)
            .expect("read session auth")
            .expect("session auth exists");
        assert_eq!(session_auth.account_id.as_deref(), Some("acct-b"));
        let process = { state.sessions.lock().expect("sessions").remove("session-1") };
        if let Some(mut process) = process {
            let _ = process.child.kill();
            let _ = process.child.wait();
        }
    }

    #[test]
    fn fallback_hot_swap_relaunches_with_target_profile_auth() {
        let temp = TempDir::new("swap-relaunch");
        let state = test_state(temp.path(), false);
        let source_profile = profile(temp.path(), "profile-a", "Profile A");
        let target_profile = profile(temp.path(), "profile-b", "Profile B");
        state.db.upsert_profile(&source_profile).expect("profile a");
        state.db.upsert_profile(&target_profile).expect("profile b");

        let target_home = environment::manager_windows_home(temp.path(), &target_profile.id);
        fs::create_dir_all(&target_home).expect("target home");
        write_auth(&target_home, StorageMode::File, &auth("acct-b")).expect("target auth");

        let source_home = environment::manager_windows_home(temp.path(), &source_profile.id);
        fs::create_dir_all(&source_home).expect("source home");
        write_auth(&source_home, StorageMode::File, &auth("acct-a")).expect("source auth");

        let session_home = environment::manager_windows_home_for_session(temp.path(), "session-2");
        clone_codex_home(&source_home, &session_home).expect("clone home");

        let child = sleeper();
        let pid = child.id();
        state.sessions.lock().expect("sessions").insert(
            "session-2".into(),
            ManagedProcess {
                session: ManagedSession {
                    id: "session-2".into(),
                    profile_id: source_profile.id.clone(),
                    runtime: RuntimeKind::DesktopApp,
                    executable: "cmd.exe".into(),
                    cwd: None,
                    args: vec!["/C".into(), "exit".into()],
                    pid: Some(pid),
                    started_at: 1772866969,
                    status: SessionStatus::Running,
                    supports_hot_swap: true,
                    session_codex_home: session_home.to_string_lossy().to_string(),
                },
                child,
                spec: LaunchSpec {
                    runtime: RuntimeKind::DesktopApp,
                    executable: "cmd.exe".into(),
                    args: vec!["/C".into(), "exit".into()],
                    cwd: None,
                    distro: None,
                    session_home_windows_path: session_home.clone(),
                    session_home_display: session_home.to_string_lossy().to_string(),
                    storage_mode: StorageMode::File,
                },
            },
        );

        let updated =
            experimental_hot_swap(&state, "session-2", &target_profile).expect("hot swap");

        assert_eq!(updated.id, "session-2");
        assert_eq!(updated.profile_id, target_profile.id);
        let relaunched_auth = read_auth(
            &environment::manager_windows_home_for_session(temp.path(), "session-2"),
            StorageMode::File,
        )
        .expect("read relaunched auth")
        .expect("relaunch auth exists");
        assert_eq!(relaunched_auth.account_id.as_deref(), Some("acct-b"));

        let process = { state.sessions.lock().expect("sessions").remove("session-2") };
        if let Some(mut process) = process {
            let _ = process.child.kill();
            let _ = process.child.wait();
        }
    }
}
