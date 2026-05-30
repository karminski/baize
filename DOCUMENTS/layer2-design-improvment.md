# Layer 2 并行 MFT Carve（已实现）

## 概述

Layer 2 对全盘按 MFT record 大小（通常 1024，再跑 4096 pass）做 stride 扫描。实现位于 `crates/baize-ntfs/src/carve.rs`。

- **默认单线程**（`--carve-threads 1`），与旧行为一致
- **`--carve-threads N`（N>1）**：对齐 range 分片 + 每 worker 独立 `open_read_only`
- **镜像与活卷统一**：同一 source path，worker 各自打开只读 handle
- **无 sliding window**：分片边界按 `record_size` 对齐，slot 互不重叠

## 架构

```
CarvedVolume::open_carve_with_options(path, opts)
  ├─ 单 handle 读 boot sector
  ├─ carve_all_passes(path, device, boot, opts)
  │    ├─ Pass record_size (1024 等)
  │    └─ Pass 4096（若 record_size != 4096）
  │         workers=1: 单 handle + batch read
  │         workers>1: rayon + 每 worker open_read_only
  ├─ dedupe_by_offset → dedupe_prefer_old_fragments → filter
  └─ 保留单 device 供 recover read_data_at
```

## 关键 API

| 类型/函数 | 说明 |
|-----------|------|
| `CarveOptions { workers, batch_bytes }` | 默认 `workers=1`, `batch_bytes=1MB` |
| `split_aligned_ranges` | 按 record 对齐切分 `[0, total)` |
| `carve_mft_records_range` | 单 range + batch 顺序读 |
| `carve_mft_records_parallel` | 多 worker 并行 carve |
| `carve_all_passes` | 双 pass + dedupe pipeline |

## 分片规则

- Worker A: `[0, R0)`，Worker B: `[R0, R1)`，边界为 `record_size` 倍数
- 各 slot 读完整 record → USA fixup → `FILE` magic 校验 → parse
- 两次 pass（1024/4096）在 `workers>1` 时可并行执行，结果 `extend` 后 dedupe

## CLI

```bash
cargo run -p baize-cli -- scan --image disk.img --layer 2 --carve-threads 4
cargo run -p baize-cli -- recover --device H: --layer 2 --carve-threads 4 --output ./out/
```

`triage` 内置 `probe_image` 仍用默认单线程 carve，避免 U 盘上默认多 handle 压力。

## 测试

- `split_aligned_ranges_covers_full_image_without_gaps`
- `parallel_carve_matches_single_thread_on_fixture`
- `layer2_parallel_scan_matches_single_thread`（baize-core 集成）

## 后续（未实现）

- L2 进度条
- Triage probe 采样（非全盘 L2）
- Layer 3 magic scan 并行
