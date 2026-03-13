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
import type {
  AuthPayload,
  BootstrapState,
  ManagedSession,
  Profile,
  RateLimitSnapshotRecord,
  RuntimeKind,
} from "./lib/types";
import { formatTimestamp } from "./lib/format";
import { EnvironmentPanel } from "./components/EnvironmentPanel";
import { ProfileCard } from "./components/ProfileCard";

const EMPTY_TOKENS: AuthPayload = {
  authMode: "chatgpt",
  openaiApiKey: null,
  idToken: null,
  accessToken: null,
  refreshToken: null,
  accountId: null,
  lastRefresh: null,
};

function App() {
  const [state, setState] = useState<BootstrapState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [flash, setFlash] = useState<string | null>(null);
  const [newProfileName, setNewProfileName] = useState("Workspace Rotation");
  const [workspaceId, setWorkspaceId] = useState("");
  const [selectedProfileId, setSelectedProfileId] = useState<string | null>(null);
  const [importTargetProfileId, setImportTargetProfileId] = useState<string | null>(null);
  const [importTargetRuntime, setImportTargetRuntime] = useState<RuntimeKind>("windowsCli");
  const [tokenDraft, setTokenDraft] = useState<AuthPayload>(EMPTY_TOKENS);
  const [swapTargetProfileId, setSwapTargetProfileId] = useState<string | null>(null);

  async function load() {
    setBusy(true);
    setError(null);

    try {
      const payload = await bootstrapState();
      setState(payload);

      if (!selectedProfileId && payload.profiles[0]) {
        setSelectedProfileId(payload.profiles[0].id);
        setImportTargetProfileId(payload.profiles[0].id);
      }

      if (!swapTargetProfileId && payload.profiles[1]) {
        setSwapTargetProfileId(payload.profiles[1].id);
      }
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : String(loadError));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    void load();
  }, []);

  useEffect(() => {
    if (!flash) {
      return;
    }

    const timeout = window.setTimeout(() => setFlash(null), 4000);
    return () => window.clearTimeout(timeout);
  }, [flash]);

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

  const selectedProfile = useMemo(
    () => state?.profiles.find((profile) => profile.id === selectedProfileId) ?? null,
    [selectedProfileId, state],
  );

  const activeSessions = useMemo(() => state?.sessions ?? [], [state]);

  async function mutate<T>(work: () => Promise<T>, successMessage?: string) {
    setBusy(true);
    setError(null);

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
    if (!importTargetProfileId) {
      return;
    }

    await mutate(async () => {
      const response = await importTokens(
        importTargetProfileId,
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
    <div className="app-shell">
      <header className="hero">
        <div>
          <p className="eyebrow">Experimental Control Plane</p>
          <h1>Codex multi-profile manager for Windows and WSL</h1>
          <p className="hero-copy">
            This build isolates Codex account state per profile, imports existing homes, surfaces
            5-hour and weekly windows from live snapshots, and keeps hot-swap behind an explicit
            fallback to managed relaunch.
          </p>
        </div>
        <div className="hero-status">
          <div>
            <span>Profiles</span>
            <strong>{state?.profiles.length ?? 0}</strong>
          </div>
          <div>
            <span>Managed sessions</span>
            <strong>{state?.sessions.length ?? 0}</strong>
          </div>
          <div>
            <span>Last refresh</span>
            <strong>{state ? formatTimestamp(Math.floor(Date.now() / 1000)) : "Loading"}</strong>
          </div>
        </div>
      </header>

      {error ? <div className="banner error">{error}</div> : null}
      {flash ? <div className="banner success">{flash}</div> : null}
      {busy ? <div className="banner neutral">Working…</div> : null}

      {state ? (
        <>
          <EnvironmentPanel
            environment={state.environment}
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

          <section className="two-column">
            <div className="panel">
              <div className="panel-header">
                <div>
                  <p className="eyebrow">Create and seed profiles</p>
                  <h2>Manager-owned profile homes</h2>
                </div>
              </div>

              <label className="field">
                <span>Display name</span>
                <input
                  value={newProfileName}
                  onChange={(event) => setNewProfileName(event.target.value)}
                  placeholder="Team workspace rotation"
                />
              </label>

              <label className="field">
                <span>Restricted workspace ID</span>
                <input
                  value={workspaceId}
                  onChange={(event) => setWorkspaceId(event.target.value)}
                  placeholder="Optional forced_chatgpt_workspace_id"
                />
              </label>

              <button onClick={handleCreateProfile}>Create profile</button>

              <div className="divider" />

              <div className="panel-header compact">
                <div>
                  <p className="eyebrow">ChatGPT login</p>
                  <h3>Launch Codex-managed login flow</h3>
                </div>
              </div>

              <label className="field">
                <span>Selected profile</span>
                <select
                  value={selectedProfileId ?? ""}
                  onChange={(event) => {
                    setSelectedProfileId(event.target.value);
                    setImportTargetProfileId(event.target.value);
                  }}
                >
                  <option value="" disabled>
                    Select a profile
                  </option>
                  {state.profiles.map((profile) => (
                    <option key={profile.id} value={profile.id}>
                      {profile.displayName}
                    </option>
                  ))}
                </select>
              </label>

              <div className="action-grid">
                <button className="secondary" onClick={() => handleLogin("windowsCli")}>
                  Login via Windows CLI
                </button>
                <button className="secondary" onClick={() => handleLogin("wslCli")}>
                  Login via WSL CLI
                </button>
              </div>

              <div className="divider" />

              <div className="panel-header compact">
                <div>
                  <p className="eyebrow">Token import</p>
                  <h3>Experimental internal-token seeding</h3>
                </div>
              </div>

              <label className="field">
                <span>Target runtime</span>
                <select
                  value={importTargetRuntime}
                  onChange={(event) => setImportTargetRuntime(event.target.value as RuntimeKind)}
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
                      setTokenDraft((current) => ({ ...current, accountId: event.target.value }))
                    }
                  />
                </label>
                <label className="field">
                  <span>Access token</span>
                  <textarea
                    rows={5}
                    value={tokenDraft.accessToken ?? ""}
                    onChange={(event) =>
                      setTokenDraft((current) => ({ ...current, accessToken: event.target.value }))
                    }
                  />
                </label>
                <label className="field">
                  <span>Refresh token</span>
                  <textarea
                    rows={4}
                    value={tokenDraft.refreshToken ?? ""}
                    onChange={(event) =>
                      setTokenDraft((current) => ({ ...current, refreshToken: event.target.value }))
                    }
                  />
                </label>
                <label className="field">
                  <span>ID token</span>
                  <textarea
                    rows={4}
                    value={tokenDraft.idToken ?? ""}
                    onChange={(event) =>
                      setTokenDraft((current) => ({ ...current, idToken: event.target.value }))
                    }
                  />
                </label>
              </div>

              <button onClick={handleImportTokens}>Import tokens into managed profile</button>
            </div>

            <div className="panel">
              <div className="panel-header">
                <div>
                  <p className="eyebrow">Managed sessions</p>
                  <h2>Hot-swap and relaunch control</h2>
                </div>
              </div>

              <label className="field">
                <span>Swap target profile</span>
                <select
                  value={swapTargetProfileId ?? ""}
                  onChange={(event) => setSwapTargetProfileId(event.target.value)}
                >
                  <option value="" disabled>
                    Select target profile
                  </option>
                  {state.profiles.map((profile) => (
                    <option key={profile.id} value={profile.id}>
                      {profile.displayName}
                    </option>
                  ))}
                </select>
              </label>

              {activeSessions.length === 0 ? (
                <div className="empty-state">
                  No manager-owned sessions are running yet. Launch a CLI or desktop session from a
                  profile card to test hot-swap and relaunch behavior.
                </div>
              ) : (
                <div className="session-list">
                  {activeSessions.map((session) => (
                    <div className="session-card" key={session.id}>
                      <div className="profile-card-top">
                        <div>
                          <strong>{session.runtime}</strong>
                          <p>{session.executable}</p>
                        </div>
                        <span className={`pill ${session.supportsHotSwap ? "warn" : "neutral"}`}>
                          {session.status}
                        </span>
                      </div>
                      <p>
                        PID: {session.pid ?? "Unknown"} | Started {formatTimestamp(session.startedAt)}
                      </p>
                      <code>{session.args.join(" ") || "No prompt arguments"}</code>
                      <div className="action-grid">
                        <button className="secondary" onClick={() => handleHotSwap(session)}>
                          Experimental hot-swap
                        </button>
                        <button onClick={() => handleForceRelaunch(session)}>
                          Force relaunch on target
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              )}

              <div className="divider" />

              <div className="panel-header compact">
                <div>
                  <p className="eyebrow">Recent activity</p>
                  <h3>Persistent control-plane log</h3>
                </div>
              </div>

              <div className="activity-list">
                {state.activities.map((entry) => (
                  <div className="activity-item" key={entry.id}>
                    <strong>{entry.kind}</strong>
                    <p>{entry.message}</p>
                    <span>{formatTimestamp(entry.createdAt)}</span>
                  </div>
                ))}
              </div>
            </div>
          </section>

          <section className="profiles-section">
            <div className="panel-header">
              <div>
                <p className="eyebrow">Profiles</p>
                <h2>Rate-limited account inventory</h2>
              </div>
            </div>
            <div className="profiles-grid">
              {state.profiles.map((profile) => (
                <ProfileCard
                  key={profile.id}
                  profile={profile}
                  snapshot={snapshotMap.get(profile.id)}
                  sessions={state.sessions.filter((session) => session.profileId === profile.id)}
                  onSwitch={(profileId) =>
                    mutate(async () => {
                      const response = await switchActiveProfile(profileId);
                      setFlash(response.message);
                    })
                  }
                  onRefreshLimits={(profileId) =>
                    mutate(async () => {
                      const response = await refreshLimits(profileId);
                      setFlash(response.message);
                    })
                  }
                  onRefreshAuth={(profileId) =>
                    mutate(async () => {
                      const response = await refreshAuthStatus(profileId);
                      setFlash(response.message);
                    })
                  }
                  onSyncHomes={(profileId) =>
                    mutate(async () => {
                      const response = await syncProfileHomes(profileId);
                      setFlash(response.message);
                    })
                  }
                  onStartWindowsCli={(profileId) =>
                    mutate(async () => {
                      const response = await startWindowsCli(profileId, null, null);
                      setFlash(response.message);
                    })
                  }
                  onStartWslCli={(profileId) =>
                    mutate(async () => {
                      const response = await startWslCli(profileId, null, null, null);
                      setFlash(response.message);
                    })
                  }
                  onStartDesktopApp={(profileId) =>
                    mutate(async () => {
                      const response = await startDesktopApp(profileId);
                      setFlash(response.message);
                    })
                  }
                />
              ))}
            </div>
          </section>
        </>
      ) : (
        <div className="empty-state large">Loading manager state…</div>
      )}
    </div>
  );
}

export default App;

