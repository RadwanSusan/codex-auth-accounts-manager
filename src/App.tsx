import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  applyProfileToExternalScope,
  beginChatgptLogin,
  bootstrapState,
  deleteProfile,
  detectWslDistros,
  importExistingProfiles,
  loginChatgpt,
  refreshAuthStatus,
  refreshLimits,
  switchActiveProfile,
  syncProfileHomes,
} from "./lib/api";
import { RUNTIMES } from "./lib/constants";
import type {
  BootstrapState,
  RateLimitSnapshotRecord,
  RuntimeKind,
} from "./lib/types";
import { AppHeader } from "./components/AppHeader";
import { Sidebar } from "./components/Sidebar";
import { DetailPanel } from "./components/DetailPanel";

function App() {
  const [state, setState] = useState<BootstrapState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [flash, setFlash] = useState<string | null>(null);
  const [lastLoadedAt, setLastLoadedAt] = useState<number | null>(null);
  const [selectedRuntime, setSelectedRuntime] = useState<RuntimeKind>("windowsCli");
  const [selectedProfileByRuntime, setSelectedProfileByRuntime] = useState<
    Record<RuntimeKind, string | null>
  >({
    windowsCli: null,
    wslCli: null,
    desktopApp: null,
  });
  const [pendingLoginProfileIds, setPendingLoginProfileIds] = useState<string[]>([]);
  const flashTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const pendingLoginSeenRef = useRef<Set<string>>(new Set());

  const dismissFlash = useCallback(() => {
    clearTimeout(flashTimer.current);
    flashTimer.current = setTimeout(() => setFlash(null), 3000);
  }, []);

  useEffect(() => {
    if (flash) dismissFlash();
    return () => clearTimeout(flashTimer.current);
  }, [flash, dismissFlash]);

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
    if (!runtimeProfiles.length) return;
    setSelectedProfileByRuntime((current) => {
      const next = { ...current };
      for (const runtime of RUNTIMES) {
        const candidate = next[runtime.id];
        if (!candidate || !runtimeProfiles.some((p) => p.id === candidate)) {
          next[runtime.id] = runtimeProfiles[0]?.id ?? null;
        }
      }
      return next;
    });
  }, [runtimeProfiles]);

  const selectedProfileId = selectedProfileByRuntime[selectedRuntime];

  const selectedProfile = useMemo(
    () => runtimeProfiles.find((p) => p.id === selectedProfileId) ?? null,
    [runtimeProfiles, selectedProfileId],
  );

  const selectedSnapshot = useMemo(
    () => (selectedProfile ? snapshotMap.get(selectedProfile.id) ?? undefined : undefined),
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
    () => externalRuntimeDetections.filter((d) => d.runtimeKind === selectedRuntime),
    [externalRuntimeDetections, selectedRuntime],
  );

  const liveProcessCountByProfile = useMemo(() => {
    const map = new Map<string, number>();
    for (const det of externalRuntimeDetections) {
      if (!det.matchedProfileId) continue;
      map.set(
        det.matchedProfileId,
        (map.get(det.matchedProfileId) ?? 0) + det.processes.length,
      );
    }
    return map;
  }, [externalRuntimeDetections]);

  const totalLiveProcessCount = useMemo(
    () => externalRuntimeDetections.reduce((t, d) => t + d.processes.length, 0),
    [externalRuntimeDetections],
  );

  const selectedProfileLiveProcessCount =
    selectedProfile !== null ? (liveProcessCountByProfile.get(selectedProfile.id) ?? 0) : 0;

  const selectedProfileMatchedSurfaceCount =
    selectedProfile !== null
      ? externalRuntimeDetections.filter((d) => d.matchedProfileId === selectedProfile.id).length
      : 0;

  const selectedProfileNeedsLogin =
    selectedProfile !== null && !selectedProfile.chatgptAccountId;

  async function mutate<T>(work: () => Promise<T>, successMessage?: string) {
    setBusy(true);
    setError(null);
    setFlash(null);
    try {
      await work();
      if (successMessage) setFlash(successMessage);
      await load();
      return true;
    } catch (mutationError) {
      setError(mutationError instanceof Error ? mutationError.message : String(mutationError));
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function handleCreateProfile(workspaceId: string | null) {
    return mutate(async () => {
      const response = await beginChatgptLogin(workspaceId, selectedRuntime);
      setFlash(response.message);
      setSelectedProfileByRuntime((current) => ({
        ...current,
        [selectedRuntime]: response.data.profile.id,
      }));
      if (response.data.loginStarted) {
        trackPendingLogin(response.data.profile.id);
      }
    });
  }

  const loginPollRef = useRef<ReturnType<typeof setInterval>>(undefined);

  function stopLoginPolling() {
    clearInterval(loginPollRef.current);
    loginPollRef.current = undefined;
  }

  function trackPendingLogin(profileId: string) {
    pendingLoginSeenRef.current.delete(profileId);
    setPendingLoginProfileIds((current) =>
      current.includes(profileId) ? current : [...current, profileId],
    );
  }

  function untrackPendingLogin(profileId: string) {
    pendingLoginSeenRef.current.delete(profileId);
    setPendingLoginProfileIds((current) => current.filter((id) => id !== profileId));
  }

  useEffect(() => {
    if (pendingLoginProfileIds.length === 0) {
      stopLoginPolling();
      return;
    }

    if (!loginPollRef.current) {
      loginPollRef.current = setInterval(() => {
        void load();
      }, 5000);
    }
  }, [pendingLoginProfileIds.length]);

  useEffect(() => {
    return () => {
      stopLoginPolling();
      pendingLoginSeenRef.current.clear();
    };
  }, []);

  // Keep polling until every tracked login either gains auth or disappears.
  useEffect(() => {
    if (!pendingLoginProfileIds.length) return;

    const profilesById = new Map(runtimeProfiles.map((profile) => [profile.id, profile] as const));
    const resolvedProfileIds: string[] = [];

    const nextPendingProfileIds = pendingLoginProfileIds.filter((profileId) => {
      const profile = profilesById.get(profileId) ?? null;
      if (profile) {
        pendingLoginSeenRef.current.add(profileId);
      }

      if (profile?.chatgptAccountId) {
        pendingLoginSeenRef.current.delete(profileId);
        resolvedProfileIds.push(profileId);
        return false;
      }

      if (!profile && pendingLoginSeenRef.current.has(profileId)) {
        pendingLoginSeenRef.current.delete(profileId);
        return false;
      }

      return true;
    });

    if (nextPendingProfileIds.length !== pendingLoginProfileIds.length) {
      setPendingLoginProfileIds(nextPendingProfileIds);
    }

    if (resolvedProfileIds.length > 0) {
      setFlash(
        resolvedProfileIds.length === 1 ? "Login detected." : "Logins detected.",
      );
    }
  }, [pendingLoginProfileIds, runtimeProfiles]);

  async function handleLogin() {
    if (!selectedProfile) return;
    await mutate(async () => {
      const response = await loginChatgpt(selectedProfile.id, selectedRuntime);
      setFlash(response.message);
      trackPendingLogin(selectedProfile.id);
    });
  }

  async function handleApplyExternalScope(controlScopeId: string) {
    if (!selectedProfile) return;
    await mutate(async () => {
      const response = await applyProfileToExternalScope(controlScopeId, selectedProfile.id);
      setFlash(response.message);
    });
  }

  return (
    <div className="app-shell">
      <AppHeader
        selectedRuntime={selectedRuntime}
        onRuntimeChange={setSelectedRuntime}
        totalLiveProcessCount={totalLiveProcessCount}
        lastLoadedAt={lastLoadedAt}
        busy={busy}
        onRefresh={() => void load()}
      />

      {state ? (
        <div className="app-body">
          <Sidebar
            profiles={runtimeProfiles}
            selectedProfileId={selectedProfileId}
            selectedRuntime={selectedRuntime}
            snapshotMap={snapshotMap}
            liveProcessCountByProfile={liveProcessCountByProfile}
            onSelectProfile={(id) =>
              setSelectedProfileByRuntime((current) => ({
                ...current,
                [selectedRuntime]: id,
              }))
            }
            onAddAccount={handleCreateProfile}
          />

          <DetailPanel
            profile={selectedProfile}
            snapshot={selectedSnapshot}
            runtime={selectedRuntime}
            state={state}
            runtimeDetections={runtimeDetections}
            externalControlScopes={externalControlScopes}
            profiles={runtimeProfiles}
            matchedSurfaceCount={selectedProfileMatchedSurfaceCount}
            liveProcessCount={selectedProfileLiveProcessCount}
            needsLogin={selectedProfileNeedsLogin}
            onRefreshAuth={() =>
              selectedProfile &&
              mutate(async () => {
                const r = await refreshAuthStatus(selectedProfile.id);
                setFlash(r.message);
              })
            }
            onRefreshLimits={() =>
              selectedProfile &&
              mutate(async () => {
                const r = await refreshLimits(selectedProfile.id);
                setFlash(r.message);
              })
            }
            onSetDefault={() =>
              selectedProfile &&
              mutate(async () => {
                const r = await switchActiveProfile(selectedProfile.id);
                setFlash(r.message);
              })
            }
            onSyncHomes={() =>
              selectedProfile &&
              mutate(async () => {
                const r = await syncProfileHomes(selectedProfile.id);
                setFlash(r.message);
              })
            }
            onDelete={() =>
              selectedProfile &&
              mutate(async () => {
                const deletedProfileId = selectedProfile.id;
                const r = await deleteProfile(selectedProfile.id);
                setFlash(r.message);
                untrackPendingLogin(deletedProfileId);
                setSelectedProfileByRuntime((current) => ({
                  ...current,
                  [selectedRuntime]: null,
                }));
              })
            }
            onLogin={handleLogin}
            onApplyProfile={handleApplyExternalScope}
            onImportExisting={() =>
              mutate(async () => {
                const r = await importExistingProfiles();
                setFlash(r.message);
              })
            }
            onDetectWsl={() =>
              mutate(async () => {
                const r = await detectWslDistros();
                setFlash(r.message);
              })
            }
          />
        </div>
      ) : (
        <div className="loading-state">Loading...</div>
      )}

      {(busy || error || flash) && (
        <div className="status-toast" aria-live="polite">
          {busy && <div className="status-toast-item status-toast-busy">Refreshing...</div>}
          {flash && <div className="status-toast-item status-toast-ok">{flash}</div>}
          {error && <div className="status-toast-item status-toast-error">{error}</div>}
        </div>
      )}
    </div>
  );
}

export default App;
