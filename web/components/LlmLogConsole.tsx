"use client";

import { useLayoutEffect, useRef } from "react";
import JsonView from "@uiw/react-json-view";
import { darkTheme } from "@uiw/react-json-view/dark";
import type { LlmLogEntry } from "@/lib/types";

interface LlmLogConsoleProps {
  entries: LlmLogEntry[];
  onClear: () => void;
  className?: string;
}

function LogBlock({
  label,
  ok,
  value,
}: {
  label: string;
  ok?: boolean;
  value: unknown;
}) {
  return (
    <div className="rounded-xl border border-white/10 bg-black/25 p-2">
      <div className="mb-1.5 flex items-center gap-2 text-[10px] font-semibold uppercase tracking-[0.18em] text-baize-panel/55">
        <span>{label}</span>
        {ok != null && (
          <span
            className={
              ok ? "text-baize-ok" : "text-baize-err"
            }
          >
            {ok ? "ok" : "error"}
          </span>
        )}
      </div>
      <div className="overflow-x-auto font-mono text-[11px] leading-relaxed">
        <JsonView
          value={value as object}
          style={darkTheme}
          collapsed={2}
          displayDataTypes={false}
          enableClipboard={false}
        />
      </div>
    </div>
  );
}

export function LlmLogConsole({
  entries,
  onClear,
  className = "",
}: LlmLogConsoleProps) {
  const scrollRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, [entries]);

  return (
    <div
      className={`flex h-full min-h-0 w-full flex-col bg-baize-graphite text-baize-panel ${className}`}
    >
      <div className="flex shrink-0 items-center justify-between gap-3 border-b border-white/10 px-4 py-2.5">
        <div>
          <div className="text-[10px] font-semibold uppercase tracking-[0.22em] text-baize-panel/45">
            Console
          </div>
          <h3 className="text-sm font-semibold text-baize-lime">LLM Log</h3>
        </div>
        <div className="flex items-center gap-2">
          <span className="rounded-full bg-white/10 px-2.5 py-0.5 text-[10px] font-medium text-baize-panel/80">
            {entries.length} entries
          </span>
          <button
            type="button"
            onClick={onClear}
            disabled={entries.length === 0}
            className="rounded-full border border-white/15 px-3 py-1 text-[10px] font-semibold text-baize-panel/80 transition hover:bg-white/10 disabled:opacity-40"
          >
            Clear
          </button>
        </div>
      </div>

      <div
        ref={scrollRef}
        className="min-h-0 flex-1 overflow-y-auto px-4 py-3 font-mono [scrollbar-width:thin]"
      >
        {entries.length === 0 ? (
          <p className="text-xs text-baize-panel/50">
            No LLM exchanges yet. Send a message in AI Recovery to capture
            request/response JSON.
          </p>
        ) : (
          <ul className="space-y-4">
            {entries.map((entry) => (
              <li
                key={entry.id}
                className="rounded-[1.25rem] border border-white/10 bg-white/5 p-3"
              >
                <div className="mb-2 flex flex-wrap items-center gap-2 text-[10px] text-baize-panel/55">
                  <span className="font-semibold text-baize-panel/80">
                    #{entry.id}
                  </span>
                  <span>round {entry.round}</span>
                  <span>
                    {new Date(entry.at_ms).toLocaleTimeString()}
                  </span>
                </div>
                <div className="space-y-2">
                  <LogBlock label="Request" value={entry.request} />
                  <LogBlock
                    label="Response"
                    ok={entry.ok}
                    value={entry.response}
                  />
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
