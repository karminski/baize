"use client";

import {
  collectUsedDiskKinds,
  DISK_LAYOUT_LEGEND,
  diskCellColor,
} from "@/lib/diskLayout";

interface DiskLayoutLegendProps {
  /** When set, marks which kinds appear on the current strip. */
  cells?: number[];
  className?: string;
}

export function DiskLayoutLegend({ cells, className = "" }: DiskLayoutLegendProps) {
  const used = cells ? collectUsedDiskKinds(cells) : null;

  return (
    <div className={className}>
      <div className="mb-1.5 text-[11px] font-medium text-baize-muted">图例</div>
      <ul className="grid grid-cols-2 gap-x-2 gap-y-1.5">
        {DISK_LAYOUT_LEGEND.map((item) => {
          const active = used === null || used.has(item.kind);
          return (
            <li
              key={item.kind}
              className={`flex min-w-0 items-start gap-1.5 text-[11px] leading-tight ${
                active ? "text-baize-graphite" : "text-baize-muted opacity-50"
              }`}
              title={item.hint}
            >
              <span
                className="mt-0.5 inline-block h-3 w-3 shrink-0 rounded-full border border-black/10"
                style={{ backgroundColor: diskCellColor(item.kind) }}
                aria-hidden
              />
              <span className="min-w-0">
                <span className="block">{item.label}</span>
                {item.hint && (
                  <span className="block text-[10px] text-baize-muted">{item.hint}</span>
                )}
              </span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
