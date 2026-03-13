use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::time::SystemTime;

use anyhow::Context;
use anyhow::Result;
use chrono::Utc;
use serde::Deserialize;
use serde_json::Value;
use walkdir::WalkDir;

use crate::auth;
use crate::environment;
use crate::models::AuthPayload;
use crate::models::EnvironmentSnapshot;
use crate::models::ExternalControlScope;
use crate::models::ExternalControlScopeKind;
use crate::models::ExternalProcessInfo;
use crate::models::ExternalRuntimeDetection;
use crate::models::Profile;
use crate::models::RuntimeKind;
use crate::models::StorageMode;
use crate::profiles;
use crate::state::AppState;

const WINDOWS_SCOPE_ID: &str = "windows-home";
const WSL_SCOPE_PREFIX: &str = "wsl-home:";

pub struct ExternalState {
    pub detections: Vec<ExternalRuntimeDetection>,
    pub control_scopes: Vec<ExternalControlScope>,
}

#[derive(Debug, Clone)]
struct ResolvedControlScope {
    id: String,
    kind: ExternalControlScopeKind,
    home_path_display: String,
    home_path_windows: PathBuf,
    shared_across_runtimes: Vec<RuntimeKind>,
    supports_live_apply: bool,
}

#[derive(Debug, Clone)]
struct ScopeObservation {
    observed_account_id: Option<String>,
    matched_profile_id: Option<String>,
    warnings: Vec<String>,
    last_seen_at: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WindowsProcessRecord {
    process_id: Option<u32>,
    name: Option<String>,
    executable_path: Option<String>,
    command_line: Option<String>,
}

pub fn collect_external_state(
    _state: &AppState,
    profiles: &[Profile],
    environment: &EnvironmentSnapshot,
) -> Result<ExternalState> {
    let now = Utc::now().timestamp();
    let (windows_processes, windows_process_warning) = match read_windows_processes() {
        Ok(processes) => (processes, None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };

    let windows_cli_processes = filter_windows_cli_processes(&windows_processes);
    let desktop_processes = filter_desktop_processes(&windows_processes);
    let windows_cli_runtime_warnings = active_process_warnings(&windows_cli_processes);
    let desktop_runtime_warnings = active_process_warnings(&desktop_processes);

    let mut control_scopes = Vec::new();
    let mut scope_observations = HashMap::new();

    if let Some(scope) = resolve_windows_scope() {
        let observation = inspect_scope(&scope, profiles)?;
        scope_observations.insert(scope.id.clone(), observation);
        control_scopes.push(ExternalControlScope {
            id: scope.id.clone(),
            kind: scope.kind.clone(),
            home_path: scope.home_path_display.clone(),
            shared_across_runtimes: scope.shared_across_runtimes.clone(),
            observed_account_id: scope_observations[&scope.id].observed_account_id.clone(),
            matched_profile_id: scope_observations[&scope.id].matched_profile_id.clone(),
            process_count: 0,
            supports_live_apply: scope.supports_live_apply,
        });
    }

    let mut wsl_detections = Vec::new();
    for distro in &environment.available_distros {
        if !environment::command_exists_in_wsl_distro(Some(distro), "codex").unwrap_or(false) {
            continue;
        }

        let Some(scope) = resolve_wsl_scope(distro)? else {
            continue;
        };

        let observation = inspect_scope(&scope, profiles)?;
        scope_observations.insert(scope.id.clone(), observation.clone());
        control_scopes.push(ExternalControlScope {
            id: scope.id.clone(),
            kind: scope.kind.clone(),
            home_path: scope.home_path_display.clone(),
            shared_across_runtimes: scope.shared_across_runtimes.clone(),
            observed_account_id: observation.observed_account_id.clone(),
            matched_profile_id: observation.matched_profile_id.clone(),
            process_count: 0,
            supports_live_apply: scope.supports_live_apply,
        });

        let processes = match list_wsl_codex_processes(distro) {
            Ok(processes) => processes,
            Err(_) => Vec::new(),
        };
        let has_live_processes = !processes.is_empty();
        let mut warnings = observation.warnings.clone();
        warnings.extend(shared_scope_warnings(RuntimeKind::WslCli, &scope));
        warnings.extend(unmanaged_account_warnings(&observation));
        warnings.extend(active_process_warnings(&processes));

        wsl_detections.push(ExternalRuntimeDetection {
            id: scope.id.clone(),
            label: format!("WSL · {distro}"),
            runtime_kind: RuntimeKind::WslCli,
            distro_name: Some(distro.clone()),
            installation_status: "detected".to_string(),
            processes,
            observed_home: Some(scope.home_path_display.clone()),
            observed_account_id: observation.observed_account_id.clone(),
            matched_profile_id: observation.matched_profile_id.clone(),
            control_scope_id: Some(scope.id.clone()),
            warnings,
            last_seen_at: runtime_last_seen(observation.last_seen_at, now, has_live_processes),
            can_apply_profile: scope.supports_live_apply,
        });
    }

    let windows_scope = resolve_windows_scope();
    let windows_observation = windows_scope
        .as_ref()
        .and_then(|scope| scope_observations.get(&scope.id))
        .cloned();
    let has_live_windows_cli = !windows_cli_processes.is_empty();
    let has_live_desktop = !desktop_processes.is_empty();
    let windows_executable = runtime_installation_status(environment, RuntimeKind::WindowsCli);
    let desktop_executable = runtime_installation_status(environment, RuntimeKind::DesktopApp);

    let mut detections = vec![
        ExternalRuntimeDetection {
            id: "windowsCli".to_string(),
            label: "Windows CLI".to_string(),
            runtime_kind: RuntimeKind::WindowsCli,
            distro_name: None,
            installation_status: windows_executable.to_string(),
            processes: windows_cli_processes,
            observed_home: windows_scope
                .as_ref()
                .map(|scope| scope.home_path_display.clone()),
            observed_account_id: windows_observation
                .as_ref()
                .and_then(|entry| entry.observed_account_id.clone()),
            matched_profile_id: windows_observation
                .as_ref()
                .and_then(|entry| entry.matched_profile_id.clone()),
            control_scope_id: windows_scope.as_ref().map(|scope| scope.id.clone()),
            warnings: build_runtime_warnings(
                RuntimeKind::WindowsCli,
                windows_scope.as_ref(),
                windows_observation.as_ref(),
                windows_process_warning.as_deref(),
                &windows_cli_runtime_warnings,
            ),
            last_seen_at: runtime_last_seen(
                windows_observation
                    .as_ref()
                    .and_then(|entry| entry.last_seen_at),
                now,
                has_live_windows_cli,
            ),
            can_apply_profile: windows_scope
                .as_ref()
                .map(|scope| scope.supports_live_apply)
                .unwrap_or(false),
        },
        ExternalRuntimeDetection {
            id: "desktopApp".to_string(),
            label: "Desktop app".to_string(),
            runtime_kind: RuntimeKind::DesktopApp,
            distro_name: None,
            installation_status: desktop_executable.to_string(),
            processes: desktop_processes,
            observed_home: windows_scope
                .as_ref()
                .map(|scope| scope.home_path_display.clone()),
            observed_account_id: windows_observation
                .as_ref()
                .and_then(|entry| entry.observed_account_id.clone()),
            matched_profile_id: windows_observation
                .as_ref()
                .and_then(|entry| entry.matched_profile_id.clone()),
            control_scope_id: windows_scope.as_ref().map(|scope| scope.id.clone()),
            warnings: build_runtime_warnings(
                RuntimeKind::DesktopApp,
                windows_scope.as_ref(),
                windows_observation.as_ref(),
                windows_process_warning.as_deref(),
                &desktop_runtime_warnings,
            ),
            last_seen_at: runtime_last_seen(
                windows_observation
                    .as_ref()
                    .and_then(|entry| entry.last_seen_at),
                now,
                has_live_desktop,
            ),
            can_apply_profile: windows_scope
                .as_ref()
                .map(|scope| scope.supports_live_apply)
                .unwrap_or(false),
        },
    ];

    if wsl_detections.is_empty() {
        let status = runtime_installation_status(environment, RuntimeKind::WslCli).to_string();
        let mut warnings = Vec::new();
        if environment.available_distros.is_empty() {
            warnings.push("No WSL distros were detected on this machine.".to_string());
        } else {
            warnings.push(
                "No detected WSL distro currently exposes the Codex CLI on its PATH.".to_string(),
            );
        }

        detections.push(ExternalRuntimeDetection {
            id: "wslCli".to_string(),
            label: "WSL CLI".to_string(),
            runtime_kind: RuntimeKind::WslCli,
            distro_name: None,
            installation_status: status,
            processes: Vec::new(),
            observed_home: None,
            observed_account_id: None,
            matched_profile_id: None,
            control_scope_id: None,
            warnings,
            last_seen_at: None,
            can_apply_profile: false,
        });
    } else {
        detections.extend(wsl_detections);
    }

    apply_process_counts(&mut control_scopes, &detections);

    Ok(ExternalState {
        detections,
        control_scopes,
    })
}

pub fn apply_profile_to_scope(
    state: &AppState,
    control_scope_id: &str,
    target_profile: &Profile,
) -> Result<ExternalControlScope> {
    let target_profile = profiles::sync_profile_homes(state, &target_profile.id)?;
    let scope = resolve_control_scope(control_scope_id)?;
    let payload = payload_for_scope(state, &target_profile, &scope)?.ok_or_else(|| {
        anyhow::anyhow!("Target profile does not have auth available for this external runtime")
    })?;

    write_payload_to_scope(&scope, &target_profile, &payload)?;
    state.db.record_activity(
        "external",
        &format!(
            "Applied {} to external runtime scope {}. Running Codex surfaces using this home may need a manual restart.",
            target_profile.display_name, scope.home_path_display
        ),
    )?;

    let profiles = state.db.list_profiles()?;
    let environment = environment::capture_environment(&state.db)?;
    let external_state = collect_external_state(state, &profiles, &environment)?;

    external_state
        .control_scopes
        .into_iter()
        .find(|scope| scope.id == control_scope_id)
        .with_context(|| {
            format!("external control scope {control_scope_id} was not found after apply")
        })
}

pub fn external_home_paths_for_profile(
    control_scopes: &[ExternalControlScope],
    profile_id: &str,
) -> Result<Vec<PathBuf>> {
    let mut homes = Vec::new();
    for scope in control_scopes {
        if scope.matched_profile_id.as_deref() != Some(profile_id) {
            continue;
        }

        let resolved = resolve_control_scope(&scope.id)?;
        homes.push(resolved.home_path_windows);
    }

    Ok(homes)
}

fn runtime_installation_status(environment: &EnvironmentSnapshot, runtime: RuntimeKind) -> &str {
    let kind = match runtime {
        RuntimeKind::WindowsCli => "windowsCli",
        RuntimeKind::WslCli => "wslCli",
        RuntimeKind::DesktopApp => "desktopApp",
    };

    environment
        .detected_executables
        .iter()
        .find(|entry| entry.kind == kind)
        .map(|entry| entry.status.as_str())
        .unwrap_or("missing")
}

fn runtime_last_seen(last_seen_at: Option<i64>, now: i64, has_live_processes: bool) -> Option<i64> {
    if has_live_processes {
        Some(now)
    } else {
        last_seen_at
    }
}

fn build_runtime_warnings(
    runtime: RuntimeKind,
    scope: Option<&ResolvedControlScope>,
    observation: Option<&ScopeObservation>,
    process_warning: Option<&str>,
    extra: &[String],
) -> Vec<String> {
    let mut warnings = Vec::new();

    if let Some(scope) = scope {
        warnings.extend(shared_scope_warnings(runtime, scope));
    } else {
        warnings.push("No external Codex home was observed for this runtime.".to_string());
    }

    if let Some(observation) = observation {
        warnings.extend(observation.warnings.clone());
        warnings.extend(unmanaged_account_warnings(observation));
    }

    if let Some(process_warning) = process_warning {
        warnings.push(format!(
            "Runtime process discovery fell back to install-only detection: {process_warning}"
        ));
    }

    warnings.extend(extra.to_vec());
    warnings
}

fn shared_scope_warnings(runtime: RuntimeKind, scope: &ResolvedControlScope) -> Vec<String> {
    if scope.shared_across_runtimes.len() <= 1 {
        return Vec::new();
    }

    let peers = scope
        .shared_across_runtimes
        .iter()
        .filter(|candidate| **candidate != runtime)
        .map(runtime_label)
        .collect::<Vec<_>>();

    if peers.is_empty() {
        return Vec::new();
    }

    vec![format!(
        "Applying a profile here may also affect {} because they share the same external Codex home.",
        peers.join(" and ")
    )]
}

fn unmanaged_account_warnings(observation: &ScopeObservation) -> Vec<String> {
    if observation.observed_account_id.is_some() && observation.matched_profile_id.is_none() {
        return vec![
            "Observed external auth is not matched to any managed profile. Import existing homes if you want that account tracked explicitly."
                .to_string(),
        ];
    }

    Vec::new()
}

fn active_process_warnings(processes: &[ExternalProcessInfo]) -> Vec<String> {
    if processes.is_empty() {
        return Vec::new();
    }

    vec![
        "Running Codex surfaces may need a manual restart before they pick up a newly applied profile."
            .to_string(),
    ]
}

fn apply_process_counts(
    control_scopes: &mut [ExternalControlScope],
    detections: &[ExternalRuntimeDetection],
) {
    let mut counts = HashMap::new();
    for detection in detections {
        if let Some(scope_id) = detection.control_scope_id.as_ref() {
            *counts.entry(scope_id.clone()).or_insert(0) += detection.processes.len();
        }
    }

    for scope in control_scopes {
        scope.process_count = counts.get(&scope.id).copied().unwrap_or(0);
    }
}

fn inspect_scope(scope: &ResolvedControlScope, profiles: &[Profile]) -> Result<ScopeObservation> {
    let config_path = scope.home_path_windows.join("config.toml");
    let config = fs::read_to_string(&config_path).unwrap_or_default();
    let storage_mode = auth::config_storage_mode(&config);
    let payload = match scope.kind {
        ExternalControlScopeKind::WindowsHome => {
            auth::read_auth(&scope.home_path_windows, storage_mode.clone())?
        }
        ExternalControlScopeKind::WslDistroHome => {
            if matches!(storage_mode, StorageMode::Keyring) {
                None
            } else {
                let auth_path = auth::auth_file_path(&scope.home_path_windows);
                if auth_path.exists() {
                    let raw = fs::read_to_string(auth_path)?;
                    auth::parse_auth_json(&raw)?
                } else {
                    None
                }
            }
        }
    };

    let mut warnings = Vec::new();
    if matches!(scope.kind, ExternalControlScopeKind::WslDistroHome)
        && matches!(storage_mode, StorageMode::Keyring)
    {
        warnings.push(
            "This WSL Codex home is configured for keyring storage, so account state cannot be read or controlled reliably from Windows."
                .to_string(),
        );
    }

    let observed_account_id = payload.as_ref().and_then(|entry| entry.account_id.clone());
    let matched_profile_id = match_profile_id(profiles, observed_account_id.as_deref());

    Ok(ScopeObservation {
        observed_account_id,
        matched_profile_id,
        warnings,
        last_seen_at: latest_activity_timestamp(&scope.home_path_windows),
    })
}

fn payload_for_scope(
    state: &AppState,
    target_profile: &Profile,
    scope: &ResolvedControlScope,
) -> Result<Option<AuthPayload>> {
    match scope.kind {
        ExternalControlScopeKind::WindowsHome => auth::read_auth(
            &environment::manager_windows_home(&state.app_root, &target_profile.id),
            target_profile.windows_storage_mode.clone(),
        ),
        ExternalControlScopeKind::WslDistroHome => auth::read_auth(
            &environment::manager_wsl_home_windows_path(&state.app_root, &target_profile.id),
            StorageMode::File,
        ),
    }
}

fn write_payload_to_scope(
    scope: &ResolvedControlScope,
    target_profile: &Profile,
    payload: &AuthPayload,
) -> Result<()> {
    let config =
        fs::read_to_string(scope.home_path_windows.join("config.toml")).unwrap_or_default();
    let previous_mode = auth::config_storage_mode(&config);
    let target_storage_mode = match scope.kind {
        ExternalControlScopeKind::WindowsHome => StorageMode::File,
        ExternalControlScopeKind::WslDistroHome => StorageMode::File,
    };

    auth::write_auth(
        &scope.home_path_windows,
        target_storage_mode.clone(),
        payload,
    )?;
    auth::write_external_config(
        &scope.home_path_windows,
        target_storage_mode,
        target_profile.workspace_id.as_deref(),
    )?;

    if matches!(scope.kind, ExternalControlScopeKind::WindowsHome)
        && matches!(previous_mode, StorageMode::Keyring)
    {
        let _ = auth::delete_auth(&scope.home_path_windows, previous_mode);
    }

    Ok(())
}

fn resolve_control_scope(control_scope_id: &str) -> Result<ResolvedControlScope> {
    if control_scope_id == WINDOWS_SCOPE_ID {
        return resolve_windows_scope()
            .with_context(|| "Windows external Codex home was not detected".to_string());
    }

    if let Some(distro) = control_scope_id.strip_prefix(WSL_SCOPE_PREFIX) {
        return resolve_wsl_scope(distro)?
            .with_context(|| format!("WSL external Codex home for {distro} was not detected"));
    }

    Err(anyhow::anyhow!(
        "Unknown external control scope {control_scope_id}"
    ))
}

fn resolve_windows_scope() -> Option<ResolvedControlScope> {
    let home = environment::windows_default_codex_home()?;
    Some(ResolvedControlScope {
        id: WINDOWS_SCOPE_ID.to_string(),
        kind: ExternalControlScopeKind::WindowsHome,
        home_path_display: home.to_string_lossy().to_string(),
        home_path_windows: home,
        shared_across_runtimes: vec![RuntimeKind::WindowsCli, RuntimeKind::DesktopApp],
        supports_live_apply: true,
    })
}

fn resolve_wsl_scope(distro: &str) -> Result<Option<ResolvedControlScope>> {
    let Some(home_linux) = environment::detect_wsl_codex_home_for_distro(distro)? else {
        return Ok(None);
    };

    Ok(Some(ResolvedControlScope {
        id: format!("{WSL_SCOPE_PREFIX}{distro}"),
        kind: ExternalControlScopeKind::WslDistroHome,
        home_path_display: home_linux.clone(),
        home_path_windows: environment::wsl_linux_path_to_windows_unc(distro, &home_linux),
        shared_across_runtimes: vec![RuntimeKind::WslCli],
        supports_live_apply: true,
    }))
}

fn latest_activity_timestamp(home: &Path) -> Option<i64> {
    let mut newest = Vec::new();
    for candidate in [
        home.join("auth.json"),
        home.join("config.toml"),
        home.join("logs_1.sqlite"),
        home.join("state_5.sqlite"),
        home.join("sqlite").join("logs_1.sqlite"),
    ] {
        if let Some(timestamp) = modified_at(&candidate) {
            newest.push(timestamp);
        }
    }

    let sessions_root = home.join("sessions");
    if sessions_root.exists() {
        for entry in WalkDir::new(&sessions_root)
            .into_iter()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_file())
        {
            if let Some(timestamp) = modified_at(entry.path()) {
                newest.push(timestamp);
            }
        }
    }

    newest.into_iter().max()
}

fn modified_at(path: &Path) -> Option<i64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    system_time_to_unix(modified)
}

