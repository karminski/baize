"use client";

import type { SectorMapSnapshot } from "@/lib/types";
import { formatBytes, formatPercent } from "@/lib/format";
import { ScanProgressTiming } from "./ScanProgressTiming";

const MAP_COLS = 36;

function cellClass(state: number): string {
  switch (state) {
    case 1:
      return "sector-cell-scanned";
    case 2:
      return "sector-cell-indexed";
    case 3:
      return "sector-cell-system";
    default:
      return "sector-cell-pending";
  }
}

interface SectorMapProps {
  snapshot: SectorMapSnapshot | null;
}

export function SectorMap({ snapshot }: SectorMapProps) {
  if (!snapshot) {
    return (
      <div className="rounded-[1.25rem] border border-baize-border bg-baize-canvas p-3 text-xs text-baize-muted">
        等待扫描进度…
      </div>
    );
  }

  const pct = formatPercent(snapshot.bytes_done, snapshot.total_bytes);

  return (
    <div className="space-y-2">
      <div className="space-y-0.5 text-xs">
        <div className="flex items-center justify-between gap-2">
          <span className="font-semibold text-baize-graphite">{snapshot.label}</span>
          <span className="text-baize-muted">
            {formatBytes(snapshot.bytes_done)} /{" "}
            {formatBytes(snapshot.total_bytes)} ({pct})
          </span>
        </div>
        <ScanProgressTiming snapshot={snapshot} className="block text-baize-muted" />
      </div>
      <div
        className="grid gap-px overflow-hidden rounded-[1rem] border border-baize-border bg-baize-border p-px"
        style={{ gridTemplateColumns: `repeat(${MAP_COLS}, minmax(0, 1fr))` }}
      >
        {snapshot.cells.map((c, i) => (
          <div
            key={i}
            className={`aspect-square min-h-[4px] ${cellClass(c)}`}
          />
        ))}
      </div>
      {snapshot.workers.length > 0 && (
        <div className="space-y-1">
          {snapshot.workers.map(([done, total], i) => (
            <div key={i} className="h-1.5 overflow-hidden rounded-full bg-baize-soft">
              <div
                className="h-full rounded-full bg-baize-lime transition-all"
                style={{
                  width: `${total > 0 ? (done / total) * 100 : 0}%`,
                }}
              />
            </div>
          ))}
        </div>
      )}
      <div className="pt-1">
        <div className="mb-1.5 text-[11px] font-medium text-baize-muted">图例</div>
        <ul className="flex flex-wrap gap-x-3 gap-y-1 text-[11px] text-baize-muted">
          <li className="inline-flex items-center gap-1.5">
            <span className="inline-block h-3 w-3 rounded-sm sector-cell-pending" />
            待扫描
          </li>
          <li className="inline-flex items-center gap-1.5">
            <span className="inline-block h-3 w-3 rounded-sm sector-cell-scanned" />
            已扫描
          </li>
          <li className="inline-flex items-center gap-1.5">
            <span className="inline-block h-3 w-3 rounded-sm sector-cell-indexed" />
            索引区
          </li>
          <li className="inline-flex items-center gap-1.5">
            <span className="inline-block h-3 w-3 rounded-sm sector-cell-system" />
            系统区
          </li>
        </ul>
      </div>
    </div>
  );
}
