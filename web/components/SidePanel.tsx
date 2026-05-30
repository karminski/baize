"use client";

import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import type {
  AgentPhase,
  AgentSession,
  DiskLayoutProgressState,
  DiskLayoutSnapshot,
  FeatureSearchSnapshot,
  SectorMapSnapshot,
  VolumeInfo,
} from "@/lib/types";
import { fetchVolumes } from "@/lib/api";
import { debugLog, isDebugEnabled } from "@/lib/debug";
import { PhaseBar } from "./PhaseBar";
import { SectorMap } from "./SectorMap";
import { FeatureSearchProgressPanel } from "./FeatureSearchProgressPanel";
import { DiskLayoutStrip } from "./DiskLayoutStrip";
import { OpenFolderButton } from "./OpenFolderButton";
import { ScanLayerTabs } from "./ScanLayerTabs";

interface SidePanelProps {
  session: AgentSession | null;
  diskLayoutLive: DiskLayoutSnapshot | null;
  diskLayoutProgress: DiskLayoutProgressState | null;
  sectorSnapshot: SectorMapSnapshot | null;
  featureSearchSnapshot: FeatureSearchSnapshot | null;
  recoverableCount: number | null;
  onSelectVolume: (letter: string) => void;
  taskBusy?: boolean;
}

function SectionTitle({
  eyebrow,
  title,
  meta,
}: {
  eyebrow: string;
  title: string;
  meta?: string;
}) {
  return (
    <div className="flex items-start justify-between gap-3">
      <div>
        <div className="text-[10px] font-semibold uppercase tracking-[0.22em] text-baize-muted">
          {eyebrow}
        </div>
        <h3 className="mt-0.5 text-sm font-semibold text-baize-ink">{title}</h3>
      </div>
      {meta && (
        <span className="rounded-full bg-baize-soft px-2.5 py-1 text-[10px] font-medium text-baize-muted">
          {meta}
        </span>
      )}
    </div>
  );
}

function TimelineCard({
  children,
  active = false,
}: {
  children: ReactNode;
  active?: boolean;
}) {
  void active;
  return (
    <div className="rounded-[1.5rem] border border-baize-border/80 bg-baize-surface p-4 shadow-card">
      {children}
    </div>
  );
}

