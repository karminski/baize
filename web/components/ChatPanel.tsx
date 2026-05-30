"use client";

import { useEffect, useLayoutEffect, useMemo, useRef } from "react";
import type {
  AgentSession,
  ChatLine,
  ConfirmPrompt,
  FeatureSearchSnapshot,
  SectorMapSnapshot,
} from "@/lib/types";
import { ConfirmDialog } from "./ConfirmDialog";
import { MarkdownContent } from "./MarkdownContent";
import {
  extractRecoveryOutputPath,
  isRecoveryCompleteMessage,
  OpenFolderButton,
} from "./OpenFolderButton";
import { TaskStatusBar } from "./TaskStatusBar";

interface ChatPanelProps {
  messages: ChatLine[];
  pendingConfirm?: ConfirmPrompt;
  input: string;
  onInputChange: (v: string) => void;
  onSend: () => void;
  onConfirm: (accepted: boolean) => void;
  onChip: (text: string) => void;
  chips: string[];
  disabled: boolean;
  agentBusy: boolean;
  sending: boolean;
  error?: string | null;
  session?: AgentSession | null;
  sectorSnapshot?: SectorMapSnapshot | null;
  featureSearchSnapshot?: FeatureSearchSnapshot | null;
}

function MessageBubble({ line }: { line: ChatLine }) {
  if (line.role === "tool_call") {
    const ok = line.tool_ok;
    const inProgress = ok === undefined;
    return (
      <div className="flex justify-start">
        <div
          className={`max-w-[88%] rounded-3xl border px-4 py-3 text-sm shadow-insetLine ${
            inProgress
              ? "border-baize-lime/80 bg-baize-lime/25"
              : ok
                ? "border-baize-ok/35 bg-baize-ok/10"
                : "border-baize-err/35 bg-baize-err/10"
          }`}
        >
          <div className="text-xs font-semibold uppercase tracking-[0.18em] text-baize-muted">
            {line.tool_name ?? "tool"}
            {inProgress && " …"}
            {ok === true && " ✓"}
            {ok === false && " ✗"}
          </div>
          <p className="mt-1 whitespace-pre-wrap break-words text-baize-graphite">
            {line.content}
          </p>
        </div>
      </div>
    );
  }

  if (line.role === "system") {
    return (
      <div className="text-center text-xs font-medium text-baize-warn">
        {line.content}
      </div>
    );
  }

  const isUser = line.role === "user";
  const recoveryPath = !isUser && isRecoveryCompleteMessage(line.content)
    ? extractRecoveryOutputPath(line.content)
    : null;

  return (
    <div className={`flex ${isUser ? "justify-end" : "justify-start"}`}>
      <div
        className={`max-w-[88%] rounded-[1.65rem] px-4 py-3 text-sm shadow-insetLine ${
          isUser
            ? "bg-baize-graphite text-baize-panel"
            : "border border-baize-border/80 bg-baize-surface text-baize-ink shadow-card"
        }`}
      >
        {isUser ? (
          <p className="whitespace-pre-wrap break-words">{line.content}</p>
        ) : (
          <MarkdownContent content={line.content} />
        )}
        {recoveryPath && (
          <OpenFolderButton path={recoveryPath} className="mt-2" />
        )}
      </div>
    </div>
  );
}

