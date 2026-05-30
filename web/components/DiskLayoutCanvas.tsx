"use client";

import { useEffect, useRef } from "react";
import { drawDiskLayoutStrip } from "@/lib/diskLayout";

interface DiskLayoutCanvasProps {
  cells: number[];
  className?: string;
  ariaLabel?: string;
}

export function DiskLayoutCanvas({
  cells,
  className = "",
  ariaLabel = "磁盘文件分布条带图",
}: DiskLayoutCanvasProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const container = containerRef.current;
    const canvas = canvasRef.current;
    if (!container || !canvas) {
      return;
    }

    const draw = () => {
      const rect = container.getBoundingClientRect();
      const cssW = Math.max(1, Math.floor(rect.width));
      const cssH = Math.max(1, Math.floor(rect.height));
      const dpr = window.devicePixelRatio || 1;

      canvas.width = Math.floor(cssW * dpr);
      canvas.height = Math.floor(cssH * dpr);
      canvas.style.width = `${cssW}px`;
      canvas.style.height = `${cssH}px`;

      const ctx = canvas.getContext("2d");
      if (!ctx) {
        return;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      drawDiskLayoutStrip(ctx, cells, cssW, cssH);
    };

    draw();
    const observer = new ResizeObserver(draw);
    observer.observe(container);
    return () => observer.disconnect();
  }, [cells]);

  return (
    <div
      ref={containerRef}
      className={`overflow-hidden rounded-full border border-baize-border bg-baize-soft shadow-inner ${className}`}
    >
      <canvas
        ref={canvasRef}
        role="img"
        aria-label={ariaLabel}
        className="block h-full w-full"
      />
    </div>
  );
}