fn system_time_to_unix(time: SystemTime) -> Option<i64> {
    let duration = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(duration.as_secs() as i64)
}

fn match_profile_id(profiles: &[Profile], account_id: Option<&str>) -> Option<String> {
    let account_id = account_id?;
    profiles
        .iter()
        .find(|profile| profile.chatgpt_account_id.as_deref() == Some(account_id))
        .map(|profile| profile.id.clone())
}

fn read_windows_processes() -> Result<Vec<WindowsProcessRecord>> {
    let script = concat!(
        "Get-CimInstance Win32_Process | ",
        "Select-Object ProcessId,Name,ExecutablePath,CommandLine | ",
        "ConvertTo-Json -Compress"
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", script])
        .output()
        .context("enumerate Windows processes")?;

    if !output.status.success() {
        return Ok(Vec::new());
    }

    parse_windows_process_snapshot(&String::from_utf8_lossy(&output.stdout))
}

fn parse_windows_process_snapshot(raw: &str) -> Result<Vec<WindowsProcessRecord>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let value: Value = serde_json::from_str(trimmed).context("parse windows process snapshot")?;
    match value {
        Value::Array(entries) => entries
            .into_iter()
            .map(serde_json::from_value)
            .collect::<std::result::Result<Vec<_>, _>>()
            .context("deserialize windows process array"),
        Value::Object(_) => Ok(vec![
            serde_json::from_value(value).context("deserialize windows process record")?
        ]),
        _ => Ok(Vec::new()),
    }
}

