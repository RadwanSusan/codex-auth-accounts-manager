import { useEffect, useMemo, useState } from "react";
import {
  applyProfileToExternalScope,
  beginChatgptLogin,
  bootstrapState,
  detectWslDistros,
  importExistingProfiles,
  loginChatgpt,
  refreshAuthStatus,
  refreshLimits,
  switchActiveProfile,
  syncProfileHomes,
} from "./lib/api";
import { EnvironmentPanel } from "./components/EnvironmentPanel";
import { ExternalRuntimeList } from "./components/ExternalRuntimeList";
import { LimitBars } from "./components/LimitBars";
import { ProfileCard } from "./components/ProfileCard";
import { formatTimestamp } from "./lib/format";
import type {
  ActivityEntry,
  BootstrapState,
  Profile,
  RateLimitSnapshotRecord,
  RuntimeKind,
} from "./lib/types";

const RUNTIMES: Array<{ id: RuntimeKind; short: string; label: string }> = [
  { id: "windowsCli", short: "W", label: "Windows" },
  { id: "wslCli", short: "L", label: "WSL" },
  { id: "desktopApp", short: "D", label: "Desktop" },
];

function detail(value: string | null | undefined, fallback: string) {
  return value && value.trim() ? value : fallback;
}

function statusTone(entry: ActivityEntry["kind"]) {
  if (entry === "warning") {
    return "warn";
  }

  if (entry === "auth" || entry === "import" || entry === "sync" || entry === "external") {
    return "ok";
  }

  return "neutral";
}

function runtimeHome(profile: Profile, runtime: RuntimeKind) {
  if (runtime === "wslCli") {
    return profile.wslCodexHome;
  }

  return profile.windowsCodexHome;
}

function runtimeStore(profile: Profile, runtime: RuntimeKind) {
  if (runtime === "wslCli") {
    return profile.wslStorageMode;
  }

  return profile.windowsStorageMode;
}

