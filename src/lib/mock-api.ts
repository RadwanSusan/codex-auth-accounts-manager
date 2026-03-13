import type {
  ActionResponse,
  ActivityEntry,
  BeginChatgptLoginResult,
  BootstrapState,
  DetectedExecutable,
  EnvironmentSnapshot,
  ExternalControlScope,
  ExternalProcessInfo,
  ExternalRuntimeDetection,
  ManagedSession,
  Profile,
  RateLimitSnapshotRecord,
  RuntimeKind,
} from "./types";

type CommandMap = {
  bootstrap_state: undefined;
  profiles_import_existing: undefined;
  profiles_create: { displayName: string; workspaceId: string | null };
  profiles_begin_chatgpt_login: { workspaceId: string | null; runtime: RuntimeKind };
  profiles_delete: { profileId: string };
  profiles_switch_active: { profileId: string };
  auth_refresh_status: { profileId: string };
  auth_login_chatgpt: { profileId: string; runtime: RuntimeKind };
  limits_refresh: { profileId: string | null };
  limits_subscribe: { profileId: string | null };
  external_apply_profile: { controlScopeId: string; targetProfileId: string };
  wsl_detect_distros: undefined;
  wsl_sync_profile_homes: { profileId: string };
};

type CommandName = keyof CommandMap;

const now = Math.floor(Date.now() / 1000);
const MOCK_WINDOWS_USER = "example";
const MOCK_WSL_USER = "example";
const MOCK_APP_DATA_ROOT =
  `C:\\Users\\${MOCK_WINDOWS_USER}\\AppData\\Roaming\\CodexAuthAccountsManager`;
const MOCK_WINDOWS_DEFAULT_CODEX_HOME = `C:\\Users\\${MOCK_WINDOWS_USER}\\.codex`;
const MOCK_WSL_DEFAULT_CODEX_HOME = `/home/${MOCK_WSL_USER}/.codex`;

function mockWindowsProfileHome(profileId: string) {
  return `${MOCK_APP_DATA_ROOT}\\profiles\\windows\\${profileId}\\codex-home`;
}

function mockWslProfileHome(profileId: string) {
  return `${MOCK_WSL_DEFAULT_CODEX_HOME}/${profileId}`;
}

const mockProfiles: Profile[] = [
  {
    id: "profile-win",
    displayName: "Pro Workspace",
    chatgptAccountId: "acct-pro-001",
    planType: "pro",
    windowsCodexHome: mockWindowsProfileHome("profile-win"),
    wslCodexHome: mockWslProfileHome("pro"),
    windowsStorageMode: "file",
    wslStorageMode: "file",
    workspaceId: "ws-pro",
    isLimited: false,
    lastSnapshotAt: now - 120,
    isActive: true,
  },
  {
    id: "profile-team",
    displayName: "Team Workspace",
    chatgptAccountId: "acct-team-002",
    planType: "team",
    windowsCodexHome: mockWindowsProfileHome("profile-team"),
    wslCodexHome: mockWslProfileHome("team"),
    windowsStorageMode: "file",
    wslStorageMode: "file",
    workspaceId: "ws-team",
    isLimited: true,
    lastSnapshotAt: now - 900,
    isActive: false,
  },
  {
    id: "profile-pending",
    displayName: "Pending account",
    chatgptAccountId: null,
    planType: null,
    windowsCodexHome: mockWindowsProfileHome("profile-pending"),
    wslCodexHome: mockWslProfileHome("pending"),
    windowsStorageMode: "file",
    wslStorageMode: "file",
    workspaceId: null,
    isLimited: false,
    lastSnapshotAt: null,
    isActive: false,
  },
];

const mockSnapshots: RateLimitSnapshotRecord[] = [
  {
    profileId: "profile-win",
    limitId: "codex",
    planType: "pro",
    primaryUsedPercent: 42,
    primaryWindowMins: 300,
    primaryResetsAt: now + 7200,
    secondaryUsedPercent: 18,
    secondaryWindowMins: 10080,
    secondaryResetsAt: now + 200000,
    source: "manual",
    capturedAt: now - 120,
  },
  {
    profileId: "profile-team",
    limitId: "codex",
    planType: "team",
    primaryUsedPercent: 100,
    primaryWindowMins: 300,
    primaryResetsAt: now + 1800,
    secondaryUsedPercent: 74,
    secondaryWindowMins: 10080,
    secondaryResetsAt: now + 250000,
    source: "manual",
    capturedAt: now - 900,
  },
];