fn filter_windows_cli_processes(processes: &[WindowsProcessRecord]) -> Vec<ExternalProcessInfo> {
    let node_backed = processes
        .iter()
        .filter(|process| is_node_backed_codex_process(process))
        .cloned()
        .collect::<Vec<_>>();
    if !node_backed.is_empty() {
        return to_external_processes(node_backed);
    }

    let native = processes
        .iter()
        .filter(|process| is_native_windows_cli_process(process))
        .cloned()
        .collect::<Vec<_>>();
    if !native.is_empty() {
        return to_external_processes(native);
    }

    to_external_processes(
        processes
            .iter()
            .filter(|process| is_wrapper_windows_cli_process(process))
            .cloned()
            .collect(),
    )
}

fn filter_desktop_processes(processes: &[WindowsProcessRecord]) -> Vec<ExternalProcessInfo> {
    to_external_processes(
        processes
            .iter()
            .filter(|process| is_main_desktop_process(process))
            .cloned()
            .collect(),
    )
}

fn list_wsl_codex_processes(distro: &str) -> Result<Vec<ExternalProcessInfo>> {
    let output = Command::new("wsl.exe")
        .args(["-d", distro, "-e", "sh", "-lc", "ps -eo pid=,args="])
        .output()
        .with_context(|| format!("enumerate WSL processes for {distro}"))?;

    if !output.status.success() {
        return Ok(Vec::new());
    }

    let processes = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| parse_wsl_process_line(line))
        .filter(|process| is_wsl_codex_process(process.command_line.as_deref().unwrap_or("")))
        .collect::<Vec<_>>();

    Ok(processes)
}

