"use client";

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { buildRecoverRequestMessage } from "@/lib/recoverPrompt";
import type {
  AgentPhase,
  AgentSession,
  DiskLayoutProgressSnapshot,
  DiskLayoutProgressState,
  DiskLayoutSnapshot,
  FeatureSearchSnapshot,
  ImageInfo,
  LlmLogEntry,
  RecoverySessionSummary,
  SampleFile,
  SectorMapSnapshot,
} from "@/lib/types";
import { PHASE_LABELS, QUICK_CHIPS } from "@/lib/types";
import {
  confirmRisk,
  createSession,
  fetchHealth,
  fetchLlmLogs,
  fetchRecentImages,
  fetchRecoveryHistory,
  fetchSession,
  openFolder,
  sendMessage,
  subscribeEvents,
} from "@/lib/api";
import { basename, formatBytes, formatRelativeTimeMs } from "@/lib/format";
import { debugLog, isDebugEnabled } from "@/lib/debug";
import { ChatPanel } from "@/components/ChatPanel";
import { SidePanel } from "@/components/SidePanel";
import { ScannedFilesPanel } from "@/components/ScannedFilesPanel";
import { LlmLogConsole } from "@/components/LlmLogConsole";
import { LlmLogPlainText } from "@/components/LlmLogPlainText";
import { LogModeSlider, type LogDisplayMode } from "@/components/LogModeSlider";

/** Panel fill; synced via `--baize-panel` in globals.css and `baize.panel` in tailwind.config.ts. */
const PANEL_COLOR = "var(--baize-panel)";
/** Main panel corner radius (matches `rounded-t-[2rem]` / `rounded-b-[2rem]`). */
const PANEL_CORNER_RADIUS = 32;
/** Straight panel top edge between the panel's upper-left corner and the active tab fillet. */
const PANEL_TOP_STRAIGHT = 20;
/** First tab inset: panel corner + straight edge + one full panel corner diameter. */
const TAB_TRACK_LEFT_INSET =
  PANEL_CORNER_RADIUS + PANEL_TOP_STRAIGHT + PANEL_CORNER_RADIUS * 2;
/** Active merged tab body height. */
const TAB_SLOT_HEIGHT = "5.5rem";
/** Inactive capsule = 80% of active tab height. */
const TAB_INACTIVE_HEIGHT = "4.4rem";
const TAB_INACTIVE_BG = "#DFDFD7";
/** Fixed tab track: pt-4 + slot + pb-3 — prevents layout shift when switching tabs. */
const TAB_TRACK_HEIGHT = "7.25rem";
/** Horizontal gutter (gray) beside main panel: base padding + 2% per side. */
const MAIN_PANEL_GUTTER_X =
  "pl-[calc(1rem+2%)] pr-[calc(1rem+2%)] lg:pl-[calc(1.5rem+2%)] lg:pr-[calc(1.5rem+2%)]";
/** Backdrop log inset = 20% of previous inset-5/6/8 and bottom-[5.5rem]. */
const BACKDROP_LOG_INSET =
  "left-1 right-1 top-1 bottom-[1.1rem] sm:left-1.5 sm:right-1.5 sm:top-1.5 lg:left-2 lg:right-2 lg:top-2";

type WorkspaceTabId = "recover" | "recent" | "history" | "search";

const WORKSPACE_TABS: Array<{
  id: WorkspaceTabId;
  label: string;
  eyebrow: string;
  icon: string;
}> = [
  {
    id: "recover",
    label: "AI恢复",
    eyebrow: "Assistant",
    icon: "/icon/ai-recovery.svg",
  },
  {
    id: "recent",
    label: "最近镜像",
    eyebrow: "History",
    icon: "/icon/disk.svg",
  },
  {
    id: "history",
    label: "历史恢复文件",
    eyebrow: "Recovery",
    icon: "/icon/history.svg",
  },
  {
    id: "search",
    label: "搜索已扫描文件",
    eyebrow: "Search",
    icon: "/icon/search.svg",
  },
];

type TabIndicator = {
  left: number;
  width: number;
  top: number;
  height: number;
};

/**
 * Concave fillet at the bottom corner of the sliding merged tab, hugging the
 * dark track edge so the panel-colored surface flows into the panel below.
 */
function TabFillet({ side }: { side: "left" | "right" }) {
  const isLeft = side === "left";
  const r = `${PANEL_CORNER_RADIUS}px`;
  return (
    <span
      aria-hidden="true"
      className={`pointer-events-none absolute bottom-0 ${
        isLeft ? "left-0 -translate-x-full" : "right-0 translate-x-full"
      }`}
      style={{
        width: PANEL_CORNER_RADIUS,
        height: PANEL_CORNER_RADIUS,
        background: `radial-gradient(circle at ${
          isLeft ? "top left" : "top right"
        }, transparent ${r}, ${PANEL_COLOR} ${r})`,
      }}
    />
  );
}

