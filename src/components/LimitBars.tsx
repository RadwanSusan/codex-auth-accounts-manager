import type { RateLimitSnapshotRecord } from "../lib/types";
import { formatLimitLabel, formatRelativeReset, formatTimestamp } from "../lib/format";

interface LimitBarsProps {
  snapshot?: RateLimitSnapshotRecord;
}

export function LimitBars({ snapshot }: LimitBarsProps) {
  if (!snapshot) {
    return <div className="empty-state subtle">No rate-limit snapshot captured yet.</div>;
  }

  const rows = [
    {
      label: formatLimitLabel(snapshot.primaryWindowMins),
      percent: snapshot.primaryUsedPercent,
      reset: snapshot.primaryResetsAt,
    },
    {
      label: formatLimitLabel(snapshot.secondaryWindowMins),
      percent: snapshot.secondaryUsedPercent,
      reset: snapshot.secondaryResetsAt,
    },
  ].filter((row) => row.percent !== null);

  if (rows.length === 0) {
    return (
      <div className="empty-state subtle">
        Snapshot recorded from <strong>{snapshot.source}</strong>, but no primary or secondary
        windows were present.
      </div>
    );
  }

  return (
    <div className="limit-bars">
      {rows.map((row) => (
        <div className="limit-row" key={`${row.label}-${row.reset}`}>
          <div className="limit-row-header">
            <span>{row.label}</span>
            <span>{row.percent}%</span>
          </div>
          <div className="bar-track">
            <div className="bar-fill" style={{ width: `${Math.min(row.percent ?? 0, 100)}%` }} />
          </div>
          <div className="limit-row-footer">
            <span>Resets in {formatRelativeReset(row.reset)}</span>
            <span>{formatTimestamp(row.reset)}</span>
          </div>
        </div>
      ))}
    </div>
  );
}

