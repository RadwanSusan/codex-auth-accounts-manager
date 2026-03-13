import type { EnvironmentSnapshot, RuntimeKind } from "../lib/types";

interface EnvironmentPanelProps {
  environment: EnvironmentSnapshot;
  runtime: RuntimeKind;
  profileCount: number;
  detectionCount: number;
  liveProcessCount: number;
  onImportExisting: () => Promise<void>;
  onDetectWsl: () => Promise<void>;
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

export function EnvironmentPanel({
  environment,
  runtime,
  profileCount,
  detectionCount,
  liveProcessCount,
  onImportExisting,
  onDetectWsl,
}: EnvironmentPanelProps) {
  const executable =
    environment.detectedExecutables.find((entry) => entry.kind === runtime) ?? null;

  return (
    <div className="environment-content">
      <div className="runtime-summary">
        <div>
          <strong>{runtimeLabel(runtime)}</strong>
          <p>
            {profileCount} profiles available. {detectionCount} external surfaces tracked.{" "}
            {liveProcessCount} live processes observed.
          </p>
        </div>
        <span className={`status-tag ${executable?.status === "detected" ? "ok" : "neutral"}`}>
          {executable?.status ?? "unknown"}
        </span>
      </div>

      <dl className="detail-grid">
        <div>
          <dt>Executable</dt>
          <dd>
            <code>{executable?.path ?? "Not detected"}</code>
          </dd>
        </div>
        <div>
          <dt>App data root</dt>
          <dd>
            <code>{environment.appDataRoot}</code>
          </dd>
        </div>
        {runtime === "windowsCli" ? (
          <div>
            <dt>Windows home</dt>
            <dd>
              <code>{environment.windowsDefaultCodexHome ?? "Not detected"}</code>
            </dd>
          </div>
        ) : null}
        {runtime === "wslCli" ? (
          <>
            <div>
              <dt>WSL home</dt>
              <dd>
                <code>{environment.wslDefaultCodexHome ?? "Not detected"}</code>
              </dd>
            </div>
            <div>
              <dt>Distros</dt>
              <dd>{environment.availableDistros.join(", ") || "No distro found"}</dd>
            </div>
          </>
        ) : null}
      </dl>

      <div className="button-row secondary-row">
        <button className="secondary" onClick={onImportExisting}>
          Import existing homes
        </button>
        {runtime === "wslCli" ? (
          <button className="secondary" onClick={onDetectWsl}>
            Detect distros
          </button>
        ) : null}
      </div>
    </div>
  );
}