function TabIcon({ src, active }: { src: string; active: boolean }) {
  return (
    <img
      src={src}
      alt=""
      aria-hidden
      className={`shrink-0 object-contain transition-[width,height] duration-300 ease-out ${
        active ? "h-10 w-10" : "h-8 w-8"
      }`}
    />
  );
}

function WorkspaceTabBar({
  activeTab,
  tabCounts,
  onTabChange,
}: {
  activeTab: WorkspaceTabId;
  tabCounts: Partial<Record<WorkspaceTabId, number>>;
  onTabChange: (tab: WorkspaceTabId) => void;
}) {
  const navRef = useRef<HTMLElement>(null);
  const tabRefs = useRef(new Map<WorkspaceTabId, HTMLDivElement>());
  const [indicator, setIndicator] = useState<TabIndicator | null>(null);

  const measureIndicator = useCallback(() => {
    const nav = navRef.current;
    const activeEl = tabRefs.current.get(activeTab);
    if (!nav || !activeEl) return;

    const navRect = nav.getBoundingClientRect();
    const tabRect = activeEl.getBoundingClientRect();
    setIndicator({
      left: tabRect.left - navRect.left,
      width: tabRect.width,
      top: tabRect.top - navRect.top,
      height: navRect.bottom - tabRect.top,
    });
  }, [activeTab]);

  useLayoutEffect(() => {
    measureIndicator();
  }, [measureIndicator, tabCounts]);

  useEffect(() => {
    const nav = navRef.current;
    if (!nav || typeof ResizeObserver === "undefined") return;

    const observer = new ResizeObserver(() => measureIndicator());
    observer.observe(nav);
    for (const button of tabRefs.current.values()) {
      observer.observe(button);
    }
    return () => observer.disconnect();
  }, [measureIndicator]);

  return (
    <nav
      ref={navRef}
      aria-label="Recovery workspace"
      className="relative flex shrink-0 items-end gap-2 overflow-x-auto pb-3 pr-5 pt-4 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
      style={{
        paddingLeft: TAB_TRACK_LEFT_INSET,
        height: TAB_TRACK_HEIGHT,
        minHeight: TAB_TRACK_HEIGHT,
      }}
    >
      {indicator && (
        <div
          aria-hidden="true"
          className="pointer-events-none absolute z-10 transition-[left,width,top,height] duration-300 ease-out"
          style={{
            left: indicator.left,
            width: indicator.width,
            top: indicator.top,
            height: indicator.height,
            backgroundColor: PANEL_COLOR,
            borderTopLeftRadius: PANEL_CORNER_RADIUS,
            borderTopRightRadius: PANEL_CORNER_RADIUS,
          }}
        >
          <TabFillet side="left" />
          <TabFillet side="right" />
        </div>
      )}

      {WORKSPACE_TABS.map((tab) => {
        const active = activeTab === tab.id;
        const count = tabCounts[tab.id];
        return (
          <div
            key={tab.id}
            ref={(node) => {
              if (node) tabRefs.current.set(tab.id, node);
              else tabRefs.current.delete(tab.id);
            }}
            className="flex shrink-0 items-end"
            style={{ height: TAB_SLOT_HEIGHT }}
          >
            <button
              type="button"
              aria-pressed={active}
              onClick={() => onTabChange(tab.id)}
              className={`relative z-20 inline-flex items-center text-left transition-[padding,gap,colors] duration-300 ease-out ${
                active
                  ? "h-full gap-5 px-10 text-baize-ink"
                  : "gap-3 rounded-full px-8 text-baize-graphite hover:brightness-95"
              }`}
              style={
                active
                  ? undefined
                  : { height: TAB_INACTIVE_HEIGHT, backgroundColor: TAB_INACTIVE_BG }
              }
            >
              <TabIcon src={tab.icon} active={active} />
              <span
                className={`workspace-tab-copy min-w-0 ${
                  active ? "is-active" : "is-inactive"
                }`}
              >
                <span
                  className={`block font-semibold uppercase tracking-[0.2em] ${
                    active ? "text-[20px] text-baize-muted" : "text-[16px] text-baize-muted"
                  }`}
                >
                  {tab.eyebrow}
                </span>
                <span
                  className={`block truncate font-semibold ${
                    active ? "text-[28px] leading-tight" : "text-[22px] leading-tight"
                  }`}
                >
                  {tab.label}
                </span>
              </span>
              {count != null && (
              <span
                className={`workspace-tab-copy shrink-0 rounded-full font-semibold transition-[font-size,padding] duration-300 ease-out ${
                  active ? "is-active px-5 py-1 text-[20px]" : "is-inactive px-4 py-0.5 text-[16px]"
                } ${
                  active
                    ? "bg-baize-lime text-baize-ink"
                    : "bg-baize-soft text-baize-muted"
                }`}
              >
                {count}
              </span>
            )}
            </button>
          </div>
        );
      })}
    </nav>
  );
}

