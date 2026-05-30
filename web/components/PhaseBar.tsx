"use client";

import type { AgentPhase } from "@/lib/types";
import { PHASE_LABELS, PHASE_ORDER } from "@/lib/types";

interface PhaseBarProps {
  phase: AgentPhase;
}

export function PhaseBar({ phase }: PhaseBarProps) {
  const idx = PHASE_ORDER.indexOf(phase);

  return (
    <div className="rounded-[1.5rem] border border-baize-border/80 bg-baize-surface p-4 shadow-card">
      <h3 className="text-[10px] font-semibold uppercase tracking-[0.22em] text-baize-muted">
        阶段
      </h3>
      <ol className="mt-3 flex flex-wrap gap-1.5">
        {PHASE_ORDER.map((p, i) => {
          const active = p === phase;
          const done = i < idx;
          return (
            <li
              key={p}
              className={`rounded-full border px-2.5 py-1 text-[11px] font-medium ${
                active
                  ? "border-baize-lime bg-baize-lime text-baize-ink"
                  : done
                    ? "border-baize-ok/30 bg-baize-ok/10 text-baize-ok"
                    : "border-baize-border bg-baize-canvas text-baize-muted"
              }`}
              title={PHASE_LABELS[p]}
            >
              {PHASE_LABELS[p]}
            </li>
          );
        })}
      </ol>
    </div>
  );
}
