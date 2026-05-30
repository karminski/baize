import type {
  AgentSession,
  DiskLayoutProgressState,
  DiskLayoutSnapshot,
  HealthResponse,
  ImageInfo,
  LlmLogEntry,
  RecoverySessionSummary,
  SampleFile,
  ScanResult,
  VolumeInfo,
} from "./types";
import { debugLog, debugWarn, describeValue } from "./debug";

const BASE = "/api";

async function request<T>(
  path: string,
  init?: RequestInit,
): Promise<T> {
  const res = await fetch(`${BASE}${path}`, {
    ...init,
    headers: {
      "Content-Type": "application/json",
      ...init?.headers,
    },
  });
  const text = await res.text();
  if (!res.ok) {
    throw new Error(text || res.statusText);
  }
  if (!text.trim()) {
    debugLog("api", `${init?.method ?? "GET"} ${path} empty body`, {
      status: res.status,
    });
    return undefined as T;
  }
  try {
    return JSON.parse(text) as T;
  } catch (err) {
    debugWarn("api", `${init?.method ?? "GET"} ${path} invalid JSON`, {
      status: res.status,
      body: text.slice(0, 300),
      err,
    });
    throw new Error(
      `Invalid JSON from ${path} (${res.status}): ${text.slice(0, 120)}`,
    );
  }
}

export async function fetchHealth(): Promise<HealthResponse> {
  return request<HealthResponse>("/health");
}

export async function createSession(): Promise<{
  session_id: string;
  session: AgentSession;
}> {
  return request("/sessions", {
    method: "POST",
    body: JSON.stringify({}),
  });
}

/** Lean session from server (scan file list omitted; use fetchScan for catalog). */
export async function fetchSession(sessionId: string): Promise<AgentSession> {
  const data = await request<{ session: AgentSession }>(
    `/sessions/${sessionId}`,
  );
  return data.session;
}

export async function sendMessage(
  sessionId: string,
  content: string,
): Promise<void> {
  await request(`/sessions/${sessionId}/messages`, {
    method: "POST",
    body: JSON.stringify({ content }),
  });
}

export async function confirmRisk(
  sessionId: string,
  accepted: boolean,
): Promise<AgentSession> {
  const data = await request<{ session: AgentSession }>(
    `/sessions/${sessionId}/confirm`,
    {
      method: "POST",
      body: JSON.stringify({ accepted }),
    },
  );
  return data.session;
}

export async function fetchVolumes(): Promise<VolumeInfo[]> {
  const data = await request<VolumeInfo[] | { volumes: VolumeInfo[] }>(
    "/volumes",
  );
  debugLog("api", "GET /volumes raw", {
    type: describeValue(data),
    sample: Array.isArray(data) ? data[0] : data,
  });
  const volumes = Array.isArray(data) ? data : data.volumes ?? [];
  debugLog("api", "GET /volumes parsed", { count: volumes.length });
  return volumes;
}

function normalizeImageInfo(item: unknown, index: number): ImageInfo | null {
  if (typeof item === "string") {
    return { path: item, size_bytes: 0 };
  }
  if (item && typeof item === "object") {
    const rec = item as Record<string, unknown>;
    const path = rec.path;
    if (typeof path === "string" && path.length > 0) {
      const size = rec.size_bytes;
      const lastUsed = rec.last_used_at_ms;
      return {
        path,
        size_bytes: typeof size === "number" ? size : 0,
        last_used_at_ms:
          typeof lastUsed === "number" ? lastUsed : undefined,
      };
    }
    debugWarn("api", `recent-images[${index}] missing string path`, item);
    return null;
  }
  debugWarn("api", `recent-images[${index}] unexpected item`, {
    type: describeValue(item),
    item,
  });
  return null;
}

export async function fetchRecentImages(): Promise<ImageInfo[]> {
  const data = await request<unknown>("/recent-images");
  debugLog("api", "GET /recent-images raw", {
    type: describeValue(data),
    sample: Array.isArray(data) ? data[0] : data,
  });

  const list = Array.isArray(data)
    ? data
    : data &&
        typeof data === "object" &&
        Array.isArray((data as { images?: unknown[] }).images)
      ? (data as { images: unknown[] }).images
      : null;

  if (!list) {
    debugWarn("api", "GET /recent-images expected array", data);
    return [];
  }

  const images = list
    .map((item, index) => normalizeImageInfo(item, index))
    .filter((item): item is ImageInfo => item !== null);

  debugLog("api", "GET /recent-images parsed", {
    count: images.length,
    paths: images.map((img) => img.path),
  });
  return images;
}

export async function fetchRecoveryHistory(): Promise<RecoverySessionSummary[]> {
  const data = await request<{ sessions?: RecoverySessionSummary[] }>(
    "/recovery-history",
  );
  const sessions = Array.isArray(data.sessions) ? data.sessions : [];
  debugLog("api", "GET /recovery-history parsed", { count: sessions.length });
  return sessions;
}

export async function startScanAtLayer(
  sessionId: string,
  layer: 1 | 2 | 3,
): Promise<AgentSession> {
  const data = await request<{ session: AgentSession }>(
    `/sessions/${sessionId}/scan/start`,
    {
      method: "POST",
      body: JSON.stringify({ layer }),
    },
  );
  return data.session;
}

export async function fetchLlmLogs(sessionId: string): Promise<LlmLogEntry[]> {
  const data = await request<{ entries?: LlmLogEntry[] }>(
    `/sessions/${sessionId}/llm-logs`,
  );
  return Array.isArray(data.entries) ? data.entries : [];
}

export async function fetchDiskLayout(sessionId: string): Promise<{
  disk_layout: DiskLayoutSnapshot;
  pending: boolean;
  progress: DiskLayoutProgressState | null;
} | null> {
  try {
    return await request(`/sessions/${sessionId}/disk-layout`);
  } catch {
    return null;
  }
}

export async function fetchScan(
  sessionId: string,
): Promise<ScanResult | null> {
  try {
    const data = await request<{ scan: ScanResult }>(
      `/sessions/${sessionId}/scan`,
    );
    return data.scan;
  } catch {
    return null;
  }
}

export async function searchFiles(
  sessionId: string,
  q: string,
): Promise<SampleFile[]> {
  const data = await request<{ files: SampleFile[] }>(
    `/sessions/${sessionId}/files/search?q=${encodeURIComponent(q)}`,
  );
  return data.files;
}

export async function openFolder(path: string): Promise<void> {
  await request<{ ok: boolean }>("/open-folder", {
    method: "POST",
    body: JSON.stringify({ path }),
  });
}

export function subscribeEvents(
  sessionId: string,
  onEvent: (eventName: string, data: unknown) => void,
  onError?: (err: Event) => void,
): EventSource {
  const es = new EventSource(`${BASE}/sessions/${sessionId}/events`);
  const types = [
    "session_updated",
    "scan_progress",
    "scan_complete",
    "disk_layout_progress",
    "disk_layout_complete",
    "recover_progress",
    "recover_complete",
    "feature_search_progress",
    "feature_search_complete",
    "error",
    "llm_log",
  ];
  for (const t of types) {
    es.addEventListener(t, (ev) => {
      try {
        const data = JSON.parse((ev as MessageEvent).data);
        onEvent(t, data);
      } catch {
        onEvent(t, (ev as MessageEvent).data);
      }
    });
  }
  es.onerror = (e) => onError?.(e);
  return es;
}
