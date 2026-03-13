export type StorageMode = "file" | "keyring" | "auto" | "ephemeral" | "unsupported";
export type RuntimeKind = "windowsCli" | "wslCli" | "desktopApp";
export type SnapshotSource = "appServer" | "sessionJsonl" | "logsSqlite" | "manual";
export type SessionStatus = "running" | "paused" | "relaunching" | "exited" | "unsupported";
export type ExternalControlScopeKind = "windowsHome" | "wslDistroHome";
export type InstallationStatus = "detected" | "missing" | "unsupported";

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

export interface ExternalProcessInfo {
  pid: number | null;
  name: string;
  commandLine: string | null;
  executablePath: string | null;
}

export interface ExternalRuntimeDetection {
  id: string;
  label: string;
  runtimeKind: RuntimeKind;
  distroName: string | null;
  installationStatus: InstallationStatus;
  processes: ExternalProcessInfo[];
  observedHome: string | null;
  observedAccountId: string | null;
  matchedProfileId: string | null;
  controlScopeId: string | null;
  warnings: string[];
  lastSeenAt: number | null;
  canApplyProfile: boolean;
}

export interface ExternalControlScope {
  id: string;
  kind: ExternalControlScopeKind;
  homePath: string;
  sharedAcrossRuntimes: RuntimeKind[];
  observedAccountId: string | null;
  matchedProfileId: string | null;
  processCount: number;
  supportsLiveApply: boolean;
}

export interface BootstrapState {
  profiles: Profile[];
  latestSnapshots: RateLimitSnapshotRecord[];
  environment: EnvironmentSnapshot;
  activities: ActivityEntry[];
  externalRuntimeDetections: ExternalRuntimeDetection[];
  externalControlScopes: ExternalControlScope[];
  sessions: ManagedSession[];
}

export interface ActionResponse<T> {
  message: string;
  data: T;
}

export interface BeginChatgptLoginResult {
  profile: Profile;
  loginStarted: boolean;
}
