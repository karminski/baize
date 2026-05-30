"use client";

import { useEffect, useId, useRef, useState } from "react";
import type { SampleFile } from "@/lib/types";

interface FileSearchInputProps {
  value: string;
  onChange: (value: string) => void;
  suggestions: SampleFile[];
  onSelectSuggestion: (file: SampleFile) => void;
  disabled?: boolean;
  placeholder?: string;
}

export function FileSearchInput({
  value,
  onChange,
  suggestions,
  onSelectSuggestion,
  disabled,
  placeholder = "输入文件名前缀搜索…",
}: FileSearchInputProps) {
  const listId = useId();
  const [open, setOpen] = useState(false);
  const [activeIdx, setActiveIdx] = useState(0);
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setActiveIdx(0);
  }, [suggestions, value]);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (!wrapRef.current?.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, []);

  const showMenu = open && !disabled && suggestions.length > 0 && value.trim().length > 0;

  const pick = (file: SampleFile) => {
    onChange(file.file_name);
    onSelectSuggestion(file);
    setOpen(false);
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (!showMenu) {
      if (e.key === "ArrowDown" && suggestions.length > 0) {
        setOpen(true);
      }
      return;
    }
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActiveIdx((i) => Math.min(i + 1, suggestions.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActiveIdx((i) => Math.max(i - 1, 0));
    } else if (e.key === "Enter" && suggestions[activeIdx]) {
      e.preventDefault();
      pick(suggestions[activeIdx]);
    } else if (e.key === "Escape") {
      setOpen(false);
    }
  };

  return (
    <div ref={wrapRef} className="relative">
      <input
        type="search"
        value={value}
        onChange={(e) => {
          onChange(e.target.value);
          setOpen(true);
        }}
        onFocus={() => setOpen(true)}
        onKeyDown={onKeyDown}
        disabled={disabled}
        placeholder={placeholder}
        aria-autocomplete="list"
        aria-controls={listId}
        aria-expanded={showMenu}
        className="w-full rounded-full border border-baize-border bg-baize-canvas px-3 py-2 text-xs text-baize-ink outline-none placeholder:text-baize-muted focus:border-baize-graphite disabled:opacity-50"
      />
      {showMenu && (
        <ul
          id={listId}
          role="listbox"
          className="absolute z-20 mt-2 max-h-44 w-full overflow-auto rounded-2xl border border-baize-border bg-baize-surface py-1 shadow-card"
        >
          {suggestions.map((file, i) => (
            <li key={`${file.mft_index}-${file.path}`} role="option" aria-selected={i === activeIdx}>
              <button
                type="button"
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => pick(file)}
                className={`block w-full px-3 py-2 text-left text-xs hover:bg-baize-soft ${
                  i === activeIdx ? "bg-baize-soft" : ""
                }`}
              >
                <span className="block truncate font-semibold text-baize-graphite">
                  {file.file_name}
                </span>
                <span className="block truncate text-[10px] text-baize-muted">
                  {file.path}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
