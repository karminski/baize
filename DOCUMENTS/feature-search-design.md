# Feature-Guided Recovery (特征检索恢复)

## Goal

Help users recover files when they remember **content clues** (contract text, phone numbers, keywords) but not the original path or filename. The pipeline is **local-first** with optional **lightweight LLM** stages; LLM never receives full scan lists or whole file bodies.

## Data flow

```mermaid
flowchart LR
  clues[User clues]
  parse[parse_profile]
  meta[metadata_filter]
  probe[content_probe]
  rank[rank_hits]
  hits[ContentHit list]
  recover[recover_with_layer mft_ids]
  clues --> parse --> meta --> probe --> rank --> hits --> recover
```

## Evidence model

| Evidence | Source | Role |
|----------|--------|------|
| `PathKeyword` | Path / filename | Soft signal |
| `ByteMatch` | UTF-8 / UTF-16 LE substring in raw bytes | **Hard** signal for `must_contain` (e.g. phone in txt) |
| `OfficeTextMatch` | Decompressed OOXML part (docx/xlsx) | **Hard** signal for `must_contain` in Word/Excel |
| `PdfTextMatch` | PDF literal/hex `Tj`/`TJ` or FlateDecode stream | **Hard** signal for `must_contain` in PDF |
| `PdfEncrypted` | `/Encrypt` in PDF header/trailer | Informational; body search skipped |
| `LlmReason` | Optional batch rank | Disambiguation only; cannot invent byte hits |

## Structured document probe (docx / xlsx / pdf)

Word, Excel, and PDF store body text in formats that **raw byte substring** search often misses (ZIP+deflate XML, PDF object streams).

For `.docx` / `.xlsx` / `.pdf` candidates:

1. Reads up to **2 MiB** by default (`FeatureSearchOptions.max_bytes_per_probe_file`), overridable via `SearchProfile.file_probe_limit` or CLI `--file-probe-mb` (alias `--office-probe-mb`)
2. **OOXML** (`office_ooxml`): ZIP in memory, decompress docx/xlsx text parts, `find_needles` on XML
3. **PDF** (`pdf_probe`): literal `(…) Tj` / `[…] TJ`, hex `<…> Tj`, FlateDecode streams (via `flate2`); skip when `/Encrypt` detected
4. Falls back to raw byte search if structured probe finds nothing

### When to ask file size (Agent)

| Type | Extensions | Why |
|------|------------|-----|
| Word | `.docx` `.doc` | Body XML may sit beyond default 2 MiB read |
| Excel | `.xlsx` `.xls` | `sharedStrings` may be far into the file |
| PDF | `.pdf` | Flate object streams may be distributed in large files |

Agent flow: before feature search, ask approximate file size (MB). If unknown, omit `file_probe_mb` (default 2 MiB). If no hits, suggest increasing limit or filename clues; for encrypted PDF, explain body search is impossible.

Environment: `BAIZE_FEATURE_FILE_PROBE_MB` (fallback `BAIZE_FEATURE_OFFICE_PROBE_MB`) overrides default read cap.

## Parallel content probe

Default `probe_workers = 1` (fully sequential, backward compatible). Set via CLI `--probe-workers N` or `BAIZE_FEATURE_PROBE_WORKERS` (max 16).

| Mode | When | Behavior |
|------|------|----------|
| Sequential | `probe_workers <= 1` | One file at a time: read → match (current behavior) |
| P0 | `probe_workers > 1`, L2/L3, or live volume | Single volume handle; sequential read all samples, then **rayon** parallel in-memory match |
| P1 | `probe_workers > 1`, **Layer 1 file image** | Round-robin split; each worker opens its own `NtfsVolume`, parallel read + match |

L2/L3 cannot use P1 because each `open` re-runs full carve/blob scan. Agent/Web: `--probe-workers` on CLI or optional `probe_workers` in Web session create; otherwise `BAIZE_FEATURE_PROBE_WORKERS` from `.env`.

## Token policy

| Stage | LLM | Input cap |
|-------|-----|-----------|
| `parse_profile` | Optional | User clues only (no `files[]`) |
| `metadata_filter` | No | Full local |
| `content_probe` | No | Default 30 files × 128 KiB (plain) or 2 MiB (structured docs) |
| Rule score | No | Full local |
| `rank_hits` | Optional | One batch, ≤8 candidates, short snippets |

Typical usage stays under ~4K tokens per search. Disable rank tokens with `--no-llm-rank` or `BAIZE_FEATURE_LLM_RANK=0`.

## Module layout (`baize-core::feature_search`)

- `types` — `SearchProfile`, `ContentHit`, `Evidence`, `FeatureSearchOptions`
- `profile` — rule + optional `baize_llm::parse_search_profile`
- `filter` — extension / path pre-filter
- `probe` — L1/L2/L3 read + raw / OOXML / PDF probe
- `office_ooxml` — ZIP decompress + XML text match for docx/xlsx
- `pdf_probe` — PDF text operators + FlateDecode for pdf
- `probe_limits` — shared `file_probe_read_limit` for structured documents
- `rank` — rule scoring + optional `baize_llm::rank_feature_hits_batch`
- `search_by_features` — orchestration API

## Privacy

Only user clues and short hit snippets (≤120 chars) are sent to the LLM. Scan digests, full path lists, and `content_sample(2000)` recovery payloads are **not** used for search rank.

## Agent integration

Phases: `FeatureSearch` → `FeatureConfirm` → `recover_selected` → `recover_with_layer(..., Some(mft_ids))`.

Tools: `capture_search_clues` (optional `file_probe_mb`, alias `office_probe_mb`), `search_by_features`, `preview_candidate`, `recover_selected`.
