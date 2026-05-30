"use client";

import { useCallback, useEffect, useMemo, useState } from "react";
import type { AgentSession, SampleFile } from "@/lib/types";
import { fetchScan } from "@/lib/api";

function toSampleFiles(
  files: NonNullable<AgentSession["last_scan"]>["files"],
): SampleFile[] {
  return files.map((f) => ({
    path: f.path,
    file_name: f.file_name,
    mft_index: f.mft_index,
    size: f.size,
    recoverable: f.recoverable,
  }));
}

export function useScannedFileCatalog(
  session: AgentSession | null,
  sessionId: string | null,
) {
  const [catalog, setCatalog] = useState<SampleFile[]>([]);
  const [loadingCatalog, setLoadingCatalog] = useState(false);
  const [scanMetaLabel, setScanMetaLabel] = useState<string | null>(null);

  const scanFingerprint = useMemo(() => {
    const scan = session?.last_scan;
    if (!scan) return null;
    return `${scan.image}|${scan.layer}|${scan.deleted_count}|${scan.recoverable_count}`;
  }, [session?.last_scan]);

  const deletedCount =
    session?.last_scan?.deleted_count ?? (catalog.length > 0 ? catalog.length : 0);

  const hasScannedFiles = deletedCount > 0 || catalog.length > 0;

  const loadCatalog = useCallback(async () => {
    if (!sessionId || !scanFingerprint) return;
    setLoadingCatalog(true);
    try {
      const scan = await fetchScan(sessionId);
      if (scan?.files?.length) {
        const samples = toSampleFiles(scan.files);
        setCatalog(samples);
        setScanMetaLabel(
          `Layer ${scan.layer} · ${scan.deleted_count} 个文件`,
        );
      } else if (session?.last_scan?.files?.length) {
        const samples = toSampleFiles(session.last_scan.files);
        setCatalog(samples);
        setScanMetaLabel(
          `Layer ${session.last_scan.layer} · ${session.last_scan.deleted_count} 个文件`,
        );
      }
    } catch {
      if (session?.last_scan?.files?.length) {
        const samples = toSampleFiles(session.last_scan.files);
        setCatalog(samples);
        setScanMetaLabel(
          `Layer ${session.last_scan.layer} · ${session.last_scan.deleted_count} 个文件`,
        );
      }
    } finally {
      setLoadingCatalog(false);
    }
  }, [sessionId, scanFingerprint, session?.last_scan]);

  useEffect(() => {
    if (!scanFingerprint) {
      setCatalog([]);
      setScanMetaLabel(null);
      return;
    }
    loadCatalog();
  }, [scanFingerprint, loadCatalog]);

  return {
    catalog,
    loadingCatalog,
    scanMetaLabel,
    scanFingerprint,
    deletedCount,
    hasScannedFiles,
    loadCatalog,
  };
}
