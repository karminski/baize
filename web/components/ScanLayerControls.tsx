"use client";

import { useEffect, useMemo, useState } from "react";
import type { AgentPhase, AgentSession } from "@/lib/types";
import {
  buildLayerScanStatus,
  formatScanAge,
  latestScanCompletedAtMs,
  SCAN_LAYER_TABS,
} from "@/lib/scanLayers";

interface ScanLayerControlsProps {
  session: AgentSession;
  phase: AgentPhase;
  disabled?: boolean;
  onStartLayer: (layer: 1 | 2 | 3) => void;
}

export function ScanLayerControls({
  session,
  phase,
  disabled = false,
  onStartLayer,
}: ScanLayerControlsProps) {
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    const id = window.setInterval(() => setNowMs(Date.now()), 30_000);
    return () => window.clearInterval(id);
  }, []);

  const statuses = useMemo(
    () => buildLayerScanStatus(session.scan_layers, session.last_scan),
    [session.scan_layers, session.last_scan],
  );

  const lastScanMs = latestScanCompletedAtMs(statuses);
  const scanningLayer =
    phase === "scanning" ? session.current_layer : null;

  return (
    <div className="rounded-[1.25rem] border border-baize-border bg-baize-canvas px-3 py-3 text-xs">
      <div className="mb-1.5 flex items-center justify-between gap-2">
        <span className="font-semibold text-baize-graphite">扫描层级</span>
        <span className="text-[10px] text-baize-muted">
          {lastScanMs != null
            ? `上次扫描 ${formatScanAge(lastScanMs, nowMs)}`
            : "尚未完成扫描"}
        </span>
      </div>
      <div className="flex gap-1.5">
        {SCAN_LAYER_TABS.map(({ layer, label, title }) => {
          const status = statuses.find((s) => s.layer === layer);
          const done = status?.completedAtMs != null;
          const active = scanningLayer === layer;
          const layerNum = layer as 1 | 2 | 3;
          return (
            <button
              key={layer}
              type="button"
              title={title}
              disabled={disabled || active}
              onClick={() => onStartLayer(layerNum)}
              className={`flex flex-1 items-center justify-center gap-1 rounded-full border px-2 py-1.5 text-center transition hover:brightness-95 disabled:cursor-not-allowed disabled:opacity-60 ${
                active
                  ? "border-baize-lime bg-baize-lime text-baize-ink"
                  : done
                    ? "border-baize-ok/35 bg-baize-ok/10 text-baize-ok"
                    : "border-baize-border/80 bg-baize-surface text-baize-muted"
              }`}
            >
              <span className="font-semibold">{label}</span>
              {active ? (
                <span className="text-[10px]">扫描中</span>
              ) : done ? (
                <span aria-hidden>✓</span>
              ) : (
                <span className="text-[10px] opacity-60">开始</span>
              )}
            </button>
          );
        })}
      </div>
      <p className="mt-2 text-[10px] leading-snug text-baize-muted">
        选择扫描深度后点击对应层级；Layer 1 最快，Layer 3 覆盖签名深度扫描。
      </p>
    </div>
  );
}
