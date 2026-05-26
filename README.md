# Baize

Heuristic disk recovery with a three-layer engine.

- **Layer 1 (v0.1)** — recover deleted NTFS files from a partition image via sequential MFT scan.
- **Layer 2 (v0.2)** — recover files after a **quick format** by carving MFT remnants across the image, rebuilding paths with confidence scores, and falling back to flat output when the directory tree cannot be reconstructed.
- **Layer 3 (v0.3)** — magic-number carving when metadata is destroyed; optional **LLM pipeline** (naming, repair, reassembly, extraction report).

## Requirements

- Rust 1.75+
- Linux/WSL to regenerate Layer 2 fixtures (`ntfs-3g`, `mkfs.ntfs`)
- Windows (Administrator) to regenerate Layer 1 fixtures
- LLM features: copy `.env.example` to `.env` and set `OPENAI_API_KEY`

## Build

```bash
cargo build --release
```

## CLI Usage

```bash
# Layer 1: list deleted, recoverable files
cargo run -p baize-cli -- scan --image fixtures/ntfs-deleted-v1.img

# Layer 2: quick-format carve mode
cargo run -p baize-cli -- scan --image fixtures/ntfs-quickformat-v1.img --layer 2

# Auto: try Layer 1 → Layer 2 → Layer 3
cargo run -p baize-cli -- scan --image fixtures/ntfs-carve-v1.img --auto

# Layer 3: magic-number carve
cargo run -p baize-cli -- scan --image fixtures/ntfs-carve-v1.img --layer 3

# Layer 3 recover + LLM post-processing
cargo run -p baize-cli -- recover --image fixtures/ntfs-carve-v1.img --layer 3 --output ./out/ --llm

# JSON output
cargo run -p baize-cli -- scan --image fixtures/ntfs-deleted-v1.img --json

# Recover all files (Layer 1 default)
cargo run -p baize-cli -- recover --image fixtures/ntfs-deleted-v1.img --output ./recovered/

# Recover after quick format
cargo run -p baize-cli -- recover --image fixtures/ntfs-quickformat-v1.img --layer 2 --output ./recovered/

# Recover specific MFT entry
cargo run -p baize-cli -- recover --image fixtures/ntfs-deleted-v1.img --output ./recovered/ --id 42
```

`--layer 1|2|3` and `--auto` are mutually exclusive. Default is `--layer 1`. See [USAGE.md](USAGE.md) for full Chinese documentation.

## Test Fixtures

See [fixtures/README.md](fixtures/README.md).

- Layer 1: `fixtures/scripts/create-fixture.ps1` (Windows)
- Layer 2: `fixtures/scripts/create-layer2-fixture.sh` (WSL/Linux)
- Layer 3: `fixtures/scripts/create-layer3-fixture.ps1` (Windows) or `.sh` (WSL)

## Architecture

See [DOCUMENTS/architecture.md](DOCUMENTS/architecture.md), [DOCUMENTS/layer1-design.md](DOCUMENTS/layer1-design.md), [DOCUMENTS/layer2-design.md](DOCUMENTS/layer2-design.md), and [DOCUMENTS/layer3-design.md](DOCUMENTS/layer3-design.md).

## Legal Notice

Use only on volumes you own or are authorized to recover. Read-only access to source images; no writes to the source volume.

## License

MIT
