# Layer 1 Design: NTFS Deleted-File Recovery

## Scope

Layer 1 targets the scenario where the partition table and file system remain intact (e.g. Shift+Delete, empty Recycle Bin). The engine reads the NTFS Master File Table (MFT), finds records marked as deleted, follows Data Runs to cluster data, and restores files with original names and directory paths.

**v0.1 input:** raw `.img` / `.dd` NTFS volume images (read-only).  
**v0.2+:** live Windows volumes via `\\.\X:` or physical drives.

## Recovery Pipeline

```
Open image (read-only)
  → Parse boot sector (geometry, $MFT location)
  → Scan MFT entries [0 .. N)
  → Filter: not FILE_RECORD_IN_USE, has $FILE_NAME + $DATA
  → Rebuild path from parent MFT references
  → Check $Bitmap: clusters not reallocated
  → Read cluster chains via Data Runs
  → Write recovered files to output directory
```

## NTFS Boot Sector

Key fields (from offset 0):

| Offset | Field | Size |
|--------|-------|------|
| 0x0B | Bytes per sector | 2 |
| 0x0D | Sectors per cluster | 1 |
| 0x28 | Total sectors | 8 |
| 0x30 | $MFT starting cluster | 8 |
| 0x38 | $MFT mirror cluster | 8 |
| 0x40 | Clusters per MFT record | 1 (signed) |
| 0x44 | Clusters per index record | 1 (signed) |

If `clusters_per_mft_record` is negative, record size = 2^(-value) bytes (typically 1024).  
If positive, record size = value × bytes_per_cluster.

## MFT Record

Each record begins with a 48-byte header:

| Offset | Field |
|--------|-------|
| 0x00 | Magic `FILE` (0x454C4946) |
| 0x14 | Offset to first attribute |
| 0x16 | Flags (see below) |
| 0x18 | Used size of entry |
| 0x1C | Allocated size of entry |

### Flags (offset 0x16)

| Bit | Name | Meaning |
|-----|------|---------|
| 0 | FILE_RECORD_IN_USE | Record is active; **cleared = deleted** |
| 1 | FILE_RECORD_IS_DIRECTORY | Entry is a directory |

**Deleted file detection:** `flags & FILE_RECORD_IN_USE == 0` and magic is still `FILE`.

Skip system entries: `$MFT`, `$MFTMirr`, `$LogFile`, `$Volume`, `$AttrDef`, `$Bitmap`, `$Boot`, `$BadClus`, `$Secure`, `$UpCase`, `$Extend` (MFT index 0–11 typically).

## Attributes

Attributes follow the header. Each attribute header:

| Offset | Field |
|--------|-------|
| 0x00 | Type (u32) |
| 0x04 | Length (u32) |
| 0x08 | Non-resident flag (u8) |
| 0x09 | Name length |
| 0x0A | Name offset |
| 0x0C | Flags |
| 0x10 | Attribute id |

### Resident vs Non-resident

- **Resident:** data inline; value offset at 0x14, value length at 0x10.
- **Non-resident:** Data Runs at 0x20 (starting VCN), run list follows; `data_size` at 0x30.

### Required attribute types

| Type | Value | Use |
|------|-------|-----|
| $STANDARD_INFORMATION | 0x10 | Timestamps, file attributes |
| $FILE_NAME | 0x30 | Name, parent directory reference |
| $DATA | 0x80 | File content (unnamed stream) |

For deleted-file listing we require at least one `$FILE_NAME` and one unnamed `$DATA` (name length 0).

### $FILE_NAME layout (resident value)

| Offset | Field |
|--------|-------|
| 0x00 | Parent directory MFT reference (u64) |
| 0x18 | Flags |
| 0x28 | Name length (chars) |
| 0x29 | Namespace |
| 0x2A | File name (UTF-16LE) |

Prefer **Win32** namespace (2) or **POSIX** (0) over **DOS** (1) for long names.

### $STANDARD_INFORMATION (resident)

| Offset | Field |
|--------|-------|
| 0x00 | Creation time |
| 0x08 | Modification time |
| 0x10 | MFT modification time |
| 0x18 | Access time |

Windows FILETIME (100-ns intervals since 1601-01-01).

## Data Runs

Non-resident attributes encode cluster mapping as a run list:

```
[header_length][run0][run1]...
Each run: [length_delta][offset_delta]
```

- Length: number of clusters in this run (delta-encoded).
- Offset: starting cluster LCN (delta from previous run's end; first run is absolute from 0).

Decoding uses signed variable-length encoding (7 data bits per byte, high bit = continue).

Reading file data: for each run, `byte_offset = lcn × bytes_per_cluster`, read `length × bytes_per_cluster` bytes sequentially into output.

## Directory Tree Reconstruction

1. Build map: `mft_index → (parent_ref, filename)` from all **in-use and deleted** `$FILE_NAME` attributes.
2. For deleted file at MFT index `N`, walk parent references until root (MFT 5 = `\`).
3. Join path components: `\docs\report.docx`.

If parent chain is broken (parent record reused), mark path as partial: `\?\unknown\filename`.

## Recoverability Check ($Bitmap)

$MFT entry 6 (`$Bitmap`) is a data attribute mapping cluster allocation (1 bit per cluster).

For each cluster in the file's Data Runs:

- If bitmap bit is **set** (allocated), cluster may have been overwritten → mark file as **partially overwritten** or **not recoverable** depending on policy.

**v0.1 policy:** skip files with any allocated cluster in their runs; report reason `cluster_reallocated`.

## Read-Only Guarantee

- Image files opened with read-only file handle (`OpenOptions::read(true)`).
- No writes to source volume.
- Recovery output goes only to user-specified `--output` directory.

## Error Model

| Error | Handling |
|-------|----------|
| Invalid/corrupt boot sector | Fail fast with clear message |
| Bad MFT magic | Skip entry, log warning |
| Missing $DATA | Skip (directory-only deleted entry) |
| Resident $DATA too large for record | Read available bytes, flag truncated |
| Cluster reallocated | Skip or list as unrecoverable in scan |

## Testing Strategy

Use a 100 MB golden NTFS `.img` fixture:

1. Known directory tree with varied file sizes (resident + non-resident).
2. Known files deleted before snapshot.
3. `manifest.json` lists expected recoverable files with SHA-256 hashes.
4. Integration tests: `scan` count, `recover` hash match.

See [fixtures/README.md](../fixtures/README.md).

## Out of Scope (Layer 1 v0.1)

- FAT32 / exFAT
- Live volume access
- Layer 2 (fragmented FS rebuild) / Layer 3 (carving)
- LLM-assisted recovery
