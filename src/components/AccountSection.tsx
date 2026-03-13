import { formatTimestamp } from "../lib/format";
import type { Profile, RuntimeKind } from "../lib/types";

interface AccountSectionProps {
  profile: Profile;
  runtime: RuntimeKind;
  matchedSurfaceCount: number;
  liveProcessCount: number;
  onRefreshAuth: () => void;
  onSetDefault: () => void;
  onSyncHomes: () => void;
  onDelete: () => void;
}

function runtimeHome(profile: Profile, runtime: RuntimeKind) {
  return runtime === "wslCli" ? profile.wslCodexHome : profile.windowsCodexHome;
}

function runtimeStore(profile: Profile, runtime: RuntimeKind) {
  return runtime === "wslCli" ? profile.wslStorageMode : profile.windowsStorageMode;
}

export function AccountSection({
  profile,
  runtime,
  matchedSurfaceCount,
  liveProcessCount,
  onRefreshAuth,
  onSetDefault,
  onSyncHomes,
  onDelete,
}: AccountSectionProps) {
  return (
    <>
      <dl className="detail-grid">
        <div>
          <dt>Plan</dt>
          <dd>{profile.planType ?? "Unknown"}</dd>
        </div>
        <div>
          <dt>Account</dt>
          <dd>{profile.chatgptAccountId ?? "None"}</dd>
        </div>
        <div>
          <dt>Workspace</dt>
          <dd>{profile.workspaceId ?? "Any"}</dd>
        </div>
        <div>
          <dt>Storage</dt>
          <dd>{runtimeStore(profile, runtime)}</dd>
        </div>
        <div>
          <dt>Home</dt>
          <dd><code>{runtimeHome(profile, runtime)}</code></dd>
        </div>
        <div>
          <dt>Last snapshot</dt>
          <dd>{formatTimestamp(profile.lastSnapshotAt)}</dd>
        </div>
        <div>
          <dt>External matches</dt>
          <dd>
            {matchedSurfaceCount} surface{matchedSurfaceCount !== 1 ? "s" : ""},{" "}
            {liveProcessCount} live
          </dd>
        </div>
        <div>
          <dt>Default</dt>
          <dd>{profile.isActive ? "Yes" : "No"}</dd>
        </div>
      </dl>

      <div className="section-actions" style={{ marginTop: "var(--sp-4)" }}>
        <button type="button" onClick={onRefreshAuth}>Refresh auth</button>
        <button
          type="button"
          onClick={onSetDefault}
          disabled={profile.isActive}
        >
          {profile.isActive ? "Default" : "Set default"}
        </button>
        <button type="button" onClick={onSyncHomes}>Sync homes</button>
        <button type="button" className="danger-btn" onClick={onDelete}>Delete account</button>
      </div>
    </>
  );
}
