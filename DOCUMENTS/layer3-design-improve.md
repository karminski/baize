**可以，而且空间还很大。** 当前 `--llm` 主要做的是 **恢复之后的增强**（命名、少量结构修复、文本重组、残骸报告），对「能不能找到文件」帮助有限。要提高**成功率**，AI 最好同时介入 **发现 → 判定 → 修复 → 归类** 四个阶段。

---

## 先分清两类「成功率」

| 类型       | 含义                                           | 当前 AI 覆盖                         |
| ---------- | ---------------------------------------------- | ------------------------------------ |
| **发现率** | 磁盘上有没有 carve/扫描出来                    | 弱（L3 靠 magic，纯文本几乎找不到）  |
| **可用率** | 找到的文件能不能打开、名字对不对、内容是否完整 | 中等（repair/naming 已有，但格式少） |

真正拉高整体成功率，需要 **前面多找、后面修准** 一起做。

---

## 当前 AI 已做什么（基线）

```text
carve 出 blob
  → naming（猜文件名）
  → repair（docx/xml、PDF 补 %%EOF）
  → reassembly（小文本块语义排序）
  → extraction（截断残骸 NER 报告）
```

Harness 里已经暴露几个短板：

- 命名会出现 `baize.pdf.pdf` 这种双扩展名
- 重组把 PDF + docx 误合并，而不是 report 文本碎片
- 无 magic 的纯文本 **根本进不了** L3 pipeline

---

## 还能用 AI 做什么（按收益排序）

### 1. Carve 后「真伪 + 质量」筛选（高收益、实现相对简单）

**问题**：magic carving 假阳性多（随机字节碰巧像 PDF/JPEG）。

**AI 可做**：

- 对每个 blob 做 **二分类**：真文件 / 噪声 / 严重截断
- 输出 **0–100 可用分**，recover 时只导出高分项
- 对 JPEG/PNG/PDF 用 **vision/多模态模型** 判断「能否正常解码」

```text
carve 100 个候选 → AI 打分 → 只恢复 score ≥ 70 的 23 个
```

这比单纯多 carve 更能提高 **有效成功率**。

---

### 2. 类型纠错 + 扩展名修正（高收益）

**问题**：ZIP 被标成 docx、Office 变体、损坏 header 导致类型错。

**AI 可做**：

- 读内容样本（不只 magic）→ 判断真实类型
- 修正扩展名，避免 `image.jpg.jpg`
- 对 **docx/xlsx/pptx/odt** 统一走 Office 修复分支

这是 naming 的自然延伸，但应 **先判类型再命名**。

---

### 3. 文本/日志碎片发现（高收益，补 L3 最大缺口）

**问题**：纯 `.txt`、日志、CSV、JSON 无 magic，Layer 3 **完全漏掉**。

**AI 可做**（需配合非 LLM 预处理）：

1. 引擎先做 **entropy + 可打印字符率** 扫描，找出 text-like 区域  
2. 切成候选碎片  
3. LLM 做：
   - 是否人类可读文本
   - 语言/主题（财务报告、聊天、代码）
   - 与哪些碎片属于同一文档

这能显著提高「删了索引只剩数据区」场景的发现率。

---

### 4. 碎片重组升级（中高收益，当前最该改进）

现有 reassembly 只看 HEAD/TAIL + 语义排序，容易误合并（harness 已复现）。

**改进方向**：

| 步骤     | 做法                                                |
| -------- | --------------------------------------------------- |
| 预聚类   | embedding 相似度 / 共享关键词（人名、日期、项目名） |
| 边界匹配 | 上一块 TAIL 与下一块 HEAD 字面/语义衔接评分         |
| 类型约束 | PDF 只和 PDF 组，docx 只和 docx 组                  |
| 重叠去重 | 两段有重复句 → 合并时去重                           |

LLM 适合 **排序 + 边界判定**；聚类可用 embedding API 或本地模型。

---

### 5. 结构修复扩展（中收益）

当前 repair 只覆盖 **docx/xml、PDF 补尾**。

**可扩展**：

| 格式          | AI 能做什么                               |
| ------------- | ----------------------------------------- |
| HTML/XML/JSON | 补闭合标签、修 truncated JSON             |
| RTF           | 补括号平衡                                |
| ZIP           | 重建 central directory（规则 + LLM 辅助） |
| PDF           | 修 xref / trailer（比只加 `%%EOF` 强）    |
| SQLite        | 检测 header 损坏，尝试 page 边界推断      |

原则：**结构修复 = 规则引擎为主，LLM 补全文本/XML 部分**；二进制主体不要全靠 LLM 猜。

**已落地**：

- HTML/XML：规则检查标签形态，必要时 LLM 返回 balanced markup。
- JSON：先规则补齐括号/引号并用 `serde_json` 验证，失败后再请求 LLM 返回 JSON only。
- RTF：规则补齐 `{}` 平衡。
- ZIP：对缺 central directory 的 local-header ZIP 重新打包。
- PDF：补最小 trailer/startxref/`%%EOF`，标记为 heuristic。
- SQLite：识别 header 和 page size，仅做 page boundary 对齐，不让 LLM 猜二进制页内容。

---

### 6. Layer 2 路径/文件名 AI 辅助（中收益）

Layer 2 常有 `_flat/`、`_partial/`，路径重建失败但 **MFT 里可能还有文件名碎片**。

**AI 可做**：

