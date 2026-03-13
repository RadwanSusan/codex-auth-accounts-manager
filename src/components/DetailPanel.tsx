import { RUNTIMES } from "../lib/constants";
import type {
  BootstrapState,
  ExternalControlScope,
  ExternalRuntimeDetection,
  Profile,
  RateLimitSnapshotRecord,
  RuntimeKind,
} from "../lib/types";
import { AccountSection } from "./AccountSection";
import { ActivityLog } from "./ActivityLog";
import { CollapsibleSection } from "./CollapsibleSection";
import { ExternalRuntimes } from "./ExternalRuntimes";
import { LimitBars } from "./LimitBars";

interface DetailPanelProps {
  profile: Profile | null;
  snapshot?: RateLimitSnapshotRecord;
  runtime: RuntimeKind;
  state: BootstrapState;
  runtimeDetections: ExternalRuntimeDetection[];
  externalControlScopes: ExternalControlScope[];
  profiles: Profile[];
  matchedSurfaceCount: number;
  liveProcessCount: number;
  needsLogin: boolean;
  onRefreshAuth: () => void;
  onRefreshLimits: () => void;
  onSetDefault: () => void;
  onSyncHomes: () => void;
  onDelete: () => void;
  onLogin: () => void;
  onApplyProfile: (controlScopeId: string) => Promise<void>;
  onImportExisting: () => void;
  onDetectWsl: () => void;
}

function runtimeHome(profile: Profile, runtime: RuntimeKind) {
  return runtime === "wslCli" ? profile.wslCodexHome : profile.windowsCodexHome;
}

function runtimeStore(profile: Profile, runtime: RuntimeKind) {
  return runtime === "wslCli" ? profile.wslStorageMode : profile.windowsStorageMode;
}

export function DetailPanel({
  profile,
  snapshot,
  runtime,
  state,
  runtimeDetections,
  externalControlScopes,
  profiles,
  matchedSurfaceCount,
  liveProcessCount,
  needsLogin,
  onRefreshAuth,
  onRefreshLimits,
  onSetDefault,
  onSyncHomes,
  onDelete,
  onLogin,
  onApplyProfile,
  onImportExisting,
  onDetectWsl,
}: DetailPanelProps) {
  if (!profile) {
    return (
      <div className="detail-panel">
        <div className="detail-empty">Select a profile to view details</div>
      </div>
    );
  }

  const runtimeLabel = RUNTIMES.find((r) => r.id === runtime)?.label ?? "";
  const statusClass = needsLogin ? "warn" : profile.isLimited ? "danger" : "ok";
  const statusText = needsLogin ? "Login required" : profile.isLimited ? "Limited" : "Available";

  return (
    <div className="detail-panel">
      <div className="detail-header">
        <h1 className="detail-title">{profile.displayName}</h1>
        <span className={`detail-status ${statusClass}`}>{statusText}</span>
      </div>

      {!needsLogin && (
        <p className="detail-subtitle">
          {profile.planType ?? "Unknown plan"} &middot;{" "}
          {profile.chatgptAccountId ?? "Unknown account"} &middot;{" "}
          {profile.workspaceId ?? "Any workspace"}
        </p>
      )}

      {needsLogin ? (
        <div className="login-section">
          <p className="login-prompt">
            Complete the ChatGPT login flow for {runtimeLabel} to activate this profile
            and enable external runtime control.
          </p>
          <div className="login-actions">
            <button type="button" className="primary" onClick={onLogin}>
              Continue login in {runtimeLabel}
            </button>
            <button type="button" onClick={onRefreshAuth}>Refresh auth</button>
            <button type="button" onClick={onSyncHomes}>Sync homes</button>
            <button type="button" className="danger-btn" onClick={onDelete}>Delete account</button>
          </div>

          <CollapsibleSection title="Details">
            <dl className="detail-grid">
              <div>
                <dt>Storage</dt>
                <dd>{runtimeStore(profile, runtime)}</dd>
              </div>
              <div>
                <dt>Home</dt>
                <dd><code>{runtimeHome(profile, runtime)}</code></dd>
              </div>
            </dl>
          </CollapsibleSection>
        </div>
      ) : (
        <>
          <CollapsibleSection
            title="Limits"
            defaultOpen
            actions={
              <button type="button" className="ghost" onClick={onRefreshLimits}>
                Refresh
              </button>
            }
          >
            <LimitBars snapshot={snapshot} />
          </CollapsibleSection>

          <CollapsibleSection title="Account" defaultOpen>
            <AccountSection
              profile={profile}
              runtime={runtime}
              matchedSurfaceCount={matchedSurfaceCount}
              liveProcessCount={liveProcessCount}
              onRefreshAuth={onRefreshAuth}
              onSetDefault={onSetDefault}
              onSyncHomes={onSyncHomes}
              onDelete={onDelete}
            />
          </CollapsibleSection>

          <CollapsibleSection
            title="External runtimes"
            badge={`${runtimeDetections.length}`}
          >
            <ExternalRuntimes
              runtime={runtime}
              detections={runtimeDetections}
              controlScopes={externalControlScopes}
              profiles={profiles}
              selectedProfile={profile}
              onApplyProfile={onApplyProfile}
            />
          </CollapsibleSection>
        </>
      )}

      <CollapsibleSection
        title="Environment"
        badge={runtimeLabel}
      >
        {(() => {
          const env = state.environment;
          const exec = env.detectedExecutables.find((e) => e.kind === runtime) ?? null;
          return (
            <>
              <dl className="env-grid">
                <div>
                  <dt>Executable</dt>
                  <dd><code>{exec?.path ?? "Not detected"}</code></dd>
                </div>
                <div>
                  <dt>Status</dt>
                  <dd>{exec?.status ?? "Unknown"}</dd>
                </div>
                <div>
                  <dt>App data</dt>
                  <dd><code>{env.appDataRoot}</code></dd>
                </div>
                {runtime === "windowsCli" && (
                  <div>
                    <dt>Windows home</dt>
                    <dd><code>{env.windowsDefaultCodexHome ?? "Not detected"}</code></dd>
                  </div>
                )}
                {runtime === "wslCli" && (
                  <>
                    <div>
                      <dt>WSL home</dt>
                      <dd><code>{env.wslDefaultCodexHome ?? "Not detected"}</code></dd>
                    </div>
                    <div>
                      <dt>Distros</dt>
                      <dd>{env.availableDistros.join(", ") || "None found"}</dd>
                    </div>
                  </>
                )}
              </dl>
              <div className="env-actions">
                <button type="button" onClick={onImportExisting}>Import existing</button>
                {runtime === "wslCli" && (
                  <button type="button" onClick={onDetectWsl}>Detect distros</button>
                )}
              </div>
            </>
          );
        })()}
      </CollapsibleSection>

      <CollapsibleSection
        title="Activity"
        badge={`${state.activities.length}`}
      >
        <ActivityLog activities={state.activities} />
      </CollapsibleSection>
    </div>
  );
}
