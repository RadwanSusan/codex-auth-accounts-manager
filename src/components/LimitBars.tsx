import { formatLimitLabel, formatRelativeReset, formatTimestamp } from "../lib/format";
import type { RateLimitSnapshotRecord } from "../lib/types";

interface LimitBarsProps {
  snapshot?: RateLimitSnapshotRecord;
}

export function LimitBars({ snapshot }: LimitBarsProps) {
  if (!snapshot) {
    return <div className="empty-state">No rate-limit data captured yet.</div>;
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
  ].filter((r) => r.percent !== null);

  if (rows.length === 0) {
    return <div className="empty-state">No window data recorded.</div>;
  }

  return (
    <div className="limit-bars">
      {rows.map((row) => {
        const pct = row.percent ?? 0;
        const fillClass = pct >= 90 ? "critical" : pct >= 70 ? "high" : "";

        return (
          <div className="limit-row" key={`${row.label}-${row.reset}`}>
            <div className="limit-label">
              <span>{row.label} window</span>
              <span>{pct}%</span>
            </div>
            <div className="bar-track">
              <div
                className={`bar-fill ${fillClass}`}
                style={{ width: `${Math.min(pct, 100)}%` }}
              />
            </div>
            <div className="limit-footer">
              <span>Resets in {formatRelativeReset(row.reset)}</span>
              <span>{formatTimestamp(row.reset)}</span>
            </div>
          </div>
        );
      })}
    </div>
  );
}