const mockEnvironment: EnvironmentSnapshot = {
  appDataRoot: MOCK_APP_DATA_ROOT,
  windowsDefaultCodexHome: MOCK_WINDOWS_DEFAULT_CODEX_HOME,
  wslDefaultCodexHome: MOCK_WSL_DEFAULT_CODEX_HOME,
  availableDistros: ["Ubuntu-24.04"],
  detectedExecutables: [
    {
      kind: "windowsCli",
      path: `C:\\Users\\${MOCK_WINDOWS_USER}\\AppData\\Roaming\\npm\\codex.cmd`,
      status: "detected",
      note: "Windows Codex CLI path detected.",
      detectedAt: now - 300,
    },
    {
      kind: "wslCli",
      path: "Ubuntu-24.04 -> codex",
      status: "detected",
      note: "WSL Codex CLI available in Ubuntu-24.04.",
      detectedAt: now - 300,
    },
    {
      kind: "desktopApp",
      path: "C:\\Program Files\\WindowsApps\\OpenAI.Codex_26.311.2262.0_x64__2p2nqsd0c76g0\\app\\Codex.exe",
      status: "detected",
      note: "Codex desktop app executable detected.",
      detectedAt: now - 300,
    },
  ] satisfies DetectedExecutable[],
};

const mockActivities: ActivityEntry[] = [
  {
    id: "activity-external",
    kind: "external",
    message:
      "Applied Pro Workspace to the shared Windows external Codex home. Running Codex surfaces may need restart.",
    createdAt: now - 180,
  },
  {
    id: "activity-sync",
    kind: "sync",
    message: "Synced Windows and WSL homes for Pro Workspace.",
    createdAt: now - 900,
  },
  {
    id: "activity-warning",
    kind: "warning",
    message: "Windows CLI and Desktop app currently share the same external Codex home.",
    createdAt: now - 1200,
  },
];

function sharedWindowsWarnings() {
  return [
    "Applying a profile here may also affect Desktop app because they share the same external Codex home.",
    "Running Codex surfaces may need a manual restart before they pick up a newly applied profile.",
  ];
}

function wslWarnings() {
  return [
    "Running Codex surfaces may need a manual restart before they pick up a newly applied profile.",
  ];
}

function mockProcess(
  pid: number,
  name: string,
  commandLine: string,
  executablePath: string,
): ExternalProcessInfo {
  return {
    pid,
    name,
    commandLine,
    executablePath,
  };
}

const mockControlScopes: ExternalControlScope[] = [
  {
    id: "windows-home",
    kind: "windowsHome",
    homePath: MOCK_WINDOWS_DEFAULT_CODEX_HOME,
    sharedAcrossRuntimes: ["windowsCli", "desktopApp"],
    observedAccountId: "acct-pro-001",
    matchedProfileId: "profile-win",
    processCount: 2,
    supportsLiveApply: true,
  },
  {
    id: "wsl-home:Ubuntu-24.04",
    kind: "wslDistroHome",
    homePath: MOCK_WSL_DEFAULT_CODEX_HOME,
    sharedAcrossRuntimes: ["wslCli"],
    observedAccountId: "acct-pro-001",
    matchedProfileId: "profile-win",
    processCount: 1,
    supportsLiveApply: true,
  },
];

const mockDetections: ExternalRuntimeDetection[] = [
  {
    id: "windowsCli",
    label: "Windows CLI",
    runtimeKind: "windowsCli",
    distroName: null,
    installationStatus: "detected",
    processes: [
      mockProcess(
        32010,
        "node.exe",
        `node C:\\Users\\${MOCK_WINDOWS_USER}\\AppData\\Roaming\\npm\\node_modules\\@openai\\codex\\bin\\codex.js`,
        "C:\\Program Files\\nodejs\\node.exe",
      ),
    ],
    observedHome: MOCK_WINDOWS_DEFAULT_CODEX_HOME,
    observedAccountId: "acct-pro-001",
    matchedProfileId: "profile-win",
    controlScopeId: "windows-home",
    warnings: sharedWindowsWarnings(),
    lastSeenAt: now - 60,
    canApplyProfile: true,
  },
  {
    id: "wslCli:Ubuntu-24.04",
    label: "WSL · Ubuntu-24.04",
    runtimeKind: "wslCli",
    distroName: "Ubuntu-24.04",
    installationStatus: "detected",
    processes: [
      {
        pid: 4210,
        name: "codex",
        commandLine: "codex",
        executablePath: null,
      },
    ],
    observedHome: MOCK_WSL_DEFAULT_CODEX_HOME,
    observedAccountId: "acct-pro-001",
    matchedProfileId: "profile-win",
    controlScopeId: "wsl-home:Ubuntu-24.04",
    warnings: wslWarnings(),
    lastSeenAt: now - 90,
    canApplyProfile: true,
  },
  {
    id: "desktopApp",
    label: "Desktop app",
    runtimeKind: "desktopApp",
    distroName: null,
    installationStatus: "detected",
    processes: [
      mockProcess(
        4892,
        "Codex.exe",
        "\"C:\\Program Files\\WindowsApps\\OpenAI.Codex_26.311.2262.0_x64__2p2nqsd0c76g0\\app\\Codex.exe\"",
        "C:\\Program Files\\WindowsApps\\OpenAI.Codex_26.311.2262.0_x64__2p2nqsd0c76g0\\app\\Codex.exe",
      ),
    ],
    observedHome: MOCK_WINDOWS_DEFAULT_CODEX_HOME,
    observedAccountId: "acct-pro-001",
    matchedProfileId: "profile-win",
    controlScopeId: "windows-home",
    warnings: sharedWindowsWarnings(),
    lastSeenAt: now - 45,
    canApplyProfile: true,
  },
];

