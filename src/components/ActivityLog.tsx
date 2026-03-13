import { formatTimestamp } from "../lib/format";
import type { ActivityEntry } from "../lib/types";

interface ActivityLogProps {
  activities: ActivityEntry[];
}

function kindTone(kind: string) {
  if (kind === "warning") return "warn";
  if (["auth", "import", "sync", "external"].includes(kind)) return "ok";
  return "neutral";
}

export function ActivityLog({ activities }: ActivityLogProps) {
  if (!activities.length) {
    return <div className="empty-state">No activity recorded yet.</div>;
  }

  return (
    <div className="activity-list">
      {activities.map((entry) => (
        <div className="activity-row" key={entry.id}>
          <span className={`activity-kind ${kindTone(entry.kind)}`}>
            {entry.kind}
          </span>
          <span className="activity-msg">{entry.message}</span>
          <span className="activity-time">{formatTimestamp(entry.createdAt)}</span>
        </div>
      ))}
    </div>
  );
}
