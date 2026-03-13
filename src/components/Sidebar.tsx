import { useState } from "react";
import { RUNTIMES } from "../lib/constants";
import type { Profile, RateLimitSnapshotRecord, RuntimeKind } from "../lib/types";

interface SidebarProps {
  profiles: Profile[];
  selectedProfileId: string | null;
  selectedRuntime: RuntimeKind;
  snapshotMap: Map<string, RateLimitSnapshotRecord>;
  liveProcessCountByProfile: Map<string, number>;
  onSelectProfile: (profileId: string) => void;
  onAddAccount: (workspaceId: string | null) => Promise<boolean>;
}

function limitLabel(snapshot: RateLimitSnapshotRecord | undefined): string | null {
  if (!snapshot || snapshot.primaryUsedPercent === null) return null;
  return `${Math.round(snapshot.primaryUsedPercent)}%`;
}

function statusBadge(profile: Profile, snapshot?: RateLimitSnapshotRecord) {
  if (!profile.chatgptAccountId) {
    return { label: "Login", tone: "warn" as const };
  }
  if (profile.isLimited) {
    return { label: "Limited", tone: "danger" as const };
  }
  const pct = snapshot?.primaryUsedPercent;
  if (pct !== null && pct !== undefined && pct >= 80) {
    return { label: `${Math.round(pct)}%`, tone: "warn" as const };
  }
  return { label: "Ready", tone: "ok" as const };
}

export function Sidebar({
  profiles,
  selectedProfileId,
  selectedRuntime,
  snapshotMap,
  liveProcessCountByProfile,
  onSelectProfile,
  onAddAccount,
}: SidebarProps) {
  const [workspaceId, setWorkspaceId] = useState("");
  const runtimeLabel = RUNTIMES.find((r) => r.id === selectedRuntime)?.label ?? "";
  const workspaceInputId = `workspace-id-${selectedRuntime}`;

  async function handleAddAccount() {
    const nextWorkspaceId = workspaceId.trim();
    const success = await onAddAccount(nextWorkspaceId || null);
    if (success) {
      setWorkspaceId("");
    }
  }

  return (
    <aside className="sidebar">
      <div className="sidebar-section-label">Accounts</div>

      <nav className="profile-list" aria-label="Accounts">
        {profiles.map((profile) => {
          const snapshot = snapshotMap.get(profile.id);
          const badge = statusBadge(profile, snapshot);
          const pct = limitLabel(snapshot);
          const liveCount = liveProcessCountByProfile.get(profile.id) ?? 0;
          const meta = [
            profile.planType ?? "Unknown",
            pct ? `${pct} used` : null,
            liveCount > 0 ? `${liveCount} live` : null,
          ]
            .filter(Boolean)
            .join(" \u00b7 ");

          return (
            <button
              type="button"
              key={profile.id}
              className="profile-item"
              aria-pressed={profile.id === selectedProfileId}
              onClick={() => onSelectProfile(profile.id)}
            >
              <div className="profile-indicator" />
              <div className="profile-info">
                <div className="profile-name">{profile.displayName}</div>
                <div className="profile-meta">{meta}</div>
              </div>
              <span className={`profile-badge ${badge.tone}`}>{badge.label}</span>
            </button>
          );
        })}
        {profiles.length === 0 && (
          <div className="empty-state">No accounts yet</div>
        )}
      </nav>

      <div className="sidebar-divider" />

      <div className="sidebar-add">
        <label htmlFor={workspaceInputId}>Add account</label>
        <div className="sidebar-add-row">
          <input
            id={workspaceInputId}
            type="text"
            value={workspaceId}
            onChange={(event) => setWorkspaceId(event.target.value)}
            placeholder="Workspace ID or leave blank"
          />
          <button
            type="button"
            className="primary"
            onClick={() => void handleAddAccount()}
          >
            Add account in {runtimeLabel}
          </button>
        </div>
      </div>
    </aside>
  );
}
