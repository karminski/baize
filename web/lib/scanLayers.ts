/** Layer scan tab labels — keep in sync with baize-agent session layer labels. */
export const SCAN_LAYER_TABS = [
  { layer: 1, label: "L1", title: "Layer 1 · 快速扫描 (MFT 删除项)" },
  { layer: 2, label: "L2", title: "Layer 2 · 加深扫描 (MFT 残骸)" },
  { layer: 3, label: "L3", title: "Layer 3 · 深度签名扫描" },
] as const;

export interface LayerScanStatus {
  layer: number;
  completedAtMs: number | null;
}

export function buildLayerScanStatus(
  scanLayers: { layer: number; completed_at_ms: number }[] | undefined,
  lastScan?: { layer: number } | null,
): LayerScanStatus[] {
  const map = new Map<number, number>();
  for (const row of scanLayers ?? []) {
    map.set(row.layer, row.completed_at_ms);
  }
  if (lastScan && !map.has(lastScan.layer)) {
    map.set(lastScan.layer, Date.now());
  }
  return SCAN_LAYER_TABS.map(({ layer }) => ({
    layer,
    completedAtMs: map.get(layer) ?? null,
  }));
}

export function latestScanCompletedAtMs(statuses: LayerScanStatus[]): number | null {
  let latest: number | null = null;
  for (const s of statuses) {
    if (s.completedAtMs != null && (latest == null || s.completedAtMs > latest)) {
      latest = s.completedAtMs;
    }
  }
  return latest;
}

export function formatScanAge(completedAtMs: number, nowMs = Date.now()): string {
  const diffMs = Math.max(0, nowMs - completedAtMs);
  const secs = Math.floor(diffMs / 1000);
  if (secs < 45) {
    return "刚刚";
  }
  const mins = Math.floor(secs / 60);
  if (mins < 60) {
    return `${mins} 分钟前`;
  }
  const hours = Math.floor(mins / 60);
  if (hours < 24) {
    return `${hours} 小时前`;
  }
  const days = Math.floor(hours / 24);
  return `${days} 天前`;
}
