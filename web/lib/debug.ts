/** Enable via `?debug=1` in URL or `localStorage.setItem("baize.debug", "1")`. */
export function isDebugEnabled(): boolean {
  if (typeof window === "undefined") return false;
  try {
    if (window.localStorage.getItem("baize.debug") === "1") return true;
    return new URLSearchParams(window.location.search).get("debug") === "1";
  } catch {
    return false;
  }
}

export function debugLog(scope: string, message: string, data?: unknown): void {
  if (!isDebugEnabled()) return;
  if (data === undefined) {
    console.log(`[baize:${scope}] ${message}`);
  } else {
    console.log(`[baize:${scope}] ${message}`, data);
  }
}

export function debugWarn(scope: string, message: string, data?: unknown): void {
  if (!isDebugEnabled()) return;
  if (data === undefined) {
    console.warn(`[baize:${scope}] ${message}`);
  } else {
    console.warn(`[baize:${scope}] ${message}`, data);
  }
}

export function describeValue(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  return `${typeof value}${Array.isArray(value) ? `[${value.length}]` : ""}`;
}
