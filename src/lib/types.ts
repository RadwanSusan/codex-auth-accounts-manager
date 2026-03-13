export type StorageMode = "file" | "keyring" | "auto" | "ephemeral" | "unsupported";
export type RuntimeKind = "windowsCli" | "wslCli" | "desktopApp";
export type SnapshotSource = "appServer" | "sessionJsonl" | "logsSqlite" | "manual";
export type SessionStatus = "running" | "paused" | "relaunching" | "exited" | "unsupported";

export interface Profile {
  id: string;
  displayName: string;
  chatgptAccountId: string | null;
  planType: string | null;
  windowsCodexHome: string;
  wslCodexHome: string;
  windowsStorageMode: StorageMode;
  wslStorageMode: StorageMode;
  workspaceId: string | null;
  isLimited: boolean;
  lastSnapshotAt: number | null;
  isActive: boolean;
}

export interface RateLimitSnapshotRecord {
  profileId: string;
  limitId: string;
  planType: string | null;
  primaryUsedPercent: number | null;
  primaryWindowMins: number | null;
  primaryResetsAt: number | null;
  secondaryUsedPercent: number | null;
  secondaryWindowMins: number | null;
  secondaryResetsAt: number | null;
  source: SnapshotSource;
  capturedAt: number;
}

export interface DetectedExecutable {
  kind: string;
  path: string | null;
  status: "detected" | "missing" | "unsupported";
  note: string;
  detectedAt: number;
}

export interface EnvironmentSnapshot {
  appDataRoot: string;
  windowsDefaultCodexHome: string | null;
  wslDefaultCodexHome: string | null;
  availableDistros: string[];
  detectedExecutables: DetectedExecutable[];
}

export interface ActivityEntry {
  id: string;
  kind: string;
  message: string;
  createdAt: number;
}

export interface ManagedSession {
  id: string;
  profileId: string;
  runtime: RuntimeKind;
  executable: string;
  cwd: string | null;
  args: string[];
  pid: number | null;
  startedAt: number;
  status: SessionStatus;
  supportsHotSwap: boolean;
  sessionCodexHome: string;
}

export interface BootstrapState {
  profiles: Profile[];
  latestSnapshots: RateLimitSnapshotRecord[];
  environment: EnvironmentSnapshot;
  activities: ActivityEntry[];
  sessions: ManagedSession[];
}

export interface ActionResponse<T> {
  message: string;
  data: T;
}

export interface AuthPayload {
  authMode: "chatgpt" | "apikey" | "chatgptAuthTokens" | null;
  openaiApiKey: string | null;
  idToken: string | null;
  accessToken: string | null;
  refreshToken: string | null;
  accountId: string | null;
  lastRefresh: string | null;
}
