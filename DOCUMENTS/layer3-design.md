# Layer 3 Design: Magic Carving + LLM Pipeline

## Scope

Layer 3 is the **last-resort** recovery path when filesystem metadata (MFT, directory tree) is destroyed or overwritten. The engine scans the partition image for **file format magic numbers**, infers blob size, and carves recoverable data.

Optional **LLM post-processing** renames files, repairs truncated structures, reassembles text fragments, and extracts intelligence from unrecoverable debris.

**v0.1 input:** NTFS partition image (`.img`) only.  
**No filename recovery** without LLM naming stage.

## Pipeline

```
Open partition image (read-only)
  → Chunked magic-number scan (1MB windows)
  → Text/log/CSV/JSON heuristic scan for no-magic fragments
  → Size detection per format (footer / structured / cap)
  → Deterministic quality scoring (0–100)
  → Dedupe overlapping hits
  → Output CarvedBlob list (offset, size, type, source, quality)
  → Recover to {output}/carved/Recovered_NNNN.ext
  → [optional --llm] type correction → quality review → naming → extended repair → reassembly → extraction report
  → [optional --dedupe / --auto-merge] duplicate grouping → best-copy selection
```

## Supported Signatures (MVP)

| ID | Magic | Size detection |
|----|-------|----------------|
| pdf | `%PDF-` | Reverse `%%EOF` |
| zip | `PK\x03\x04` | EOCD scan or cap |
| jpeg | `FF D8 FF` | Forward `FF D9` |
| png | `\x89PNG\r\n\x1a\n` | `IEND` chunk |
| gif | `GIF87a` / `GIF89a` | `0x3B` or cap |
| pe | `MZ` | PE optional header or cap |
| rtf | `{\rtf` | Heuristic cap |
| text/log/csv/json | none | Printable-ratio / entropy / pattern scan |

## LLM Stages

1. **Type correction** — ZIP/Office/text-like samples → corrected type and extension
2. **Quality review** — low-confidence / truncated / text-like blobs → true/false and score refinement
3. **Naming** — sample content → filename + summary
4. **Repair** — JSON/markup/RTF/PDF/ZIP/SQLite structural repair where safe
5. **Reassembly** — text-like fragments → clustered semantic ordering and overlap-aware merge
6. **Extraction** — failed debris → NER report (`llm_report.md`)

Configuration via `.env` (see `.env.example`): OpenAI-compatible API, thinking mode, retries.

## Layer 2 LLM Assist

Layer 2 can optionally ask the LLM for `_flat/` and `_partial/` path suggestions. These suggestions are written as metadata (`llm_suggested_path`, `llm_path_confidence`, `llm_path_reason`) and do not change the on-disk output path by default.

## Cross-Layer Dedupe

`--dedupe` marks duplicates within a recovery result. `--auto-merge` explicitly runs multiple recovery layers into subdirectories and then selects the best copy by SHA-256, weak metadata similarity, quality score, integrity, source layer, and path confidence.

## Auto Mode

1. Layer 1 — sequential MFT deleted scan
2. Layer 2 — MFT carve (if L1 empty)
3. Layer 3 — magic carve (if L2 empty)

## Warnings

- `Layer 3: magic-number carve mode — no original filenames.`
- `Layer 3: text-like candidates are heuristic and may include false positives.`
- LLM rename/repair/reassembly summaries
- Flat output under `carved/`, repaired under `repaired/`, reassembled under `reassembled/`

## Testing

See [fixtures/README.md](../fixtures/README.md) — `ntfs-carve-v1.img` from `create-layer3-fixture.sh`.

## Out of Scope

- Full-disk RAW / GPT
- FAT32 / exFAT
- Binary fragment LLM reassembly
- Web UI (v0.3)
