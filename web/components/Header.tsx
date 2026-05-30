"use client";

import type { AgentPhase, AgentSession } from "@/lib/types";
import { PHASE_LABELS } from "@/lib/types";

interface HeaderProps {
  session: AgentSession | null;
  llmConfigured: boolean;
}

export function Header({
  session,
  llmConfigured,
}: HeaderProps) {
  const phase = session?.phase ?? "welcome";
  const target = session?.target_display ?? session?.target_open_path;

  return (
    <header className="shrink-0 px-4 pt-4 lg:px-6">
      <div className="rounded-t-[2.25rem] bg-baize-graphite/95 px-3 pb-3 pt-3 shadow-card backdrop-blur-xl">
        <div className="flex flex-col gap-3 xl:flex-row xl:items-start xl:justify-between">
          <div className="flex min-w-0 flex-wrap items-center gap-3">
            <button
              type="button"
              aria-label="close"
              className="inline-flex h-11 w-11 items-center justify-center rounded-full border border-white/35 bg-baize-panel text-lg leading-none text-baize-graphite shadow-insetLine transition hover:bg-white"
            >
              ×
            </button>
            <div className="flex h-16 min-w-[15rem] items-center rounded-[2rem] bg-baize-panel px-6 shadow-insetLine">
              <div>
                <span className="text-2xl font-semibold tracking-tight text-baize-ink">
                  Baize
                </span>
                <div className="text-[10px] font-semibold uppercase tracking-[0.22em] text-baize-muted">
                  AI Recovery Console
                </div>
              </div>
            </div>
          </div>

          <div className="flex shrink-0 flex-wrap items-center gap-2 xl:justify-end">
            <span className="rounded-full bg-baize-lime px-4 py-3 text-xs font-semibold text-baize-ink shadow-insetLine">
              {PHASE_LABELS[phase as AgentPhase] ?? phase}
            </span>
            <span className="inline-flex items-center gap-2 rounded-full border border-white/40 bg-baize-panel px-4 py-3 text-xs font-semibold text-baize-muted shadow-insetLine">
              <span
                className={`inline-block h-2.5 w-2.5 rounded-full ${
                  llmConfigured ? "bg-baize-ok" : "bg-baize-warn"
                }`}
              />
              LLM {llmConfigured ? "已配置" : "未配置"}
            </span>
          </div>
        </div>
      </div>
      {target && (
        <div className="mx-4 -mt-1 truncate rounded-b-[1.5rem] border border-t-0 border-baize-border bg-baize-panel/85 px-5 py-2 text-xs font-medium text-baize-muted shadow-insetLine">
          当前目标：<span className="text-baize-graphite">{target}</span>
        </div>
      )}
    </header>
  );
}
