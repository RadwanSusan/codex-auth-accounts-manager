import { formatTimestamp } from "../lib/format";
import type {
  ExternalControlScope,
  ExternalRuntimeDetection,
  Profile,
  RuntimeKind,
} from "../lib/types";

interface ExternalRuntimeListProps {
  runtime: RuntimeKind;
  detections: ExternalRuntimeDetection[];
  controlScopes: ExternalControlScope[];
  profiles: Profile[];
  selectedProfile: Profile;
  onApplyProfile: (controlScopeId: string) => Promise<void>;
}

function pluralize(value: number, singular: string, plural: string) {
  return `${value} ${value === 1 ? singular : plural}`;
}

function runtimeLabel(runtime: RuntimeKind) {
  if (runtime === "windowsCli") {
    return "Windows CLI";
  }

  if (runtime === "wslCli") {
    return "WSL CLI";
  }

  return "Desktop app";
}

function installationTone(detection: ExternalRuntimeDetection) {
  if (detection.processes.length > 0) {
    return "ok";
  }

  if (detection.installationStatus === "missing") {
    return "danger";
  }

  if (detection.installationStatus === "unsupported") {
    return "warn";
  }

  return "neutral";
}

function matchedProfileLabel(
  detection: ExternalRuntimeDetection,
  profiles: Profile[],
  selectedProfileId: string,
) {
  const matchedProfile =
    profiles.find((profile) => profile.id === detection.matchedProfileId) ?? null;

  if (!matchedProfile && detection.observedAccountId) {
    return "Unmanaged external account";
  }

  if (!matchedProfile) {
    return "No account observed";
  }

  if (matchedProfile.id === selectedProfileId) {
    return `${matchedProfile.displayName} · selected`;
  }

  return matchedProfile.displayName;
}

export function ExternalRuntimeList({
  runtime,
  detections,
  controlScopes,
  profiles,
  selectedProfile,
  onApplyProfile,
}: ExternalRuntimeListProps) {
  const scopeMap = new Map(controlScopes.map((scope) => [scope.id, scope]));

  if (!detections.length) {
    return (
      <div className="empty-state">
        No detected {runtimeLabel(runtime).toLowerCase()} surfaces are available right now.
      </div>
    );
  }

  return (
    <div className="external-runtime-list">
      {detections.map((detection) => {
        const scope =
          detection.controlScopeId !== null
            ? (scopeMap.get(detection.controlScopeId) ?? null)
            : null;
        const canApply =
          detection.canApplyProfile &&
          detection.controlScopeId !== null &&
          selectedProfile.chatgptAccountId !== null;

        return (
          <section className="external-runtime-card" key={detection.id}>
            <div className="workspace-section-head">
              <div>
                <h4>{detection.label}</h4>
                <p className="workspace-meta">
                  {detection.processes.length
                    ? `${pluralize(detection.processes.length, "live process", "live processes")} observed`
                    : "No live process observed right now"}
                </p>
              </div>
              <span className={`status-tag ${installationTone(detection)}`}>
                {detection.processes.length ? "running" : detection.installationStatus}
              </span>
            </div>

            <dl className="detail-grid">
              <div>
                <dt>Observed home</dt>
                <dd>
                  <code>{detection.observedHome ?? "Not observed"}</code>
                </dd>
              </div>
              <div>
                <dt>Detected account</dt>
                <dd>{detection.observedAccountId ?? "No account observed"}</dd>
              </div>
              <div>
                <dt>Matched profile</dt>
                <dd>
                  {matchedProfileLabel(detection, profiles, selectedProfile.id)}
                </dd>
              </div>
              <div>
                <dt>Last seen</dt>
                <dd>{formatTimestamp(detection.lastSeenAt)}</dd>
              </div>
              <div>
                <dt>Control scope</dt>
                <dd>{scope ? scope.sharedAcrossRuntimes.map(runtimeLabel).join(", ") : "Unavailable"}</dd>
              </div>
              <div>
                <dt>Apply target</dt>
                <dd>{selectedProfile.displayName}</dd>
              </div>
            </dl>

            {detection.processes.length ? (
              <div className="process-stack">
                {detection.processes.map((process) => (
                  <div className="process-pill" key={`${detection.id}-${process.pid ?? process.name}`}>
                    {process.pid ? `PID ${process.pid}` : process.name}
                  </div>
                ))}
              </div>
            ) : null}

            {detection.warnings.length ? (
              <div className="warning-stack">
                {detection.warnings.map((warning) => (
                  <div className="warning-row" key={`${detection.id}-${warning}`}>
                    {warning}
                  </div>
                ))}
              </div>
            ) : null}

            <div className="button-row secondary-row">
              <button
                type="button"
                disabled={!canApply}
                onClick={() =>
                  detection.controlScopeId
                    ? void onApplyProfile(detection.controlScopeId)
                    : undefined
                }
              >
                Apply selected profile
              </button>
            </div>
          </section>
        );
      })}
    </div>
  );
}