fn parse_wsl_process_line(line: &str) -> Option<ExternalProcessInfo> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let pid = parts.next()?.trim().parse::<u32>().ok();
    let command_line = parts.next()?.trim().to_string();

    Some(ExternalProcessInfo {
        pid,
        name: "codex".to_string(),
        command_line: Some(command_line),
        executable_path: None,
    })
}

fn is_wsl_codex_process(command_line: &str) -> bool {
    let command_line = command_line.to_ascii_lowercase();
    if command_line.contains("ps -eo") || command_line.contains("grep codex") {
        return false;
    }

    command_line.contains("@openai/codex")
        || command_line.starts_with("codex")
        || command_line.contains("/codex ")
        || command_line.ends_with("/codex")
}

fn is_node_backed_codex_process(process: &WindowsProcessRecord) -> bool {
    let executable_path = lowercase(process.executable_path.as_deref());
    let command_line = lowercase(process.command_line.as_deref());
    executable_path.ends_with("node.exe")
        && (command_line.contains("@openai\\codex\\bin\\codex.js")
            || command_line.contains("@openai/codex/bin/codex.js"))
}

fn is_native_windows_cli_process(process: &WindowsProcessRecord) -> bool {
    let executable_path = lowercase(process.executable_path.as_deref());
    let command_line = lowercase(process.command_line.as_deref());

    executable_path.ends_with("\\codex.exe")
        && !executable_path.contains("windowsapps\\openai.codex")
        && !command_line.contains("--type=")
}