let state: BootstrapState = {
  profiles: [...mockProfiles],
  latestSnapshots: [...mockSnapshots],
  environment: mockEnvironment,
  activities: [...mockActivities],
  externalControlScopes: [...mockControlScopes],
  externalRuntimeDetections: [...mockDetections],
  sessions: [],
};
const pendingLoginPolls = new Map<string, number>();

function cloneState(): BootstrapState {
  return JSON.parse(JSON.stringify(state)) as BootstrapState;
}

function ok<T>(message: string, data: T): ActionResponse<T> {
  return { message, data };
}

function replaceProfile(profileId: string, updater: (profile: Profile) => Profile) {
  state = {
    ...state,
    profiles: state.profiles.map((profile) =>
      profile.id === profileId ? updater(profile) : profile,
    ),
  };
}

function resolvePendingLogin(profileId: string) {
  replaceProfile(profileId, (entry) => ({
    ...entry,
    displayName: entry.workspaceId || "Account acct-new-03",
    chatgptAccountId: "acct-new-03",
    planType: "pro",
  }));
  pendingLoginPolls.delete(profileId);
}

function schedulePendingLogin(profileId: string) {
  pendingLoginPolls.set(profileId, 0);
}

function advancePendingLogins() {
  for (const [profileId, pollCount] of pendingLoginPolls.entries()) {
    const profile = state.profiles.find((entry) => entry.id === profileId) ?? null;
    if (!profile || profile.chatgptAccountId) {
      pendingLoginPolls.delete(profileId);
      continue;
    }

    const nextPollCount = pollCount + 1;
    if (nextPollCount >= 2) {
      resolvePendingLogin(profileId);
      continue;
    }

    pendingLoginPolls.set(profileId, nextPollCount);
  }
}

function updateScope(scopeId: string, updater: (scope: ExternalControlScope) => ExternalControlScope) {
  state = {
    ...state,
    externalControlScopes: state.externalControlScopes.map((scope) =>
      scope.id === scopeId ? updater(scope) : scope,
    ),
  };
}

function updateDetectionsForScope(
  scopeId: string,
  updater: (detection: ExternalRuntimeDetection) => ExternalRuntimeDetection,
) {
  state = {
    ...state,
    externalRuntimeDetections: state.externalRuntimeDetections.map((detection) =>
      detection.controlScopeId === scopeId ? updater(detection) : detection,
    ),
  };
}

function profileById(profileId: string) {
  return state.profiles.find((profile) => profile.id === profileId)!;
}

