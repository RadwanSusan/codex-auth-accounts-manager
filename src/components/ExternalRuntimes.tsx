import { formatTimestamp } from "../lib/format";
import type {
  ExternalControlScope,
  ExternalRuntimeDetection,
  Profile,
  RuntimeKind,
} from "../lib/types";

interface ExternalRuntimesProps {
  runtime: RuntimeKind;
  detections: ExternalRuntimeDetection[];
  controlScopes: ExternalControlScope[];
  profiles: Profile[];
  selectedProfile: Profile;
  onApplyProfile: (controlScopeId: string) => Promise<void>;
}

function statusTone(detection: ExternalRuntimeDetection) {
  if (detection.processes.length > 0) return "ok";
  if (detection.installationStatus === "missing") return "danger";
  if (detection.installationStatus === "unsupported") return "warn";
  return "neutral";
}

function statusLabel(detection: ExternalRuntimeDetection) {
  if (detection.processes.length > 0) return "Running";
  return detection.installationStatus;
}

function matchLabel(
  detection: ExternalRuntimeDetection,
  profiles: Profile[],
  selectedId: string,
) {
  const matched = profiles.find((p) => p.id === detection.matchedProfileId) ?? null;
  if (!matched && detection.observedAccountId) return "Unmanaged";
  if (!matched) return "None";
  if (matched.id === selectedId) return `${matched.displayName} (selected)`;
  return matched.displayName;
}

export function ExternalRuntimes({
  detections,
  controlScopes,
  profiles,
  selectedProfile,
  onApplyProfile,
}: ExternalRuntimesProps) {
  const scopeMap = new Map(controlScopes.map((s) => [s.id, s]));

  if (!detections.length) {
    return <div className="empty-state">No external surfaces detected right now.</div>;
  }

  return (
    <div className="ext-list">
      {detections.map((det) => {
        const canApply =
          det.canApplyProfile &&
          det.controlScopeId !== null &&
          selectedProfile.chatgptAccountId !== null;

        return (
          <div className="ext-card" key={det.id}>
            <div className="ext-card-head">
              <span className="ext-card-title">{det.label}</span>
              <span className={`ext-card-status ${statusTone(det)}`}>
                {statusLabel(det)}
              </span>
            </div>

            <div className="ext-card-detail">
              <strong>Profile:</strong> {matchLabel(det, profiles, selectedProfile.id)}
              {det.observedHome && (
                <>
                  {" \u00b7 "}
                  <strong>Home:</strong> <code>{det.observedHome}</code>
                </>
              )}
              {det.lastSeenAt && (
                <>
                  {" \u00b7 "}
                  <strong>Seen:</strong> {formatTimestamp(det.lastSeenAt)}
                </>
              )}
            </div>

            {det.processes.length > 0 && (
              <div className="ext-card-processes">
                {det.processes.map((proc) => (
                  <span className="process-pill" key={`${det.id}-${proc.pid ?? proc.name}`}>
                    {proc.pid ? `PID ${proc.pid}` : proc.name}
                  </span>
                ))}
              </div>
            )}

            {det.warnings.length > 0 && (
              <div className="ext-card-warnings">
                {det.warnings.map((w) => (
                  <div className="ext-warning" key={`${det.id}-${w}`}>{w}</div>
                ))}
              </div>
            )}

            <div className="ext-card-footer">
              <button
                type="button"
                className="primary"
                disabled={!canApply}
                onClick={() =>
                  det.controlScopeId
                    ? void onApplyProfile(det.controlScopeId)
                    : undefined
                }
              >
                Apply {selectedProfile.displayName}
              </button>
            </div>
          </div>
        );
      })}
    </div>
  );
}
