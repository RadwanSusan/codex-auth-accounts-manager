import { invoke } from "@tauri-apps/api/core";
import { mockInvoke } from "./mock-api";
import type {
  ActionResponse,
  BeginChatgptLoginResult,
  BootstrapState,
  ExternalControlScope,
  ManagedSession,
  Profile,
  RateLimitSnapshotRecord,
  RuntimeKind,
} from "./types";

function hasTauriInvoke() {
  if (typeof window === "undefined") {
    return false;
  }

  return typeof (window as Window & { __TAURI_INTERNALS__?: { invoke?: unknown } })
    .__TAURI_INTERNALS__?.invoke === "function";
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (hasTauriInvoke()) {
    return invoke(command, args) as Promise<T>;
  }

  return mockInvoke(command as never, args as never) as Promise<T>;
}

export async function bootstrapState(): Promise<BootstrapState> {
  return call("bootstrap_state");
}

export async function importExistingProfiles(): Promise<ActionResponse<BootstrapState>> {
  return call("profiles_import_existing");
}

export async function createProfile(
  displayName: string,
  workspaceId: string | null,
): Promise<ActionResponse<Profile>> {
  return call("profiles_create", { displayName, workspaceId });
}

export async function beginChatgptLogin(
  workspaceId: string | null,
  runtime: RuntimeKind,
): Promise<ActionResponse<BeginChatgptLoginResult>> {
  return call("profiles_begin_chatgpt_login", { workspaceId, runtime });
}

export async function switchActiveProfile(
  profileId: string,
): Promise<ActionResponse<BootstrapState>> {
  return call("profiles_switch_active", { profileId });
}

export async function refreshAuthStatus(
  profileId: string,
): Promise<ActionResponse<Profile>> {
  return call("auth_refresh_status", { profileId });
}

export async function loginChatgpt(
  profileId: string,
  runtime: RuntimeKind,
): Promise<ActionResponse<ManagedSession | null>> {
  return call("auth_login_chatgpt", { profileId, runtime });
}

export async function refreshLimits(
  profileId: string | null,
): Promise<ActionResponse<RateLimitSnapshotRecord[]>> {
  return call("limits_refresh", { profileId });
}

export async function subscribeLimits(
  profileId: string | null,
): Promise<ActionResponse<RateLimitSnapshotRecord[]>> {
  return call("limits_subscribe", { profileId });
}

export async function applyProfileToExternalScope(
  controlScopeId: string,
  targetProfileId: string,
): Promise<ActionResponse<ExternalControlScope>> {
  return call("external_apply_profile", { controlScopeId, targetProfileId });
}

export async function detectWslDistros(): Promise<ActionResponse<string[]>> {
  return call("wsl_detect_distros");
}

export async function syncProfileHomes(
  profileId: string,
): Promise<ActionResponse<Profile>> {
  return call("wsl_sync_profile_homes", { profileId });
}

export async function deleteProfile(
  profileId: string,
): Promise<ActionResponse<BootstrapState>> {
  return call("profiles_delete", { profileId });
}
