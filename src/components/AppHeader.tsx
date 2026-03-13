import { useEffect, useState } from "react";
import { RUNTIMES } from "../lib/constants";
import { formatTimestamp } from "../lib/format";
import type { RuntimeKind } from "../lib/types";

interface AppHeaderProps {
  selectedRuntime: RuntimeKind;
  onRuntimeChange: (runtime: RuntimeKind) => void;
  totalLiveProcessCount: number;
  lastLoadedAt: number | null;
  busy: boolean;
  onRefresh: () => void;
}

function hasTauri() {
  return typeof window !== "undefined" &&
    typeof (window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ !== "undefined";
}

async function windowAction(action: "minimize" | "toggleMaximize" | "close") {
  if (!hasTauri()) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const win = getCurrentWindow();
  if (action === "minimize") await win.minimize();
  else if (action === "toggleMaximize") await win.toggleMaximize();
  else if (action === "close") await win.close();
}

async function startDrag() {
  if (!hasTauri()) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  await getCurrentWindow().startDragging();
}

export function AppHeader({
  selectedRuntime,
  onRuntimeChange,
  totalLiveProcessCount,
  lastLoadedAt,
  busy,
  onRefresh,
}: AppHeaderProps) {
  const tauriWindow = hasTauri();
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!tauriWindow) return;

    let cancelled = false;
    let cleanup: (() => void) | undefined;

    async function bindWindowState() {
      const { getCurrentWindow } = await import("@tauri-apps/api/window");
      const win = getCurrentWindow();

      const syncMaximizedState = async () => {
        const nextState = await win.isMaximized();
        if (!cancelled) {
          setMaximized(nextState);
        }
      };

      await syncMaximizedState();
      const unlisten = await win.onResized(async () => {
        await syncMaximizedState();
      });
      if (cancelled) {
        unlisten();
        return;
      }
      cleanup = unlisten;
    }

    void bindWindowState();

    return () => {
      cancelled = true;
      cleanup?.();
    };
  }, [tauriWindow]);

  return (
    <header
      className="app-header"
      onMouseDown={(event) => {
        if (event.button !== 0 || !tauriWindow) return;
        if (event.detail === 2) {
          void windowAction("toggleMaximize");
          return;
        }
        void startDrag();
      }}
    >
      <span className="header-brand">CM</span>

      <nav
        className="runtime-tabs"
        aria-label="Runtime environment"
        onMouseDown={(event) => event.stopPropagation()}
        onDoubleClick={(event) => event.stopPropagation()}
      >
        {RUNTIMES.map((rt) => (
          <button
            type="button"
            key={rt.id}
            className="runtime-tab"
            aria-pressed={rt.id === selectedRuntime}
            onClick={() => onRuntimeChange(rt.id)}
          >
            {rt.label}
          </button>
        ))}
      </nav>

      <div className="header-spacer" />

      <div className="header-meta">
        {totalLiveProcessCount > 0 && (
          <>
            <span className="live-dot" />
            <span>{totalLiveProcessCount} live</span>
          </>
        )}
        <span>{formatTimestamp(lastLoadedAt)}</span>
      </div>

      <button
        type="button"
        className="ghost"
        onClick={onRefresh}
        onMouseDown={(event) => event.stopPropagation()}
        onDoubleClick={(event) => event.stopPropagation()}
        disabled={busy}
        aria-label="Refresh state"
      >
        Refresh
      </button>

      <div
        className="window-controls"
        onMouseDown={(event) => event.stopPropagation()}
        onDoubleClick={(event) => event.stopPropagation()}
      >
        <button
          type="button"
          className="win-btn"
          onClick={() => void windowAction("minimize")}
          aria-label="Minimize"
          disabled={!tauriWindow}
        >
          <svg width="10" height="1" viewBox="0 0 10 1">
            <rect width="10" height="1" fill="currentColor" />
          </svg>
        </button>
        <button
          type="button"
          className="win-btn"
          onClick={() => void windowAction("toggleMaximize")}
          aria-label={maximized ? "Restore" : "Maximize"}
          disabled={!tauriWindow}
        >
          {maximized ? (
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1">
              <rect x="2" y="0" width="8" height="8" rx="1" />
              <rect x="0" y="2" width="8" height="8" rx="1" />
            </svg>
          ) : (
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1">
              <rect x="0.5" y="0.5" width="9" height="9" rx="1" />
            </svg>
          )}
        </button>
        <button
          type="button"
          className="win-btn win-btn-close"
          onClick={() => void windowAction("close")}
          aria-label="Close"
          disabled={!tauriWindow}
        >
          <svg width="10" height="10" viewBox="0 0 10 10" stroke="currentColor" strokeWidth="1.2">
            <line x1="1" y1="1" x2="9" y2="9" />
            <line x1="9" y1="1" x2="1" y2="9" />
          </svg>
        </button>
      </div>
    </header>
  );
}