function App() {
  const [state, setState] = useState<BootstrapState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [flash, setFlash] = useState<string | null>(null);
  const [lastLoadedAt, setLastLoadedAt] = useState<number | null>(null);
  const [workspaceId, setWorkspaceId] = useState("");
  const [selectedRuntime, setSelectedRuntime] = useState<RuntimeKind>("windowsCli");
  const [selectedProfileByRuntime, setSelectedProfileByRuntime] = useState<
    Record<RuntimeKind, string | null>
  >({
    windowsCli: null,
    wslCli: null,
    desktopApp: null,
  });
  const [sidebarOpen, setSidebarOpen] = useState(true);

  async function load() {
    setBusy(true);
    setError(null);

    try {
      const payload = await bootstrapState();
      setState(payload);
      setLastLoadedAt(Math.floor(Date.now() / 1000));
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : String(loadError));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    void load();
  }, []);

  const snapshotMap = useMemo(() => {
    const map = new Map<string, RateLimitSnapshotRecord>();
    state?.latestSnapshots.forEach((snapshot) => {
      const current = map.get(snapshot.profileId);
      if (!current || current.capturedAt < snapshot.capturedAt) {
        map.set(snapshot.profileId, snapshot);
      }
    });
    return map;
  }, [state]);

  const runtimeProfiles = useMemo(() => state?.profiles ?? [], [state]);

  useEffect(() => {
    if (!runtimeProfiles.length) {
      return;
    }

    setSelectedProfileByRuntime((current) => {
      const next = { ...current };
      for (const runtime of RUNTIMES) {
        const candidate = next[runtime.id];
        if (!candidate || !runtimeProfiles.some((profile) => profile.id === candidate)) {
          next[runtime.id] = runtimeProfiles[0]?.id ?? null;
        }
      }
      return next;
    });
  }, [runtimeProfiles]);

  const selectedProfileId = selectedProfileByRuntime[selectedRuntime];

  const selectedProfile = useMemo(
    () => runtimeProfiles.find((profile) => profile.id === selectedProfileId) ?? null,
    [runtimeProfiles, selectedProfileId],
  );

  const selectedSnapshot = useMemo(
    () =>
      selectedProfile ? (snapshotMap.get(selectedProfile.id) ?? undefined) : undefined,
    [selectedProfile, snapshotMap],
  );

  const externalRuntimeDetections = useMemo(
    () => state?.externalRuntimeDetections ?? [],
    [state],
  );
  const externalControlScopes = useMemo(
    () => state?.externalControlScopes ?? [],
    [state],
  );

  const runtimeDetections = useMemo(
    () =>
      externalRuntimeDetections.filter(
        (detection) => detection.runtimeKind === selectedRuntime,
      ),
    [externalRuntimeDetections, selectedRuntime],
  );

  const liveProcessCountByProfile = useMemo(() => {
    const map = new Map<string, number>();
    for (const detection of externalRuntimeDetections) {
      if (!detection.matchedProfileId) {
        continue;
      }
      map.set(
        detection.matchedProfileId,
        (map.get(detection.matchedProfileId) ?? 0) + detection.processes.length,
      );
    }
    return map;
  }, [externalRuntimeDetections]);

  const totalLiveProcessCount = useMemo(
    () =>
      externalRuntimeDetections.reduce(
        (total, detection) => total + detection.processes.length,
        0,
      ),
    [externalRuntimeDetections],
  );

  const selectedRuntimeLiveProcessCount = useMemo(
    () => runtimeDetections.reduce((total, detection) => total + detection.processes.length, 0),
    [runtimeDetections],
  );

  const selectedProfileLiveProcessCount =
    selectedProfile !== null ? (liveProcessCountByProfile.get(selectedProfile.id) ?? 0) : 0;
  const selectedProfileMatchedSurfaceCount =
    selectedProfile !== null
      ? externalRuntimeDetections.filter(
          (detection) => detection.matchedProfileId === selectedProfile.id,
        ).length
      : 0;

  async function mutate<T>(work: () => Promise<T>, successMessage?: string) {
    setBusy(true);
    setError(null);
    setFlash(null);

    try {
      await work();
      if (successMessage) {
        setFlash(successMessage);
      }
      await load();
    } catch (mutationError) {
      setError(mutationError instanceof Error ? mutationError.message : String(mutationError));
    } finally {
      setBusy(false);
    }
  }

  async function handleCreateProfile() {
    await mutate(async () => {
      const response = await beginChatgptLogin(workspaceId || null, selectedRuntime);
      setFlash(response.message);
      setSelectedProfileByRuntime((current) => ({
        ...current,
        [selectedRuntime]: response.data.id,
      }));
      setWorkspaceId("");
    });
  }

  async function handleLogin(runtime: RuntimeKind) {
    if (!selectedProfile) {
      return;
    }

    await mutate(async () => {
      const response = await loginChatgpt(selectedProfile.id, runtime);
      setFlash(response.message);
    });
  }

  async function handleApplyExternalScope(controlScopeId: string) {
    if (!selectedProfile) {
      return;
    }

    await mutate(async () => {
      const response = await applyProfileToExternalScope(controlScopeId, selectedProfile.id);
      setFlash(response.message);
    });
  }

  const selectedProfileNeedsLogin =
    selectedProfile !== null && !selectedProfile.chatgptAccountId;

  return (
    <div className="desktop-shell">
      <aside className="shell-rail" aria-label="Runtime rail">
        <button
          type="button"
          className="rail-logo"
          onClick={() => setSidebarOpen((current) => !current)}
          aria-label="Toggle runtime panel"
          aria-expanded={sidebarOpen}
        >
          CM
        </button>

        <nav className="rail-items">
          {RUNTIMES.map((runtime) => (
            <button
              type="button"
              key={runtime.id}
              className={`rail-item ${runtime.id === selectedRuntime ? "selected" : ""}`}
              onClick={() => setSelectedRuntime(runtime.id)}
              aria-pressed={runtime.id === selectedRuntime}
              aria-label={runtime.label}
              title={runtime.label}
            >
              {runtime.short}
            </button>
          ))}
        </nav>

        <button
          type="button"
          className="rail-item utility"
          onClick={() => setSidebarOpen(true)}
          aria-label="Open runtime panel"
        >
          →
        </button>
      </aside>

      <aside className={`shell-panel ${sidebarOpen ? "open" : "closed"}`}>
        <div className="panel-topbar">
          <div>
            <h1>{RUNTIMES.find((runtime) => runtime.id === selectedRuntime)?.label}</h1>
            <p>{runtimeProfiles.length} profiles available</p>
          </div>
          <button
            type="button"
            className="panel-toggle"
            onClick={() => setSidebarOpen(false)}
            aria-label="Collapse runtime panel"
          >
            ←
          </button>
        </div>

        <div className="panel-group">
          <div className="panel-group-title">Profiles in this runtime</div>
          <nav className="profile-panel-list" aria-label="Runtime profiles">
            {runtimeProfiles.map((profile) => (
              <ProfileCard
                key={profile.id}
                profile={profile}
                snapshot={snapshotMap.get(profile.id)}
                liveProcessCount={liveProcessCountByProfile.get(profile.id) ?? 0}
                runtime={selectedRuntime}
                isSelected={profile.id === selectedProfileId}
                onSelect={(profileId) =>
                  setSelectedProfileByRuntime((current) => ({
                    ...current,
                    [selectedRuntime]: profileId,
                  }))
                }
              />
            ))}
          </nav>
        </div>

        <div className="panel-group">
          <div className="panel-group-title">Add account</div>
          <label className="field">
            <span>Workspace ID (optional)</span>
            <input
              value={workspaceId}
              onChange={(event) => setWorkspaceId(event.target.value)}
              placeholder="Optional"
            />
          </label>

          <button onClick={handleCreateProfile}>
            Add account in{" "}
            {RUNTIMES.find((runtime) => runtime.id === selectedRuntime)?.label}
          </button>
        </div>
      </aside>

      <div className="shell-main">
        <header className="titlebar">
          <div className="titlebar-group">
            <button
              type="button"
              className="titlebar-icon"
              onClick={() => setSidebarOpen((current) => !current)}
              aria-label="Toggle runtime panel"
            >
              ☰
            </button>
            <span className="titlebar-label">
              {RUNTIMES.find((runtime) => runtime.id === selectedRuntime)?.label} ·{" "}
              {selectedProfile?.displayName ?? "No profile selected"}
            </span>
          </div>

          <div className="titlebar-group titlebar-meta">
            <span>{totalLiveProcessCount} live processes</span>
            <span>{formatTimestamp(lastLoadedAt)}</span>
          </div>
        </header>

        {(busy || error || flash) && (
          <section className="status-strip" aria-live="polite" aria-atomic="true">
            {busy ? <div className="status-line">Refreshing current state.</div> : null}
            {flash ? <div className="status-line status-line-ok">{flash}</div> : null}
            {error ? <div className="status-line status-line-error">{error}</div> : null}
          </section>
        )}

        {state ? (
          <main className="workspace">
            {selectedProfile ? (
              <>
                <section className="workspace-block">
                  <div className="workspace-head">
                    <div>
                      <h2>{RUNTIMES.find((runtime) => runtime.id === selectedRuntime)?.label}</h2>
                      <p className="workspace-meta">
                        External runtime detection first, then selected profile controls.
                      </p>
                    </div>
                  </div>

                  <EnvironmentPanel
                    environment={state.environment}
                    runtime={selectedRuntime}
                    profileCount={runtimeProfiles.length}
                    detectionCount={runtimeDetections.length}
                    liveProcessCount={selectedRuntimeLiveProcessCount}
                    onImportExisting={() =>
                      mutate(async () => {
                        const response = await importExistingProfiles();
                        setFlash(response.message);
                      })
                    }
                    onDetectWsl={() =>
                      mutate(async () => {
                        const response = await detectWslDistros();
                        setFlash(response.message);
                      })
                    }
                  />

                  <div className="runtime-profile-picks">
                    {runtimeProfiles.map((profile) => (
                      <button
                        type="button"
                        key={profile.id}
                        className={`runtime-profile-pick ${
                          profile.id === selectedProfileId ? "selected" : ""
                        }`}
                        onClick={() =>
                          setSelectedProfileByRuntime((current) => ({
                            ...current,
                            [selectedRuntime]: profile.id,
                          }))
                        }
                      >
                        {profile.displayName}
                      </button>
                    ))}
                  </div>
                </section>

                <section className="workspace-block">
                  <div className="workspace-head">
                    <div>
                      <h2>{selectedProfile.displayName}</h2>
                      <p className="workspace-meta">
                        {selectedProfileNeedsLogin
                          ? "Login required for this profile."
                          : `${detail(selectedProfile.planType, "Unknown plan")} · ${detail(
                              selectedProfile.chatgptAccountId,
                              "Unknown account",
                            )} · ${detail(selectedProfile.workspaceId, "Any workspace")}`}
                      </p>
                    </div>
                    <div className="workspace-status">
                      <span
                        className={`status-tag ${
                          selectedProfileNeedsLogin
                            ? "warn"
                            : selectedProfile.isLimited
                              ? "danger"
                              : "ok"
                        }`}
                      >
                        {selectedProfileNeedsLogin
                          ? "Login required"
                          : selectedProfile.isLimited
                            ? "Limited"
                            : "Available"}
                      </span>
                    </div>
                  </div>
                </section>

                {selectedProfileNeedsLogin ? (
                  <section className="workspace-block">
                    <div className="workspace-section-head">
                      <h3>Login required</h3>
                      <button
                        className="secondary"
                        onClick={() =>
                          mutate(async () => {
                            const response = await refreshAuthStatus(selectedProfile.id);
                            setFlash(response.message);
                          })
                        }
                      >
                        Refresh auth
                      </button>
                    </div>

                    <p className="workspace-meta">
                      Finish the ChatGPT login flow for this runtime to save the account and enable
                      external runtime control.
                    </p>

                    <div className="button-row">
                      <button onClick={() => handleLogin(selectedRuntime)}>
                        Continue login in{" "}
                        {RUNTIMES.find((runtime) => runtime.id === selectedRuntime)?.label}
                      </button>
                      <button
                        className="secondary"
                        onClick={() =>
                          mutate(async () => {
                            const response = await syncProfileHomes(selectedProfile.id);
                            setFlash(response.message);
                          })
                        }
                      >
                        Sync homes
                      </button>
                    </div>

                    <details className="details-block">
                      <summary>Details</summary>
                      <div className="details-content">
                        <dl className="detail-grid">
                          <div>
                            <dt>Store</dt>
                            <dd>{runtimeStore(selectedProfile, selectedRuntime)}</dd>
                          </div>
                          <div>
                            <dt>Home</dt>
                            <dd>
                              <code>{runtimeHome(selectedProfile, selectedRuntime)}</code>
                            </dd>
                          </div>
                        </dl>
                      </div>
                    </details>
                  </section>
                ) : (
                  <>
                    <section className="workspace-block">
                      <div className="workspace-section-head">
                        <h3>Limits</h3>
                        <button
                          className="secondary"
                          onClick={() =>
                            mutate(async () => {
                              const response = await refreshLimits(selectedProfile.id);
                              setFlash(response.message);
                            })
                          }
                        >
                          Refresh
                        </button>
                      </div>
                      <LimitBars snapshot={selectedSnapshot} />
                    </section>

                    <section className="workspace-block">
                      <div className="workspace-section-head">
                        <h3>Account</h3>
                        <div className="workspace-actions">
                          <button
                            className="secondary"
                            onClick={() =>
                              mutate(async () => {
                                const response = await refreshAuthStatus(selectedProfile.id);
                                setFlash(response.message);
                              })
                            }
                          >
                            Refresh auth
                          </button>
                          <button
                            className="secondary"
                            onClick={() =>
                              mutate(async () => {
                                const response = await switchActiveProfile(selectedProfile.id);
                                setFlash(response.message);
                              })
                            }
                          >
                            {selectedProfile.isActive ? "Already default" : "Set default"}
                          </button>
                        </div>
                      </div>

                      <dl className="detail-grid">
                        <div>
                          <dt>Store</dt>
                          <dd>{runtimeStore(selectedProfile, selectedRuntime)}</dd>
                        </div>
                        <div>
                          <dt>Home</dt>
                          <dd>
                            <code>{runtimeHome(selectedProfile, selectedRuntime)}</code>
                          </dd>
                        </div>
                        <div>
                          <dt>Last snapshot</dt>
                          <dd>{formatTimestamp(selectedProfile.lastSnapshotAt)}</dd>
                        </div>
                        <div>
                          <dt>External matches</dt>
                          <dd>
                            {selectedProfileMatchedSurfaceCount} surfaces ·{" "}
                            {selectedProfileLiveProcessCount} live processes
                          </dd>
                        </div>
                      </dl>

                      <div className="button-row secondary-row">
                        <button
                          className="secondary"
                          onClick={() =>
                            mutate(async () => {
                              const response = await syncProfileHomes(selectedProfile.id);
                              setFlash(response.message);
                            })
                          }
                        >
                          Sync homes
                        </button>
                      </div>
                    </section>

                    <section className="workspace-block">
                      <div className="workspace-section-head">
                        <h3>External runtimes</h3>
                      </div>

                      <p className="workspace-meta">
                        Detected Codex surfaces outside the manager. Applying a profile here
                        rewrites the real external runtime home for this scope.
                      </p>

                      <ExternalRuntimeList
                        runtime={selectedRuntime}
                        detections={runtimeDetections}
                        controlScopes={externalControlScopes}
                        profiles={runtimeProfiles}
                        selectedProfile={selectedProfile}
                        onApplyProfile={handleApplyExternalScope}
                      />
                    </section>
                  </>
                )}

                <details className="workspace-block secondary-block">
                  <summary>More details</summary>
                  <div className="advanced-content">
                    <section className="subsection">
                      <div className="workspace-section-head">
                        <h3>Activity</h3>
                      </div>

                      <div className="flat-list">
                        {state.activities.map((entry) => (
                          <div className="flat-list-row" key={entry.id}>
                            <div>
                              <strong>{entry.kind}</strong>
                              <p>{entry.message}</p>
                            </div>
                            <div className="row-main">
                              <span className={`status-tag ${statusTone(entry.kind)}`}>
                                {entry.kind}
                              </span>
                              <span>{formatTimestamp(entry.createdAt)}</span>
                            </div>
                          </div>
                        ))}
                      </div>
                    </section>
                  </div>
                </details>
              </>
            ) : (
              <div className="empty-state large">
                Select a profile from the panel to open its workspace.
              </div>
            )}
          </main>
        ) : (
          <div className="empty-state large">Loading manager state…</div>
        )}
      </div>
    </div>
  );
}

export default App;
