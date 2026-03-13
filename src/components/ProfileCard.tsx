import type { ManagedSession, Profile, RateLimitSnapshotRecord } from "../lib/types";
import { formatTimestamp } from "../lib/format";
import { LimitBars } from "./LimitBars";

interface ProfileCardProps {
  profile: Profile;
  snapshot?: RateLimitSnapshotRecord;
  sessions: ManagedSession[];
  onSwitch: (profileId: string) => Promise<void>;
  onRefreshLimits: (profileId: string) => Promise<void>;
  onRefreshAuth: (profileId: string) => Promise<void>;
  onSyncHomes: (profileId: string) => Promise<void>;
  onStartWindowsCli: (profileId: string) => Promise<void>;
  onStartWslCli: (profileId: string) => Promise<void>;
  onStartDesktopApp: (profileId: string) => Promise<void>;
}

export function ProfileCard({
  profile,
  snapshot,
  sessions,
  onSwitch,
  onRefreshLimits,
  onRefreshAuth,
  onSyncHomes,
  onStartWindowsCli,
  onStartWslCli,
  onStartDesktopApp,
}: ProfileCardProps) {
  return (
    <article className={`profile-card ${profile.isActive ? "active" : ""}`}>
      <div className="profile-card-top">
        <div>
          <p className="eyebrow">Profile</p>
          <h3>{profile.displayName}</h3>
        </div>
        <span className={`pill ${profile.isLimited ? "danger" : "good"}`}>
          {profile.isLimited ? "Limited" : "Launchable"}
        </span>
      </div>

      <div className="profile-meta">
        <div>
          <span>Account</span>
          <strong>{profile.chatgptAccountId ?? "Unknown"}</strong>
        </div>
        <div>
          <span>Plan</span>
          <strong>{profile.planType ?? "Unknown"}</strong>
        </div>
        <div>
          <span>Workspace</span>
          <strong>{profile.workspaceId ?? "Any"}</strong>
        </div>
        <div>
          <span>Last snapshot</span>
          <strong>{formatTimestamp(profile.lastSnapshotAt)}</strong>
        </div>
      </div>

      <LimitBars snapshot={snapshot} />

      <div className="path-grid">
        <div>
          <span>Windows `CODEX_HOME`</span>
          <code>{profile.windowsCodexHome}</code>
        </div>
        <div>
          <span>WSL `CODEX_HOME`</span>
          <code>{profile.wslCodexHome}</code>
        </div>
      </div>

      <div className="storage-grid">
        <div>
          <span>Windows store</span>
          <strong>{profile.windowsStorageMode}</strong>
        </div>
        <div>
          <span>WSL store</span>
          <strong>{profile.wslStorageMode}</strong>
        </div>
        <div>
          <span>Managed sessions</span>
          <strong>{sessions.length}</strong>
        </div>
      </div>

      <div className="action-grid">
        <button className="secondary" onClick={() => onSwitch(profile.id)}>
          {profile.isActive ? "Active profile" : "Set active"}
        </button>
        <button className="secondary" onClick={() => onRefreshLimits(profile.id)}>
          Refresh limits
        </button>
        <button className="secondary" onClick={() => onRefreshAuth(profile.id)}>
          Refresh auth
        </button>
        <button className="secondary" onClick={() => onSyncHomes(profile.id)}>
          Sync homes
        </button>
        <button onClick={() => onStartWindowsCli(profile.id)}>Start Windows CLI</button>
        <button onClick={() => onStartWslCli(profile.id)}>Start WSL CLI</button>
        <button onClick={() => onStartDesktopApp(profile.id)}>Start Desktop App</button>
      </div>
    </article>
  );
}

