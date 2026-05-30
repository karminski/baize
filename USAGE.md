# Baize 使用说明

Baize 是一个 NTFS 分区镜像恢复工具，采用分层恢复策略。当前版本支持：

| 层级 | 适用场景 | 说明 |
|------|----------|------|
| **Layer 1** | 正常删除文件 | 读取当前文件系统中的 MFT，查找已删除（`IN_USE=0`）且簇未被重用的条目 |
| **Layer 2** | 快速格式化后 | 全盘扫描 MFT 记录残骸，尽力重建目录路径；路径不可靠时扁平输出到 `_flat/` |
| **Layer 3** | 索引彻底损坏 | Magic Number 全盘 carving，无原始文件名；可选 LLM 自动命名/修复/重组 |

> **输入要求**：支持 **NTFS 分区镜像**（`.img` / `.dd`）或 **Windows 直连卷**（`--device H:`）。镜像不是整盘 RAW、不是 VHD/VMDK 容器（需先导出为 raw）。直连卷首版仅支持 Windows 盘符，且卷必须为 NTFS。

> **LLM 配置**：复制 [`.env.example`](.env.example) 为 `.env`，填写 `OPENAI_API_KEY` 等参数后使用 `--llm`。

---

## 环境要求

- Rust 1.75 或更高版本
- 操作系统：Windows / Linux / macOS 均可运行 CLI（`--device` 直连卷仅 Windows）
- 只读访问源数据，**不会修改源镜像或源卷**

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

### Web 模式（默认入口）

无子命令运行 `baize` 会启动本机 Web 服务（仅 `127.0.0.1`）并打开浏览器，通过 Agent 对话完成选盘 → 探测 → 扫描 → 恢复。

**发布构建**（静态 UI 嵌入 `web/out`，由 axum 托管）：

```powershell
.\scripts\build-web.ps1
.\target\release\baize.exe
```

**开发模式**（前后端分离）：

```powershell
# 终端 1 — API
cargo run -p baize-cli -- web --no-open

# 终端 2 — Next.js（/api 代理到 3847）
cd web
npm install
npm run dev
```

常用参数：

| 命令 | 说明 |
|------|------|
| `baize` | 默认 Web，端口 3847，自动打开浏览器 |
| `baize web --port 8080 --no-open` | 指定端口、不打开浏览器 |
| `baize web --carve-threads 4 --probe-workers 10` | 新会话默认 Layer 2 扫描 4 线程、特征内容探测 10 线程 |
| `baize agent` | 原有 ratatui TUI 向导 |

环境变量：`BAIZE_WEB_PORT`（端口）、`BAIZE_WEB_ROOT`（静态文件目录，默认 `web/out`）。

需要 `.env` 中配置 `OPENAI_API_KEY`；`/api/health` 可检查 LLM 状态。

控制台 **「历史恢复文件」** Tab 会读取本机 `baize-recovered` 下各 `session-*` 目录中的 `recover-manifest.json`（每次 Web 恢复成功后自动生成），按会话展示已恢复文件，并可在资源管理器中打开对应输出文件夹。

### 探测侧栏「磁盘分布」

扫描结束后会**立即**推送 `scan_complete`（可恢复数量、占位条带），随后在后台按批构建完整分布图，通过 SSE 增量同步，**不阻塞**聊天与其它操作：

| SSE 事件 | 说明 |
|----------|------|
| `disk_layout_progress` | 条带 `cells` 与进度 `files_processed` / `files_total` |
| `disk_layout_complete` | 最终布局与会话快照 |

文件类型按**精确扩展名**分类，并用 `mime_guess` 作回退；源码与配置（`.c` / `.cpp` / `.ini` / `.yaml` 等）显示为 **代码/配置** 图例。断线重连可请求 `GET /api/sessions/{id}/disk-layout`。

环境变量：`BAIZE_DISK_LAYOUT_BATCH`（默认 `8192`，每批处理文件数）。

---

## AI 向导模式（TUI，面向小白）

交互式分屏 TUI：左侧对话、右侧扇区图与扫描状态。需要配置 `.env` 中的 `OPENAI_API_KEY`。

