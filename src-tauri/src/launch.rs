use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::anyhow;
use anyhow::Context;
use anyhow::Result;
use chrono::Utc;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use crate::auth;
use crate::environment;
use crate::models::ManagedSession;
use crate::models::Profile;
use crate::models::RuntimeKind;
use crate::models::SessionStatus;
use crate::models::StorageMode;
use crate::state::AppState;
use crate::state::LaunchSpec;
use crate::state::ManagedProcess;

pub(crate) const SESSION_HOME_MANIFEST_FILENAME: &str = ".cmam-session.json";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionHomeManifest {
    profile_id: String,
}

pub fn start_windows_cli(
    state: &AppState,
    profile: &Profile,
    prompt: Option<String>,
    working_dir: Option<String>,
) -> Result<ManagedSession> {
    let executable = environment::detect_executables()?
        .into_iter()
        .find(|entry| entry.kind == "windowsCli" && entry.status == "detected")
        .and_then(|entry| entry.path)
        .ok_or_else(|| anyhow!("Windows Codex CLI executable was not detected"))?;

    spawn_managed_session(
        state,
        profile,
        RuntimeKind::WindowsCli,
        executable,
        prompt.into_iter().collect(),
        working_dir,
        None,
        None,
    )
}

pub fn start_wsl_cli(
    state: &AppState,
    profile: &Profile,
    prompt: Option<String>,
    working_dir: Option<String>,
    distro: Option<String>,
) -> Result<ManagedSession> {
    spawn_managed_session(
        state,
        profile,
        RuntimeKind::WslCli,
        "wsl.exe".to_string(),
        prompt.into_iter().collect(),
        working_dir,
        distro,
        None,
    )
}

pub fn start_desktop_app(state: &AppState, profile: &Profile) -> Result<ManagedSession> {
    let executable = environment::detect_executables()?
        .into_iter()
        .find(|entry| entry.kind == "desktopApp" && entry.status == "detected")
        .and_then(|entry| entry.path)
        .ok_or_else(|| anyhow!("Desktop app executable path was not detected"))?;

    spawn_managed_session(
        state,
        profile,
        RuntimeKind::DesktopApp,
        executable,
        Vec::new(),
        None,
        None,
        None,
    )
}

pub fn relaunch_managed_session(
    state: &AppState,
    session_id: &str,
    target_profile: &Profile,
) -> Result<ManagedSession> {
    let previous = {
        let mut sessions = state.sessions.lock().expect("lock sessions");
        let previous = sessions
            .remove(session_id)
            .with_context(|| format!("Managed session {session_id} was not found"))?;
        previous
    };

    let mut child = previous.child;
    let _ = child.kill();
    let _ = child.wait();

    spawn_managed_session(
        state,
        target_profile,
        previous.spec.runtime,
        previous.spec.executable,
        previous.spec.args,
        previous.spec.cwd,
        previous.spec.distro,
        Some(session_id.to_string()),
    )
}

fn spawn_managed_session(
    state: &AppState,
    profile: &Profile,
    runtime: RuntimeKind,
    executable: String,
    prompt_args: Vec<String>,
    working_dir: Option<String>,
    distro: Option<String>,
    existing_session_id: Option<String>,
) -> Result<ManagedSession> {
    if profile.is_limited {
        return Err(anyhow!(
            "Profile {} is currently marked limited. Refresh limits or switch profiles before launching.",
            profile.display_name
        ));
    }

    let session_id = existing_session_id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let (source_home, session_home, display_home, storage_mode) = match runtime {
        RuntimeKind::WindowsCli | RuntimeKind::DesktopApp => {
            let canonical = environment::manager_windows_home(&state.app_root, &profile.id);
            let session_home =
                environment::manager_windows_home_for_session(&state.app_root, &session_id);
            (
                canonical,
                session_home.clone(),
                session_home.to_string_lossy().to_string(),
                profile.windows_storage_mode.clone(),
            )
        }
        RuntimeKind::WslCli => {
            let canonical =
                environment::manager_wsl_home_windows_path(&state.app_root, &profile.id);
            let session_home =
                environment::manager_wsl_home_for_session(&state.app_root, &session_id);
            (
                canonical,
                session_home.clone(),
                environment::windows_path_to_wsl(&session_home)
                    .ok_or_else(|| anyhow!("Could not derive WSL session home path"))?,
                StorageMode::File,
            )
        }
    };

    clone_codex_home(&source_home, &session_home)?;
    if let Some(payload) = auth::read_auth(&source_home, storage_mode.clone())? {
        auth::write_auth(&session_home, storage_mode.clone(), &payload)?;
    }
    write_session_home_manifest(&session_home, &profile.id)?;

    let mut command = build_command(
        &runtime,
        &executable,
        &session_home,
        &display_home,
        &prompt_args,
        working_dir.clone(),
        distro.clone(),
    )?;
    let child = match command
        .spawn()
        .with_context(|| format!("launch {}", executable))
    {
        Ok(child) => child,
        Err(error) => {
            let _ = remove_session_home(&session_home);
            return Err(error);
        }
    };
    let session = ManagedSession {
        id: session_id.clone(),
        profile_id: profile.id.clone(),
        runtime: runtime.clone(),
        executable: executable.clone(),
        cwd: working_dir.clone(),
        args: prompt_args.clone(),
        pid: Some(child.id()),
        started_at: Utc::now().timestamp(),
        status: SessionStatus::Running,
        supports_hot_swap: true,
        session_codex_home: display_home.clone(),
    };
    let spec = LaunchSpec {
        runtime,
        executable,
        args: prompt_args,
        cwd: working_dir,
        distro,
        session_home_windows_path: session_home,
        storage_mode,
    };

    state.sessions.lock().expect("lock sessions").insert(
        session_id,
        ManagedProcess {
            session: session.clone(),
            child,
            spec,
        },
    );
    state.db.record_activity(
        "launch",
        &format!(
            "Started {:?} for {}.",
            session.runtime, profile.display_name
        ),
    )?;
    Ok(session)
}

