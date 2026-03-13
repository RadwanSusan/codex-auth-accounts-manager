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

pub fn wsl_linux_path_to_windows_unc(distro: &str, linux_path: &str) -> PathBuf {
    let remainder = linux_path.trim_start_matches('/').replace('/', "\\");
    PathBuf::from(format!(r"\\wsl$\{}\{}", distro, remainder))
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
    read_wsl_file_in_distro(None, path)
}

pub fn read_wsl_file_in_distro(distro: Option<&str>, path: &str) -> Result<Option<String>> {
    let escaped = path.replace('\'', "'\"'\"'");
    let mut command = Command::new("wsl.exe");
    if let Some(distro) = distro {
        command.args(["-d", distro]);
    }
    let output = command
        .args(["-e", "sh", "-lc", &format!("cat '{escaped}'")])
        .output()
        .context("read file from WSL")?;

    if !output.status.success() {
        return Ok(None);
    }

    Ok(Some(String::from_utf8_lossy(&output.stdout).to_string()))
}

pub fn command_exists_in_wsl(command: &str) -> Result<bool> {
    command_exists_in_wsl_distro(None, command)
}

pub fn command_exists_in_wsl_distro(distro: Option<&str>, command: &str) -> Result<bool> {
    let mut process = Command::new("wsl.exe");
    if let Some(distro) = distro {
        process.args(["-d", distro]);
    }
    let output = process
        .args(["-e", "sh", "-lc", &format!("command -v {command}")])
        .output()
        .context("run command -v in WSL")?;
    Ok(output.status.success())
}

pub fn detect_wsl_codex_home_for_distro(distro: &str) -> Result<Option<String>> {
    let output = Command::new("wsl.exe")
        .args([
            "-d",
            distro,
            "-e",
            "sh",
            "-lc",
            "printf %s \"$HOME/.codex\"",
        ])
        .output()
        .context("detect WSL codex home for distro")?;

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

fn windows_launcher_rank(path: &str) -> Option<u8> {
    let lowercase = path.trim().to_ascii_lowercase();
    if lowercase.ends_with(".exe") {
        return Some(0);
    }
    if lowercase.ends_with(".cmd") {
        return Some(1);
    }
    if lowercase.ends_with(".bat") {
        return Some(2);
    }
    if lowercase.ends_with(".com") {
        return Some(3);
    }
    None
}

fn preferred_where_match(stdout: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter_map(|line| windows_launcher_rank(line).map(|rank| (rank, line.to_string())))
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, line)| line)
}

fn detect_path_via_where(candidates: &[&str]) -> Option<String> {
    for candidate in candidates {
        if let Ok(output) = Command::new("where.exe").arg(candidate).output() {
            if output.status.success() {
                if let Some(line) = preferred_where_match(&output.stdout) {
                    return Some(line);
                }
            }
        }
    }

    None
}

pub fn command_for_windows_launcher(executable: &str) -> Command {
    let lowercase = executable.trim().to_ascii_lowercase();
    if lowercase.ends_with(".cmd") || lowercase.ends_with(".bat") {
        let mut command = Command::new("cmd.exe");
        command.arg("/C").arg(executable);
        return command;
    }

    Command::new(executable)
}

pub fn detect_executables() -> Result<Vec<DetectedExecutable>> {
    let detected_at = Utc::now().timestamp();
    let windows_home = windows_default_codex_home();

    let windows_cli_path = detect_path_via_where(&["codex.exe", "codex.cmd", "codex.bat", "codex"])
        .or_else(|| {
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

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::command_for_windows_launcher;
    use super::preferred_where_match;

    #[test]
    fn where_selection_prefers_real_windows_launchers() {
        let stdout = br"C:\Users\example\AppData\Roaming\npm\codex
C:\Users\example\AppData\Roaming\npm\codex.cmd
";

        let selected = preferred_where_match(stdout).expect("select launcher");
        assert_eq!(selected, r"C:\Users\example\AppData\Roaming\npm\codex.cmd");
    }

    #[test]
    fn batch_launchers_are_wrapped_through_cmd() {
        let command = command_for_windows_launcher(r"C:\Users\example\AppData\Roaming\npm\codex.cmd");
        let args: Vec<_> = command.get_args().collect();

        assert_eq!(command.get_program(), OsStr::new("cmd.exe"));
        assert_eq!(
            args,
            vec![
                OsStr::new("/C"),
                OsStr::new(r"C:\Users\example\AppData\Roaming\npm\codex.cmd")
            ]
        );
    }
}