启动后右侧状态栏会显示 `LLM endpoint: ... | api_key: set/missing`，用于确认 `.env` 是否被正确加载。若 endpoint 仍是 `https://api.openai.com/v1` 而你配置的是 DashScope/其他网关，说明程序没找到 `.env`：请在仓库根目录运行，或设置 `BAIZE_ENV_FILE` 指向绝对路径，例如：

```powershell
$env:BAIZE_ENV_FILE = "Z:\works\github.com\public\baize\.env"
cargo run -p baize-cli -- agent
```

若 Windows 用户环境变量里已有空的 `OPENAI_API_KEY`，会覆盖 `.env`；当前版本已用 override 方式加载，一般可自动修复。

```bash
cargo run -p baize-cli -- agent
cargo run -p baize-cli -- agent --output D:\recovery-out --carve-threads 4 --probe-workers 4
```

### 测试 LLM API 连通性（无 TUI）

向当前 `.env` 配置的模型发送一条短消息，成功或失败都会立即退出并打印结果（用于排查 401/代理等问题）：

```bash
cargo run -p baize-cli -- test-agent-api
cargo run -p baize-cli -- test-agent-api --message "你好"
```

成功时输出 `test-agent-api: SUCCESS` 与模型回复预览；失败时输出 `FAILED` 及完整 HTTP 错误（含请求 URL）。

流程概要：

1. 助手询问想恢复什么（照片、文档等）
2. 列出本机盘符或最近镜像文件，选择目标并探测是否为 NTFS
3. 风险提示（活盘只读）— 需你在弹窗中确认
4. **快速扫描 (Layer 1)** → 展示扇区图 → 总结结果
5. 若找到需要的文件可一键恢复；否则自动建议 **加深 (L2)** / **深度 (L3)** 扫描

专家命令 `scan` / `recover` / `search` 仍可用于脚本与高级用户。

### 特征检索（不记得文件名）

在 Agent 对话中说明线索（合同、手机号、关键词），助手会先询问 Word/Excel/PDF 文件大概多大（不确定则默认 **2MB** 读取上限），再调用 `capture_search_clues` → 扫描 → `search_by_features`（**docx/xlsx 解压 XML、pdf 解析 Tj/Flate 流再匹配**），列出候选，确认后用 `recover_selected` 只恢复指定 MFT。若无结果，可告知更大文件大小（如 8MB）后重试；加密 PDF 无法搜正文。

CLI 示例：

```powershell
# 先扫描（或复用已有 JSON）
cargo run -p baize-cli -- scan --device H: --layer 1 --json > scan.json

# 按线索搜索
cargo run -p baize-cli -- search --clues "合同 手机号13811223344" --device H: --from-scan scan.json --json

# 按输出的 mft_index 定向恢复
cargo run -p baize-cli -- recover --device H: --output ./out --id 42
```

设计说明见 [DOCUMENTS/feature-search-design.md](DOCUMENTS/feature-search-design.md)。

---

## 命令概览

```text
baize agent   [--output <目录>] [--carve-threads N] [--probe-workers N]
baize test-agent-api [--message <文本>]
baize dump    --device <盘符> --output <镜像路径> [--force] [--sha256] [--verify] [--buffer-mb 4] [--json]
baize scan    (--image <镜像> | --device <盘符>) [--layer 1|2|3] [--auto] [--triage] [--carve-threads N] [--json]
baize search  --clues "<线索>" (--image <镜像> | --device <盘符>) [--layer 1] [--from-scan scan.json] [--max-probe 30] [--file-probe-mb 2] [--probe-workers 1] [--no-llm-rank] [--no-llm-parse] [--json]
baize recover (--image <镜像> | --device <盘符>) --output <输出目录> [--layer 1|2|3] [--auto] [--triage] [--carve-threads N] [--llm] [--json]
```

