"use client";

import type { DiskLayoutSnapshot } from "@/lib/types";
import { formatBytes } from "@/lib/format";
import { DiskLayoutLegend } from "./DiskLayoutLegend";
import { DiskLayoutCanvas } from "./DiskLayoutCanvas";

interface DiskLayoutStripProps {
  layout: DiskLayoutSnapshot;
  pending?: boolean;
  filesProcessed?: number;
  filesTotal?: number;
}

export function DiskLayoutStrip({
  layout,
  pending = false,
  filesProcessed,
  filesTotal,
}: DiskLayoutStripProps) {
  const pct =
    pending && filesTotal != null && filesTotal > 0 && filesProcessed != null
      ? Math.min(100, Math.round((filesProcessed / filesTotal) * 100))
      : null;

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2 text-xs">
        <span className="font-semibold text-baize-graphite">磁盘分布</span>
        <span className="text-baize-muted">
          {pending && pct != null ? `生成中 ${pct}%` : formatBytes(layout.total_bytes)}
        </span>
      </div>
      <p className="text-[10px] leading-snug text-baize-muted">
        从左到右对应磁盘物理位置；条带高度固定，宽度按容量比例划分。
      </p>
      <DiskLayoutCanvas cells={layout.cells} className="h-8 w-full" />
      <DiskLayoutLegend cells={layout.cells} />
    </div>
  );
}
