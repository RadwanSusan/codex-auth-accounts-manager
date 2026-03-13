import type { Profile, RateLimitSnapshotRecord, RuntimeKind } from "../lib/types";

interface ProfileCardProps {
  profile: Profile;
  snapshot?: RateLimitSnapshotRecord;
  liveProcessCount: number;
  runtime: RuntimeKind;
  isSelected: boolean;
  onSelect: (profileId: string) => void;
}

function detail(value: string | null | undefined, fallback: string) {
  return value && value.trim() ? value : fallback;
}

function runtimeStoreLabel(profile: Profile, runtime: RuntimeKind) {
  if (runtime === "wslCli") {
    return profile.wslStorageMode;
  }

  return profile.windowsStorageMode;
}

export function ProfileCard({
  profile,
  snapshot,
  liveProcessCount,
  runtime,
  isSelected,
  onSelect,
}: ProfileCardProps) {
  const primaryPercent =
    snapshot?.primaryUsedPercent !== null && snapshot?.primaryUsedPercent !== undefined
      ? `${Math.round(snapshot.primaryUsedPercent)}%`
      : null;

  return (
    <button
      type="button"
      className={`panel-profile-item ${isSelected ? "selected" : ""}`}
      onClick={() => onSelect(profile.id)}
      aria-pressed={isSelected}
    >
      <div className="panel-profile-row">
        <strong>{profile.displayName}</strong>
        <span>{profile.isLimited ? "limited" : "ready"}</span>
      </div>
      <span>{detail(profile.planType, "Unknown plan")}</span>
      <span>{runtimeStoreLabel(profile, runtime)}</span>
      <span>
        {primaryPercent ? `${primaryPercent} primary` : "No limit sample"}
        {liveProcessCount ? ` · ${liveProcessCount} live` : ""}
      </span>
    </button>
  );
}
