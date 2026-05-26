# Baize Architecture

## Overview

Baize is a disk recovery engine with three layers (consult, stitch, search) plus optional LLM post-processing.

| Layer | Status | Scenario |
|-------|--------|----------|
| Layer 1 | Implemented | Intact NTFS, deleted files via MFT |
| Layer 2 | Implemented | Quick-format NTFS, MFT carve + virtual tree |
| Layer 3 | Implemented | Magic-number carving + optional LLM pipeline |

## Crate Layout

```
baize/
├── crates/
│   ├── baize-io/      # Block device I/O abstraction
│   ├── baize-ntfs/    # NTFS parser + Layer 2 MFT carve
│   ├── baize-carve/   # Layer 3 magic signatures + scanner
│   ├── baize-llm/     # OpenAI-compatible client + LLM pipeline
│   ├── baize-core/    # Recovery orchestration (L1–L3, auto)
│   └── baize-cli/     # CLI entry point
```

## Dependency Graph

```mermaid
flowchart TB
  cli[baize-cli]
  core[baize-core]
  ntfs[baize-ntfs]
  carve[baize-carve]
  llm[baize-llm]
  io[baize-io]
  cli --> core
  core --> ntfs
  core --> carve
  core --> llm
  ntfs --> io
  carve --> io
```

## Crate Responsibilities

### baize-io

- `BlockDevice` trait: sector/cluster reads
- `ImageReader`: raw `.img` / `.dd` file backed device

### baize-ntfs

**Layer 1:** `NtfsVolume` — boot sector, sequential MFT, `$Bitmap`, deleted scan.

**Layer 2:** `CarvedVolume` — full-disk MFT carve, `path_tree`, confidence paths.

### baize-carve

**Layer 3:** signature library, chunked scanner, size detectors, `CarveVolume`.

### baize-llm

OpenAI-compatible chat client, `.env` config, pipeline stages (naming, repair, reassembly, extraction).

### baize-core

- Layer 1: `scan_deleted_files`, `recover_files`
- Layer 2: `scan_carved_files`, `recover_carved_files`
- Layer 3: `scan_carved_blobs`, `recover_carved_blobs`
- Auto: `scan_auto`, `recover_auto` (L1 → L2 → L3)
- Types: `ScanResult`, `RecoverResult`, `CarveStats`, LLM fields

### baize-cli

```bash
baize scan  --image PATH [--layer 1|2|3] [--auto] [--json]
baize recover --image PATH --output DIR [--layer 1|2|3] [--auto] [--llm] [--id N] [--json]
```

## Auto Flow

```mermaid
flowchart TD
  open[Open image]
  auto{--auto?}
  l1[Layer1 scan]
  l1ok{L1 has results?}
  l2[Layer2 carve scan]
  l2ok{L2 has results?}
  l3[Layer3 magic carve]
  out[ScanResult]

  open --> auto
  auto -->|layer 1| l1 --> out
  auto -->|layer 2| l2 --> out
  auto -->|layer 3| l3 --> out
  auto -->|auto| l1
  l1 --> l1ok
  l1ok -->|yes| out
  l1ok -->|no| l2
  l2 --> l2ok
  l2ok -->|yes| out
  l2ok -->|no| l3 --> out
```

## Future Extensions

| Version | Addition |
|---------|----------|
| v0.3 | HTTP API + Next.js web UI |
| v1.1 | RAW disk / GPT partition locate |

See [layer1-design.md](layer1-design.md), [layer2-design.md](layer2-design.md), [layer3-design.md](layer3-design.md).