export async function mockInvoke<TCommand extends CommandName>(
  command: TCommand,
  payload?: CommandMap[TCommand],
): Promise<unknown> {
  switch (command) {
    case "bootstrap_state":
      advancePendingLogins();
      return cloneState();
    case "profiles_import_existing":
      return ok("Imported existing homes.", cloneState());
    case "profiles_create": {
      const args = payload as CommandMap["profiles_create"];
      const profile: Profile = {
        id: `profile-${state.profiles.length + 1}`,
        displayName: args.displayName,
        chatgptAccountId: null,
        planType: "pro",
        windowsCodexHome: mockWindowsProfileHome(String(state.profiles.length + 1)),
        wslCodexHome: mockWslProfileHome(String(state.profiles.length + 1)),
        windowsStorageMode: "file",
        wslStorageMode: "file",
        workspaceId: args.workspaceId,
        isLimited: false,
        lastSnapshotAt: null,
        isActive: false,
      };
      state = { ...state, profiles: [...state.profiles, profile] };
      return ok("Created profile.", profile);
    }
    case "profiles_begin_chatgpt_login": {
      const args = payload as CommandMap["profiles_begin_chatgpt_login"];
      const profile: Profile = {
        id: `profile-login-${state.profiles.length + 1}`,
        displayName: "Pending account",
        chatgptAccountId: null,
        planType: null,
        windowsCodexHome: mockWindowsProfileHome(`login-${state.profiles.length + 1}`),
        wslCodexHome: mockWslProfileHome(`login-${state.profiles.length + 1}`),
        windowsStorageMode: "file",
        wslStorageMode: "file",
        workspaceId: args.workspaceId,
        isLimited: false,
        lastSnapshotAt: null,
        isActive: false,
      };
      state = {
        ...state,
        profiles: [...state.profiles, profile],
        activities: [
          {
            id: `activity-login-${state.activities.length + 1}`,
            kind: "login",
            message: `Started ChatGPT login flow for ${profile.displayName} in ${args.runtime}.`,
            createdAt: now,
          },
          ...state.activities,
        ],
      };
      schedulePendingLogin(profile.id);
      return ok("Created a pending profile and started ChatGPT login.", {
        profile,
        loginStarted: true,
      } satisfies BeginChatgptLoginResult);
    }
    case "profiles_delete": {
      const args = payload as CommandMap["profiles_delete"];
      pendingLoginPolls.delete(args.profileId);
      state = {
        ...state,
        profiles: state.profiles.filter((p) => p.id !== args.profileId),
        latestSnapshots: state.latestSnapshots.filter((s) => s.profileId !== args.profileId),
        activities: [
          {
            id: `activity-delete-${state.activities.length + 1}`,
            kind: "import",
            message: `Deleted profile ${args.profileId}.`,
            createdAt: Math.floor(Date.now() / 1000),
          },
          ...state.activities,
        ],
      };
      return ok("Profile deleted.", cloneState());
    }
    case "profiles_switch_active": {
      const args = payload as CommandMap["profiles_switch_active"];
      state = {
        ...state,
        profiles: state.profiles.map((profile) => ({
          ...profile,
          isActive: profile.id === args.profileId,
        })),
      };
      return ok("Updated active profile.", cloneState());
    }
    case "auth_refresh_status": {
      const args = payload as CommandMap["auth_refresh_status"];
      let profile = state.profiles.find((entry) => entry.id === args.profileId)!;
      if (!profile.chatgptAccountId && profile.id.startsWith("profile-login-")) {
        resolvePendingLogin(args.profileId);
        profile = state.profiles.find((entry) => entry.id === args.profileId)!;
      }
      return ok("Refreshed auth status.", profile);
    }
    case "auth_login_chatgpt": {
      const args = payload as CommandMap["auth_login_chatgpt"];
      schedulePendingLogin(args.profileId);
      return ok("Started the login flow.", null);
    }
    case "limits_refresh":
    case "limits_subscribe":
      return ok("Loaded rate limits.", [...state.latestSnapshots]);
    case "external_apply_profile": {
      const args = payload as CommandMap["external_apply_profile"];
      const target = profileById(args.targetProfileId);
      if (!target.chatgptAccountId) {
        throw new Error("Target profile does not have auth available for this external runtime");
      }

      updateScope(args.controlScopeId, (scope) => ({
        ...scope,
        observedAccountId: target.chatgptAccountId,
        matchedProfileId: target.id,
      }));
      updateDetectionsForScope(args.controlScopeId, (detection) => ({
        ...detection,
        observedAccountId: target.chatgptAccountId,
        matchedProfileId: target.id,
        lastSeenAt: now,
      }));
      state = {
        ...state,
        activities: [
          {
            id: `activity-external-${state.activities.length + 1}`,
            kind: "external",
            message: `Applied ${target.displayName} to external runtime scope ${args.controlScopeId}.`,
            createdAt: now,
          },
          ...state.activities,
        ],
      };

      return ok(
        "Applied the selected profile to the external Codex runtime scope. Running Codex surfaces may need a manual restart to pick up the new auth.",
        state.externalControlScopes.find((scope) => scope.id === args.controlScopeId)!,
      );
    }
    case "wsl_detect_distros":
      return ok("Detected WSL distros.", [...state.environment.availableDistros]);
    case "wsl_sync_profile_homes": {
      const args = payload as CommandMap["wsl_sync_profile_homes"];
      return ok("Synced homes.", profileById(args.profileId));
    }
    default:
      throw new Error(`Unhandled mock command: ${command satisfies never}`);
  }
}
