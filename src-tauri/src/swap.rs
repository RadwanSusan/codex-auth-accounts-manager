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
