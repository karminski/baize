"use client";

import type { SectorMapSnapshot } from "@/lib/types";
import { formatDurationMs } from "@/lib/format";

interface ScanProgressTimingProps {
  snapshot: SectorMapSnapshot;
  className?: string;
}

/** Elapsed and estimated remaining time for scan/recover progress. */
export function ScanProgressTiming({
  snapshot,
  className = "text-baize-muted",
}: ScanProgressTimingProps) {
  const elapsedMs = snapshot.elapsed_ms ?? 0;
  const inProgress =
    snapshot.total_bytes > 0 && snapshot.bytes_done < snapshot.total_bytes;

  const etaLabel =
    snapshot.eta_ms != null && snapshot.eta_ms > 0
      ? `剩余约 ${formatDurationMs(snapshot.eta_ms)}`
      : inProgress && snapshot.bytes_done > 0
        ? "剩余 —"
        : null;

  return (
    <span className={className}>
      已用 {formatDurationMs(elapsedMs)}
      {etaLabel != null && (
        <>
          <span className="mx-1 text-baize-border">·</span>
          <span className="text-baize-warn">{etaLabel}</span>
        </>
      )}
    </span>
  );
}
