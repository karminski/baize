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
│   ├── baize-tui/     # Sector map progress UI
│   ├── baize-agent/   # AI wizard FSM + phased tool_call + split TUI
│   ├── baize-server/  # Localhost axum API + SSE + static Web UI
│   └── baize-cli/     # CLI entry point
├── web/               # Next.js static export (chat + sector map)
```

## Dependency Graph

```mermaid
flowchart TB
  cli[baize-cli]
  server[baize-server]
  agent[baize-agent]
  core[baize-core]
  tui[baize-tui]
  ntfs[baize-ntfs]
  carve[baize-carve]
  llm[baize-llm]
  io[baize-io]
  web[web Next.js]
  cli --> server
  cli --> agent
  cli --> core
  server --> agent
  web -->|REST SSE| server
  agent --> llm
  agent --> tui
  agent --> io
  core --> ntfs
  core --> carve
  core --> llm
  tui --> io
  ntfs --> io
  carve --> io
```

## Crate Responsibilities

### baize-io

- `BlockDevice` trait: sector/cluster reads
- `ImageReader`: raw `.img` / `.dd` file backed device
- `ReadOnlyDevice`: unified opener for image files and Windows live volumes (`\\.\X:`)
- `WindowsVolumeReader` (Windows only): read-only raw access to mounted drive letters
- `dump_block_device`: sector-accurate volume → raw image copy (CLI `baize dump`)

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
- **Feature search:** `feature_search` module — `parse_profile`, `metadata_filter`, `content_probe`, `office_ooxml` (docx/xlsx), `rank_hits`, `search_by_features` (see [feature-search-design.md](feature-search-design.md))
- Types: `ScanResult`, `RecoverResult`, `CarveStats`, LLM fields

### baize-tui

- `SectorMapView` / `ProgressGuard`: defrag-style scan progress (CLI + agent)

### baize-agent

- FSM-driven wizard: Welcome → Intent → PickTarget → Probe → Confirm → Scan → Review → (FeatureSearch → FeatureConfirm) → Decide
- Feature-guided path: `capture_search_clues`, `search_by_features`, `preview_candidate`, `recover_selected`
- `PhaseToolRegistry`: only injects tools for the current phase (no global tool dump)
- `AgentService`: shared headless session orchestration + SSE events (Web + TUI frontends)
- `baize agent` subcommand: split ratatui UI (chat + status/sector map) over `AgentService`

### baize-server

- Localhost-only axum API (`127.0.0.1`, default port 3847)
- REST: sessions, messages, confirm, scan results, file search, volumes, `GET /recovery-history`
- SSE: `session_updated`, `scan_progress`, `scan_complete`, `recover_*`, `error`
- Serves Next.js static export from `web/out` when present
- Default CLI entry: `baize` / `baize web`

### baize-io volumes

- `list_volumes()` (Windows drive letters)
- `probe_target()` / `validate_image_path()`
- `list_recent_images()` — persisted history in `~/.baize/recent-images.json` (updated on successful image `set_target`), plus shallow discovery under Downloads/Documents/Desktop when history has fewer than the requested limit
- `default_recover_output_base()` — `~/baize-recovered` (override `BAIZE_RECOVER_BASE` in tests)

### Recovery history (Web)

- Each Web session writes recovered files under `{baize-recovered}/session-{timestamp}/`
- On recover complete, `baize-core` writes `recover-manifest.json` in that directory (source image, layer, file list)
- `GET /api/recovery-history` lists up to 30 recent sessions with manifests (skips dirs without manifest)

### baize-cli

```bash
baize                    # Web UI (localhost)
baize web [--port N] [--no-open]
baize agent [--output DIR] [--carve-threads N]
baize scan  --image PATH | --device H: [--layer 1|2|3] [--auto] [--json]
baize search --clues "..." --image PATH | --device H: [--layer 1] [--from-scan scan.json] [--json] [--no-llm-rank]
baize recover --image PATH | --device H: --output DIR [--layer 1|2|3] [--auto] [--llm] [--id N] [--json]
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
| v1.1 | RAW disk / GPT partition locate |
| v1.2 | Remote/LAN Web access + auth |

See [layer1-design.md](layer1-design.md), [layer2-design.md](layer2-design.md), [layer3-design.md](layer3-design.md), [feature-search-design.md](feature-search-design.md).
