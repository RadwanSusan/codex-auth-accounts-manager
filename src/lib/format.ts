export function formatTimestamp(timestamp: number | null): string {
  if (!timestamp) {
    return "Unknown";
  }

  return new Date(timestamp * 1000).toLocaleString();
}

export function formatRelativeReset(timestamp: number | null): string {
  if (!timestamp) {
    return "Unknown reset";
  }

  const now = Date.now() / 1000;
  const delta = Math.max(0, Math.floor(timestamp - now));
  const hours = Math.floor(delta / 3600);
  const minutes = Math.floor((delta % 3600) / 60);

  if (hours > 0) {
    return `${hours}h ${minutes}m`;
  }

  return `${minutes}m`;
}

export function formatLimitLabel(windowMins: number | null): string {
  if (windowMins === 300) {
    return "5h";
  }

  if (windowMins === 10080) {
    return "Weekly";
  }

  if (!windowMins) {
    return "Window";
  }

  if (windowMins >= 60) {
    const hours = Math.floor(windowMins / 60);
    return `${hours}h`;
  }

  return `${windowMins}m`;
}