| 参数 | 适用命令 | 说明 |
|------|----------|------|
| `--image` | scan / recover | NTFS 分区镜像路径（与 `--device` 二选一） |
| `--device` | scan / recover / dump | Windows 盘符或卷路径，如 `H:`、`\\.\H:`（scan/recover 与 `--image` 二选一；dump **必填**） |
| `--output` | recover / dump | recover：**必填**，恢复文件写入目录；dump：**必填**，输出 raw 镜像路径（`.img` / `.dd`） |
| `--layer 1\|2\|3` | scan / recover | 指定恢复层，默认 `1` |
| `--auto` | scan / recover | 自动模式：L1 → L2 → L3 逐级降级 |
| `--triage` | scan / recover | **可选**。智能分诊：采样 boot/MFT，推荐恢复层；配合 `--llm` 时控制 LLM 调用预算 |
| `--probe-workers` | search / agent / **web** | 特征内容探测并行 worker 数（默认 1）。`search` 未指定时为 1；`agent` / `web` 未指定时读 `BAIZE_FEATURE_PROBE_WORKERS` |
| `--carve-threads` | scan / recover / agent / **web** | Layer 2 MFT carve 并行 worker 数，**默认 `1`（单线程）**；`N>1` 时按 record 对齐分片并行扫描。`web` 为新会话默认值 |
| `--triage-large-file-mb` | recover | 配合 `--triage --llm` 使用，默认 `8`；超过此大小的文件跳过 LLM repair（仍可做 naming） |
| `--llm` | recover | 启用 LLM 后处理（命名、修复、重组、信息抽取） |
| `--no-llm-repair` | recover | 跳过 LLM 结构修复 |
| `--no-llm-reassemble` | recover | 跳过 LLM 碎片重组 |
| `--no-llm-extract` | recover | 跳过 LLM 残骸报告 |
| `--no-llm-quality` | recover | 跳过 LLM 质量复核（保留确定性质量分） |
| `--no-llm-type-correction` | recover | 跳过 LLM 类型纠错 |
| `--dedupe` | recover | 对当前恢复结果做去重和最佳副本标记 |
| `--auto-merge` | recover | `--auto` 恢复时显式运行多层恢复并做跨层去重 |
| `--json` | scan / recover / search | 以 JSON 格式输出结果（便于脚本处理） |
| `--id` | recover | 仅恢复指定条目；Layer 1/2 为 MFT 索引，Layer 3 为磁盘偏移；可多次指定，支持十进制或 `0x` 十六进制 |
| `--clues` | search | **必填**。用户记得的内容线索（如「合同 手机号13811223344」） |
| `--from-scan` | search | 跳过扫描，使用已有 `scan --json` 结果文件 |
| `--max-probe` | search | 最多探测多少个候选文件内容（默认 30） |
| `--file-probe-mb` | search | 每个 docx/xlsx/pdf 最多读取多少 MB 做内容匹配（默认 2；别名 `--office-probe-mb`） |
| `--force` | dump | 覆盖已存在的输出镜像文件 |
| `--sha256` | dump | dump 过程中计算 SHA256 摘要 |
| `--verify` | dump | dump 完成后重新读取镜像并校验 SHA256（隐含 `--sha256`） |
| `--buffer-mb` | dump | 读写缓冲大小（MiB），默认 `4` |
| `--no-llm-rank` | search | 仅规则打分，不调用 LLM 消歧（0 rank token） |
| `--no-llm-parse` | search | 仅用规则解析线索，不调用 LLM |

**注意**：`--image` 与 `--device` **互斥**，必须指定其一。`--layer` 与 `--auto` **互斥**。`--triage` 默认关闭。

### Windows 直连 U 盘（`--device`）

对已挂载到盘符的 **NTFS** U 盘，可跳过镜像步骤直接扫描（Windows 专用）。

**前置**：U 盘为 NTFS；建议**管理员 PowerShell**；盘符如 `H:`（内部规范化为 `\\.\H:`）。

```powershell
# 分诊 scan（只读）
cargo run -p baize-cli -- scan --device H: --auto --triage

# recover（只写 --output，不改 U 盘）
cargo run -p baize-cli -- recover --device H: --auto --triage --output .\recovered\
```

| 现象 | 处理 |
|------|------|
| `volume access denied` | 以管理员身份运行 |
| `volume is not NTFS` | exFAT/FAT32 不支持 |
| Layer 3 极慢 | 大 U 盘全盘 carve 耗时；用 `--auto --triage` |

首版不支持 `\\.\PhysicalDriveN` 整盘偏移；无法直连时改用 `--image` 镜像方案。

