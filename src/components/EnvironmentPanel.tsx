import type { EnvironmentSnapshot } from "../lib/types";

interface EnvironmentPanelProps {
  environment: EnvironmentSnapshot;
  onImportExisting: () => Promise<void>;
  onDetectWsl: () => Promise<void>;
}

export function EnvironmentPanel({
  environment,
  onImportExisting,
  onDetectWsl,
}: EnvironmentPanelProps) {
  return (
    <section className="environment-panel">
      <div className="panel-header">
        <div>
          <p className="eyebrow">Environment</p>
          <h2>Windows-hosted manager, WSL-aware runtime graph</h2>
        </div>
        <div className="toolbar">
          <button className="secondary" onClick={onDetectWsl}>
            Detect distros
          </button>
          <button onClick={onImportExisting}>Import existing Codex homes</button>
        </div>
      </div>

      <div className="environment-grid">
        <div className="environment-card">
          <span>App data root</span>
          <code>{environment.appDataRoot}</code>
        </div>
        <div className="environment-card">
          <span>Windows default home</span>
          <code>{environment.windowsDefaultCodexHome ?? "Not detected"}</code>
        </div>
        <div className="environment-card">
          <span>WSL default home</span>
          <code>{environment.wslDefaultCodexHome ?? "Not detected"}</code>
        </div>
        <div className="environment-card">
          <span>WSL distros</span>
          <strong>{environment.availableDistros.join(", ") || "No distro found"}</strong>
        </div>
      </div>

      <div className="executables-grid">
        {environment.detectedExecutables.map((executable) => (
          <div className="executable-card" key={executable.kind}>
            <div className="profile-card-top">
              <strong>{executable.kind}</strong>
              <span className={`pill ${executable.status === "detected" ? "good" : "warn"}`}>
                {executable.status}
              </span>
            </div>
            <code>{executable.path ?? "No executable path detected"}</code>
            <p>{executable.note}</p>
          </div>
        ))}
      </div>
    </section>
  );
}

