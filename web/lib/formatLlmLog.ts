import type { LlmLogEntry } from "./types";

export function formatLlmLogPlainText(entries: LlmLogEntry[]): string {
  if (entries.length === 0) {
    return "";
  }

  const lines: string[] = [];
  for (const entry of entries) {
    lines.push(
      `--- ${entry.id} round=${entry.round} ${new Date(entry.at_ms).toISOString()} ${entry.ok ? "ok" : "ERR"} ---`,
    );
    lines.push("[request]");
    lines.push(JSON.stringify(entry.request, null, 2));
    lines.push(`[response] ${entry.ok ? "ok" : "error"}`);
    lines.push(JSON.stringify(entry.response, null, 2));
    lines.push("");
  }
  return lines.join("\n");
}
