/** Disk strip cell kind IDs — must match baize-core disk_layout.rs */
export const DISK_CELL = {
  FREE: 0,
  SYSTEM: 1,
  INDEX: 2,
  IMAGE: 3,
  DOCUMENT: 4,
  VIDEO: 5,
  AUDIO: 6,
  ARCHIVE: 7,
  TEXT: 8,
  PDF: 9,
  OTHER: 10,
  CODE: 11,
} as const;

export const DISK_CELL_CLASS: Record<number, string> = {
  [DISK_CELL.FREE]: "disk-cell-free",
  [DISK_CELL.SYSTEM]: "disk-cell-system",
  [DISK_CELL.INDEX]: "disk-cell-index",
  [DISK_CELL.IMAGE]: "disk-cell-image",
  [DISK_CELL.DOCUMENT]: "disk-cell-document",
  [DISK_CELL.VIDEO]: "disk-cell-video",
  [DISK_CELL.AUDIO]: "disk-cell-audio",
  [DISK_CELL.ARCHIVE]: "disk-cell-archive",
  [DISK_CELL.TEXT]: "disk-cell-text",
  [DISK_CELL.PDF]: "disk-cell-pdf",
  [DISK_CELL.OTHER]: "disk-cell-other",
  [DISK_CELL.CODE]: "disk-cell-code",
};

/** Canvas fill colors — keep in sync with globals.css disk-cell-* rules. */
export const DISK_CELL_COLOR: Record<number, string> = {
  [DISK_CELL.FREE]: "#e3e4db",
  [DISK_CELL.SYSTEM]: "#3f8f5e",
  [DISK_CELL.INDEX]: "#2e332f",
  [DISK_CELL.IMAGE]: "#c24a3a",
  [DISK_CELL.DOCUMENT]: "#b58421",
  [DISK_CELL.VIDEO]: "#a855f7",
  [DISK_CELL.AUDIO]: "#ec4899",
  [DISK_CELL.ARCHIVE]: "#efff38",
  [DISK_CELL.TEXT]: "#3aa7a3",
  [DISK_CELL.PDF]: "#6366f1",
  [DISK_CELL.OTHER]: "#aeb0a4",
  [DISK_CELL.CODE]: "#5b6ee1",
};

export interface DiskLegendEntry {
  kind: number;
  label: string;
  hint?: string;
}

/** Complete reference legend for the disk distribution strip. */
export const DISK_LAYOUT_LEGEND: DiskLegendEntry[] = [
  { kind: DISK_CELL.FREE, label: "空白", hint: "未命中扫描结果的区域" },
  { kind: DISK_CELL.SYSTEM, label: "系统区", hint: "引导扇区、$MFT 等" },
  { kind: DISK_CELL.INDEX, label: "索引 / MFT", hint: "文件系统元数据记录" },
  { kind: DISK_CELL.IMAGE, label: "图片", hint: "jpg / png / gif 等" },
  { kind: DISK_CELL.DOCUMENT, label: "文档", hint: "doc / xls / ppt 等" },
  { kind: DISK_CELL.VIDEO, label: "视频", hint: "mp4 / mkv 等" },
  { kind: DISK_CELL.AUDIO, label: "音频", hint: "mp3 / wav 等" },
  { kind: DISK_CELL.ARCHIVE, label: "压缩包", hint: "zip / rar 等" },
  { kind: DISK_CELL.TEXT, label: "文本", hint: "txt / log / json 等" },
  { kind: DISK_CELL.PDF, label: "PDF", hint: "pdf 文件" },
  {
    kind: DISK_CELL.CODE,
    label: "代码/配置",
    hint: "c / cpp / ini / yaml 等",
  },
  { kind: DISK_CELL.OTHER, label: "其他文件", hint: "未分类的可恢复文件" },
];

export function diskCellClass(kind: number): string {
  return DISK_CELL_CLASS[kind] ?? DISK_CELL_CLASS[DISK_CELL.FREE];
}

export function diskCellColor(kind: number): string {
  return DISK_CELL_COLOR[kind] ?? DISK_CELL_COLOR[DISK_CELL.FREE];
}

/** Paint the horizontal disk strip; merges adjacent cells of the same kind. */
export function drawDiskLayoutStrip(
  ctx: CanvasRenderingContext2D,
  cells: number[],
  width: number,
  height: number,
): void {
  const n = cells.length;
  if (n === 0 || width <= 0 || height <= 0) {
    return;
  }

  ctx.clearRect(0, 0, width, height);

  const cellW = width / n;
  let runKind = cells[0] ?? DISK_CELL.FREE;
  let runStart = 0;

  const flushRun = (runEnd: number) => {
    const count = runEnd - runStart;
    if (count <= 0) {
      return;
    }
    ctx.fillStyle = diskCellColor(runKind);
    ctx.fillRect(runStart * cellW, 0, count * cellW, height);
  };

  for (let i = 1; i <= n; i++) {
    const kind = i < n ? cells[i]! : -1;
    if (i === n || kind !== runKind) {
      flushRun(i);
      if (i < n) {
        runKind = cells[i]!;
        runStart = i;
      }
    }
  }
}

export function collectUsedDiskKinds(cells: number[]): Set<number> {
  return new Set(cells);
}