- 输入：文件名、父目录残片、文件内容摘要、相邻 MFT 条目  
- 输出：最可能原始路径 + 置信度  
- 例：`report_Q4` + 内容含 "finance" → `\docs\finance\report_Q4.txt`

这不增加 carve 数量，但提高 **「找得到且认得出来」** 的比例。

**已落地**：Layer 2 recover 在 `--llm` 下只对 `_flat/` / `_partial` 或非 high confidence 结果调用 path assist，输出 `llm_suggested_path`、`llm_path_confidence`、`llm_path_reason`。默认不移动文件，避免幻觉路径影响原始恢复结果。

---

### 7. 跨层去重与「最佳副本」选择（中收益）

同文件可能在 L2（MFT carve）和 L3（magic carve）各出现一份，或 carve 出多个重叠 blob。

**AI/规则可做**：

- SHA256 / 相似度去重  
- 比较 size、integrity、结构完整度  
- 保留 **最完整的一份**

避免用户以为「恢复了 4 个」其实 3 个是重复或损坏副本。

**已落地**：新增 `--dedupe` 和 `--auto-merge`。前者对当前结果标记重复项，后者显式运行多层恢复并做跨层 best-copy 选择。首版不删除任何恢复产物，只在 JSON 中写入 `selected_as_best`、`duplicate_of`、`selection_reason` 和 `dedupe_summary`。

---

### 8. 智能分诊 Agent（中收益，32GB U 盘很实用）

**问题**：32GB 全盘 L3 + LLM 太慢。

**AI 编排**：

```text
采样 boot/MFT 区 → 判断场景（误删 / 快格 / 全毁）
  → 推荐 layer + 扫描范围
  → 只对 truncated/flat/text-like 调 LLM
  → 大文件跳过 repair，只做 naming
```

把 LLM 预算花在 **最可能救回来的文件** 上，整体成功率/成本比更好。

**已落地**：新增可选 `--triage`（scan / recover）与 `--triage-large-file-mb`（recover，默认 8MB）。启用后：

- 采样 boot/MFT + 轻量 L2 探测，判断场景（误删 / 快格 / 全毁）并推荐 layer
- `--auto --triage` 直接跳到推荐层，必要时 fallback
- `--triage --llm` 时对 LLM repair 做预算门控（truncated/text-like 优先，大文件跳过 repair，仍做 naming）
- JSON 输出 `triage_summary`（scenario、confidence、recommended_layer、signals）

**限制**：首版不做 L3 部分字节范围扫描；TotalDestruction 仍全盘 carve。默认不开启分诊。

---

### 9. 多模态增强（特定场景高收益）

| 场景      | AI                                           |
| --------- | -------------------------------------------- |
| 照片/截图 | Vision 模型描述内容 → 命名；OCR 提取图中文字 |
| 扫描 PDF  | OCR + 实体抽取进 `llm_report.md`             |
| 聊天导出  | 识别 WhatsApp/WeChat 格式模式                |

对「图片和扫描件」用户体验提升明显。

---

### 10. 残骸报告 → 反向线索挖掘（中低收益，调查场景）

现有 extraction 只写报告。可以再加一步：

- 从报告中的 **人名、日期、项目名、邮箱**  
- 反向在 **未识别 byte 区** 搜索 UTF-16/UTF-8 字符串  
- 找到新的 text-like 区域再 carve

适合取证/调查，对普通误删恢复帮助较小。

---

## 不建议指望 AI 的事

| 场景                              | 原因                              |
| --------------------------------- | --------------------------------- |
| 完全格式化（zero-fill）           | 数据已物理覆盖，AI 无法无中生有   |
| 大二进制碎片化（视频、VM 镜像）   | 语义重组无效，要靠 ext4/NTFS 簇链 |
| 纯靠 LLM 猜 JPEG/MP4 二进制中间段 | 幻觉风险高，文件更大更不可信      |
| 替代 L1/L2 MFT 解析               | 有元数据时应优先确定性算法        |

**AI 最适合处理「已经有字节，但结构/语义不完整」的情况。**

---

## 建议落地优先级（若要做下一版）

```text
P0（最快提高有效成功率）
  ├── carve 后 AI 质量打分 + 过滤假阳性
  ├── 类型纠错（先判类型再命名，修双扩展名）
  └── reassembly 加类型约束 + 边界匹配

P1（扩大发现面）
  ├── text-like 区域扫描 + LLM 分类/聚类
  └── Layer 2 flat 文件路径猜测

P2（体验与大规模）
  ├── 智能分诊（按场景选 layer，控制 LLM 成本）
  ├── 多模态命名/OCR（图片、扫描 PDF）
  └── 跨层去重、最佳副本选择
```

---

## 和 32GB U 盘实测的关系

若你接下来做实体测试，建议：

1. **先 `--auto` scan**，不要直接 L3 + 全量 LLM  
2. 若主要是误删/快格 → 重点加强 **L1/L2 + 路径 AI**，比 L3 更有用  
3. 若索引全毁 → 优先做 **text-like 扫描 + carve 质量打分**，否则 LLM 只能给少量 magic 文件改名  

---

如果你打算往代码里加，我建议从 **P0 三项** 开始：改动集中在 `baize-llm` pipeline，对现有 CLI 兼容性好，harness 也能立刻验证。你想先做哪一块（打分过滤 / 文本发现 / 重组修复）？我可以直接帮你设计接口和实现方案。
