export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}

export function formatPercent(done: number, total: number): string {
  if (total <= 0) return "0%";
  return `${Math.min(100, Math.round((done / total) * 100))}%`;
}

/** Human-readable duration for scan progress (Chinese). */
export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "—";
  const total = Math.ceil(seconds);
  if (total < 60) return `${total} 秒`;
  const mins = Math.floor(total / 60);
  const secs = total % 60;
  if (mins < 60) {
    return secs > 0 ? `${mins} 分 ${secs} 秒` : `${mins} 分钟`;
  }
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  return remMins > 0 ? `${hours} 小时 ${remMins} 分` : `${hours} 小时`;
}

export function formatDurationMs(ms: number | undefined | null): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return "—";
  return formatDuration(ms / 1000);
}

/** Relative time for recent-image history (Chinese). */
export function formatRelativeTimeMs(ms: number | undefined | null): string {
  if (ms == null || !Number.isFinite(ms) || ms <= 0) return "";
  const delta = Date.now() - ms;
  if (delta < 60_000) return "刚刚";
  if (delta < 3_600_000) {
    const mins = Math.floor(delta / 60_000);
    return mins <= 1 ? "1 分钟前" : `${mins} 分钟前`;
  }
  if (delta < 86_400_000) {
    const hours = Math.floor(delta / 3_600_000);
    return hours <= 1 ? "1 小时前" : `${hours} 小时前`;
  }
  const days = Math.floor(delta / 86_400_000);
  return days <= 1 ? "昨天" : `${days} 天前`;
}

export function basename(path: unknown): string {
  if (typeof path !== "string" || path.length === 0) {
    return String(path ?? "");
  }
  return path.split(/[/\\]/).pop() ?? path;
}
