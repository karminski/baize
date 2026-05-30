"use client";

import { useLayoutEffect, useMemo, useRef } from "react";
import type { LlmLogEntry } from "@/lib/types";
import { formatLlmLogPlainText } from "@/lib/formatLlmLog";

interface LlmLogPlainTextProps {
  entries: LlmLogEntry[];
  className?: string;
}

/** Raw console-style text; no cards or JSON tree UI. */
export function LlmLogPlainText({ entries, className = "" }: LlmLogPlainTextProps) {
  const scrollRef = useRef<HTMLPreElement>(null);
  const text = useMemo(() => formatLlmLogPlainText(entries), [entries]);

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, [text]);

  if (!text) {
    return null;
  }

  return (
    <pre
      ref={scrollRef}
      className={className}
    >
      {text}
    </pre>
  );
}
