"use client";

import { useState } from "react";
import { openFolder } from "@/lib/api";

interface OpenFolderButtonProps {
  path: string;
  className?: string;
}

export function OpenFolderButton({ path, className = "" }: OpenFolderButtonProps) {
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleClick = async () => {
    setLoading(true);
    setError(null);
    try {
      await openFolder(path);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className={className}>
      <button
        type="button"
        onClick={handleClick}
        disabled={loading}
        title={path}
        className="inline-flex items-center gap-1.5 rounded-full border border-baize-ok/45 bg-baize-ok/10 px-3 py-1.5 text-xs font-semibold text-baize-ok transition hover:bg-baize-ok/20 disabled:opacity-50"
      >
        <FolderIcon />
        {loading ? "正在打开…" : "打开文件夹"}
      </button>
      {error && (
        <p className="mt-1 text-xs text-baize-err">{error}</p>
      )}
    </div>
  );
}

function FolderIcon() {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-3.5 w-3.5"
      aria-hidden
    >
      <path d="M3.5 4A1.5 1.5 0 0 0 2 5.5V6h16v-.5A1.5 1.5 0 0 0 16.5 4h-4.379a1.5 1.5 0 0 1-1.06-.44L9.44 2.44A1.5 1.5 0 0 0 8.378 2H3.5Z" />
      <path d="M2 7v8.5A1.5 1.5 0 0 0 3.5 17h13a1.5 1.5 0 0 0 1.5-1.5V7H2Z" />
    </svg>
  );
}

const RECOVERY_MESSAGE_RE = /^已恢复 \d+ 个文件到 (.+)$/;

export function extractRecoveryOutputPath(content: string): string | null {
  const match = content.match(RECOVERY_MESSAGE_RE);
  return match?.[1]?.trim() ?? null;
}

export function isRecoveryCompleteMessage(content: string): boolean {
  return RECOVERY_MESSAGE_RE.test(content.trim());
}
