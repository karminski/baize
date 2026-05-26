# Baize 使用说明

Baize 是一个 NTFS 分区镜像恢复工具，采用分层恢复策略。当前版本支持：

| 层级 | 适用场景 | 说明 |
|------|----------|------|
| **Layer 1** | 正常删除文件 | 读取当前文件系统中的 MFT，查找已删除（`IN_USE=0`）且簇未被重用的条目 |
| **Layer 2** | 快速格式化后 | 全盘扫描 MFT 记录残骸，尽力重建目录路径；路径不可靠时扁平输出到 `_flat/` |
| **Layer 3** | 索引彻底损坏 | Magic Number 全盘 carving，无原始文件名；可选 LLM 自动命名/修复/重组 |

> **输入要求**：必须是 **NTFS 分区镜像**（`.img` 原始扇区文件），不是整盘 RAW、不是 VHD/VMDK 容器（需先导出为 raw）。

> **LLM 配置**：复制 [`.env.example`](.env.example) 为 `.env`，填写 `OPENAI_API_KEY` 等参数后使用 `--llm`。

---

## 环境要求

- Rust 1.75 或更高版本
- 操作系统：Windows / Linux / macOS 均可运行 CLI
- 仅读取镜像文件，**不会修改源镜像**

---

## 编译与安装

在项目根目录执行：

```bash
# 调试版
cargo build -p baize-cli

# 发布版（推荐）
cargo build --release -p baize-cli
```

发布版二进制位于：

```text
target/release/baize.exe    # Windows
target/release/baize        # Linux / macOS
```

开发阶段也可直接用 `cargo run` 调用（见下文示例）。

---

## 命令概览

```text
baize scan    --image <镜像路径> [--layer 1|2|3] [--auto] [--json]
baize recover --image <镜像路径> --output <输出目录> [--layer 1|2|3] [--auto] [--llm] [--id <偏移>...] [--json]
```

| 参数 | 适用命令 | 说明 |
|------|----------|------|
| `--image` | scan / recover | **必填**。NTFS 分区镜像路径 |
| `--output` | recover | **必填**。恢复文件写入目录（自动创建） |
| `--layer 1\|2\|3` | scan / recover | 指定恢复层，默认 `1` |
| `--auto` | scan / recover | 自动模式：L1 → L2 → L3 逐级降级 |
| `--llm` | recover | 启用 LLM 后处理（命名、修复、重组、信息抽取） |
| `--no-llm-repair` | recover | 跳过 LLM 结构修复 |
| `--no-llm-reassemble` | recover | 跳过 LLM 碎片重组 |
| `--no-llm-extract` | recover | 跳过 LLM 残骸报告 |
| `--no-llm-quality` | recover | 跳过 LLM 质量复核（保留确定性质量分） |
| `--no-llm-type-correction` | recover | 跳过 LLM 类型纠错 |
| `--json` | scan / recover | 以 JSON 格式输出结果（便于脚本处理） |
| `--id` | recover | 仅恢复指定 MFT 索引，可多次指定；支持十进制或 `0x` 十六进制 |

**注意**：`--layer` 与 `--auto` **互斥**，不能同时使用。

---

## 如何选择恢复层

```text
                    ┌─────────────────┐
                    │  打开分区镜像    │
                    └────────┬────────┘
                             │
              ┌──────────────┼──────────────┐
              │              │              │
         --layer 1      --layer 2       --auto
              │              │              │
              ▼              ▼              ▼
         顺序读 MFT      全盘 carve MFT    L1→L2→L3
              │              │              │
              ▼              ▼              ▼
         已删除文件      快速格式化残留     自动选层
```

| 你的情况 | 推荐命令 |
|----------|----------|
| 文件被删除，分区未格式化 | `--layer 1`（默认） |
| 分区被**快速格式化**，需要找格式化前的文件 | `--layer 2` |
| 索引/MFT 彻底损坏，只剩数据区 | `--layer 3` |
| 不确定分区状态 | `--auto` |

**Layer 3 + LLM**：恢复时加 `--llm`，需配置 `.env`（见 `.env.example`）。

**Layer 1 局限**：依赖当前有效的 Boot Sector 和 MFT；快速格式化后新 BPB 指向空 MFT，Layer 1 通常找不到文件。

**Layer 2 局限**：仅针对快速格式化（旧数据仍在磁盘上）；完全格式化（zero-fill）无法恢复；不检查 `$Bitmap`，文件完整性标记为 `unknown`。

