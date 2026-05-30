export type AgentPhase =
  | "welcome"
  | "intent"
  | "pick_target"
  | "probe_target"
  | "confirm_risk"
  | "plan_scan"
  | "scanning"
  | "review"
  | "feature_search"
  | "feature_confirm"
  | "decide"
  | "recovering"
  | "done";

export interface ChatLine {
  role: string;
  content: string;
  tool_name?: string;
  tool_ok?: boolean;
}

export interface ConfirmPrompt {
  title: string;
  body: string;
  yes_label: string;
  no_label: string;
}

export interface ProbeResult {
  fs_type?: string;
  ntfs?: boolean;
  total_bytes?: number;
  free_bytes?: number;
}

export interface LayerScanRecord {
  layer: number;
  completed_at_ms: number;
  recoverable_count: number;
}

export interface AgentSession {
  phase: AgentPhase;
  intent?: string;
  target_open_path?: string;
  target_display?: string;
  probe?: ProbeResult;
  risk_confirmed: boolean;
  current_layer: number;
  last_scan?: ScanResult;
  scan_layers?: LayerScanRecord[];
  output_dir: string;
  carve_threads: number;
  messages: ChatLine[];
  pending_confirm?: ConfirmPrompt;
  busy?: boolean;
  status_line?: string;
  disk_layout_pending?: boolean;
  disk_layout_progress?: DiskLayoutProgressState;
}

export interface DiskLayoutProgressState {
  files_processed: number;
  files_total: number;
}

export interface DiskLayoutProgressSnapshot {
  layout: DiskLayoutSnapshot;
  files_processed: number;
  files_total: number;
}

export interface ScanResult {
  image: string;
  layer: number;
  deleted_count: number;
  recoverable_count: number;
  files: DeletedFileInfo[];
  warnings: string[];
  disk_layout?: DiskLayoutSnapshot;
}

export interface DiskLayoutLegendItem {
  kind: number;
  label: string;
}

export interface DiskLayoutSnapshot {
  total_bytes: number;
  cells: number[];
  legend: DiskLayoutLegendItem[];
}

export interface DeletedFileInfo {
  mft_index: number;
  path: string;
  file_name: string;
  size: number;
  recoverable: boolean;
  path_confidence?: string;
}

export interface SampleFile {
  path: string;
  file_name: string;
  mft_index: number;
  size: number;
  recoverable: boolean;
}

export interface VolumeInfo {
  device_path: string;
  display_name: string;
  letter?: string;
  label?: string;
  fs_type?: string;
  drive_kind?: string;
  total_bytes: number;
  free_bytes: number;
  accessible: boolean;
  is_live_volume: boolean;
}

export interface ImageInfo {
  path: string;
  size_bytes: number;
  last_used_at_ms?: number;
}

export interface RecoveryFileSummary {
  logical_path: string;
  output_path: string;
  size_bytes: number;
  source_layer?: number;
}

export interface RecoverySessionSummary {
  session_dir_name: string;
  output_dir: string;
  completed_at_ms: number;
  source_image: string;
  layer: number;
  file_count: number;
  total_bytes: number;
  files: RecoveryFileSummary[];
}

export interface SectorMapSnapshot {
  label: string;
  total_bytes: number;
  bytes_done: number;
  cells: number[];
  workers: [number, number][];
  /** Milliseconds since scan progress started (from server). */
  elapsed_ms?: number;
  /** Estimated remaining milliseconds; null/omitted when unknown. */
  eta_ms?: number | null;
}

export interface FeatureSearchSnapshot {
  phase: string;
  phase_label: string;
  total_in_scan: number;
  filtered_candidates: number;
  files_to_probe: number;
  files_probed: number;
  match_count: number;
  current_path?: string;
  read_limit_bytes: number;
  elapsed_ms: number;
  eta_ms?: number | null;
}

export type AgentEvent =
  | { type: "session_updated"; session: AgentSession }
  | { type: "scan_progress"; snapshot: SectorMapSnapshot }
  | {
      type: "scan_complete";
      recoverable_count: number;
      layer: number;
      session?: AgentSession;
    }
  | {
      type: "disk_layout_progress";
      snapshot: DiskLayoutProgressSnapshot;
    }
  | { type: "disk_layout_complete"; session: AgentSession }
  | { type: "recover_progress"; snapshot: SectorMapSnapshot }
  | { type: "recover_complete"; recovered_count: number; output_dir: string }
  | { type: "feature_search_progress"; snapshot: FeatureSearchSnapshot }
  | { type: "feature_search_complete"; hit_count: number }
  | { type: "error"; message: string };

export interface LlmLogEntry {
  id: string;
  at_ms: number;
  round: number;
  ok: boolean;
  request: unknown;
  response: unknown;
}

export interface HealthResponse {
  ok: boolean;
  llm_configured: boolean;
}

export const PHASE_ORDER: AgentPhase[] = [
  "welcome",
  "intent",
  "pick_target",
  "probe_target",
  "confirm_risk",
  "plan_scan",
  "scanning",
  "review",
  "feature_search",
  "feature_confirm",
  "decide",
  "recovering",
  "done",
];

export const PHASE_LABELS: Record<AgentPhase, string> = {
  welcome: "欢迎",
  intent: "意图",
  pick_target: "选目标",
  probe_target: "探测",
  confirm_risk: "确认",
  plan_scan: "计划",
  scanning: "扫描",
  review: "浏览",
  feature_search: "特征检索",
  feature_confirm: "确认候选",
  decide: "决策",
  recovering: "恢复",
  done: "完成",
};

export const QUICK_CHIPS = [
  "我想恢复误删的照片",
  "帮我恢复文档",
  "U盘被快速格式化了",
];

export const TOOL_LABELS: Record<string, string> = {
  capture_intent: "记录意图",
  capture_search_clues: "特征线索",
  set_target: "选择目标",
  list_volumes: "列出卷",
  list_recent_images: "最近镜像",
  probe_target: "探测目标",
  request_scan_confirm: "确认扫描",
  schedule_scan: "开始扫描",
  search_by_features: "特征检索",
  search_files: "搜索文件",
  get_scan_digest: "扫描摘要",
  preview_candidate: "预览候选",
  recover_selected: "恢复选中",
  recover_all: "全部恢复",
  deepen_scan: "加深扫描",
  end_session: "结束会话",
};
