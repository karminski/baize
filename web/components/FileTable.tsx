"use client";

import type { SampleFile } from "@/lib/types";
import { formatBytes, basename } from "@/lib/format";

interface FileTableProps {
  files: SampleFile[];
  loading?: boolean;
  totalCount?: number;
  onRecover?: (file: SampleFile) => void;
  recoverDisabled?: boolean;
  recoveringMft?: number | null;
}

export function FileTable({
  files,
  loading,
  totalCount,
  onRecover,
  recoverDisabled,
  recoveringMft,
}: FileTableProps) {
  if (loading) {
    return (
      <p className="rounded-2xl bg-baize-canvas px-3 py-2 text-xs text-baize-muted">
        加载文件列表…
      </p>
    );
  }

  if (files.length === 0) {
    return (
      <p className="rounded-2xl bg-baize-canvas px-3 py-2 text-xs text-baize-muted">
        无匹配文件，试试更短的前缀或文件名
      </p>
    );
  }

  const totalLabel =
    totalCount != null && totalCount > files.length
      ? `显示 ${files.length} / ${totalCount}`
      : `${files.length} 个文件`;

  return (
    <div className="space-y-1">
      <p className="px-1 text-[10px] text-baize-muted">{totalLabel}</p>
      <div className="max-h-64 overflow-auto rounded-[1.25rem] border border-baize-border bg-baize-canvas">
        <table className="w-full text-left text-xs">
          <thead className="sticky top-0 bg-baize-soft text-baize-muted">
            <tr>
              <th className="px-3 py-2 font-semibold">文件</th>
              <th className="px-3 py-2 font-semibold">大小</th>
              {onRecover && <th className="w-8 px-1 py-1" />}
            </tr>
          </thead>
          <tbody>
            {files.map((f) => {
              const busy = recoveringMft === f.mft_index;
              const canRecover = f.recoverable && onRecover && !recoverDisabled && !busy;
              return (
                <tr
                  key={`${f.mft_index}-${f.path}`}
                  className="border-t border-baize-border/60 transition hover:bg-baize-surface"
                >
                  <td className="max-w-[160px] px-3 py-2" title={f.path}>
                    <div className="truncate font-semibold text-baize-graphite">
                      {f.file_name || basename(f.path)}
                    </div>
                    <div className="truncate text-[10px] text-baize-muted">{f.path}</div>
                  </td>
                  <td className="whitespace-nowrap px-3 py-2 text-baize-muted">
                    {formatBytes(f.size)}
                  </td>
                  {onRecover && (
                    <td className="px-1 py-1 text-center">
                      <button
                        type="button"
                        title={
                          f.recoverable
                            ? `恢复 ${f.file_name}`
                            : "不可恢复"
                        }
                        disabled={!canRecover}
                        onClick={() => onRecover(f)}
                        className="inline-flex h-8 w-8 items-center justify-center rounded-full bg-baize-surface text-baize-ok transition hover:bg-baize-ok/15 disabled:cursor-not-allowed disabled:opacity-30"
                      >
                        {busy ? (
                          <span className="text-[10px]">…</span>
                        ) : (
                          <RecoverIcon />
                        )}
                      </button>
                    </td>
                  )}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}

function RecoverIcon() {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 20 20"
      fill="currentColor"
      className="h-4 w-4"
      aria-hidden
    >
      <path
        fillRule="evenodd"
        d="M15.312 11.424a5.5 5.5 0 0 1-9.201 2.466 1 1 0 1 0-1.885.666A7.5 7.5 0 0 0 17.5 9.5a1 1 0 0 0-2.188-.076ZM4.688 8.576a5.5 5.5 0 0 1 9.201-2.466 1 1 0 0 0 1.885-.666A7.5 7.5 0 0 0 2.5 10.5a1 1 0 0 0 2.188.076ZM10 4.5a1 1 0 0 0-1 1v4.086l-1.293-1.293a1 1 0 0 0-1.414 1.414l3 3a1 1 0 0 0 1.414 0l3-3a1 1 0 0 0-1.414-1.414L11 9.586V5.5a1 1 0 0 0-1-1Z"
        clipRule="evenodd"
      />
    </svg>
  );
}
