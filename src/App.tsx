import { useEffect, useMemo, useState } from "react";
import {
  bootstrapState,
  createProfile,
  detectWslDistros,
  experimentalHotSwap,
  forceRelaunch,
  importExistingProfiles,
  importTokens,
  loginChatgpt,
  refreshAuthStatus,
  refreshLimits,
  startDesktopApp,
  startWindowsCli,
  startWslCli,
  switchActiveProfile,
  syncProfileHomes,
} from "./lib/api";
import { EnvironmentPanel } from "./components/EnvironmentPanel";
import { LimitBars } from "./components/LimitBars";
import { ProfileCard } from "./components/ProfileCard";
import { formatTimestamp } from "./lib/format";
import type {
  ActivityEntry,
  AuthPayload,
  BootstrapState,
  ManagedSession,
  Profile,
  RateLimitSnapshotRecord,
  RuntimeKind,
} from "./lib/types";

const EMPTY_TOKENS: AuthPayload = {
  authMode: "chatgpt",
  openaiApiKey: null,
  idToken: null,
  accessToken: null,
  refreshToken: null,
  accountId: null,
  lastRefresh: null,
};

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

  if (entry === "auth" || entry === "import" || entry === "sync") {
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
  const [newProfileName, setNewProfileName] = useState("Workspace Rotation");
  const [workspaceId, setWorkspaceId] = useState("");
  const [selectedRuntime, setSelectedRuntime] = useState<RuntimeKind>("windowsCli");
  const [selectedProfileByRuntime, setSelectedProfileByRuntime] = useState<
    Record<RuntimeKind, string | null>
  >({
    windowsCli: null,
    wslCli: null,
    desktopApp: null,
  });
  const [importTargetRuntime, setImportTargetRuntime] =
    useState<RuntimeKind>("windowsCli");
  const [tokenDraft, setTokenDraft] = useState<AuthPayload>(EMPTY_TOKENS);
  const [swapTargetProfileId, setSwapTargetProfileId] = useState<string | null>(null);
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

  const activeSessions = useMemo(() => state?.sessions ?? [], [state]);

  const selectedSessions = useMemo(
    () =>
      selectedProfile
        ? activeSessions.filter((session) => session.profileId === selectedProfile.id)
        : [],
    [activeSessions, selectedProfile],
  );

  useEffect(() => {
    if (!runtimeProfiles.length) {
      return;
    }

    if (!swapTargetProfileId || swapTargetProfileId === selectedProfileId) {
      const fallback =
        runtimeProfiles.find((profile) => profile.id !== selectedProfileId)?.id ?? null;
      setSwapTargetProfileId(fallback);
    }
  }, [runtimeProfiles, selectedProfileId, swapTargetProfileId]);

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
      const response = await createProfile(newProfileName, workspaceId || null);
      setFlash(response.message);
      setWorkspaceId("");
    }, "Created profile");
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

  async function handleImportTokens() {
    if (!selectedProfile) {
      return;
    }

    await mutate(async () => {
      const response = await importTokens(
        selectedProfile.id,
        importTargetRuntime,
        tokenDraft,
        importTargetRuntime === "windowsCli" ? "keyring" : "file",
      );
      setFlash(response.message);
      setTokenDraft(EMPTY_TOKENS);
    });
  }

  async function handleHotSwap(session: ManagedSession) {
    if (!swapTargetProfileId) {
      return;
    }

    await mutate(async () => {
      const response = await experimentalHotSwap(session.id, swapTargetProfileId);
      setFlash(response.message);
    });
  }

  async function handleForceRelaunch(session: ManagedSession) {
    if (!swapTargetProfileId) {
      return;
    }

    await mutate(async () => {
      const response = await forceRelaunch(session.id, swapTargetProfileId);
      setFlash(response.message);
    });
  }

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
                sessionsCount={
                  activeSessions.filter((session) => session.profileId === profile.id).length
                }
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
          <div className="panel-group-title">Create profile</div>
          <label className="field">
            <span>Name</span>
            <input
              value={newProfileName}
              onChange={(event) => setNewProfileName(event.target.value)}
              placeholder="Workspace Rotation"
            />
          </label>

          <label className="field">
            <span>Workspace ID</span>
            <input
              value={workspaceId}
              onChange={(event) => setWorkspaceId(event.target.value)}
              placeholder="Optional"
            />
          </label>

          <button onClick={handleCreateProfile}>Create profile</button>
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
            <span>{activeSessions.length} sessions</span>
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
                        Runtime overview first, then selected profile actions.
                      </p>
                    </div>
                  </div>

                  <EnvironmentPanel
                    environment={state.environment}
                    runtime={selectedRuntime}
                    profileCount={runtimeProfiles.length}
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
                        {detail(selectedProfile.planType, "Unknown plan")} ·{" "}
                        {detail(selectedProfile.chatgptAccountId, "Unknown account")} ·{" "}
                        {detail(selectedProfile.workspaceId, "Any workspace")}
                      </p>
                    </div>
                    <div className="workspace-status">
                      <span
                        className={`status-tag ${selectedProfile.isLimited ? "danger" : "ok"}`}
                      >
                        {selectedProfile.isLimited ? "Limited" : "Available"}
                      </span>
                    </div>
                  </div>
                </section>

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
                      <dt>Sessions</dt>
                      <dd>{selectedSessions.length}</dd>
                    </div>
                  </dl>
                </section>

                <section className="workspace-block">
                  <div className="workspace-section-head">
                    <h3>Launch</h3>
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

                  <div className="button-row">
                    {selectedRuntime === "windowsCli" ? (
                      <button
                        onClick={() =>
                          mutate(async () => {
                            const response = await startWindowsCli(
                              selectedProfile.id,
                              null,
                              null,
                            );
                            setFlash(response.message);
                          })
                        }
                      >
                        Start Windows CLI
                      </button>
                    ) : null}

                    {selectedRuntime === "wslCli" ? (
                      <button
                        onClick={() =>
                          mutate(async () => {
                            const response = await startWslCli(
                              selectedProfile.id,
                              null,
                              null,
                              null,
                            );
                            setFlash(response.message);
                          })
                        }
                      >
                        Start WSL CLI
                      </button>
                    ) : null}

                    {selectedRuntime === "desktopApp" ? (
                      <button
                        onClick={() =>
                          mutate(async () => {
                            const response = await startDesktopApp(selectedProfile.id);
                            setFlash(response.message);
                          })
                        }
                      >
                        Start Desktop App
                      </button>
                    ) : null}
                  </div>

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
                    <button
                      className="secondary"
                      onClick={() => handleLogin(selectedRuntime)}
                    >
                      Login in {RUNTIMES.find((runtime) => runtime.id === selectedRuntime)?.label}
                    </button>
                  </div>
                </section>

                <details className="workspace-block secondary-block">
                  <summary>More details</summary>
                  <div className="advanced-content">
                    <section className="subsection">
                      <div className="workspace-section-head">
                        <h3>Sessions</h3>
                      </div>

                      {activeSessions.length === 0 ? (
                        <div className="empty-state">No manager-owned sessions are active.</div>
                      ) : (
                        <div className="flat-list">
                          {activeSessions.map((session) => (
                            <div className="flat-list-row" key={session.id}>
                              <div>
                                <strong>{session.runtime}</strong>
                                <p>
                                  {session.profileId === selectedProfile.id
                                    ? "Selected profile"
                                    : "Another profile"}
                                </p>
                              </div>
                              <div className="row-main">
                                <code>{session.sessionCodexHome}</code>
                                <span>{session.status}</span>
                              </div>
                            </div>
                          ))}
                        </div>
                      )}
                    </section>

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

                <details className="workspace-block secondary-block">
                  <summary>Advanced</summary>
                  <div className="advanced-content">
                    <section className="subsection">
                      <div className="workspace-section-head">
                        <h3>Login and token import</h3>
                      </div>

                      <label className="field">
                        <span>Target runtime</span>
                        <select
                          value={importTargetRuntime}
                          onChange={(event) =>
                            setImportTargetRuntime(event.target.value as RuntimeKind)
                          }
                        >
                          <option value="windowsCli">Windows CLI</option>
                          <option value="wslCli">WSL CLI</option>
                          <option value="desktopApp">Desktop App</option>
                        </select>
                      </label>

                      <div className="token-grid">
                        <label className="field">
                          <span>Account ID</span>
                          <input
                            value={tokenDraft.accountId ?? ""}
                            onChange={(event) =>
                              setTokenDraft((current) => ({
                                ...current,
                                accountId: event.target.value,
                              }))
                            }
                          />
                        </label>
                        <label className="field">
                          <span>Access token</span>
                          <textarea
                            rows={4}
                            value={tokenDraft.accessToken ?? ""}
                            onChange={(event) =>
                              setTokenDraft((current) => ({
                                ...current,
                                accessToken: event.target.value,
                              }))
                            }
                          />
                        </label>
                        <label className="field">
                          <span>Refresh token</span>
                          <textarea
                            rows={4}
                            value={tokenDraft.refreshToken ?? ""}
                            onChange={(event) =>
                              setTokenDraft((current) => ({
                                ...current,
                                refreshToken: event.target.value,
                              }))
                            }
                          />
                        </label>
                        <label className="field">
                          <span>ID token</span>
                          <textarea
                            rows={4}
                            value={tokenDraft.idToken ?? ""}
                            onChange={(event) =>
                              setTokenDraft((current) => ({
                                ...current,
                                idToken: event.target.value,
                              }))
                            }
                          />
                        </label>
                      </div>

                      <button className="secondary" onClick={handleImportTokens}>
                        Import tokens
                      </button>
                    </section>

                    <section className="subsection">
                      <div className="workspace-section-head">
                        <h3>Experimental session controls</h3>
                      </div>

                      <label className="field">
                        <span>Target profile</span>
                        <select
                          value={swapTargetProfileId ?? ""}
                          onChange={(event) => setSwapTargetProfileId(event.target.value)}
                        >
                          <option value="" disabled>
                            Select target profile
                          </option>
                          {runtimeProfiles
                            .filter((profile) => profile.id !== selectedProfile.id)
                            .map((profile) => (
                              <option key={profile.id} value={profile.id}>
                                {profile.displayName}
                              </option>
                            ))}
                        </select>
                      </label>

                      {selectedSessions.length === 0 ? (
                        <div className="empty-state">
                          No active sessions are currently attached to this profile.
                        </div>
                      ) : (
                        <div className="flat-list">
                          {selectedSessions.map((session) => (
                            <div className="flat-list-row" key={session.id}>
                              <div>
                                <strong>{session.runtime}</strong>
                                <p>{session.executable}</p>
                              </div>
                              <div className="row-main">
                                <button
                                  className="secondary"
                                  onClick={() => handleHotSwap(session)}
                                >
                                  Hot-swap
                                </button>
                                <button
                                  className="secondary"
                                  onClick={() => handleForceRelaunch(session)}
                                >
                                  Force relaunch
                                </button>
                              </div>
                            </div>
                          ))}
                        </div>
                      )}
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