export function SidePanel({
  session,
  diskLayoutLive,
  diskLayoutProgress,
  sectorSnapshot,
  featureSearchSnapshot,
  recoverableCount,
  onSelectVolume,
  taskBusy = false,
}: SidePanelProps) {
  const [volumes, setVolumes] = useState<VolumeInfo[]>([]);

  const phase = session?.phase ?? "welcome";
  const diskLayout =
    diskLayoutLive ?? session?.last_scan?.disk_layout ?? null;
  const layoutPending =
    session?.disk_layout_pending === true ||
    (diskLayoutProgress != null &&
      diskLayoutProgress.files_processed < diskLayoutProgress.files_total);

  const showVolumes =
    phase === "pick_target" ||
    phase === "intent" ||
    phase === "welcome" ||
    phase === "probe_target";

  useEffect(() => {
    if (showVolumes) {
      if (isDebugEnabled()) {
        debugLog("SidePanel", "loading volumes", { phase });
      }
      fetchVolumes()
        .then((v) => {
          debugLog("SidePanel", "volumes loaded", { count: v.length });
          setVolumes(v);
        })
        .catch((err) => {
          debugLog("SidePanel", "volumes failed", err);
          setVolumes([]);
        });
    }
  }, [showVolumes, phase]);

  const showSector =
    phase === "scanning" ||
    phase === "recovering" ||
    sectorSnapshot !== null;

  const showFeatureSearch =
    phase === "feature_search" && featureSearchSnapshot !== null;

  const showDiskLayout = diskLayout != null;

  return (
    <aside className="scrollbar-hidden relative flex w-full shrink-0 flex-col gap-4 overflow-y-auto rounded-[2rem] border border-baize-border/70 bg-baize-panel p-4 shadow-card lg:w-[26rem]">
      <div className="relative z-10 rounded-[1.75rem] bg-baize-graphite p-4 text-baize-panel shadow-card">
        <div className="text-[10px] font-semibold uppercase tracking-[0.22em] text-baize-lime">
          Recovery Path
        </div>
        <div className="mt-2 flex items-end justify-between gap-3">
          <div>
            <div className="text-2xl font-semibold tracking-tight">工作流</div>
            <p className="mt-1 text-xs text-baize-panel/70">
              阶段、扫描和恢复候选会在这里串成一条路径。
            </p>
          </div>
          <span className="rounded-full bg-baize-lime px-3 py-1 text-xs font-semibold text-baize-ink">
            {phase}
          </span>
        </div>
      </div>

      <div className="relative z-10">
        <PhaseBar phase={phase as AgentPhase} />
      </div>

      {session?.probe && (
        <TimelineCard active={phase === "probe_target" || phase === "plan_scan"}>
          <ScanLayerTabs session={session} phase={phase as AgentPhase} />
          <div className="mt-3 rounded-[1.25rem] border border-baize-border bg-baize-canvas p-3 text-xs">
            <SectionTitle eyebrow="Probe" title="探测结果" />
          <dl className="mt-3 space-y-1 text-baize-graphite">
            {session.probe.fs_type && (
              <div>
                FS: {session.probe.fs_type}
                {session.probe.ntfs === false && (
                  <span className="ml-1 text-baize-warn">(非 NTFS)</span>
                )}
              </div>
            )}
            {session.probe.total_bytes != null && (
              <div>
                容量: {(session.probe.total_bytes / 1024 ** 3).toFixed(2)} GB
              </div>
            )}
          </dl>
          {showDiskLayout && diskLayout && (
            <div className="mt-3 border-t border-baize-border/70 pt-3">
              <DiskLayoutStrip
                layout={diskLayout}
                pending={layoutPending}
                filesProcessed={diskLayoutProgress?.files_processed}
                filesTotal={diskLayoutProgress?.files_total}
              />
            </div>
          )}
        </div>
        </TimelineCard>
      )}

      {showFeatureSearch && (
        <TimelineCard active>
          <SectionTitle eyebrow="Layer 3" title="特征检索" />
          <div className="mt-3">
          <FeatureSearchProgressPanel snapshot={featureSearchSnapshot} />
          </div>
        </TimelineCard>
      )}

      {showSector && (
        <TimelineCard active>
          <SectionTitle eyebrow="Scan" title="扇区进度" />
          <div className="mt-3">
            <SectorMap snapshot={sectorSnapshot} />
          </div>
        </TimelineCard>
      )}

      {(recoverableCount != null || session?.last_scan) && (
        <TimelineCard active>
          <SectionTitle eyebrow="Result" title="恢复候选" />
          <div className="mt-3 rounded-[1.25rem] bg-baize-lime px-4 py-3 text-sm text-baize-ink">
          <span className="text-baize-graphite">可恢复: </span>
          <span className="text-xl font-semibold">
            {recoverableCount ??
              session?.last_scan?.recoverable_count ??
              0}
          </span>
          {session?.current_layer && (
            <span className="ml-2 text-xs text-baize-muted">
              Layer {session.current_layer}
            </span>
          )}
        </div>
        </TimelineCard>
      )}

      {showVolumes && volumes.length > 0 && (
        <TimelineCard active={showVolumes}>
          <SectionTitle eyebrow="Targets" title="卷列表" meta={`${volumes.length} 个`} />
          <ul className="scrollbar-hidden mt-3 max-h-44 space-y-1.5 overflow-auto text-xs">
            {volumes.map((v) => (
              <li key={v.device_path}>
                <button
                  type="button"
                  disabled={!v.accessible}
                  onClick={() =>
                    onSelectVolume(v.letter ?? v.display_name)
                  }
                  className="w-full rounded-2xl border border-transparent bg-baize-canvas px-3 py-2 text-left transition hover:border-baize-line hover:bg-baize-soft disabled:opacity-40"
                >
                  <span className="font-semibold text-baize-graphite">
                    {v.letter ?? v.display_name}
                  </span>
                  {v.label && (
                    <span className="ml-1 text-baize-muted">{v.label}</span>
                  )}
                  {!v.accessible && (
                    <span className="ml-1 text-baize-warn">(需管理员)</span>
                  )}
                </button>
              </li>
            ))}
          </ul>
        </TimelineCard>
      )}

      {phase === "done" && session?.output_dir && (
        <TimelineCard active>
          <div className="font-semibold text-baize-ok">恢复完成</div>
          <p className="mt-1 break-all text-xs text-baize-graphite">{session.output_dir}</p>
          <OpenFolderButton path={session.output_dir} className="mt-2" />
        </TimelineCard>
      )}
    </aside>
  );
}