fn is_wrapper_windows_cli_process(process: &WindowsProcessRecord) -> bool {
    let executable_path = lowercase(process.executable_path.as_deref());
    let command_line = lowercase(process.command_line.as_deref());
    (executable_path.ends_with("cmd.exe") || executable_path.ends_with("powershell.exe"))
        && (command_line.contains("codex.cmd")
            || command_line.contains("codex.bat")
            || command_line.contains("@openai\\codex\\bin\\codex.js")
            || command_line.contains("@openai/codex/bin/codex.js"))
}

fn is_main_desktop_process(process: &WindowsProcessRecord) -> bool {
    let executable_path = lowercase(process.executable_path.as_deref());
    let command_line = lowercase(process.command_line.as_deref());

    executable_path.contains("openai.codex")
        && executable_path.ends_with("\\codex.exe")
        && !command_line.contains("--type=")
}

fn to_external_processes(processes: Vec<WindowsProcessRecord>) -> Vec<ExternalProcessInfo> {
    processes
        .into_iter()
        .map(|process| ExternalProcessInfo {
            pid: process.process_id,
            name: process.name.unwrap_or_else(|| "codex".to_string()),
            command_line: process.command_line,
            executable_path: process.executable_path,
        })
        .collect()
}

fn lowercase(value: Option<&str>) -> String {
    value.unwrap_or("").to_ascii_lowercase()
}

