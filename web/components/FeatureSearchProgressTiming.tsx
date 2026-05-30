"use client";

import type { FeatureSearchSnapshot } from "@/lib/types";
import { formatDurationMs } from "@/lib/format";

interface FeatureSearchProgressTimingProps {
  snapshot: FeatureSearchSnapshot;
  className?: string;
}

export function FeatureSearchProgressTiming({
  snapshot,
  className = "text-baize-muted",
}: FeatureSearchProgressTimingProps) {
  const elapsedMs = snapshot.elapsed_ms ?? 0;
  const inProgress =
    snapshot.phase === "probing" &&
    snapshot.files_to_probe > 0 &&
    snapshot.files_probed < snapshot.files_to_probe;

  const etaLabel =
    snapshot.eta_ms != null && snapshot.eta_ms > 0
      ? `剩余约 ${formatDurationMs(snapshot.eta_ms)}`
      : inProgress && snapshot.files_probed > 0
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
