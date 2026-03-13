use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Child;
use std::sync::Mutex;

use anyhow::Result;

use crate::db::Database;
use crate::environment;
use crate::external;
use crate::models::BootstrapState;
use crate::models::ManagedSession;
use crate::models::RuntimeKind;
use crate::models::StorageMode;

#[derive(Debug, Clone)]
pub struct LaunchSpec {
    pub runtime: RuntimeKind,
    pub executable: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub distro: Option<String>,
    pub session_home_windows_path: PathBuf,
    pub storage_mode: StorageMode,
}

#[derive(Debug)]
pub struct ManagedProcess {
    pub session: ManagedSession,
    pub child: Child,
    pub spec: LaunchSpec,
}

#[derive(Debug)]
pub struct LoginProcess {
    pub child: Child,
}

#[derive(Debug)]
pub struct AppState {
    pub app_root: PathBuf,
    pub db: Database,
    pub sessions: Mutex<HashMap<String, ManagedProcess>>,
    pub login_processes: Mutex<HashMap<String, LoginProcess>>,
    pub allow_store_only_hot_swap: bool,
}

impl AppState {
    pub fn new() -> Result<Self> {
        let app_root = environment::app_data_root();
        std::fs::create_dir_all(&app_root)?;
        let db = Database::new(app_root.join("manager.sqlite3"))?;
        Ok(Self {
            app_root,
            db,
            sessions: Mutex::new(HashMap::new()),
            login_processes: Mutex::new(HashMap::new()),
            allow_store_only_hot_swap: std::env::var("CMAM_ALLOW_STORE_ONLY_HOT_SWAP")
                .map(|value| value == "1")
                .unwrap_or(false),
        })
    }

    pub fn bootstrap(&self) -> Result<BootstrapState> {
        self.prune_login_processes();
        let environment = environment::capture_environment(&self.db)?;
        let profiles = self.db.list_profiles()?;
        let external_state = external::collect_external_state(self, &profiles, &environment)?;
        Ok(BootstrapState {
            profiles,
            latest_snapshots: self.db.list_snapshots(None)?,
            environment,
            activities: self.db.list_activities(24)?,
            external_runtime_detections: external_state.detections,
            external_control_scopes: external_state.control_scopes,
            sessions: self.list_sessions(),
        })
    }

    pub fn list_sessions(&self) -> Vec<ManagedSession> {
        let mut sessions = self.sessions.lock().expect("lock sessions");
        let mut removed = Vec::new();

        for (id, process) in sessions.iter_mut() {
            if let Ok(Some(_)) = process.child.try_wait() {
                process.session.status = crate::models::SessionStatus::Exited;
                removed.push(id.clone());
            }
        }

        let values = sessions
            .values()
            .map(|entry| entry.session.clone())
            .collect();
        for id in removed {
            if let Some(process) = sessions.remove(&id) {
                let _ = crate::launch::remove_session_home(&process.spec.session_home_windows_path);
            }
        }
        values
    }

    pub fn register_login_process(&self, profile_id: String, process: LoginProcess) -> Result<()> {
        let previous = {
            let mut login_processes = self.login_processes.lock().expect("lock login processes");
            login_processes.insert(profile_id, process)
        };

        if let Some(mut previous) = previous {
            terminate_child_process(&mut previous.child)?;
        }

        Ok(())
    }

    pub fn terminate_login_process(&self, profile_id: &str) -> Result<bool> {
        let process = {
            self.login_processes
                .lock()
                .expect("lock login processes")
                .remove(profile_id)
        };

        if let Some(mut process) = process {
            terminate_child_process(&mut process.child)?;
            return Ok(true);
        }

        Ok(false)
    }

    fn prune_login_processes(&self) {
        let mut login_processes = self.login_processes.lock().expect("lock login processes");
        let mut removed = Vec::new();

        for (profile_id, process) in login_processes.iter_mut() {
            if let Ok(Some(_)) = process.child.try_wait() {
                removed.push(profile_id.clone());
            }
        }

        for profile_id in removed {
            login_processes.remove(&profile_id);
        }
    }
}

pub fn terminate_child_process(child: &mut Child) -> Result<()> {
    if child.try_wait()?.is_some() {
        return Ok(());
    }

    match child.kill() {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {}
        Err(error) => return Err(error.into()),
    }

    match child.wait() {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::AppState;
    use super::LaunchSpec;
    use super::ManagedProcess;
    use crate::db::Database;
    use crate::environment;
    use crate::models::ManagedSession;
    use crate::models::RuntimeKind;
    use crate::models::SessionStatus;
    use crate::models::StorageMode;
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
    fn spawn_exiting_child() -> std::process::Child {
        Command::new("cmd.exe")
            .args(["/C", "exit 0"])
            .spawn()
            .expect("spawn child")
    }

    #[cfg(not(windows))]
    fn spawn_exiting_child() -> std::process::Child {
        Command::new("sh")
            .args(["-lc", "exit 0"])
            .spawn()
            .expect("spawn child")
    }

    #[test]
    fn list_sessions_removes_session_home_after_process_exit() {
        let temp = TempDir::new("state-list-sessions");
        let state = test_state(temp.path());
        let session_home = environment::manager_windows_home_for_session(temp.path(), "session-1");
        fs::create_dir_all(&session_home).expect("create session home");
        fs::write(session_home.join("auth.json"), "{}").expect("write auth");

        let child = spawn_exiting_child();

        state.sessions.lock().expect("sessions").insert(
            "session-1".into(),
            ManagedProcess {
                session: ManagedSession {
                    id: "session-1".into(),
                    profile_id: "profile-1".into(),
                    runtime: RuntimeKind::WindowsCli,
                    executable: "codex".into(),
                    cwd: None,
                    args: Vec::new(),
                    pid: None,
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

        let mut sessions = Vec::new();
        for _ in 0..20 {
            sessions = state.list_sessions();
            if sessions.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }

        assert!(sessions.is_empty());
        assert!(!session_home.exists());
    }
}