export function ChatPanel({
  messages,
  pendingConfirm,
  input,
  onInputChange,
  onSend,
  onConfirm,
  onChip,
  chips,
  disabled,
  agentBusy,
  sending,
  error,
  session,
  sectorSnapshot,
  featureSearchSnapshot,
}: ChatPanelProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);

  const typingLocked =
    disabled || agentBusy || sending || !!pendingConfirm;
  const confirmLocked = sending;

  const messagesSignature = useMemo(
    () =>
      messages
        .map((m) => `${m.role}:${m.tool_name ?? ""}:${m.tool_ok ?? ""}:${m.content}`)
        .join("\n"),
    [messages],
  );

  const scrollToBottom = () => {
    const el = scrollRef.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
  };

  useLayoutEffect(() => {
    scrollToBottom();
  }, [messagesSignature, pendingConfirm, error]);

  useEffect(() => {
    const el = scrollRef.current;
    const bottom = bottomRef.current;
    if (!el || !bottom || typeof ResizeObserver === "undefined") return;

    const observer = new ResizeObserver(() => scrollToBottom());
    observer.observe(el);
    observer.observe(bottom);
    return () => observer.disconnect();
  }, []);

  const handleKey = (e: React.KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      onSend();
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div
        ref={scrollRef}
        className="min-h-0 flex-1 space-y-4 overflow-y-auto p-4 lg:p-6"
      >
        <div className="rounded-[1.75rem] bg-baize-canvas/70 p-4 shadow-insetLine">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="text-xs font-semibold uppercase tracking-[0.22em] text-baize-muted">
                Assistant Dialogue
              </div>
              <h2 className="mt-1 text-2xl font-semibold tracking-tight text-baize-ink">
                让 Baize 帮你完成恢复路径
              </h2>
            </div>
            <div className="rounded-full bg-baize-lime px-3 py-1.5 text-xs font-semibold text-baize-ink">
              {agentBusy || sending ? "处理中" : "待命"}
            </div>
          </div>
        </div>
        {messages.map((m, i) => (
          <MessageBubble key={i} line={m} />
        ))}
        {pendingConfirm && (
          <ConfirmDialog
            prompt={pendingConfirm}
            onConfirm={onConfirm}
            disabled={confirmLocked}
          />
        )}
        {error && (
          <div className="rounded-2xl border border-baize-err/40 bg-baize-err/10 px-4 py-3 text-sm font-medium text-baize-err">
            {error}
          </div>
        )}
        <div ref={bottomRef} aria-hidden className="h-px shrink-0" />
      </div>

      {chips.length > 0 && !typingLocked && (
        <div className="flex flex-wrap gap-2 px-4 py-3 lg:px-6">
          {chips.map((c) => (
            <button
              key={c}
              type="button"
              onClick={() => onChip(c)}
              className="rounded-full bg-baize-surface px-3 py-1.5 text-xs font-medium text-baize-graphite shadow-insetLine transition hover:-translate-y-0.5 hover:bg-baize-soft"
            >
              {c}
            </button>
          ))}
        </div>
      )}

      <TaskStatusBar
        session={session ?? null}
        sectorSnapshot={sectorSnapshot ?? null}
        featureSearchSnapshot={featureSearchSnapshot ?? null}
      />

      <div className="p-4 lg:p-6">
        <div className="flex gap-3 rounded-[1.75rem] bg-baize-surface p-2 shadow-card">
        <textarea
          value={input}
          onChange={(e) => onInputChange(e.target.value)}
          onKeyDown={handleKey}
          disabled={typingLocked}
          placeholder={
            agentBusy || sending
              ? "助手处理中，请稍候…"
              : disabled
                ? "扫描/恢复进行中…"
                : pendingConfirm
                  ? "请先确认风险提示"
                  : "描述你的恢复需求，或输入盘符如 H:"
          }
          rows={2}
          className="min-h-[52px] flex-1 resize-none rounded-[1.35rem] border border-transparent bg-baize-soft/70 px-4 py-3 text-sm text-baize-ink outline-none placeholder:text-baize-muted focus:border-baize-line disabled:opacity-50"
        />
          <button
            type="button"
            onClick={onSend}
            disabled={typingLocked || !input.trim()}
            className="flex min-h-[52px] shrink-0 items-center rounded-[1.35rem] bg-baize-graphite px-5 text-sm font-semibold text-baize-lime shadow-card transition hover:-translate-y-0.5 disabled:cursor-not-allowed disabled:opacity-45"
          >
            {agentBusy || sending ? "处理中" : "发送"}
          </button>
        </div>
      </div>
    </div>
  );
}
