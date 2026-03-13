use serde::Deserialize;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StorageMode {
    File,
    Keyring,
    Auto,
    Ephemeral,
    Unsupported,
}

impl StorageMode {
    pub fn as_config_value(&self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Keyring => "keyring",
            Self::Auto => "auto",
            Self::Ephemeral => "ephemeral",
            Self::Unsupported => "unsupported",
        }
    }

    pub fn from_config_value(value: &str) -> Self {
        match value.trim().trim_matches('"') {
            "file" => Self::File,
            "keyring" => Self::Keyring,
            "auto" => Self::Auto,
            "ephemeral" => Self::Ephemeral,
            _ => Self::Unsupported,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeKind {
    WindowsCli,
    WslCli,
    DesktopApp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SnapshotSource {
    AppServer,
    SessionJsonl,
    LogsSqlite,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SessionStatus {
    Running,
    Paused,
    Relaunching,
    Exited,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ExternalControlScopeKind {
    WindowsHome,
    WslDistroHome,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub display_name: String,
    pub chatgpt_account_id: Option<String>,
    pub plan_type: Option<String>,
    pub windows_codex_home: String,
    pub wsl_codex_home: String,
    pub windows_storage_mode: StorageMode,
    pub wsl_storage_mode: StorageMode,
    pub workspace_id: Option<String>,
    pub is_limited: bool,
    pub last_snapshot_at: Option<i64>,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitSnapshotRecord {
    pub profile_id: String,
    pub limit_id: String,
    pub plan_type: Option<String>,
    pub primary_used_percent: Option<f64>,
    pub primary_window_mins: Option<i64>,
    pub primary_resets_at: Option<i64>,
    pub secondary_used_percent: Option<f64>,
    pub secondary_window_mins: Option<i64>,
    pub secondary_resets_at: Option<i64>,
    pub source: SnapshotSource,
    pub captured_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedExecutable {
    pub kind: String,
    pub path: Option<String>,
    pub status: String,
    pub note: String,
    pub detected_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentSnapshot {
    pub app_data_root: String,
    pub windows_default_codex_home: Option<String>,
    pub wsl_default_codex_home: Option<String>,
    pub available_distros: Vec<String>,
    pub detected_executables: Vec<DetectedExecutable>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: String,
    pub kind: String,
    pub message: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedSession {
    pub id: String,
    pub profile_id: String,
    pub runtime: RuntimeKind,
    pub executable: String,
    pub cwd: Option<String>,
    pub args: Vec<String>,
    pub pid: Option<u32>,
    pub started_at: i64,
    pub status: SessionStatus,
    pub supports_hot_swap: bool,
    pub session_codex_home: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalProcessInfo {
    pub pid: Option<u32>,
    pub name: String,
    pub command_line: Option<String>,
    pub executable_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalRuntimeDetection {
    pub id: String,
    pub label: String,
    pub runtime_kind: RuntimeKind,
    pub distro_name: Option<String>,
    pub installation_status: String,
    pub processes: Vec<ExternalProcessInfo>,
    pub observed_home: Option<String>,
    pub observed_account_id: Option<String>,
    pub matched_profile_id: Option<String>,
    pub control_scope_id: Option<String>,
    pub warnings: Vec<String>,
    pub last_seen_at: Option<i64>,
    pub can_apply_profile: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalControlScope {
    pub id: String,
    pub kind: ExternalControlScopeKind,
    pub home_path: String,
    pub shared_across_runtimes: Vec<RuntimeKind>,
    pub observed_account_id: Option<String>,
    pub matched_profile_id: Option<String>,
    pub process_count: usize,
    pub supports_live_apply: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub profiles: Vec<Profile>,
    pub latest_snapshots: Vec<RateLimitSnapshotRecord>,
    pub environment: EnvironmentSnapshot,
    pub activities: Vec<ActivityEntry>,
    pub external_runtime_detections: Vec<ExternalRuntimeDetection>,
    pub external_control_scopes: Vec<ExternalControlScope>,
    pub sessions: Vec<ManagedSession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionResponse<T> {
    pub message: String,
    pub data: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeginChatgptLoginResult {
    pub profile: Profile,
    pub login_started: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AuthPayload {
    pub auth_mode: Option<String>,
    pub openai_api_key: Option<String>,
    pub id_token: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub account_id: Option<String>,
    pub last_refresh: Option<String>,
}
