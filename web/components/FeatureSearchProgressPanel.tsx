"use client";

import type { FeatureSearchSnapshot } from "@/lib/types";
import { formatBytes, formatPercent } from "@/lib/format";
import { FeatureSearchProgressTiming } from "./FeatureSearchProgressTiming";

interface FeatureSearchProgressPanelProps {
  snapshot: FeatureSearchSnapshot | null;
  compact?: boolean;
}

function phaseDetail(snapshot: FeatureSearchSnapshot): string {
  switch (snapshot.phase) {
    case "filtering":
      if (snapshot.filtered_candidates > 0) {
        return `候选 ${snapshot.filtered_candidates.toLocaleString()} 个，将探测 ${snapshot.files_to_probe.toLocaleString()} 个`;
      }
      return `从 ${snapshot.total_in_scan.toLocaleString()} 项扫描结果中筛选…`;
    case "probing":
      return `${snapshot.files_probed.toLocaleString()} / ${snapshot.files_to_probe.toLocaleString()} (${formatPercent(snapshot.files_probed, snapshot.files_to_probe)}) · 匹配 ${snapshot.match_count.toLocaleString()}`;
    case "ranking":
      return `初步匹配 ${snapshot.match_count.toLocaleString()} 个，正在排序…`;
    default:
      return "";
  }
}

function progressPercent(snapshot: FeatureSearchSnapshot): number {
  if (snapshot.phase === "probing" && snapshot.files_to_probe > 0) {
    return (snapshot.files_probed / snapshot.files_to_probe) * 100;
  }
  if (snapshot.phase === "filtering") {
    return snapshot.filtered_candidates > 0 ? 100 : 35;
  }
  if (snapshot.phase === "ranking") {
    return 95;
  }
  return 0;
}

export function FeatureSearchProgressPanel({
  snapshot,
  compact = false,
}: FeatureSearchProgressPanelProps) {
  if (!snapshot) return null;

  const detail = phaseDetail(snapshot);
  const pct = progressPercent(snapshot);
  const indeterminate =
    snapshot.phase === "filtering" && snapshot.filtered_candidates === 0;

  return (
    <div
      className={
        compact
          ? "space-y-1"
          : "rounded-[1.25rem] border border-baize-border bg-baize-canvas p-3 text-xs"
      }
    >
      {!compact && (
        <div className="font-semibold text-baize-graphite">{snapshot.phase_label}</div>
      )}
      {compact && (
        <div className="font-semibold text-baize-graphite">{snapshot.phase_label}</div>
      )}
      {detail && <div className="text-baize-muted">{detail}</div>}
      {!compact && (
        <div className="text-baize-muted">
          每文件读取上限 {formatBytes(snapshot.read_limit_bytes)}
        </div>
      )}
      {snapshot.current_path && (
        <div
          className="truncate font-mono text-[11px] text-baize-muted"
          title={snapshot.current_path}
        >
          {snapshot.current_path}
        </div>
      )}
      <div className="h-2 overflow-hidden rounded-full bg-baize-soft">
        <div
          className={`h-full rounded-full bg-baize-lime transition-all duration-300 ${indeterminate ? "w-1/3 animate-pulse" : ""}`}
          style={indeterminate ? undefined : { width: `${pct}%` }}
        />
      </div>
      <FeatureSearchProgressTiming snapshot={snapshot} />
    </div>
  );
}
