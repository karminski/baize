"use client";

import { useEffect, useMemo, useState } from "react";
import type {
  AgentPhase,
  AgentSession,
  SampleFile,
  SectorMapSnapshot,
} from "@/lib/types";
import { startScanAtLayer } from "@/lib/api";
import { FilePrefixIndex } from "@/lib/fileIndex";
import { useScannedFileCatalog } from "@/lib/useScannedFileCatalog";
import { ConfirmDialog } from "./ConfirmDialog";
import { FileSearchInput } from "./FileSearchInput";
import { FileTable } from "./FileTable";
import { ScanLayerControls } from "./ScanLayerControls";
import { SectorMap } from "./SectorMap";

interface ScannedFilesPanelProps {
  session: AgentSession | null;
  sessionId: string | null;
  sectorSnapshot: SectorMapSnapshot | null;
  taskBusy?: boolean;
  onConfirm: (accepted: boolean) => Promise<void>;
  onRecoverFile: (file: SampleFile) => void;
  recoveringMft?: number | null;
  onGoRecoverTab: () => void;
  onSessionUpdate: (session: AgentSession) => void;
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

export function ScannedFilesPanel({
  session,
  sessionId,
  sectorSnapshot,
  taskBusy = false,
  onConfirm,
  onRecoverFile,
  recoveringMft = null,
  onGoRecoverTab,
  onSessionUpdate,
}: ScannedFilesPanelProps) {
  const [searchQ, setSearchQ] = useState("");
  const [files, setFiles] = useState<SampleFile[]>([]);
  const [scanStarting, setScanStarting] = useState(false);
  const [scanError, setScanError] = useState<string | null>(null);

  const {
    catalog,
    loadingCatalog,
    scanMetaLabel,
    hasScannedFiles,
  } = useScannedFileCatalog(session, sessionId);

  const phase = session?.phase ?? "welcome";

  const fileIndex = useMemo(
    () => (catalog.length > 0 ? new FilePrefixIndex(catalog) : null),
    [catalog],
  );

  const suggestions = useMemo(
    () => fileIndex?.suggest(searchQ, 8) ?? [],
    [fileIndex, searchQ],
  );

  useEffect(() => {
    if (!fileIndex) {
      setFiles([]);
      return;
    }
    setFiles(fileIndex.search(searchQ, 200));
  }, [fileIndex, searchQ]);

  const canRecoverFromList =
    hasScannedFiles &&
    phase !== "scanning" &&
    phase !== "welcome" &&
    phase !== "pick_target" &&
    phase !== "intent" &&
    phase !== "probe_target" &&
    phase !== "confirm_risk" &&
    phase !== "plan_scan";

  const controlsDisabled =
    taskBusy || scanStarting || !session || !sessionId;

  const showSector =
    phase === "scanning" ||
    phase === "recovering" ||
    sectorSnapshot !== null;

  const hasTarget = Boolean(session?.target_open_path && session?.probe);
  const showConfirm =
    session?.phase === "confirm_risk" && session.pending_confirm != null;

  const handleStartLayer = async (layer: 1 | 2 | 3) => {
    if (!sessionId || !session || controlsDisabled) return;
    setScanError(null);
    setScanStarting(true);
    try {
      const updated = await startScanAtLayer(sessionId, layer);
      onSessionUpdate(updated);
    } catch (e) {
      setScanError(e instanceof Error ? e.message : String(e));
    } finally {
      setScanStarting(false);
    }
  };

  if (!session) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center p-8 text-sm text-baize-muted">
        正在初始化会话…
      </div>
    );
  }

  if (hasScannedFiles) {
    return (
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden p-4 lg:p-5">
        <div className="relative overflow-hidden rounded-[1.75rem] border border-baize-border/70 bg-baize-surface p-5 shadow-card">
          <div className="pointer-events-none absolute -right-12 -top-16 h-44 w-44 rounded-full bg-baize-lime/50 blur-3xl" />
          <div className="relative">
            <SectionTitle
              eyebrow="Search"
              title="搜索已扫描文件"
              meta={scanMetaLabel ?? undefined}
            />
            <p className="mt-2 max-w-2xl text-sm leading-6 text-baize-muted">
              输入文件名前缀联想匹配；可在此浏览扫描结果并恢复文件。
            </p>
          </div>
        </div>

        <div className="mt-4 min-h-0 flex-1 overflow-auto rounded-[1.75rem] border border-baize-border/70 bg-baize-elevated p-4 shadow-insetLine">
          <div className="space-y-2">
            <FileSearchInput
              value={searchQ}
              onChange={setSearchQ}
              suggestions={suggestions}
              onSelectSuggestion={(file) => {
                setSearchQ(file.file_name);
                setFiles([file]);
              }}
              disabled={loadingCatalog || taskBusy}
            />
            <FileTable
              files={files}
              loading={loadingCatalog}
              totalCount={catalog.length}
              onRecover={canRecoverFromList ? onRecoverFile : undefined}
              recoverDisabled={taskBusy}
              recoveringMft={recoveringMft}
            />
            {canRecoverFromList && (
              <p className="text-[10px] leading-snug text-baize-muted">
                点击右侧恢复按钮将通过助手恢复该文件。
              </p>
            )}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden p-4 lg:p-5">
      <div className="relative overflow-hidden rounded-[1.75rem] border border-baize-border/70 bg-baize-surface p-5 shadow-card">
        <SectionTitle eyebrow="Search" title="搜索已扫描文件" />
        <p className="mt-2 max-w-2xl text-sm leading-6 text-baize-muted">
          完成扫描后，可在此按文件名搜索并恢复。选择下方扫描层级开始扫描。
        </p>
      </div>

      <div className="mt-4 min-h-0 flex-1 space-y-4 overflow-auto rounded-[1.75rem] border border-baize-border/70 bg-baize-elevated p-4 shadow-insetLine">
        {!hasTarget && (
          <div className="rounded-[1.25rem] border border-baize-border bg-baize-canvas p-4 text-sm text-baize-graphite">
            <p>请先在 AI 恢复中选择镜像或卷，并完成探测。</p>
            <button
              type="button"
              onClick={onGoRecoverTab}
              className="mt-3 rounded-full bg-baize-graphite px-4 py-2 text-xs font-semibold text-baize-lime shadow-card transition hover:-translate-y-0.5"
            >
              前往 AI 恢复
            </button>
          </div>
        )}

        {hasTarget && showConfirm && session.pending_confirm && (
          <ConfirmDialog
            prompt={session.pending_confirm}
            onConfirm={onConfirm}
            disabled={taskBusy || scanStarting}
          />
        )}

        {hasTarget && (
          <>
            <ScanLayerControls
              session={session}
              phase={phase as AgentPhase}
              disabled={controlsDisabled || showConfirm}
              onStartLayer={handleStartLayer}
            />
            {scanError && (
              <div className="rounded-[1.25rem] border border-baize-err/30 bg-baize-err/10 px-4 py-3 text-xs text-baize-err">
                {scanError}
              </div>
            )}
            {showSector && (
              <div>
                <div className="mb-2 text-[10px] font-semibold uppercase tracking-[0.22em] text-baize-muted">
                  扫描进度
                </div>
                <SectorMap snapshot={sectorSnapshot} />
              </div>
            )}
            {!session.risk_confirmed && !showConfirm && (
              <p className="text-xs text-baize-warn">
                需要先在 AI 恢复流程中完成风险确认，或等待助手弹出确认后再扫描。
              </p>
            )}
          </>
        )}
      </div>
    </div>
  );
}