function PlaceholderTabPanel() {
  return <div className="min-h-0 flex-1 bg-baize-panel" aria-hidden />;
}

function RecentImagesPanel({
  images,
  loading,
  error,
  onRefresh,
  onSelectImage,
}: {
  images: ImageInfo[];
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
  onSelectImage: (target: string) => void;
}) {
  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden p-4 lg:p-5">
      <div className="relative overflow-hidden rounded-[1.75rem] border border-baize-border/70 bg-baize-surface p-5 shadow-card">
        <div className="pointer-events-none absolute -right-12 -top-16 h-44 w-44 rounded-full bg-baize-lime/50 blur-3xl" />
        <div className="relative flex flex-col gap-4 md:flex-row md:items-end md:justify-between">
          <div>
            <div className="text-[10px] font-semibold uppercase tracking-[0.22em] text-baize-muted">
              Recently Used Images
            </div>
            <h2 className="mt-1 text-3xl font-semibold tracking-tight text-baize-ink">
              最近操作过的历史镜像
            </h2>
            <p className="mt-2 max-w-2xl text-sm leading-6 text-baize-muted">
              这里会展示最近选择、探测或扫描过的镜像。点击任意镜像后会回到
              AI 恢复流程，并把它作为当前目标。
            </p>
          </div>
          <button
            type="button"
            onClick={onRefresh}
            disabled={loading}
            className="inline-flex h-11 items-center justify-center rounded-full bg-baize-graphite px-5 text-xs font-semibold text-baize-lime shadow-card transition hover:-translate-y-0.5 disabled:cursor-wait disabled:opacity-60"
          >
            {loading ? "刷新中…" : "刷新列表"}
          </button>
        </div>
      </div>

      <div className="mt-4 min-h-0 flex-1 overflow-auto rounded-[1.75rem] border border-baize-border/70 bg-baize-elevated p-3 shadow-insetLine">
        {error && (
          <div className="rounded-[1.25rem] border border-baize-err/30 bg-baize-err/10 px-4 py-3 text-sm text-baize-err">
            {error}
          </div>
        )}

        {!error && loading && images.length === 0 && (
          <div className="flex h-full min-h-64 items-center justify-center text-sm text-baize-muted">
            正在加载最近镜像…
          </div>
        )}

        {!error && !loading && images.length === 0 && (
          <div className="flex h-full min-h-64 flex-col items-center justify-center rounded-[1.5rem] border border-dashed border-baize-border bg-baize-panel text-center">
            <div className="text-sm font-semibold text-baize-graphite">
              还没有历史镜像
            </div>
            <p className="mt-1 max-w-sm text-xs leading-5 text-baize-muted">
              在 AI 恢复里选择镜像并完成探测后，会在此记录；也可从本机常用文件夹发现镜像。
            </p>
          </div>
        )}

        {images.length > 0 && (
          <ul className="grid gap-3 lg:grid-cols-2 2xl:grid-cols-3">
            {images.map((image, index) => (
              <li key={image.path}>
                <button
                  type="button"
                  onClick={() => onSelectImage(image.path)}
                  className="group flex h-full w-full flex-col rounded-[1.5rem] border border-baize-border/70 bg-baize-panel p-4 text-left shadow-card transition hover:-translate-y-0.5 hover:border-baize-graphite/40 hover:bg-white"
                  title={image.path}
                >
                  <div className="flex items-start justify-between gap-3">
                    <span className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-baize-lime text-xs font-bold text-baize-ink">
                      {String(index + 1).padStart(2, "0")}
                    </span>
                    <div className="flex flex-col items-end gap-1">
                      <span className="rounded-full bg-baize-soft px-2.5 py-1 text-[10px] font-semibold text-baize-muted">
                        {formatBytes(image.size_bytes)}
                      </span>
                      {image.last_used_at_ms != null && (
                        <span className="text-[10px] font-medium text-baize-muted">
                          {formatRelativeTimeMs(image.last_used_at_ms)}
                        </span>
                      )}
                    </div>
                  </div>
                  <div className="mt-4 min-w-0">
                    <div className="truncate text-base font-semibold text-baize-ink">
                      {basename(image.path)}
                    </div>
                    <div className="mt-2 line-clamp-2 break-all text-xs leading-5 text-baize-muted">
                      {image.path}
                    </div>
                  </div>
                  <span className="mt-5 inline-flex items-center text-xs font-semibold text-baize-graphite transition group-hover:text-baize-cyan">
                    设为恢复目标
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function RecoveryHistoryPanel({
  sessions,
  loading,
  error,
  onRefresh,
}: {
  sessions: RecoverySessionSummary[];
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
}) {
  const [expanded, setExpanded] = useState<Set<string>>(new Set());

  const toggle = (name: string) => {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden p-4 lg:p-5">
      <div className="relative overflow-hidden rounded-[1.75rem] border border-baize-border/70 bg-baize-surface p-5 shadow-card">
        <div className="pointer-events-none absolute -right-12 -top-16 h-44 w-44 rounded-full bg-baize-cyan/30 blur-3xl" />
        <div className="relative flex flex-col gap-4 md:flex-row md:items-end md:justify-between">
          <div>
            <div className="text-[10px] font-semibold uppercase tracking-[0.22em] text-baize-muted">
              Recovered Files
            </div>
            <h2 className="mt-1 text-3xl font-semibold tracking-tight text-baize-ink">
              历史恢复文件
            </h2>
            <p className="mt-2 max-w-2xl text-sm leading-6 text-baize-muted">
              展示本机 baize-recovered 下各次会话恢复的文件，可按会话打开输出文件夹。
            </p>
          </div>
          <button
            type="button"
            onClick={onRefresh}
            disabled={loading}
            className="inline-flex h-11 items-center justify-center rounded-full bg-baize-graphite px-5 text-xs font-semibold text-baize-lime shadow-card transition hover:-translate-y-0.5 disabled:cursor-wait disabled:opacity-60"
          >
            {loading ? "刷新中…" : "刷新列表"}
          </button>
        </div>
      </div>

      <div className="mt-4 min-h-0 flex-1 overflow-auto rounded-[1.75rem] border border-baize-border/70 bg-baize-elevated p-3 shadow-insetLine">
        {error && (
          <div className="rounded-[1.25rem] border border-baize-err/30 bg-baize-err/10 px-4 py-3 text-sm text-baize-err">
            {error}
          </div>
        )}

        {!error && loading && sessions.length === 0 && (
          <div className="flex h-full min-h-64 items-center justify-center text-sm text-baize-muted">
            正在加载历史恢复记录…
          </div>
        )}

        {!error && !loading && sessions.length === 0 && (
          <div className="flex h-full min-h-64 flex-col items-center justify-center rounded-[1.5rem] border border-dashed border-baize-border bg-baize-panel text-center">
            <div className="text-sm font-semibold text-baize-graphite">
              还没有恢复记录
            </div>
            <p className="mt-1 max-w-sm text-xs leading-5 text-baize-muted">
              在 AI 恢复流程中完成文件恢复后，会在此按会话列出输出目录与文件。
            </p>
          </div>
        )}

        {sessions.length > 0 && (
          <ul className="flex flex-col gap-3">
            {sessions.map((s) => {
              const open = expanded.has(s.session_dir_name);
              return (
                <li
                  key={s.session_dir_name}
                  className="rounded-[1.5rem] border border-baize-border/70 bg-baize-panel shadow-card"
                >
                  <div className="flex flex-wrap items-start justify-between gap-3 p-4">
                    <button
                      type="button"
                      onClick={() => toggle(s.session_dir_name)}
                      className="min-w-0 flex-1 text-left"
                    >
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-sm font-semibold text-baize-ink">
                          {s.session_dir_name}
                        </span>
                        <span className="rounded-full bg-baize-soft px-2 py-0.5 text-[10px] font-semibold text-baize-muted">
                          Layer {s.layer}
                        </span>
                        {s.completed_at_ms > 0 && (
                          <span className="text-[10px] font-medium text-baize-muted">
                            {formatRelativeTimeMs(s.completed_at_ms)}
                          </span>
                        )}
                      </div>
                      <p className="mt-1 truncate text-xs text-baize-muted" title={s.source_image}>
                        {basename(s.source_image)}
                      </p>
                      <p className="mt-1 text-xs text-baize-muted">
                        {s.file_count} 个文件 · {formatBytes(s.total_bytes)}
                      </p>
                    </button>
                    <button
                      type="button"
                      onClick={() => openFolder(s.output_dir)}
                      className="inline-flex h-9 shrink-0 items-center justify-center rounded-full border border-baize-border bg-white px-4 text-xs font-semibold text-baize-graphite transition hover:border-baize-graphite/40"
                    >
                      打开文件夹
                    </button>
                  </div>
                  {open && s.files.length > 0 && (
                    <ul className="border-t border-baize-border/60 px-4 py-3">
                      {s.files.map((f) => (
                        <li
                          key={f.output_path}
                          className="flex items-center justify-between gap-3 border-b border-baize-border/40 py-2 last:border-0"
                        >
                          <div className="min-w-0">
                            <div className="truncate text-sm font-medium text-baize-ink">
                              {basename(f.logical_path) || basename(f.output_path)}
                            </div>
                            <div className="truncate text-[10px] text-baize-muted" title={f.output_path}>
                              {f.output_path}
                            </div>
                          </div>
                          <span className="shrink-0 text-[10px] font-semibold text-baize-muted">
                            {formatBytes(f.size_bytes)}
                          </span>
                        </li>
                      ))}
                    </ul>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </div>
  );
}

export default function HomePage() {
  const [llmConfigured, setLlmConfigured] = useState(false);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [session, setSession] = useState<AgentSession | null>(null);
  const [input, setInput] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [sectorSnapshot, setSectorSnapshot] =
    useState<SectorMapSnapshot | null>(null);
  const [featureSearchSnapshot, setFeatureSearchSnapshot] =
    useState<FeatureSearchSnapshot | null>(null);
  const [recoverableCount, setRecoverableCount] = useState<number | null>(null);
  const [recoveringMft, setRecoveringMft] = useState<number | null>(null);
  const [activeTab, setActiveTab] = useState<WorkspaceTabId>("recover");
  const [recentImages, setRecentImages] = useState<ImageInfo[]>([]);
  const [recentImagesLoading, setRecentImagesLoading] = useState(false);
  const [recentImagesError, setRecentImagesError] = useState<string | null>(
    null,
  );
  const [recoverySessions, setRecoverySessions] = useState<
    RecoverySessionSummary[]
  >([]);
  const [recoveryLoading, setRecoveryLoading] = useState(false);
  const [recoveryError, setRecoveryError] = useState<string | null>(null);
  const [logMode, setLogMode] = useState<LogDisplayMode>("backdrop");
  const [llmLogs, setLlmLogs] = useState<LlmLogEntry[]>([]);
  const [diskLayoutLive, setDiskLayoutLive] =
    useState<DiskLayoutSnapshot | null>(null);
  const [diskLayoutProgress, setDiskLayoutProgress] =
    useState<DiskLayoutProgressState | null>(null);
  const esRef = useRef<EventSource | null>(null);
  const lastScanFingerprintRef = useRef<string | null>(null);

  const scanFingerprint = (s: AgentSession | null) => {
    const scan = s?.last_scan;
    if (!scan) return null;
    return `${scan.layer}:${scan.deleted_count}:${scan.recoverable_count}:${scan.disk_layout?.cells?.length ?? 0}`;
  };

  const appendLlmLog = useCallback((entry: LlmLogEntry) => {
    setLlmLogs((prev) => {
      if (prev.some((e) => e.id === entry.id)) {
        return prev;
      }
      return [...prev, entry];
    });
  }, []);

  const agentBusy = session?.busy === true;
  const taskBusy = agentBusy;

  const init = useCallback(async () => {
    setError(null);
    try {
      const health = await fetchHealth();
      setLlmConfigured(health.llm_configured);
      if (!health.llm_configured) {
        setError(
          "LLM 未配置：请复制 .env.example 为 .env 并设置 OPENAI_API_KEY，然后重启 baize。",
        );
        return;
      }
      const { session_id, session: s } = await createSession();
      setSessionId(session_id);
      setSession(s);
      setLlmLogs([]);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  const loadRecentImages = useCallback(async () => {
    setRecentImagesLoading(true);
    setRecentImagesError(null);
    try {
      const images = await fetchRecentImages();
      setRecentImages(images);
    } catch (e) {
      setRecentImagesError(e instanceof Error ? e.message : String(e));
      setRecentImages([]);
    } finally {
      setRecentImagesLoading(false);
    }
  }, []);

  const loadRecoveryHistory = useCallback(async () => {
    setRecoveryLoading(true);
    setRecoveryError(null);
    try {
      const sessions = await fetchRecoveryHistory();
      setRecoverySessions(sessions);
    } catch (e) {
      setRecoveryError(e instanceof Error ? e.message : String(e));
      setRecoverySessions([]);
    } finally {
      setRecoveryLoading(false);
    }
  }, []);

  const scannedFileCount = session?.last_scan?.deleted_count ?? 0;

  const tabCounts = useMemo(
    () => ({
      recover: session?.last_scan?.recoverable_count ?? recoverableCount ?? 0,
      recent: recentImages.length,
      history: recoverySessions.length,
      search:
        scannedFileCount > 0 ? scannedFileCount : undefined,
    }),
    [
      recoverableCount,
      recentImages.length,
      recoverySessions.length,
      session?.last_scan,
      scannedFileCount,
    ],
  );

  const handleWorkspaceTab = (tab: WorkspaceTabId) => {
    setActiveTab(tab);
    if (tab === "recent") {
      loadRecentImages();
    }
    if (tab === "history") {
      loadRecoveryHistory();
    }
  };

  const refreshSessionAfterScan = useCallback(
    async (id: string, hint?: AgentSession) => {
      if (hint) {
        setSession(hint);
        if (!hint.busy) {
          setSending(false);
        }
        const count =
          hint.last_scan?.recoverable_count ??
          hint.scan_layers?.[hint.scan_layers.length - 1]?.recoverable_count;
        if (typeof count === "number") {
          setRecoverableCount(count);
        }
      }
      try {
        const merged = await fetchSession(id);
        setSession(merged);
        lastScanFingerprintRef.current = scanFingerprint(merged);
        if (!merged.disk_layout_pending) {
          setDiskLayoutLive(null);
          setDiskLayoutProgress(null);
        }
        if (!merged.busy) {
          setSending(false);
        }
        if (merged.last_scan?.recoverable_count != null) {
          setRecoverableCount(merged.last_scan.recoverable_count);
        }
        debugLog("app", "session refreshed after scan", {
          layer: merged.last_scan?.layer,
          recoverable: merged.last_scan?.recoverable_count,
          hasDiskLayout: Boolean(merged.last_scan?.disk_layout),
        });
      } catch (e) {
        debugLog("app", "fetchSession after scan_complete failed", e);
      }
    },
    [],
  );

  useEffect(() => {
    if (isDebugEnabled()) {
      debugLog("app", "debug mode on — filter console by [baize:");
    }
    init();
    loadRecentImages();
  }, [init, loadRecentImages]);

  useEffect(() => {
    if (!sessionId) return;

    esRef.current?.close();
    const es = subscribeEvents(
      sessionId,
      (eventName, data) => {
        const payload = data as Record<string, unknown>;
        if (eventName === "session_updated" && payload.session) {
          const next = payload.session as AgentSession;
          setSession(next);
          if (!next.busy) {
            setSending(false);
          }
          const fp = scanFingerprint(next);
          if (fp && fp !== lastScanFingerprintRef.current) {
            lastScanFingerprintRef.current = fp;
            void refreshSessionAfterScan(sessionId, next);
          }
        }
        if (eventName === "scan_progress" && payload.snapshot) {
          setSectorSnapshot(payload.snapshot as SectorMapSnapshot);
        }
        if (eventName === "recover_progress" && payload.snapshot) {
          setSectorSnapshot(payload.snapshot as SectorMapSnapshot);
        }
        if (eventName === "scan_complete") {
          setRecoverableCount(payload.recoverable_count as number);
          setSectorSnapshot(null);
          const hint = payload.session as AgentSession | undefined;
          if (hint) {
            lastScanFingerprintRef.current = scanFingerprint(hint);
            setSession(hint);
            if (hint.disk_layout_pending) {
              setDiskLayoutLive(hint.last_scan?.disk_layout ?? null);
              setDiskLayoutProgress(hint.disk_layout_progress ?? null);
            } else {
              setDiskLayoutLive(null);
              setDiskLayoutProgress(null);
            }
            if (!hint.busy) {
              setSending(false);
            }
          }
          void refreshSessionAfterScan(sessionId, hint);
        }
        if (eventName === "disk_layout_progress" && payload.snapshot) {
          const snap = payload.snapshot as DiskLayoutProgressSnapshot;
          setDiskLayoutLive(snap.layout);
          setDiskLayoutProgress({
            files_processed: snap.files_processed,
            files_total: snap.files_total,
          });
        }
        if (eventName === "disk_layout_complete" && payload.session) {
          const next = payload.session as AgentSession;
          setSession(next);
          setDiskLayoutLive(null);
          setDiskLayoutProgress(null);
          lastScanFingerprintRef.current = scanFingerprint(next);
        }
        if (eventName === "recover_complete") {
          setSectorSnapshot(null);
          setSending(false);
          setRecoveringMft(null);
          loadRecoveryHistory();
        }
        if (eventName === "feature_search_progress" && payload.snapshot) {
          setFeatureSearchSnapshot(payload.snapshot as FeatureSearchSnapshot);
        }
        if (eventName === "feature_search_complete") {
          setFeatureSearchSnapshot(null);
          setSectorSnapshot(null);
        }
        if (eventName === "error" && payload.message) {
          setError(String(payload.message));
        }
        if (eventName === "llm_log" && payload.entry) {
          appendLlmLog(payload.entry as LlmLogEntry);
        }
      },
      () => {
        /* reconnect handled by browser EventSource */
      },
    );
    esRef.current = es;

    return () => {
      es.close();
    };
  }, [sessionId, loadRecoveryHistory, refreshSessionAfterScan, appendLlmLog]);

  useEffect(() => {
    if (logMode === "off" || !sessionId || llmLogs.length > 0) return;
    fetchLlmLogs(sessionId)
      .then((entries) => {
        if (entries.length > 0) {
          setLlmLogs(entries);
        }
      })
      .catch(() => {
        /* ignore */
      });
  }, [logMode, sessionId, llmLogs.length]);

  useEffect(() => {
    if (session?.target_open_path && session.probe) {
      loadRecentImages();
    }
  }, [session?.target_open_path, session?.probe, loadRecentImages]);

  const handleSend = async (text?: string) => {
    const content = (text ?? input).trim();
    if (!content || !sessionId || taskBusy || sending) return;
    setSending(true);
    setError(null);
    if (!text) setInput("");
    try {
      await sendMessage(sessionId, content);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setSending(false);
    }
  };

  const handleConfirm = async (accepted: boolean) => {
    if (!sessionId || sending) return;
    if (taskBusy && !session?.pending_confirm) return;
    setSending(true);
    setError(null);
    try {
      const updated = await confirmRisk(sessionId, accepted);
      setSession(updated);
      setSending(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setSending(false);
    }
  };

  const handleRecoverFile = async (file: SampleFile) => {
    if (!sessionId || taskBusy || sending || !session) return;
    const layer = session.current_layer ?? session.last_scan?.layer ?? 1;
    setRecoveringMft(file.mft_index);
    setSending(true);
    setError(null);
    try {
      await sendMessage(sessionId, buildRecoverRequestMessage(file, layer));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setSending(false);
      setRecoveringMft(null);
    }
  };

  const handleSelectVolume = (target: string) => {
    const msg = target.includes(":") || target.includes("\\")
      ? `选择 ${target}`
      : `选择盘符 ${target}`;
    handleSend(msg);
  };

  const handleSelectRecentImage = (target: string) => {
    setActiveTab("recover");
    handleSelectVolume(target);
  };

  const showChips =
    session?.phase === "welcome" ||
    session?.phase === "intent" ||
    !session;

  const phase = session?.phase ?? "welcome";
  const target = session?.target_display ?? session?.target_open_path;

  return (
    <div className="min-h-screen p-3 text-baize-ink sm:p-6 lg:p-10">
      <div className="relative mx-auto flex h-[calc(100vh-1.5rem)] w-full min-w-[80vw] max-w-[1500px] flex-col overflow-hidden rounded-console bg-baize-graphite-glass shadow-console sm:h-[calc(100vh-3rem)] lg:h-[calc(100vh-5rem)]">
        {logMode === "backdrop" && (
          <LlmLogPlainText
            entries={llmLogs}
            className={`scrollbar-hidden pointer-events-none absolute z-0 m-0 max-h-full overflow-auto whitespace-pre-wrap break-words border-0 bg-transparent p-0 font-mono text-[10px] leading-snug text-baize-panel/35 ${BACKDROP_LOG_INSET}`}
          />
        )}
        <div className="relative z-10 flex min-h-0 flex-1 flex-col">
        <div className={`flex min-h-0 flex-1 flex-col pt-4 ${MAIN_PANEL_GUTTER_X}`}>
          <div
            className="relative z-20 shrink-0 overflow-visible rounded-t-[2rem]"
            style={{ height: TAB_TRACK_HEIGHT, minHeight: TAB_TRACK_HEIGHT }}
          >
            <WorkspaceTabBar
              activeTab={activeTab}
              tabCounts={tabCounts}
              onTabChange={handleWorkspaceTab}
            />
          </div>
          <section className="relative -mt-px flex min-h-0 flex-1 flex-col overflow-hidden rounded-b-[2rem] rounded-t-[2rem] bg-baize-panel">
            <div
              className={`relative min-h-0 ${
                logMode === "split" ? "flex-[3]" : "flex-1"
              }`}
            >
              <div
                aria-hidden={activeTab !== "recover"}
                className={`absolute inset-0 flex min-h-0 flex-col ${
                  activeTab !== "recover"
                    ? "pointer-events-none invisible"
                    : ""
                }`}
              >
                <div className="flex min-h-0 flex-1 flex-col gap-4 p-4 lg:flex-row lg:p-5">
                  <main className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-[1.75rem] bg-baize-panel">
                    {!session && !error && (
                      <div className="flex flex-1 items-center justify-center text-sm text-baize-muted">
                        正在初始化会话…
                      </div>
                    )}
                    {session && (
                      <ChatPanel
                        messages={session.messages}
                        pendingConfirm={session.pending_confirm}
                        input={input}
                        onInputChange={setInput}
                        onSend={() => handleSend()}
                        onConfirm={handleConfirm}
                        onChip={handleSend}
                        chips={showChips ? QUICK_CHIPS : []}
                        disabled={taskBusy || session.phase === "done"}
                        agentBusy={agentBusy}
                        sending={sending}
                        error={error}
                        session={session}
                        sectorSnapshot={sectorSnapshot}
                        featureSearchSnapshot={featureSearchSnapshot}
                      />
                    )}
                    {!session && error && (
                      <div className="flex flex-1 flex-col items-center justify-center gap-4 p-8">
                        <p className="max-w-md text-center text-sm text-baize-err">
                          {error}
                        </p>
                        <button
                          type="button"
                          onClick={init}
                          className="rounded-full bg-baize-graphite px-5 py-2 text-sm font-semibold text-baize-lime shadow-card transition hover:translate-y-[-1px]"
                        >
                          重试
                        </button>
                      </div>
                    )}
                  </main>
                  <SidePanel
                    session={session}
                    diskLayoutLive={diskLayoutLive}
                    diskLayoutProgress={diskLayoutProgress}
                    sectorSnapshot={sectorSnapshot}
                    featureSearchSnapshot={featureSearchSnapshot}
                    recoverableCount={recoverableCount}
                    onSelectVolume={handleSelectVolume}
                    taskBusy={taskBusy}
                  />
                </div>
              </div>
              <div
                aria-hidden={activeTab !== "recent"}
                className={`absolute inset-0 flex min-h-0 flex-col ${
                  activeTab !== "recent"
                    ? "pointer-events-none invisible"
                    : ""
                }`}
              >
                <RecentImagesPanel
                  images={recentImages}
                  loading={recentImagesLoading}
                  error={recentImagesError}
                  onRefresh={loadRecentImages}
                  onSelectImage={handleSelectRecentImage}
                />
              </div>
              <div
                aria-hidden={activeTab !== "history"}
                className={`absolute inset-0 flex min-h-0 flex-col ${
                  activeTab !== "history"
                    ? "pointer-events-none invisible"
                    : ""
                }`}
              >
                <RecoveryHistoryPanel
                  sessions={recoverySessions}
                  loading={recoveryLoading}
                  error={recoveryError}
                  onRefresh={loadRecoveryHistory}
                />
              </div>
              <div
                aria-hidden={activeTab !== "search"}
                className={`absolute inset-0 flex min-h-0 flex-col ${
                  activeTab !== "search"
                    ? "pointer-events-none invisible"
                    : ""
                }`}
              >
                <ScannedFilesPanel
                  session={session}
                  sessionId={sessionId}
                  sectorSnapshot={sectorSnapshot}
                  taskBusy={taskBusy}
                  onConfirm={handleConfirm}
                  onRecoverFile={handleRecoverFile}
                  recoveringMft={recoveringMft}
                  onGoRecoverTab={() => setActiveTab("recover")}
                  onSessionUpdate={setSession}
                />
              </div>
            </div>
            {logMode === "split" && (
              <LlmLogConsole
                entries={llmLogs}
                onClear={() => setLlmLogs([])}
                className="min-h-0 shrink-0 flex-[2] border-t border-baize-border/80"
              />
            )}
          </section>
        </div>
        <footer className={`shrink-0 pb-4 pt-3 ${MAIN_PANEL_GUTTER_X}`}>
          <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 rounded-[1.5rem] px-5 py-2.5">
              <div className="flex min-w-0 flex-1 items-center gap-4 overflow-hidden">
                <div className="flex shrink-0 items-center gap-3">
                  <img
                    src="/icon/baize-logo.svg"
                    alt="Baize"
                    className="h-9 w-9 shrink-0 object-contain brightness-0 invert"
                  />
                  <div className="flex items-center gap-2 whitespace-nowrap">
                    <span className="text-sm font-semibold leading-none tracking-tight text-baize-panel">
                      Baize
                    </span>
                    <span className="text-[10px] font-semibold uppercase leading-none tracking-[0.22em] text-baize-panel/45">
                      AI Recovery Console
                    </span>
                  </div>
                </div>
                <div className="flex min-w-0 flex-1 items-center gap-2 text-xs leading-none text-baize-panel/70">
                  <span className="shrink-0 text-[10px] font-semibold uppercase tracking-[0.22em] text-baize-panel/45">
                    Target
                  </span>
                  <span className="truncate text-baize-panel">
                    {target ?? "尚未选择恢复目标"}
                  </span>
                </div>
              </div>
              <div className="flex shrink-0 flex-wrap items-center gap-2">
                {session?.status_line && (
                  <span className="max-w-[18rem] truncate rounded-full bg-white/10 px-3 py-1 text-[11px] font-medium text-baize-panel/80 ring-1 ring-white/15">
                    {session.status_line}
                  </span>
                )}
                <span className="rounded-full bg-baize-lime px-3 py-1 text-[11px] font-semibold text-baize-ink">
                  {PHASE_LABELS[phase as AgentPhase] ?? phase}
                </span>
                <span className="inline-flex items-center gap-2 rounded-full bg-white/10 px-3 py-1 text-[11px] font-semibold text-baize-panel/80 ring-1 ring-white/15">
                  <span
                    className={`inline-block h-2 w-2 rounded-full ${
                      llmConfigured ? "bg-baize-ok" : "bg-baize-warn"
                    }`}
                  />
                  LLM {llmConfigured ? "已配置" : "未配置"}
                </span>
                <LogModeSlider
                  mode={logMode}
                  onChange={setLogMode}
                  entryCount={llmLogs.length}
                />
              </div>
            </div>
        </footer>
        </div>
      </div>
    </div>
  );
}