### 慢速 U 盘加速：先 dump 再 scan（推荐大容量 U 盘）

U 盘/USB 随机读性能差，Layer 2/3 全盘 carve 与 feature probe 会反复读盘。可先用 **`baize dump`** 将卷完整复制到 NVMe 上的 raw 镜像，再用 `--image` 扫描（通常明显更快）。

**前置**：与直连 U 盘相同——NTFS、**管理员 PowerShell**、目标 NVMe 剩余空间 ≥ 卷容量 + 64MB。

```powershell
# 1. 将 U 盘 H: 整卷 dump 到 NVMe（只读源卷，写入镜像文件）
cargo run -p baize-cli -- dump --device H: --output D:\fast\usb-20260528.img

# 可选：计算并校验 SHA256
cargo run -p baize-cli -- dump --device H: --output D:\fast\usb.img --sha256 --verify

# 2. 对镜像扫描（可开多线程 carve / probe）
cargo run -p baize-cli -- scan --image D:\fast\usb-20260528.img --auto --triage --carve-threads 4
cargo run -p baize-cli -- search --clues "合同 13811223344" --image D:\fast\usb-20260528.img --probe-workers 4
cargo run -p baize-cli -- recover --image D:\fast\usb-20260528.img --auto --output .\recovered\
```

| 场景 | 建议 |
|------|------|
| 小 U 盘、仅 Layer 1 | 可直接 `--device` 扫描 |
| 大 U 盘、Layer 2/3 或 feature search | 先 `dump` 到 NVMe，再 `--image` |
| 输出文件已存在 | 加 `--force` 覆盖 |
| dump 中断 | 不完整镜像会被自动删除，需重新 dump |

dump 完成后 CLI 会提示建议的 `baize scan --image ...` 命令。`--json` 可输出机器可读结果（含 `total_bytes`、`sha256`、`elapsed_ms`）。

### 终端输出与样式

交互模式下（未加 `--json`），CLI 使用表格与颜色增强可读性：

