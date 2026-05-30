"use client";

import type {
  AgentSession,
  ChatLine,
  FeatureSearchSnapshot,
  SectorMapSnapshot,
} from "@/lib/types";
import { TOOL_LABELS } from "@/lib/types";
import { formatBytes, formatPercent } from "@/lib/format";
import { ScanProgressTiming } from "./ScanProgressTiming";
import { FeatureSearchProgressPanel } from "./FeatureSearchProgressPanel";

function activeToolLine(
  messages: ChatLine[],
  pendingConfirm: boolean,
): ChatLine | null {
  if (pendingConfirm) {
    for (let i = messages.length - 1; i >= 0; i -= 1) {
      const line = messages[i];
      if (
        line.role === "tool_call" &&
        line.tool_name === "request_scan_confirm" &&
        line.tool_ok === undefined
      ) {
        return line;
      }
    }
  }
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const line = messages[i];
    if (line.role === "tool_call" && line.tool_ok === undefined) {
      return line;
    }
  }
  return null;
}

interface TaskStatusBarProps {
  session: AgentSession | null;
  sectorSnapshot: SectorMapSnapshot | null;
  featureSearchSnapshot: FeatureSearchSnapshot | null;
}

export function TaskStatusBar({
  session,
  sectorSnapshot,
  featureSearchSnapshot,
}: TaskStatusBarProps) {
  const pendingConfirm = !!session?.pending_confirm;

  if (
    !session?.busy &&
    !sectorSnapshot &&
    !featureSearchSnapshot &&
    !pendingConfirm &&
    !session?.status_line
  ) {
    return null;
  }

  const tool = session ? activeToolLine(session.messages, pendingConfirm) : null;
  const status = pendingConfirm
    ? "等待确认…"
    : featureSearchSnapshot?.phase_label ??
      session?.status_line ??
      null;

  return (
    <div className="border-t border-baize-border/70 bg-baize-canvas/80 px-4 py-3 text-xs lg:px-6">
      <div className="flex items-start gap-3 rounded-[1.5rem] border border-baize-border bg-baize-elevated px-4 py-3 shadow-insetLine">
        <span className="mt-0.5 inline-block h-3 w-3 shrink-0 animate-pulse rounded-full bg-baize-lime ring-4 ring-baize-lime/25" />
        <div className="min-w-0 flex-1 space-y-1">
          {status && (
            <div className="font-semibold text-baize-graphite">{status}</div>
          )}
          {tool && (
            <div className="text-baize-muted">
              <span className="text-baize-muted">Tool: </span>
              {TOOL_LABELS[tool.tool_name ?? ""] ?? tool.tool_name ?? "tool"}
              {tool.content ? ` — ${tool.content}` : ""}
            </div>
          )}
          {featureSearchSnapshot ? (
            <FeatureSearchProgressPanel
              snapshot={featureSearchSnapshot}
              compact
            />
          ) : sectorSnapshot ? (
            <div className="space-y-1">
              <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-baize-muted">
                <span>{sectorSnapshot.label}</span>
                <span>
                  {formatBytes(sectorSnapshot.bytes_done)} /{" "}
                  {formatBytes(sectorSnapshot.total_bytes)} (
                  {formatPercent(
                    sectorSnapshot.bytes_done,
                    sectorSnapshot.total_bytes,
                  )}
                  )
                </span>
                <span>
                  剩余{" "}
                  {formatBytes(
                    Math.max(
                      0,
                      sectorSnapshot.total_bytes - sectorSnapshot.bytes_done,
                    ),
                  )}
                </span>
                <ScanProgressTiming snapshot={sectorSnapshot} />
              </div>
              <div className="h-2 overflow-hidden rounded-full bg-baize-soft">
                <div
                  className="h-full rounded-full bg-baize-lime transition-all duration-300"
                  style={{
                    width: `${sectorSnapshot.total_bytes > 0 ? (sectorSnapshot.bytes_done / sectorSnapshot.total_bytes) * 100 : 0}%`,
                  }}
                />
              </div>
            </div>
          ) : session?.busy ? (
            <div className="space-y-1">
              <div className="text-baize-muted">等待进度数据…</div>
              <div className="h-2 overflow-hidden rounded-full bg-baize-soft">
                <div className="h-full w-1/3 animate-pulse rounded-full bg-baize-lime" />
              </div>
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}
