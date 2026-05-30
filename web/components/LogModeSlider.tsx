"use client";

export type LogDisplayMode = "off" | "backdrop" | "split";

const MODES: Array<{ id: LogDisplayMode; label: string; title: string }> = [
  { id: "off", label: "—", title: "不显示 Log" },
  { id: "backdrop", label: "Log", title: "背景纯文本 Log" },
  { id: "split", label: "面板", title: "上下分栏 JSON 面板" },
];

interface LogModeSliderProps {
  mode: LogDisplayMode;
  onChange: (mode: LogDisplayMode) => void;
  entryCount?: number;
}

export function LogModeSlider({
  mode,
  onChange,
  entryCount = 0,
}: LogModeSliderProps) {
  const activeIndex = MODES.findIndex((m) => m.id === mode);

  return (
    <div
      className="inline-flex items-center rounded-full bg-white/10 p-0.5 ring-1 ring-white/15"
      role="group"
      aria-label="Log display mode"
    >
      {MODES.map((segment, index) => {
        const active = index === activeIndex;
        return (
          <button
            key={segment.id}
            type="button"
            title={segment.title}
            aria-pressed={active}
            onClick={() => onChange(segment.id)}
            className={`relative inline-flex min-w-[2.25rem] items-center justify-center rounded-full px-2.5 py-1 text-[11px] font-semibold transition ${
              active
                ? "bg-baize-lime text-baize-ink shadow-sm"
                : "text-baize-panel/70 hover:text-baize-panel"
            }`}
          >
            {segment.label}
            {segment.id === "backdrop" && entryCount > 0 && (
              <span
                className={`ml-1 text-[10px] ${active ? "text-baize-ink/70" : "text-baize-lime"}`}
              >
                {entryCount}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