fn build_command(
    runtime: &RuntimeKind,
    executable: &str,
    session_home_windows_path: &Path,
    session_home_display: &str,
    prompt_args: &[String],
    working_dir: Option<String>,
    distro: Option<String>,
) -> Result<Command> {
    match runtime {
        RuntimeKind::WindowsCli | RuntimeKind::DesktopApp => {
            let mut command = environment::command_for_windows_launcher(executable);
            command.env("CODEX_HOME", session_home_windows_path);
            if let Some(working_dir) = working_dir {
                command.current_dir(working_dir);
            }
            for arg in prompt_args {
                command.arg(arg);
            }
            Ok(command)
        }
        RuntimeKind::WslCli => {
            let mut command = Command::new(executable);
            if let Some(distro) = distro {
                command.args(["-d", &distro]);
            }
            let mut script = format!("export CODEX_HOME='{}'; ", session_home_display);
            if let Some(working_dir) = working_dir.as_ref() {
                script.push_str(&format!("cd '{}'; ", shell_escape(working_dir)));
            }
            script.push_str("codex");
            for arg in prompt_args {
                script.push(' ');
                script.push_str(&format!("'{}'", shell_escape(arg)));
            }
            command.args(["-e", "sh", "-lc", &script]);
            Ok(command)
        }
    }
}

pub fn clone_codex_home(source: &Path, target: &Path) -> Result<()> {
    if target.exists() {
        fs::remove_dir_all(target).with_context(|| format!("remove {}", target.display()))?;
    }
    fs::create_dir_all(target)?;
    if !source.exists() {
        return Ok(());
    }

    for entry in walkdir::WalkDir::new(source) {
        let entry = entry?;
        let relative = entry.path().strip_prefix(source)?;
        if relative.as_os_str().is_empty() {
            continue;
        }
        let destination = target.join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&destination)?;
        } else {
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &destination).with_context(|| {
                format!(
                    "copy {} -> {}",
                    entry.path().display(),
                    destination.display()
                )
            })?;
        }
    }

    Ok(())
}

pub(crate) fn remove_session_home(path: &Path) -> Result<()> {
    if path.exists() {
        fs::remove_dir_all(path).with_context(|| format!("remove {}", path.display()))?;
    }

    if let Some(parent) = path.parent() {
        remove_empty_dir(parent)?;
    }

    Ok(())
}

pub(crate) fn remove_stale_session_homes_for_profile(
    app_root: &Path,
    profile_id: &str,
) -> Result<()> {
    for root in [
        app_root.join("sessions").join("windows"),
        app_root.join("sessions").join("wsl"),
    ] {
        remove_stale_session_homes_in_root(&root, profile_id)?;
    }

    Ok(())
}

fn write_session_home_manifest(session_home: &Path, profile_id: &str) -> Result<()> {
    let manifest = SessionHomeManifest {
        profile_id: profile_id.to_string(),
    };
    let raw = serde_json::to_vec_pretty(&manifest).context("serialize session home manifest")?;
    fs::write(session_home_manifest_path(session_home), raw)
        .with_context(|| format!("write session home manifest for {}", session_home.display()))
}

fn read_session_home_manifest(session_home: &Path) -> Result<Option<SessionHomeManifest>> {
    let path = session_home_manifest_path(session_home);
    if !path.exists() {
        return Ok(None);
    }

    let raw = fs::read_to_string(&path)
        .with_context(|| format!("read session home manifest {}", path.display()))?;
    let manifest = serde_json::from_str(&raw)
        .with_context(|| format!("parse session home manifest {}", path.display()))?;
    Ok(Some(manifest))
}

fn session_home_manifest_path(session_home: &Path) -> std::path::PathBuf {
    session_home.join(SESSION_HOME_MANIFEST_FILENAME)
}

fn remove_stale_session_homes_in_root(root: &Path, profile_id: &str) -> Result<()> {
    if !root.exists() {
        return Ok(());
    }

    for entry in fs::read_dir(root).with_context(|| format!("read {}", root.display()))? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }

        let session_root = entry.path();
        let session_home = session_root.join("codex-home");
        let Some(manifest) = read_session_home_manifest(&session_home)? else {
            continue;
        };

        if manifest.profile_id == profile_id {
            remove_session_home(&session_home)?;
            remove_empty_dir(&session_root)?;
        }
    }

    Ok(())
}

fn remove_empty_dir(path: &Path) -> Result<()> {
    if path.exists() && fs::read_dir(path)?.next().is_none() {
        fs::remove_dir(path).with_context(|| format!("remove {}", path.display()))?;
    }

    Ok(())
}

fn shell_escape(value: &str) -> String {
    value.replace('\'', "'\"'\"'")
}
