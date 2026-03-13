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
    pub session_home_display: String,
    pub storage_mode: StorageMode,
}

#[derive(Debug)]
pub struct ManagedProcess {
    pub session: ManagedSession,
    pub child: Child,
    pub spec: LaunchSpec,
}

#[derive(Debug)]
pub struct AppState {
    pub app_root: PathBuf,
    pub db: Database,
    pub sessions: Mutex<HashMap<String, ManagedProcess>>,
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
            allow_store_only_hot_swap: std::env::var("CMAM_ALLOW_STORE_ONLY_HOT_SWAP")
                .map(|value| value == "1")
                .unwrap_or(false),
        })
    }

    pub fn bootstrap(&self) -> Result<BootstrapState> {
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
            sessions.remove(&id);
        }
        values
    }
}