| 特性 | 说明 |
|------|------|
| 表格 | scan / recover 结果以边框表格输出（`comfy-table`） |
| 颜色 | Layer、可恢复状态、分诊信息等着色；遵循 [NO_COLOR](https://no-color.org/) 与 `CLICOLOR` 规范 |
| 进度条 | Layer 3 全盘 carving 时显示字节进度（需 TTY；管道/重定向时自动关闭） |
| 警告 | 写入 **stderr**，避免与 stdout 表格混在一起 |
| 错误 | 失败时以结构化诊断信息输出（`miette`） |

禁用颜色示例：

```bash
# 任意一种方式均可
NO_COLOR=1 cargo run -p baize-cli -- scan --image vol.img
CLICOLOR=0 cargo run -p baize-cli -- scan --image vol.img
```

脚本/CI 请始终加 `--json`，输出为纯 JSON，不含进度条与 ANSI 转义。

---

## 智能分诊（`--triage`，可选）

对大容量镜像（如 32GB U 盘）建议先用分诊 scan，再决定恢复策略：

```bash
# 查看推荐层与场景判断（JSON 含 triage_summary）
cargo run -p baize-cli -- scan --image usb.img --auto --triage --json

# 误删场景：直接走 Layer 1，跳过全盘 L3
cargo run -p baize-cli -- recover --image usb.img --output ./out --auto --triage

# 索引全毁 + 控制 LLM 成本（truncated/text-like 优先 repair，大文件跳过 repair）
cargo run -p baize-cli -- recover --image usb.img --output ./out --auto --triage --llm
```

分诊逻辑（规则优先；`scan --triage` 在任意 `--layer` / `--auto` 下均可启用，`recover --triage` 会按推荐层跳转并可选控制 LLM 预算）：

| 场景 | 典型条件 | 推荐层 |
|------|----------|--------|
| 误删 | 存在可恢复的已删除 MFT 条目 | Layer 1 |
| 快格 | 无 L1 可恢复项，但 L2 carve 有结果 | Layer 2 |
| 全毁 | boot/MFT 严重损坏且无 L2 结果 | Layer 3 |

启用 `--triage --llm` 时，LLM pipeline 会：

- 对所有 blob 做 naming
- 仅对 truncated / text-like 等高价值候选做 repair
- 超过 `--triage-large-file-mb` 的文件跳过 repair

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

**Layer 2 并行 carve**：加 `--carve-threads N`（`N>1`）可启用多 worker 全盘 MFT 扫描；每个 worker 独立打开同一镜像或卷，按 MFT record 大小对齐分片，**无需 sliding window**。默认单线程；U 盘/USB 上并行不一定更快，建议从 `--carve-threads 2` 试探。分诊 probe（`--triage` 内置采样）仍使用单线程 carve。

**Layer 2 + LLM**：恢复时加 `--llm` 会为 `_flat/` / `_partial/` 结果生成 `llm_suggested_path`、`llm_path_confidence`、`llm_path_reason`。默认不会按 AI 建议移动文件，避免幻觉路径影响证据输出。

**Layer 3 增强**：除 magic-number carving 外，还会启发式扫描 text/log/csv/json 这类无 magic 的文本碎片，并为每个候选输出 `quality_score` / `quality_reason`。启用 `--llm` 后会先做类型纠错与质量复核，再进行命名、修复、文本重组和残骸报告。

**去重与最佳副本**：`--dedupe` 会按 SHA-256 和弱相似规则标记重复项，并在 JSON 中输出 `selected_as_best`、`duplicate_of`、`selection_reason`、`dedupe_summary`。`--auto-merge` 会显式运行多层恢复后再去重，耗时更长，适合最终整理结果时使用。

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

# Layer 2：4 线程并行 carve（大镜像可加速）
cargo run -p baize-cli -- scan --image fixtures/ntfs-quickformat-v1.img --layer 2 --carve-threads 4

# Layer 3：magic-number 全盘 carving
cargo run -p baize-cli -- scan --image fixtures/ntfs-carve-v1.img --layer 3

# 自动降级（L1 → L2 → L3）
cargo run -p baize-cli -- scan --image fixtures/ntfs-quickformat-v1.img --auto

# 分诊 scan（任意层均可加 --triage，输出 triage_summary）
cargo run -p baize-cli -- scan --image usb.img --auto --triage

# JSON 输出（无表格/进度条/颜色）
cargo run -p baize-cli -- scan --image fixtures/ntfs-deleted-v1.img --json
```

### 终端输出示例（Layer 1）

```text
Image: fixtures/ntfs-deleted-v1.img
Layer: 1
Found: 3 | Recoverable: 3
┌──────┬────────┬───────┬──────┬──────────────────┐
│ MFT  ┆ Recov? ┆ Conf. ┆ Size ┆ Path             │
╞══════╪════════╪═══════╪══════╪══════════════════╡
│ 67   ┆ yes    ┆ -     ┆ 2.0 KB ┆ \docs\report.txt │
│ 68   ┆ yes    ┆ -     ┆ 19 B   ┆ \photos\note.txt │
│ 70   ┆ yes    ┆ -     ┆ 21 B   ┆ \测试文件.txt    │
└──────┴────────┴───────┴──────┴──────────────────┘
```

（TTY 下 `yes` / Layer 等字段会着色；上图为无颜色时的结构示意。）

### 终端输出示例（Layer 2）

Layer 2 会额外显示路径置信度统计；warning 输出到 stderr：

```text
Image: fixtures/ntfs-quickformat-v1.img
Layer: 2
warning: Layer 2: quick-format NTFS carve mode.
Path confidence: high=4 partial=0 flat=0
Found: 4 | Recoverable: 4
┌──────┬────────┬───────┬──────┬──────────────────┐
│ MFT  ┆ Recov? ┆ Conf. ┆ Size ┆ Path             │
╞══════╪════════╪═══════╪══════╪══════════════════╡
│ 69   ┆ yes    ┆ high  ┆ 20 B ┆ \code\main.txt   │
│ 67   ┆ yes    ┆ high  ┆ 2.0 KB ┆ \docs\report.txt │
│ ...  ┆ ...    ┆ ...   ┆ ...  ┆ ...              │
└──────┴────────┴───────┴──────┴──────────────────┘
```

`partial` / `flat` 行的 Path 列会标注 `(-> _partial/)` 或 `(-> _flat/)`。

### 终端输出示例（Layer 3）

Layer 3 扫描时先显示 carving 进度条（TTY 下），完成后输出表格。ID 列为磁盘偏移（十六进制），Type 列为 `文件类型/质量分`：

```text
Image: fixtures/ntfs-carve-v1.img
Layer: 3
warning: Layer 3: magic-number carve mode — no original filenames.
Carve types: pdf=1 jpeg=1 zip=1 text=2
Found: 5 | Recoverable: 5
┌──────────┬────────┬─────────┬──────┬────────────────────────────────────┐
│ Offset   ┆ Recov? ┆ Type    ┆ Size ┆ Path                               │
╞══════════╪════════╪═════════╪══════╪════════════════════════════════════╡
│ 0x100000 ┆ yes    ┆ pdf/70  ┆ 44 B ┆ \carved\Recovered_0000.pdf (-> carved/) │
│ 0x200000 ┆ yes    ┆ jpeg/70 ┆ 17 B ┆ \carved\Recovered_0001.jpg (-> carved/) │
│ ...      ┆ ...    ┆ ...     ┆ ...  ┆ ...                                │
└──────────┴────────┴─────────┴──────┴────────────────────────────────────┘
warning: Layer 3: text-like candidates are heuristic and may include false positives.
```

启用 `--triage` 时，表格上方还会显示分诊摘要，例如：

```text
Triage: scenario=total_destruction confidence=high recommended_layer=L3
  boot sector invalid; no L2 carve hits; falling back to Layer 3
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

# Layer 3 + LLM 后处理
cargo run -p baize-cli -- recover \
  --image fixtures/ntfs-carve-v1.img \
  --layer 3 \
  --output ./recovered/ \
  --llm

# 分诊 + 控制 LLM 成本
cargo run -p baize-cli -- recover \
  --image usb.img \
  --auto \
  --triage \
  --llm \
  --output ./recovered/
```

### 仅恢复指定条目

**Layer 1 / 2**：`--id` 为 MFT 索引（十进制或 `0x` 十六进制）。先用 `scan` 查看 MFT 列。

**Layer 3**：`--id` 为 carving 偏移（与 scan 表格 Offset 列一致，支持 `0x100000` 或十进制）：

```bash
# Layer 1/2：恢复 MFT 索引 67 和 68
cargo run -p baize-cli -- recover \
  --image fixtures/ntfs-deleted-v1.img \
  --output ./recovered/ \
  --id 67 --id 68

# Layer 3：仅恢复指定磁盘偏移
cargo run -p baize-cli -- recover \
  --image fixtures/ntfs-carve-v1.img \
  --layer 3 \
  --output ./recovered/ \
  --id 0x100000 --id 0x200000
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

**Layer 3**（无原始路径，统一写入 `carved/`；启用 `--llm` 后可能重命名/修复）：

```text
recovered/
└── carved/
    ├── Recovered_0000.pdf
    ├── Recovered_0001.jpg
    └── ...
```

### 恢复完成摘要

```text
Recovered 4 file(s) to ./recovered/ (layer 2)
  Tree layout: 4 | Flat layout: 0
┌──────────────────┬─────────────────────────────────────┬──────┐
│ Path             ┆ Output                              ┆ Size │
╞══════════════════╪═════════════════════════════════════╪══════╡
│ \docs\report.txt ┆ ./recovered/docs/report.txt         ┆ 2.0 KB │
│ ...              ┆ ...                                 ┆ ...  │
└──────────────────┴─────────────────────────────────────┴──────┘
```

Layer 3 + `--llm` 时摘要还会列出 `LLM renamed` / `LLM repaired` / `LLM report` 等行。

---

## JSON 输出

加 `--json` 时，结果以纯 JSON 打印到 **stdout**（无表格、进度条、ANSI 颜色），便于脚本解析。warning 仍可能出现在 stderr。

### scan 结果字段

| 字段 | 说明 |
|------|------|
| `image` | 镜像路径 |
| `layer` | 实际使用的层（`1`、`2` 或 `3`） |
| `warnings` | 警告信息数组 |
| `tree_stats` | Layer 2 路径统计 `{ high, partial, flat }` |
| `carve_stats` | Layer 3 按类型计数 `{ by_type: { "pdf": 1, ... } }` |
| `deleted_count` | 发现的文件/候选总数 |
| `recoverable_count` | 可恢复数量 |
| `files[]` | 文件列表（见下表） |
| `triage_summary` | 启用 `--triage` 时出现：场景、置信度、推荐层、signals 等 |

`files[]` 常用子字段：

| 子字段 | Layer | 说明 |
|--------|-------|------|
| `mft_index` | 1/2/3 | Layer 1/2 为 MFT 索引；Layer 3 与 `disk_offset` 相同 |
| `disk_offset` | 3 | 磁盘字节偏移 |
| `carve_id` | 3 | 与 `disk_offset` 相同，用于 `--id` |
| `path` / `size` / `recoverable` | 全部 | 路径、大小、是否可恢复 |
| `path_confidence` | 2 | `high` / `partial` / `flat` |
| `file_type` / `quality_score` / `quality_reason` | 3 | 类型与确定性质量评分 |
| `integrity` / `source` | 3 | 完整性标记、`magic` / `text_heuristic` 等 |

### recover 结果字段

| 字段 | 说明 |
|------|------|
| `recovered[]` | 已恢复文件，含 `output_path`、`sha256` |
| `tree_recovered` / `flat_recovered` | Layer 2 各布局的文件数；Layer 3 时 `tree_recovered` 表示 carved 数量 |
| `skipped[]` | 跳过的不可恢复文件（Layer 1 簇被占用等） |
| `llm_renamed` / `llm_repaired` / `llm_report_path` | 启用 `--llm` 时的后处理统计 |
| `dedupe_summary` | 启用 `--dedupe` / `--auto-merge` 时的去重摘要 |
| `triage_summary` | 启用 `--triage` 时的分诊结果（与 scan 结构相同） |

`recovered[]` 还可含 `file_type`、`corrected_file_type`、`llm_suggested_path`、`duplicate_of`、`selected_as_best` 等，详见 `--json` 实际输出。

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

### 场景 C：索引损坏 / 全盘 carving（Layer 3）

```bash
# 1. Layer 1/2 通常无结果，用 --auto 或 --layer 3
cargo run -p baize-cli -- scan --image wiped.img --auto

# 2. 恢复 carved 文件；需要 AI 命名/修复时加 --llm
cargo run -p baize-cli -- recover --image wiped.img --layer 3 --output ./out/ --llm
```

### 场景 D：大容量镜像 / U 盘（推荐分诊）

```bash
# 1. 先做只读镜像（勿直接对物理盘跑 recover）
#    dd if=/dev/sdX1 of=usb.img bs=4M status=progress

# 2. 分诊 scan，查看 triage_summary.recommended_layer
cargo run -p baize-cli -- scan --image usb.img --auto --triage --json

# 3. 按推荐层恢复；需要 LLM 时加 --triage --llm
cargo run -p baize-cli -- recover --image usb.img --auto --triage --output ./out/
```

### 场景 E：脚本批量处理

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
| `fixtures/ntfs-carve-v1.img` | Layer 3：嵌入 pdf/jpeg/zip/text 等 magic blob |

```bash
# 快速自测
cargo test -p baize-core
cargo run -p baize-cli -- scan --image fixtures/ntfs-deleted-v1.img
cargo run -p baize-cli -- scan --image fixtures/ntfs-quickformat-v1.img --layer 2
cargo run -p baize-cli -- scan --image fixtures/ntfs-carve-v1.img --layer 3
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

**Q：Layer 3 扫描很慢，有没有进度提示？**

Layer 3 全盘 carving 在交互终端会显示字节进度条。管道重定向或加 `--json` 时不显示进度条。

**Q：脚本里如何关闭颜色？**

使用 `--json`，或设置环境变量 `NO_COLOR=1`。

**Q：支持 FAT32 / exFAT 吗？**

不支持。当前仅实现 NTFS Layer 1、Layer 2 与 Layer 3。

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
- [DOCUMENTS/layer3-design.md](DOCUMENTS/layer3-design.md) — Layer 3 与 LLM pipeline
