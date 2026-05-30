# Baize

[English](README.md) · **简体中文**

![](./assets/images/cover.png)

基于AI的启发式规则三层磁盘恢复引擎。

- **Layer 1（v0.1）** — 对分区镜像顺序扫描 MFT，恢复已删除的 NTFS 文件。
- **Layer 2（v0.2）** — **快速格式化**后，在全镜像中挖掘 MFT 残骸，用置信度重建路径；目录树无法还原时回退为扁平输出。
- **Layer 3（v0.3）** — 元数据损毁时的 Magic Number 全盘 carving；可选 **LLM 流水线**（命名、修复、重组、提取报告）。

## 环境要求

- Rust 1.75+
- Linux/WSL 用于重新生成 Layer 2 测试夹具（`ntfs-3g`、`mkfs.ntfs`）
- Windows（管理员）用于重新生成 Layer 1 测试夹具
- LLM 功能：将 `.env.example` 复制为 `.env` 并设置 `OPENAI_API_KEY`

## 编译

```bash
cargo build --release
```

### Web UI（默认）

不带子命令运行 `baize` 会启动本地 Web 服务（默认 `http://127.0.0.1:3847`）并打开浏览器。请先构建静态前端：

```bash
# Windows
.\scripts\build-web.ps1

# Linux / macOS
./scripts/build-web.sh
```

开发模式（API + Next.js 开发服务器）：

```bash
# 终端 1 — API
cargo run -p baize-cli -- web --no-open

# 终端 2 — 带 /api 代理的 UI
cd web && npm run dev
```

子命令：

| 命令 | 说明 |
|------|------|
| `baize` / `baize web` | 本地 Web 智能体界面（仅 127.0.0.1） |
| `baize agent` | 交互式 TUI 向导 |
| `baize scan` / `baize recover` / `baize search` | CLI 扫描、恢复与特征引导搜索 |
| `baize dump` | 将 Windows 在线卷导出为 raw 镜像，便于离线快速扫描 |

端口：`3847` 或环境变量 `BAIZE_WEB_PORT`。存在 `web/out` 时从此处提供静态资源。

## CLI 用法

```bash
# Layer 1：列出已删除、可恢复的文件
cargo run -p baize-cli -- scan --image fixtures/ntfs-deleted-v1.img

# Layer 2：快速格式化后的 carve 模式
cargo run -p baize-cli -- scan --image fixtures/ntfs-quickformat-v1.img --layer 2

# AI 引导向导（分屏 TUI，需在 .env 中配置 OPENAI_API_KEY）
cargo run -p baize-cli -- agent

# 按线索做特征搜索（合同、手机号等）— 详见 USAGE.md
cargo run -p baize-cli -- search --clues "合同 13811223344" --image fixtures/ntfs-deleted-v1.img

# 自动：依次尝试 Layer 1 → Layer 2 → Layer 3
cargo run -p baize-cli -- scan --image fixtures/ntfs-carve-v1.img --auto

# Windows：直接扫描已挂载的 NTFS U 盘（管理员 PowerShell）
cargo run -p baize-cli -- scan --device H: --auto --triage

# Windows：将慢速 U 盘 dump 到 NVMe 镜像后再扫描
cargo run -p baize-cli -- dump --device H: --output D:\fast\usb.img
cargo run -p baize-cli -- scan --image D:\fast\usb.img --auto --carve-threads 4

# Layer 3：Magic Number carving
cargo run -p baize-cli -- scan --image fixtures/ntfs-carve-v1.img --layer 3

# Layer 3 恢复 + LLM 后处理
cargo run -p baize-cli -- recover --image fixtures/ntfs-carve-v1.img --layer 3 --output ./out/ --llm

# JSON 输出
cargo run -p baize-cli -- scan --image fixtures/ntfs-deleted-v1.img --json

# 恢复全部文件（默认 Layer 1）
cargo run -p baize-cli -- recover --image fixtures/ntfs-deleted-v1.img --output ./recovered/

# 快速格式化后恢复
cargo run -p baize-cli -- recover --image fixtures/ntfs-quickformat-v1.img --layer 2 --output ./recovered/

# 恢复指定 MFT 条目
cargo run -p baize-cli -- recover --image fixtures/ntfs-deleted-v1.img --output ./recovered/ --id 42
```

`--layer 1|2|3` 与 `--auto` 互斥。`--image` 与 `--device`（Windows 在线卷）二选一。默认为 `--layer 1`。完整中文说明见 [USAGE.md](USAGE.md)。

## 测试夹具

见 [fixtures/README.md](fixtures/README.md)。

- Layer 1：`fixtures/scripts/create-fixture.ps1`（Windows）
- Layer 2：`fixtures/scripts/create-layer2-fixture.sh`（WSL/Linux）
- Layer 3：`fixtures/scripts/create-layer3-fixture.ps1`（Windows）或 `.sh`（WSL）

## 架构

见 [DOCUMENTS/architecture.md](DOCUMENTS/architecture.md)、[DOCUMENTS/layer1-design.md](DOCUMENTS/layer1-design.md)、[DOCUMENTS/layer2-design.md](DOCUMENTS/layer2-design.md)、[DOCUMENTS/layer3-design.md](DOCUMENTS/layer3-design.md)。

## 法律声明

仅对你拥有或已获授权恢复的卷使用。对源镜像与在线卷为只读访问，不会写入源数据。

## 许可证

MIT
