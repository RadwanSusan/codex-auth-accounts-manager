use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use anyhow::Context;
use anyhow::Result;
use chrono::Utc;

use crate::db::Database;
use crate::models::DetectedExecutable;
use crate::models::EnvironmentSnapshot;

pub fn app_data_root() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("CodexAuthAccountsManager")
}

pub fn windows_default_codex_home() -> Option<PathBuf> {
    dirs::home_dir().map(|path| path.join(".codex"))
}

pub fn manager_windows_home(app_root: &Path, profile_id: &str) -> PathBuf {
    app_root
        .join("profiles")
        .join("windows")
        .join(profile_id)
        .join("codex-home")
}

pub fn manager_windows_home_for_session(app_root: &Path, session_id: &str) -> PathBuf {
    app_root
        .join("sessions")
        .join("windows")
        .join(session_id)
        .join("codex-home")
}

pub fn manager_wsl_home_windows_path(app_root: &Path, profile_id: &str) -> PathBuf {
    app_root
        .join("profiles")
        .join("wsl")
        .join(profile_id)
        .join("codex-home")
}

pub fn manager_wsl_home_for_session(app_root: &Path, session_id: &str) -> PathBuf {
    app_root
        .join("sessions")
        .join("wsl")
        .join(session_id)
        .join("codex-home")
}

pub fn windows_path_to_wsl(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut chars = raw.chars();
    let drive = chars.next()?;
    if chars.next()? != ':' {
        return None;
    }
    let remainder = chars.as_str().trim_start_matches('/');
    Some(format!("/mnt/{}/{}", drive.to_ascii_lowercase(), remainder))
}

pub fn detect_wsl_distros() -> Result<Vec<String>> {
    let output = Command::new("wsl.exe")
        .args(["-l", "-q"])
        .output()
        .context("run wsl.exe -l -q")?;

    if !output.status.success() {
        return Ok(Vec::new());
    }

    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect())
}

pub fn detect_wsl_default_codex_home() -> Result<Option<String>> {
    let output = Command::new("wsl.exe")
        .args(["-e", "sh", "-lc", "printf %s \"$HOME/.codex\""])
        .output()
        .context("detect WSL default codex home")?;

    if !output.status.success() {
        return Ok(None);
    }

    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if value.is_empty() {
        Ok(None)
    } else {
        Ok(Some(value))
    }
}

pub fn read_wsl_file(path: &str) -> Result<Option<String>> {
    let escaped = path.replace('\'', "'\"'\"'");
    let output = Command::new("wsl.exe")
        .args(["-e", "sh", "-lc", &format!("cat '{escaped}'")])
        .output()
        .context("read file from WSL")?;

    if !output.status.success() {
        return Ok(None);
    }

    Ok(Some(String::from_utf8_lossy(&output.stdout).to_string()))
}

pub fn command_exists_in_wsl(command: &str) -> Result<bool> {
    let output = Command::new("wsl.exe")
        .args(["-e", "sh", "-lc", &format!("command -v {command}")])
        .output()
        .context("run command -v in WSL")?;
    Ok(output.status.success())
}

fn detect_path_via_where(candidates: &[&str]) -> Option<String> {
    for candidate in candidates {
        if let Ok(output) = Command::new("where.exe").arg(candidate).output() {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout).to_string();
                let line = stdout
                    .lines()
                    .next()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())?;
                return Some(line.replace('\\', "\\"));
            }
        }
    }

    None
}

pub fn detect_executables() -> Result<Vec<DetectedExecutable>> {
    let detected_at = Utc::now().timestamp();
    let windows_home = windows_default_codex_home();

    let windows_cli_path = detect_path_via_where(&["codex.exe", "codex"]).or_else(|| {
        windows_home
            .as_ref()
            .map(|path| path.join("bin").join("codex.exe"))
            .filter(|path| path.exists())
            .map(|path| path.to_string_lossy().to_string())
    });

    let desktop_candidates = [
        std::env::var("LOCALAPPDATA").ok().map(|root| {
            PathBuf::from(root)
                .join("Programs")
                .join("Codex")
                .join("Codex.exe")
        }),
        std::env::var("LOCALAPPDATA").ok().map(|root| {
            PathBuf::from(root)
                .join("Microsoft")
                .join("WindowsApps")
                .join("Codex.exe")
        }),
    ];
    let desktop_path = desktop_candidates
        .into_iter()
        .flatten()
        .find(|path| path.exists())
        .map(|path| path.to_string_lossy().to_string());
    let desktop_data = std::env::var("APPDATA")
        .ok()
        .map(|root| PathBuf::from(root).join("Codex"))
        .filter(|path| path.exists());

    let wsl_available = detect_path_via_where(&["wsl.exe"]).is_some();
    let wsl_cli_available = if wsl_available {
        command_exists_in_wsl("codex")?
    } else {
        false
    };

    Ok(vec![
        DetectedExecutable {
            kind: "windowsCli".to_string(),
            path: windows_cli_path.clone(),
            status: if windows_cli_path.is_some() {
                "detected".to_string()
            } else {
                "missing".to_string()
            },
            note: if windows_cli_path.is_some() {
                "Windows Codex CLI path detected and ready for manager-owned launches.".to_string()
            } else {
                "Could not resolve a native Windows Codex CLI executable. The app will keep the adapter visible but blocked until a path is detected.".to_string()
            },
            detected_at,
        },
        DetectedExecutable {
            kind: "wslCli".to_string(),
            path: if wsl_available {
                Some("wsl.exe -> codex".to_string())
            } else {
                None
            },
            status: if wsl_cli_available {
                "detected".to_string()
            } else {
                "missing".to_string()
            },
            note: if wsl_cli_available {
                "WSL is installed and `codex` is available inside the default distro.".to_string()
            } else {
                "WSL is not available or `codex` is not resolvable inside the default distro."
                    .to_string()
            },
            detected_at,
        },
        DetectedExecutable {
            kind: "desktopApp".to_string(),
            path: desktop_path.clone(),
            status: if desktop_path.is_some() {
                "detected".to_string()
            } else if desktop_data.is_some() {
                "unsupported".to_string()
            } else {
                "missing".to_string()
            },
            note: if desktop_path.is_some() {
                "Desktop app executable was found and can be launched under manager-owned wrappers."
                    .to_string()
            } else if desktop_data.is_some() {
                "Codex desktop app data exists in %APPDATA%, but the executable path was not resolved. The adapter will degrade to telemetry/import only until the path is found.".to_string()
            } else {
                "Desktop app executable and data directory were not detected.".to_string()
            },
            detected_at,
        },
    ])
}

pub fn capture_environment(database: &Database) -> Result<EnvironmentSnapshot> {
    let available_distros = detect_wsl_distros()?;
    let wsl_default_codex_home = detect_wsl_default_codex_home()?;
    let detected_executables = detect_executables()?;
    for executable in &detected_executables {
        database.upsert_executable(executable)?;
    }

    Ok(EnvironmentSnapshot {
        app_data_root: app_data_root().to_string_lossy().to_string(),
        windows_default_codex_home: windows_default_codex_home()
            .map(|path| path.to_string_lossy().to_string()),
        wsl_default_codex_home,
        available_distros,
        detected_executables,
    })
}
