import { invoke } from "@tauri-apps/api/core";
import type {
  ActionResponse,
  AuthPayload,
  BootstrapState,
  ManagedSession,
  Profile,
  RateLimitSnapshotRecord,
  RuntimeKind,
  StorageMode,
} from "./types";

export async function bootstrapState(): Promise<BootstrapState> {
  return invoke("bootstrap_state");
}

export async function importExistingProfiles(): Promise<ActionResponse<BootstrapState>> {
  return invoke("profiles_import_existing");
}

export async function createProfile(
  displayName: string,
  workspaceId: string | null,
): Promise<ActionResponse<Profile>> {
  return invoke("profiles_create", { displayName, workspaceId });
}

export async function switchActiveProfile(
  profileId: string,
): Promise<ActionResponse<BootstrapState>> {
  return invoke("profiles_switch_active", { profileId });
}

export async function refreshAuthStatus(
  profileId: string,
): Promise<ActionResponse<Profile>> {
  return invoke("auth_refresh_status", { profileId });
}

export async function loginChatgpt(
  profileId: string,
  runtime: RuntimeKind,
): Promise<ActionResponse<ManagedSession | null>> {
  return invoke("auth_login_chatgpt", { profileId, runtime });
}

export async function importTokens(
  profileId: string,
  target: RuntimeKind,
  payload: AuthPayload,
  storageMode: StorageMode | null,
): Promise<ActionResponse<Profile>> {
  return invoke("auth_import_tokens", { profileId, target, payload, storageMode });
}

export async function refreshLimits(
  profileId: string | null,
): Promise<ActionResponse<RateLimitSnapshotRecord[]>> {
  return invoke("limits_refresh", { profileId });
}

export async function subscribeLimits(
  profileId: string | null,
): Promise<ActionResponse<RateLimitSnapshotRecord[]>> {
  return invoke("limits_subscribe", { profileId });
}

export async function startWindowsCli(
  profileId: string,
  prompt: string | null,
  workingDir: string | null,
): Promise<ActionResponse<ManagedSession>> {
  return invoke("launch_start_windows_cli", { profileId, prompt, workingDir });
}

export async function startWslCli(
  profileId: string,
  prompt: string | null,
  workingDir: string | null,
  distro: string | null,
): Promise<ActionResponse<ManagedSession>> {
  return invoke("launch_start_wsl_cli", { profileId, prompt, workingDir, distro });
}

export async function startDesktopApp(
  profileId: string,
): Promise<ActionResponse<ManagedSession>> {
  return invoke("launch_start_desktop_app", { profileId });
}

export async function experimentalHotSwap(
  sessionId: string,
  targetProfileId: string,
): Promise<ActionResponse<ManagedSession>> {
  return invoke("swap_experimental_hot_swap", { sessionId, targetProfileId });
}

export async function forceRelaunch(
  sessionId: string,
  targetProfileId: string,
): Promise<ActionResponse<ManagedSession>> {
  return invoke("swap_force_relaunch", { sessionId, targetProfileId });
}

export async function detectWslDistros(): Promise<ActionResponse<string[]>> {
  return invoke("wsl_detect_distros");
}

export async function syncProfileHomes(
  profileId: string,
): Promise<ActionResponse<Profile>> {
  return invoke("wsl_sync_profile_homes", { profileId });
}

