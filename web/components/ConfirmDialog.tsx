"use client";

import type { ConfirmPrompt } from "@/lib/types";

interface ConfirmDialogProps {
  prompt: ConfirmPrompt;
  onConfirm: (accepted: boolean) => void;
  disabled?: boolean;
}

export function ConfirmDialog({
  prompt,
  onConfirm,
  disabled,
}: ConfirmDialogProps) {
  return (
    <div className="rounded-[1.5rem] border border-baize-warn/40 bg-baize-warn/10 p-4 shadow-insetLine">
      <h4 className="font-semibold text-baize-warn">{prompt.title}</h4>
      <p className="mt-2 whitespace-pre-wrap text-sm leading-relaxed text-baize-graphite">
        {prompt.body}
      </p>
      <div className="mt-4 flex gap-2">
        <button
          type="button"
          disabled={disabled}
          onClick={() => onConfirm(true)}
          className="rounded-full bg-baize-graphite px-4 py-2 text-sm font-semibold text-baize-lime disabled:opacity-50"
        >
          {prompt.yes_label}
        </button>
        <button
          type="button"
          disabled={disabled}
          onClick={() => onConfirm(false)}
          className="rounded-full border border-baize-border bg-baize-surface px-4 py-2 text-sm font-medium text-baize-graphite hover:bg-baize-soft disabled:opacity-50"
        >
          {prompt.no_label}
        </button>
      </div>
    </div>
  );
}