fn runtime_label(runtime: &RuntimeKind) -> &'static str {
    match runtime {
        RuntimeKind::WindowsCli => "Windows CLI",
        RuntimeKind::WslCli => "WSL CLI",
        RuntimeKind::DesktopApp => "Desktop app",
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;

    use uuid::Uuid;

    use super::apply_process_counts;
    use super::filter_desktop_processes;
    use super::filter_windows_cli_processes;
    use super::match_profile_id;
    use super::parse_windows_process_snapshot;
    use super::write_payload_to_scope;
    use super::ResolvedControlScope;
    use crate::auth::read_auth;
    use crate::models::AuthPayload;
    use crate::models::ExternalControlScope;
    use crate::models::ExternalControlScopeKind;
    use crate::models::ExternalRuntimeDetection;
    use crate::models::Profile;
    use crate::models::RuntimeKind;
    use crate::models::StorageMode;
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("cmam-external-{label}-{}", Uuid::new_v4()));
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
    fn windows_cli_filter_prefers_node_backed_codex_processes() {
        let processes = parse_windows_process_snapshot(
            r#"[{"ProcessId":12,"Name":"cmd.exe","ExecutablePath":"C:\\Windows\\System32\\cmd.exe","CommandLine":"cmd.exe /c codex.cmd"},{"ProcessId":16,"Name":"node.exe","ExecutablePath":"C:\\Program Files\\nodejs\\node.exe","CommandLine":"node C:\\Users\\example\\AppData\\Roaming\\npm\\node_modules\\@openai\\codex\\bin\\codex.js"},{"ProcessId":20,"Name":"Codex.exe","ExecutablePath":"C:\\Program Files\\WindowsApps\\OpenAI.Codex\\app\\Codex.exe","CommandLine":"Codex.exe"}]"#,
        )
        .expect("parse processes");

        let filtered = filter_windows_cli_processes(&processes);

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].pid, Some(16));
    }

    #[test]
    fn desktop_filter_ignores_child_processes() {
        let processes = parse_windows_process_snapshot(
            r#"[{"ProcessId":10,"Name":"Codex.exe","ExecutablePath":"C:\\Program Files\\WindowsApps\\OpenAI.Codex\\app\\Codex.exe","CommandLine":"Codex.exe"},{"ProcessId":11,"Name":"Codex.exe","ExecutablePath":"C:\\Program Files\\WindowsApps\\OpenAI.Codex\\app\\Codex.exe","CommandLine":"Codex.exe --type=renderer"}]"#,
        )
        .expect("parse processes");

        let filtered = filter_desktop_processes(&processes);

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].pid, Some(10));
    }

    #[test]
    fn process_counts_accumulate_for_shared_scope() {
        let mut scopes = vec![ExternalControlScope {
            id: "windows-home".into(),
            kind: ExternalControlScopeKind::WindowsHome,
            home_path: "C:\\Users\\example\\.codex".into(),
            shared_across_runtimes: vec![RuntimeKind::WindowsCli, RuntimeKind::DesktopApp],
            observed_account_id: None,
            matched_profile_id: None,
            process_count: 0,
            supports_live_apply: true,
        }];
        let detections = vec![
            ExternalRuntimeDetection {
                id: "windowsCli".into(),
                label: "Windows CLI".into(),
                runtime_kind: RuntimeKind::WindowsCli,
                distro_name: None,
                installation_status: "detected".into(),
                processes: vec![],
                observed_home: None,
                observed_account_id: None,
                matched_profile_id: None,
                control_scope_id: Some("windows-home".into()),
                warnings: vec![],
                last_seen_at: None,
                can_apply_profile: true,
            },
            ExternalRuntimeDetection {
                id: "desktopApp".into(),
                label: "Desktop".into(),
                runtime_kind: RuntimeKind::DesktopApp,
                distro_name: None,
                installation_status: "detected".into(),
                processes: vec![
                    crate::models::ExternalProcessInfo {
                        pid: Some(1),
                        name: "Codex.exe".into(),
                        command_line: None,
                        executable_path: None,
                    },
                    crate::models::ExternalProcessInfo {
                        pid: Some(2),
                        name: "Codex.exe".into(),
                        command_line: None,
                        executable_path: None,
                    },
                ],
                observed_home: None,
                observed_account_id: None,
                matched_profile_id: None,
                control_scope_id: Some("windows-home".into()),
                warnings: vec![],
                last_seen_at: None,
                can_apply_profile: true,
            },
        ];

        apply_process_counts(&mut scopes, &detections);

        assert_eq!(scopes[0].process_count, 2);
    }

    #[test]
    fn match_profile_uses_observed_account_id() {
        let profiles = vec![Profile {
            id: "profile-a".into(),
            display_name: "Profile A".into(),
            chatgpt_account_id: Some("acct-a".into()),
            plan_type: Some("pro".into()),
            windows_codex_home: String::new(),
            wsl_codex_home: String::new(),
            windows_storage_mode: StorageMode::File,
            wsl_storage_mode: StorageMode::File,
            workspace_id: None,
            is_limited: false,
            last_snapshot_at: None,
            is_active: true,
        }];

        assert_eq!(
            match_profile_id(&profiles, Some("acct-a")).as_deref(),
            Some("profile-a")
        );
    }

    #[test]
    fn apply_to_scope_rewrites_auth_and_workspace_config() {
        let temp = TempDir::new("apply-scope");
        let scope_home = temp.path().join("external-home");
        let payload = AuthPayload {
            auth_mode: Some("chatgpt".into()),
            openai_api_key: None,
            id_token: Some("id-a".into()),
            access_token: Some("access-a".into()),
            refresh_token: Some("refresh-a".into()),
            account_id: Some("acct-a".into()),
            last_refresh: Some("2026-03-14T00:00:00Z".into()),
        };
        let target_profile = Profile {
            id: "profile-a".into(),
            display_name: "Profile A".into(),
            chatgpt_account_id: Some("acct-a".into()),
            plan_type: Some("pro".into()),
            windows_codex_home: String::new(),
            wsl_codex_home: String::new(),
            windows_storage_mode: StorageMode::File,
            wsl_storage_mode: StorageMode::File,
            workspace_id: Some("workspace-a".into()),
            is_limited: false,
            last_snapshot_at: None,
            is_active: true,
        };
        let scope = ResolvedControlScope {
            id: "windows-home".into(),
            kind: ExternalControlScopeKind::WindowsHome,
            home_path_display: scope_home.to_string_lossy().to_string(),
            home_path_windows: scope_home.clone(),
            shared_across_runtimes: vec![RuntimeKind::WindowsCli, RuntimeKind::DesktopApp],
            supports_live_apply: true,
        };

        write_payload_to_scope(&scope, &target_profile, &payload).expect("apply payload");

        let stored = read_auth(&scope_home, StorageMode::File)
            .expect("read auth")
            .expect("auth exists");
        let config = fs::read_to_string(scope_home.join("config.toml")).expect("read config");

        assert_eq!(stored.account_id.as_deref(), Some("acct-a"));
        assert!(config.contains("cli_auth_credentials_store = \"file\""));
        assert!(config.contains("forced_chatgpt_workspace_id = \"workspace-a\""));
    }
}