**Layer 3 增强**：除 magic-number carving 外，还会启发式扫描 text/log/csv/json 这类无 magic 的文本碎片，并为每个候选输出 `quality_score` / `quality_reason`。启用 `--llm` 后会先做类型纠错与质量复核，再进行命名、修复、文本重组和残骸报告。

**Layer 3 局限**：无原始文件名（输出到 `carved/`）；text-like 候选可能有假阳性；碎片化二进制文件无法语义重组；LLM 仅处理文本类内容与结构修复。

---

## scan — 扫描可恢复文件

扫描镜像，列出可恢复文件，**不写入任何文件**。

### 基本用法

```bash
# Layer 1：扫描已删除文件（默认）
cargo run -p baize-cli -- scan --image fixtures/ntfs-deleted-v1.img

# Layer 2：快速格式化 carve 模式
cargo run -p baize-cli -- scan --image fixtures/ntfs-quickformat-v1.img --layer 2

# 自动降级
cargo run -p baize-cli -- scan --image fixtures/ntfs-quickformat-v1.img --auto

# JSON 输出
cargo run -p baize-cli -- scan --image fixtures/ntfs-deleted-v1.img --json
```

### 终端输出示例（Layer 1）

```text
Image: fixtures/ntfs-deleted-v1.img
Layer: 1
Found: 3 | Recoverable: 3
MFT    Recov?   Conf.    Size         Path
--------------------------------------------------------------------------------
67     yes      -        2007         \docs\report.txt
68     yes      -        19           \photos\note.txt
70     yes      -        21           \测试文件.txt
```

### 终端输出示例（Layer 2）

Layer 2 会额外显示路径置信度统计和 warning：

```text
Image: fixtures/ntfs-quickformat-v1.img
Layer: 2
warning: Layer 2: quick-format NTFS carve mode.
Path confidence: high=4 partial=0 flat=0
Found: 4 | Recoverable: 4
MFT    Recov?   Conf.    Size         Path
--------------------------------------------------------------------------------
69     yes      high     20           \code\main.txt
67     yes      high     2007         \docs\report.txt
...
```

### 路径置信度（Layer 2 专有）

| 置信度 | 含义 | 恢复时的目录结构 |
|--------|------|------------------|
| `high` | 父目录链完整，可重建原始路径 | 按原目录树写入 `--output` |
| `partial` | 父链部分断裂，但有文件名 | 写入 `_partial/` |
| `flat` | 无法解析路径 | 写入 `_flat/`，文件名追加 `_mft{N}_off{hex}` 后缀 |

---

## recover — 恢复文件

将扫描到的文件内容写入 `--output` 目录。

### 恢复全部可恢复文件

```bash
# Layer 1
cargo run -p baize-cli -- recover \
  --image fixtures/ntfs-deleted-v1.img \
  --output ./recovered/

# Layer 2
cargo run -p baize-cli -- recover \
  --image fixtures/ntfs-quickformat-v1.img \
  --layer 2 \
  --output ./recovered/

# 自动选层
cargo run -p baize-cli -- recover \
  --image fixtures/ntfs-quickformat-v1.img \
  --auto \
  --output ./recovered/
```

### 仅恢复指定 MFT 条目

先用 `scan` 查看 MFT 索引，再用 `--id` 指定：

```bash
# 恢复 MFT 索引 67 和 68
cargo run -p baize-cli -- recover \
  --image fixtures/ntfs-deleted-v1.img \
  --output ./recovered/ \
  --id 67 --id 68

# 十六进制 ID
cargo run -p baize-cli -- recover \
  --image fixtures/ntfs-deleted-v1.img \
  --output ./recovered/ \
  --id 0x43
```

### 输出目录结构

**Layer 1**（路径来自 MFT 目录树）：

```text
recovered/
├── docs/
│   └── report.txt
├── photos/
│   └── note.txt
└── 测试文件.txt
```

**Layer 2**（按置信度分目录）：

```text
recovered/
├── docs/
│   └── report.txt          # high → 原目录结构
├── _partial/
│   └── report.txt_mft67     # partial → 路径不完整
└── _flat/
    └── note.txt_mft68_off15000   # flat → 无法重建路径
```

### 恢复完成摘要

```text
Recovered 4 file(s) to ./recovered/ (layer 2)
  Tree layout: 4 | Flat layout: 0
  \docs\report.txt -> ./recovered/docs/report.txt (2007 bytes)
  ...
```

---

## JSON 输出

加 `--json` 时，结果打印到 stdout，便于脚本解析。

### scan 结果字段

| 字段 | 说明 |
|------|------|
| `image` | 镜像路径 |
| `layer` | 实际使用的层（1 或 2） |
| `warnings` | 警告信息数组 |
| `tree_stats` | Layer 2 路径统计 `{ high, partial, flat }` |
| `deleted_count` | 发现的文件总数 |
| `recoverable_count` | 可恢复文件数 |
| `files[]` | 文件列表，含 `mft_index`、`path`、`size`、`recoverable`、`path_confidence` 等 |

### recover 结果字段

| 字段 | 说明 |
|------|------|
| `recovered[]` | 已恢复文件，含 `output_path`、`sha256` |
| `tree_recovered` / `flat_recovered` | Layer 2 各布局的文件数 |
| `skipped[]` | 跳过的不可恢复文件（Layer 1 簇被占用等） |

---

## 完整工作流示例

### 场景 A：误删文件（未格式化）

```bash
# 1. 先对分区做只读镜像（示例：Linux）
#    dd if=/dev/sdX1 of=backup.img bs=4M status=progress

# 2. 扫描
cargo run -p baize-cli -- scan --image backup.img

# 3. 确认路径和大小后恢复
cargo run -p baize-cli -- recover --image backup.img --output ./out/
```

### 场景 B：快速格式化后找回旧文件

```bash
# 1. 扫描（Layer 1 通常无结果）
cargo run -p baize-cli -- scan --image quickformat.img --layer 1

# 2. 使用 Layer 2 或 --auto
cargo run -p baize-cli -- scan --image quickformat.img --auto

# 3. 恢复（注意阅读 warning 中 flat 文件数量）
cargo run -p baize-cli -- recover --image quickformat.img --auto --output ./out/
```

### 场景 C：脚本批量处理

```bash
cargo run -p baize-cli -- scan --image vol.img --auto --json > scan.json
cargo run -p baize-cli -- recover --image vol.img --auto --output ./out/ --json > recover.json
```

---

## 测试夹具

项目内置 golden 镜像，可用于验证工具是否正常工作：

| 镜像 | 用途 |
|------|------|
| `fixtures/ntfs-deleted-v1.img` | Layer 1：3 个已删除文件 |
| `fixtures/ntfs-quickformat-v1.img` | Layer 2：4 个格式化前文件 |

```bash
# 快速自测
cargo test -p baize-core
cargo run -p baize-cli -- scan --image fixtures/ntfs-deleted-v1.img
cargo run -p baize-cli -- scan --image fixtures/ntfs-quickformat-v1.img --layer 2
```

夹具生成方法见 [fixtures/README.md](fixtures/README.md)。

---

## 常见问题

**Q：为什么 Layer 1 找不到任何文件？**

可能是分区已被快速格式化，MFT 已被新文件系统覆盖。请尝试 `--layer 2` 或 `--auto`。

**Q：Layer 2 恢复的文件路径不对？**

查看 `scan` 输出中的 `Conf.` 列。`partial` / `flat` 表示目录树重建不完整，文件会写入 `_partial/` 或 `_flat/`，请按文件名和大小手动识别。

**Q：恢复出来的文件打不开？**

Layer 2 不验证簇是否被新数据覆盖（`integrity: unknown`）。若格式化后已有大量写入，文件内容可能已损坏。

**Q：可以用整盘镜像吗？**

当前版本仅支持 **NTFS 分区镜像**。整盘 RAW 需先提取分区偏移处的扇区（如用 `dd skip=` 或磁盘工具导出分区）。

**Q：支持 FAT32 / exFAT 吗？**

不支持。当前仅实现 NTFS Layer 1 和 Layer 2。

---

## 法律声明

- 仅对你**拥有所有权或已获得授权**的存储介质进行恢复
- Baize 以**只读**方式访问源镜像，不会修改源文件
- 恢复出的文件可能包含他人隐私或受版权保护的内容，请依法使用

---

## 延伸阅读

- [README.md](README.md) — 项目概览与编译说明
- [DOCUMENTS/architecture.md](DOCUMENTS/architecture.md) — 架构设计
- [DOCUMENTS/layer1-design.md](DOCUMENTS/layer1-design.md) — Layer 1 技术细节
- [DOCUMENTS/layer2-design.md](DOCUMENTS/layer2-design.md) — Layer 2 技术细节
