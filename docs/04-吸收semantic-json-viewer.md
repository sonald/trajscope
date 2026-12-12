# TrajScope 轨迹镜 · 从 semantic-json-viewer 吸收什么

日期：2026-12-11
对象：[sonald/llm-tools](https://github.com/sonald/llm-tools) 里的 `tools/semantic-json-viewer`（下称 SJV）。该目录最后一次提交是 `15389d8`，2026-09-28。
状态：已确认（2026-12-12）。复用方式定为**复制**（§7）；§6 列的影响已合并进 01 和 02，03 中阅读器相关的部分写进了新的会话阅读器设计。

置信度标记沿用 00：✅ 实测、🔍 读过源码、📄 来自文档、💭 推断。

---

## 0. 结论

1. **两个项目分工互补，重叠很少。** SJV 定位为“阅读器，不是工作台”，负责把一份 JSON 或 JSONL 无损、分层、按语义展示出来。它在文档里明确不做的几件事，正是 TrajScope 的主体：组装会话、聚合、查询语言、标注、奖励分析。🔍📄
2. **SJV 补上的是 TrajScope 在 step 以下缺的那一层。** TrajScope 的数据模型 TSM 只细到 step 加 `payload_ref`，payload 内部怎么拆、怎么渲染、原文怎么定位，之前没有设计。SJV 处理的正是这一层：两种递归叠在一起（§1），既要能下钻，又要能回到源字节。
3. **核心能直接当 crate 用。** 我把 SJV 的 14 个核心模块原样复制出来（未改一行），只依赖 `serde` 和 `dom_query`，在 Linux 上通过了 211/211 个测试。在本机 Claude Code 会话（46.7k 条）上，建索引、按条打开、字符串检测都正常，也够快（§2）。✅
4. **吸收分三种方式。**
   - **直接用代码**：span 保留解析器、字符串语义检测、JSONL 索引和条目状态、条目内搜索和逐条导航搜索。
   - **照规则重写**：对话格式判别、事件流字段族、渲染安全、IPC 与内存预算。
   - **只借行为**：阅读器交互约定（SJV 在最新提交 `15389d8` 里已经实现）、测量纪律、“判断可解释”。
5. **不吸收的部分**：
   - Tauri 的 IPC 层（`ipc.rs`，11,923 行）；
   - TypeScript 前端代码；
   - 用整文档 arena 做 ingest：100 MiB 的 JSON 解析后要占约 739 MiB 内存。
6. **复用方式已定：复制。** TrajScope 是独立应用，SJV 的核心模块复制进 TrajScope 自己维护（§7）。

---

## 1. 为什么契合：轨迹是两种递归叠在一起

SJV 的文档把 JSON 里的嵌套分成两种：

- **结构递归**：对象套对象。例如 会话 → 消息 → 内容块 → 工具调用 → 参数。
- **编码递归**：字符串里装着 JSON。例如 `"{\"path\": …}"` 先解码成 JSON，里面的字段又可能是 Markdown 或代码。

轨迹数据两种递归都有，而且不同来源偏重不同：

```
TrajScope 负责                          SJV 负责（step 以下）
Source → Trajectory → Step ─payload_ref─▶ payload 字节
                                          ├ 结构递归：message → content[] → tool_use → input → command
                                          └ 编码递归：function.arguments = "{\"patch\":\"```diff …\"}"
                                                        → JSON → patch 字段 → Markdown / Code
```

- **Claude Code 一类本地会话**：结构递归为主。`tool_use.input` 本身就是对象，里面的长字符串多半是代码、命令或 Markdown。
- **OpenAI 风格的 HF 数据集**：编码递归是主路径。`tool_calls[].function.arguments` 按 OpenAI 的约定是一个 JSON 字符串📄，必须先解码一层才能看。HF 数据里的 `json_string` 列也一样。

SJV 的三条原则可以直接搬过来，作为 TrajScope 阅读器的约束：

- **随时可回到原文**：原文从源字节读，不能重新序列化。
- **无损**：重复键、大整数、带指数的数字都按原写法保留。
- **渐进增强**：识别不了就退回到能读的形态，不能显示空白。

---

## 2. 实测（2026-12-11）

### 2.1 能否抽出来

| 项 | 结果 | 证据 |
|---|---|---|
| 依赖 | 14 个核心模块只依赖 `serde` 和 `dom_query 0.27`（后者用于 HTML 清洗和检测）。只有 `ipc.rs` 和 `lib.rs` 依赖 Tauri | 🔍 |
| 唯一耦合 | `html_sanitizer.rs` 里有一个测试引用了 `crate::ipc::HtmlPreviewDto`；spike 里用一个只在测试时编译的替身解决 | ✅ |
| 测试 | `cargo test --release` 211 passed、0 failed。SJV 共有 328 个 `#[test]`，其中 117 个在 `ipc.rs`，这次没跑 | ✅ |
| 平台 | rustc 1.99.1，Linux x86_64。SJV 自己的文档把 Linux 标为“未验证”，这次算补了一部分 | ✅ |
| 复现 | `spike/sjv-core-extract/`，用 `setup.sh` 按 SHA 取回源码再拼装。复制件与上游逐个 `diff` 一致 | ✅ |

### 2.2 JSONL 索引与条目状态（本机 Claude Code 会话）

`probe` 只读 `~/.claude/projects/**/*.jsonl`，只打印计数和耗时。条件：页缓存是热的，连跑 3 次（波动在 2% 以内），单线程按文件顺序处理。

| 指标 | 值 |
|---|---|
| 规模 | 141 个文件，475 MB，46,707 条。文件中位数 0.93 MB，最大 42 MB |
| 条目状态 | 46,707 条全部 Valid：坏 JSON 0、坏 UTF-8 0、Oversized 0。最大一条 2.6 MB，远低于 16 MiB 的 Oversized 线 |
| 建索引（找行边界 + 事件流采样） | 每文件 p50 4.3 ms、p95 16.7 ms、最大 29 ms；全部合计 0.86 s |
| `select_entry`（seek + 解析一条） | n=2,977：p50 22 µs、p95 约 165 µs、最大 1.75 ms |

和 00 里 DuckDB 的骨架提取（454 MB 用 0.89 s，8 线程）不能直接比，两者做的事不同。DuckDB 是抽列再写 Parquet，SJV 只找行边界，按需解析单条。两者正好分工：DuckDB 负责批量 ingest，SJV 负责打开就能读、按条精确定位。

SJV 自己在 macOS 上的基线📄，用来补本机没测的大文件场景：

- 1 GiB / 420 万行的 JSONL：前 20 条约 0.5 ms 出来，建完索引约 0.8 s，seek p50 约 50 µs，索引占 96 MiB；
- 1 万条消息的对话：打开 13 ms，翻第一页 11 µs。

### 2.3 事件流提示（Event Stream Hint）

130 个文件判为事件流，11 个判为否。逐个查了那 11 个：10 个是空文件（0 条），1 个只有 6 条（type 100%，时间戳 83%，分组字段 83%）。所以**有内容的文件几乎全部能认出来**✅。

它的局限🔍：

- 只看前 200 条（最多 8 MiB）；
- 只看顶层键。

所以它适合当嗅探的回退信号，不能代替各格式的专门识别。

### 2.4 字符串语义检测（`semantic_detection::detect`）

`detect` 是纯函数，签名是 `detect(decoded: &str, key: Option<&str>, budget)`，不需要打开文档会话🔍。所以任何来源的字符串都能直接用它，包括 SQLite 的 TEXT 列和 Parquet 的单元格。

`detect` 探针对每条记录里 ≥256 B 的字符串调用一次（共 48,007 个），并按位置分类计数。

**分类规则**：

- 沿祖先链往上找，按以下顺序归类：
  1. 在 `tool_result` 块里；
  2. 在 `tool_use` 块里；
  3. 在顶层 `toolUseResult` 下；
  4. 最近的 `text` 或 `thinking` 块。
- `thinking` 块里的 `signature` 单列。
- 都不在的，按顶层键归类。

| 位置 | 数量 | 代码 | Markdown | HTML | 嵌套 JSON | 纯文本 |
|---|---:|---:|---:|---:|---:|---:|
| `tool_use.input`（工具参数） | 4,897 | 30.5% | 17.3% | 0.8% | 0.2% | 51.2% |
| `tool_result` | 6,617 | 24.6% | 18.4% | 0.9% | 0.6% | 55.4% |
| `toolUseResult`（Claude Code 的结构化结果） | 4,148 | 23.6% | 21.9% | 0.9% | 0.7% | 52.9% |
| `text` 块（不在工具结果里） | 872 | 5.4% | 58.3% | 11.8% | 0.2% | 24.3% |
| `thinking` 正文 | 147 | 0 | 0 | 0 | 0 | 100% |
| `thinking.signature` | 6,813 | 0 | 0 | 0 | 0 | 100% |
| 顶层 `wireToolInputs` | 4,637 | 29.4% | 16.7% | 0.9% | 0.2% | 52.8% |
| 顶层 `attachment` | 14,680 | 0.1% | 23.1% | 0.8% | 0 | 76.0% |
| 顶层 `rendered` / `renderedInHumanTurn` | 1,826 | 1.8% | 20.9% | 66.7% | 0 | 10.7% |
| 其他顶层键（`shape`、`message` 字符串正文、`lastPrompt`、`content`、`origin`） | 3,370 | 0.6% | 23.1% | 9.1% | 0 | 67.3% |

单次检测耗时：p50 0.8 µs，p95 14 µs，最大 0.71 ms。数据在持续增长，这一轮比 §2.2 多了几十条。

怎么理解这张表：

- **工具参数和结果里，约四成能按代码或 Markdown 渲染。** 这正是阅读器“步骤详情”里最需要分类渲染的部分。
- **嵌套 JSON 在 Claude Code 里很少**，因为工具参数本来就是对象。到了 OpenAI 风格的数据集，它会变成主路径（见 §1）。
- **签名不该进入内容检测。** `signature` 这类不透明字符串应由 schema 层（B3）直接标为不透明，不要交给内容启发去猜。
- **这里只看了分布，没有核对准确率**（没有人工标注）。
  - `text` 块有 11.8% 被判成 HTML，`rendered` 有约三分之二，进开发前要抽样核对。
  - 在 TrajScope 里，误判的代价不在阅读器预览，因为 GPUI 和 TUI 都不渲染 HTML（E3）。代价在两处：一是选错高亮器，例如 Markdown 被当成 HTML 源码显示；二是导出 HTML 报告时走了 HTML 路径（A6）。
  - SJV 的 spec 定了检测质量的后续目标（Markdown 召回率 ≥70%、嵌套 JSON ≥95%、代码 ≥60%、HTML ≥80%），并注明“不阻塞 v0.1”，也就是还没测📄。TrajScope 可以用自己的数据建一套标注集，两边共用。

---

## 3. 吸收清单

列的含义：

- **复用方式**：crate（直接依赖代码）、规则（按 SJV 的规则和阈值重写）、行为（交互约定，前端各自实现）。
- **适用来源**：见 §5。
- **优先级**：沿用 01 的 P0–P2。

### 3.1 核心 crate（直接用代码）

| # | SJV 能力（模块） | 放进 TrajScope 哪里 | 复用方式 | 优先级 | 证据 |
|---|---|---|---|---|---|
| A1 | **span 保留解析器**（`json.rs`）。每个节点都有 NodeId 和字节区间 `[start, end)`；重复键按 `value#1` / `value#2` 保留；大整数和指数保留原写法；长字符串用解码检查点分块读。不用 `serde_json::Value` 做真值 | 让 `payload_ref` 定位到字段：`pointer`（JSON Pointer）解析到节点的 span。阅读器“原文”视图可以做成 树 + 原文 + 检查器（路径、行、字节区间）。“复制原文”拷贝的是源字节切片。注意：SJV 只有“节点 → 路径”（`tree.rs` 的 `path()`），没有“路径 → 节点”，JSON Pointer 的解析要 TrajScope 自己写（沿 `ChildLocator` 逐级查找，代码量很小） | crate | P0 | ✅ 测试；`select_entry` 实测；🔍 路径解析 |
| A2 | **字符串语义检测**（`semantic_detection.rs`）。结果是 纯文本 / Markdown / 代码 / HTML / 嵌套 JSON 五类；嵌套 JSON 有预算：默认 5 层、最多 10 层、每层 2 MiB、整条链 8 MiB；纯文本会带上原因（超限、解析失败、回退） | 阅读器里每个长字符串字段（工具参数、结果、消息正文）的默认渲染 | crate | P0 | ✅ §2.4 |
| A3 | **JSONL 索引与会话**（`jsonl_index` / `jsonl_session`）。400 万条或 128 MiB 以内用稠密索引，超过后改为步长为 2 的幂的稀疏索引；按 64 MiB 窗口读并调 `fadvise(DONTNEED)`；索引还没建完就先出前 20 条 | ING-6 拖入任意 JSONL 即可读；“原文”视图按行定位；HF 上的大 jsonl 和 prime-rl stream 可以边建索引边看 | crate | P0 | ✅ §2.2 |
| A4 | **条目状态模型**（`jsonl_entry.rs`）。每条是 Valid、InvalidJson、InvalidUtf8（附有损文本 + Hex 视图）或 Oversized（只读头尾各 64 KiB）；抽样坏行超过 20% 时给文件级警告 | 替换 02 §4 的“坏行跳过并计数”：坏行在步骤列表里占位显示，原文可查。正在写入的会话最后半行显示为 InvalidJson，不会被丢掉 | crate | P1 | ✅ |
| A5 | **文件路由 + 事件流字段族**（`file_route` / `event_hint`）。`.json` 走文档或集合模式，`.jsonl` / `.ndjson` 走逐条模式；扩展名不明的文件：≤128 MiB 先试整体解析，更大的抽样 200 行或 8 MiB，有效行 ≥90% 才判为 JSONL | `Adapter::sniff()` 全部失败后的通用回退，再进入映射编辑器 | crate | P1 | event_hint ✅ §2.3；file_route 只跑了单元测试，探针没有经过它 |
| A6 | **HTML 清洗**（`html_sanitizer.rs`，基于 `dom_query`） | 导出和分享 HTML 报告时，嵌进去的工具输出要先清洗（F-EXP）。GPUI 没有 WebView，阅读器里不直接渲染 HTML，见 E3 | crate | P2 | ✅ 测试 |

### 3.2 照规则重写，或小改上游后调用

| # | SJV 规则 | 放进 TrajScope 哪里 | 优先级 | 证据 |
|---|---|---|---|---|
| B1 | **对话格式判别**（`conversation.rs`）。先看判别字段：OpenAI 认 `tool_calls`、`function_call`、developer / tool 角色；Anthropic 认 text / thinking / redacted_thinking / tool_use / tool_result 块和顶层 `system`；通用格式要求 80% 的元素有 role/from + content/value，角色名归一（human / gpt / bot / model）。混合格式退回通用；认不出的块保留为 UnknownBlock；依赖字段重复时判为 Ambiguous 并回退 | `hf_mapped` 自动猜 openai_messages、sharegpt、anthropic_blocks 三种预设，猜不准就进映射编辑器 | P1 | 🔍 |
| B1′ | B1 的限制：公开入口 `detect_candidate` / `candidate_array` 只接受“消息数组”，而块解析函数（`anthropic_content_block`、`openai_content_block`、`openai_tool_call`）都是私有的 | 因为采用复制，直接在 TrajScope 的副本里把这几个块解析函数改成 `pub`，供 Claude Code、pi 这类一行一事件的会话使用 | — | 🔍 |
| B2 | **事件流字段族**。事件类型：type / event / event_type / kind；时间戳：timestamp / time / ts / created_at；分组：session_id / trace_id / run_id / conversation_id / request_id / case_id；序号：seq / sequence / step / index。另有一套命中阈值 | `mapping.toml` 自动猜列名；按分组字段组装轨迹（SJV 故意不做的那一步，正是 TrajScope 要做的） | P1 | 🔍 |
| B3 | **检测优先级**：用户指定 > schema 字段语义 > 解析器确认的类型 > 键和路径上下文 > 内容启发 > 纯文本。“按 schema 渲染”和“按内容猜测”在界面上分开标示；用户可以用“渲染为…”（Render As）覆盖 | TrajScope 的适配器知道字段语义，SJV 没有这一层。例如 Bash 的 `input.command` 是 shell，Edit 的 `old_string` / `new_string` 应该并排做 diff。这些规则放在第二优先级，内容启发只做兜底 | P0 | 🔍📄 |
| B4 | **渲染阈值**：超过 2 MiB 的 Markdown 不自动渲染；代码高亮上限 1 MiB 或 2 万行；HTML 预览上限 512 KiB；超出就退回纯文本加分块读取 | 阅读器配置的默认值。本机 tool_result 的 p99 是 533 KB、最大 2.6 MB，绝大多数都在阈值内 | P1 | 📄 |

### 3.3 阅读器交互（只借行为，两端各自实现）

> 2026-12-12：03 已改为 v0.2（单条会话阅读器），下表"落到 TrajScope"一列说的是 v0.1 的位置；C1–C7 在 v0.2 里的落点见 [03 §8](03-UIUX方案.md)。

C1–C6 来自 SJV 的 UX 重构方案，方案的审查基线是 `2a80ed6`。这些约定已经在最新提交 `15389d8` 里实现🔍，该提交新增了：

- `generic-reader.ts`；
- `document-outline.ts`；
- 638 行的 `test-ux-redesign-ui.mjs`。

提交说明里写着“切换视图时保留阅读范围、明确字段详情和复制操作、搜索范围和原文位置如实显示”。代码里没有用 ReaderScope / FocusTarget 这两个名字，它们是方案文档里的术语。

| # | SJV 约定 | 放进 TrajScope 哪里 | 优先级 | 证据 |
|---|---|---|---|---|
| C1 | **每个字段有三种表示**：渲染后 / 解码后的源文本 / 原始字面量；嵌套 JSON 另有“解析后” | 03 §1.1 侧栏“步骤详情”里，每个字段都能切换 | P0 | 📄 spec 的 Content Viewer 一节 |
| C2 | **复制约定**：“复制原文”和“复制 JSON 子树”都拷源字节切片；“复制解码值”只对标量开放；“复制解析后 JSON”只对嵌套 JSON 开放 | 03 的“复制原文”按钮扩成一个菜单，语义照搬 | P0 | 📄 spec；🔍 `15389d8` |
| C3 | **阅读范围（ReaderScope）和焦点（FocusTarget）分开管理**：切换视图时焦点不丢 | 对话 / 步骤 / 时间线 / 原文 四个视图（快捷键 `1 2 3 4`）之间切换，保持当前 step 和字段的焦点 | P0 | 📄 方案 UX-04、UX-05；🔍 `15389d8` |
| C4 | **“未识别 ≠ 无内容”**：认不出的结构，退回通用的树形阅读器 | 适配器遇到未知 `type`，步骤显示为通用树，不显示成空白（对应 02 §4 的 `kind=unknown`） | P0 | 📄 方案；🔍 `generic-reader.ts` |
| C5 | **给人看用“第 N 条”（从 1 开始），JSON 路径用 `[N-1]`（从 0 开始）**，两者不混用 | 步骤序号 `seq` 和 JSON Pointer 的显示 | P1 | 📄 方案；`navigation-search.md` |
| C6 | 统一的前进 / 后退历史（跨文件、跨视图）；右侧面板按需出现 | 从统计数字下钻到原文，再一路退回来 | P1 | 📄 方案；🔍 `15389d8`（恢复历史） |
| C7 | **判断要可解释**：给出命中的信号，不给未校准的百分比 | 检测器和 LLM 判定列都显示证据。**冲突**：D-tui 画板里写着“LLM 提名：改测试绕过 · 置信 0.92”。两种改法：要么换成证据（如“改了 tests/ 下 2 个文件 + 加了 pytest.skip”），要么换成已校准的分数并注明校准集 | P1 | 📄 vision、spec 的设计原则 |

### 3.4 搜索（条目内搜索和逐条导航搜索可以直接用代码）

| # | SJV 约定 | 放进 TrajScope 哪里 | 复用方式 | 优先级 | 证据 |
|---|---|---|---|---|---|
| D1 | **默认搜解码后的文本**（`你好` 能命中源文件里写成 `\u4f60\u597d` 的转义），可以切换到搜原始字节 | tantivy 索引存解码后的文本；单条 payload 内的查找直接调 `search::search(&ParsedJson, SearchRequest)`（用 `SearchRequest::decoded` / `raw` 构造请求）。上限：查询 4096 B，每页 50 个命中，每页扫描 8 MiB | crate | P1 | ✅ 测试；📄 |
| D2 | **记录级导航搜索**：<br>• 可以高亮全部，也可以只看命中；<br>• 命中后仍显示原编号；<br>• 区分“未扫描”和“无命中”；<br>• 按 8 MiB 分片协作执行，可以取消；<br>• 最多记 2,097,152 个命中，到上限时明确标出“部分结果” | 用在没有建全文索引的场景：快速打开的单个文件、索引还在建的时候、远端数据集还没下载的部分。也用于在一条轨迹内部查找。代码入口是 `navigation_search::Pattern` / `StreamMatcher` 加 `JsonlSession::navigation_entry_matches` | crate（取消、分片调度和“部分结果”的界面要自己做） | P1 | ✅ 测试；📄 `navigation-search.md` |
| D3 | 搜索范围默认取当前可见范围（当前文件、当前条目或当前子树） | 阅读器里的 `/` 搜索 | 行为 | P2 | 📄 |

### 3.5 安全

| # | 约定 | 放进 TrajScope 哪里 | 优先级 | 证据 |
|---|---|---|---|---|
| E1 | SJV 的渲染安全：<br>• HTML 先清洗，再放进 sandbox iframe，配严格的 CSP；<br>• 不加载远程图片；<br>• Markdown 链接只显示文字；<br>• 不执行任何代码；<br>• 每个渲染器都有大小、深度、DOM 节点数和时间上限，超限退回纯文本 | 02 §10 加一条“渲染安全”。工具输出里有抓下来的网页、用户仓库里的文件，都属于不可信内容 | P0 | 📄 spec；🔍 `html_sanitizer.rs` |
| E2 | **TrajScope 自己要加的**：TUI 必须过滤 ANSI 和 OSC 转义序列。OSC 52 能写剪贴板，OSC 8 是超链接，还有清屏、改标题等。工具输出里大量带 ANSI 颜色。SJV 跑在 WebView 里，不需要这一条；TUI 必须有 | TUI 的单元格和正文渲染 | P0 | 💭 |
| E3 | GPUI 没有 WebView：HTML 按源码高亮显示；Markdown 用原生方式渲染，链接默认不可点 | 02 §8.1 | P1 | 💭 |

### 3.6 协议和内存预算

| # | SJV 约定 | 放进 TrajScope 哪里 | 优先级 | 证据 |
|---|---|---|---|---|
| F1 | 每次 IPC 响应 ≤1 MiB；文本块 ≤256 KiB；分页大小为条目、集合、子节点各 200 个，对话块 100 个 | 02 §7.2 线协议。TUI 按视口取数据本来就是 KB 级；大字段按块读，不一次塞进一帧 | P1 | 📄 spec §8 |
| F2 | 内存：核心 LRU 64 MiB，前端投影预算 32 MiB，正文缓存 32 MiB，HTML 预览 16 MiB。**导航状态和可淘汰的缓存分开记账** | 02 §9 性能预算。GPUI 和 TUI 各自的缓存上限 | P1 | 📄 spec |
| F3 | 对话分页保留 16 个游标检查点，翻页时从最近的检查点重新扫 | 上万步的长轨迹在阅读器里分页 | P2 | 📄 `support-matrix.md` |

### 3.7 测量和测试纪律

| # | SJV 做法 | 放进 TrajScope 哪里 | 证据 |
|---|---|---|---|
| G1 | 测试数据用 fixture 生成器产生，并记录 SHA-256，真实数据不进仓库 | 02 §11 适配器测试 | ✅ 3 个测试调用 `fixtures/*.mjs` 生成样本，本次跑通 |
| G2 | 性能测法：每项跑 5 次、每次新开进程，取中位数和 p95；冷缓存、热缓存分开报；应用自己占的内存和文件页缓存分开算 | 02 §9 的预算要按这个方法测 | 📄 `performance-baseline.md` |
| G3 | 记账：“未测 ≠ 通过”，每个门槛标明测过没有 | 和 00、spike 里的置信度标记合并成一套 | 📄 |
| G4 | 模糊测试：截断行、坏 UTF-8、超大条目、深层嵌套 | 02 §11 | 📄 spec |

---

## 4. 不吸收

| 内容 | 原因 |
|---|---|
| `ipc.rs`（11,923 行，Tauri 命令和 DTO） | TrajScope 的服务层是进程内的 Service API 加 NDJSON JSON-RPC。只借预算数字（F1、F2） |
| TypeScript 前端（content-viewer 3,856 行、conversation-view 2,505 行等） | GPUI 用 Rust 写，TUI 用 vercel tui，两边都要重新实现，只借行为（§3.3） |
| 用整文档 arena 做 ingest | 100 MiB 的 JSON 解析后占约 739 MiB（约 7 倍）📄。批量 ingest 走 DuckDB 或流式抽骨架；SJV 的解析器只用于单条 payload（单条一般在几 MB 以内） |
| “不组装会话”这条边界 | 这对 SJV 是正确的取舍。TrajScope 恰好要组装会话，这部分得自己做 |
| 多行美化格式的 JSONL、拼接 JSON、RFC 7464 | SJV 不支持，TrajScope 也不需要（轨迹数据基本没有这几种） |

---

## 5. 按数据源看适用范围

先定义“原文 = 源字节”在不同存储里指什么，否则 A1 和 C2 的语义会不清楚。

这张表是按存储形态推断的适用性💭。只有 Claude Code 实测过（§2），其余来源本机没有数据或没有跑。

| 来源 | 存储 | A1 解析器 | A2 检测 | A3 JSONL 索引 | “原文”指什么 |
|---|---|---|---|---|---|
| Claude Code、pi、Copilot CLI、Qwen Code、Kimi Code | 明文 JSONL | 适用 | 适用 | 适用 | 源文件的字节区间（file, offset, len） |
| Gemini CLI | JSONL，带 `$set` / `$patch` / `$rewindTo` | 适用 | 适用 | 只到行级 | 源字节是操作记录。重放后的当前状态没有源字节，界面上标“派生” |
| Codex | `.jsonl.zst` 加 SQLite 索引 | 适用 | 适用 | 不适用：要先解压，或做可随机读的 zstd | 解压后数据流里的偏移（`codec=zstd`）。也可以用 `thread_turns.rollout_byte_offset` 按回合定位 |
| opencode、Goose、Crush、Cline SDK | SQLite | 适用（TEXT 列里的 JSON） | 适用 | 不适用 | (table, rowid, column) 这一格的值 |
| Amp、Cline 旧版、Gemini 旧格式 | 整个文件是一个 JSON | 适用（文档模式；文件一般不大） | 适用 | 不适用 | 文件的字节区间 |
| OpenHands | 每个事件一个 JSON 文件 | 适用 | 适用 | 不适用 | 单个文件 |
| HF Parquet | `json_string` 列 | 适用 | 适用 | 不适用 | 单元格的逻辑值，不是 Parquet 页里的字节。`store=remote` 时指本地缓存行组里的那一格 |
| HF jsonl、prime-rl stream | JSONL | 适用 | 适用 | 适用 | 源字节；远端数据指缓存后的本地副本 |

可以看出，A1 和 A2 对所有来源都有用，A3 只覆盖明文 JSONL，大约一半的来源。

---

## 6. 对 01–03 的影响（已合并，2026-12-12）

- **01 需求**
  - ING-6：嗅探失败后，先用 A5 做通用回退，再进映射编辑器。
  - RDR-2：“原文”视图细化为 树 + 原文 + 检查器，并采用复制约定（C2）。
  - 新增 RDR 条目：字段级渲染，包括三种表示（C1）、“渲染为…”、嵌套 JSON 下钻。
  - FTS：加上解码 / 原始两种搜索，区分“未扫描”和“无命中”。
- **02 架构**
  - §2.1：增加 `tscope-payload` crate（或直接依赖 `sjv-core`），负责 payload 解析、检测和渲染决策。
  - §3.3：把 `payload_ref.pointer` 定义为 JSON Pointer，解析结果是节点的 span。
  - §4：坏行处理改为条目状态（A4）。
  - §7.2：加上 F1 的上限。
  - §9：加上 F2 的预算和 G2 的测法。
  - §10：加上 E1 和 E2。
  - §11：加上 G1 和 G4。
- **03 UI/UX**
  - §1.1：侧栏“步骤详情”加三种表示切换、“渲染为…”、复制菜单。
  - 方案 D：把“置信 0.92”改成证据（C7）。v0.1 方案 D 已搁置；C7 在 03 v0.2 §5.4 落实（每条判断给依据，不给百分比）。

---

## 7. 已决定：复制进 TrajScope（2026-12-12）

TrajScope 是独立应用，不和 SJV 共享 crate，也不依赖 llm-tools。

**做法**：

- 把 14 个模块复制到 `crates/tscope-payload/src/sjv/`，原样保留 SJV 的 211 个测试和 `fixtures/` 里的生成器。
- 在 `crates/tscope-payload/UPSTREAM.md` 记录：来源 `sonald/llm-tools` 的 `tools/semantic-json-viewer/src-tauri/src/`，提交 `15389d8`，以及每一处本地改动。
- 复制以后两边各自演进，不承诺同步。SJV 后来修的 bug，按需对照 `UPSTREAM.md` 手动搬。
- llm-tools 仓库里没有 LICENSE 文件。两边作者相同，复制本身不涉及许可问题；保留来源说明是为了以后能追溯。

**复制后的本地改动（预计）**：

1. 删掉 `html_sanitizer` 测试对 `ipc::HtmlPreviewDto` 的引用，改用本地结构体。
2. 把 `anthropic_content_block`、`openai_content_block`、`openai_tool_call` 改成 `pub`（B1′）。
3. 加上“JSON Pointer → 节点”的解析（A1）。
4. 给 `semantic_detection` 补测试和标注集（§2.4）。它现在只有 7 个测试，是最薄的一块。

`dom_query` 照留。`semantic_detection` 判断 HTML 时也要用它，所以不做 feature 开关。

**放弃的方案**：在 llm-tools 里抽出共享的 `sjv-core` crate。好处是修一处 bug 两边受益，但会把两个项目的发布节奏绑在一起，和“独立应用”的定位冲突。

---

## 8. 风险和没验证的部分

- SJV 的性能门槛只在 macOS 上测过。Linux 上只有本次的 211 个测试和本机探针（热缓存、单个文件最大 42 MB）；没有测冷缓存和 GB 级的单个文件。
- `ipc.rs` 里的 117 个测试没跑。从测试名看，主要测对话分块、嵌套 JSON、原文和复制、搜索范围，以及文件变化后旧会话的拒绝和修订校验。TrajScope 不用这一层的代码，但 C2、D2、F1、F2 的行为约定就是在这一层落实的，照搬约定时这些测试可以当验收清单用。
- 检测启发式的准确率没有核对（§2.4），需要抽样标注，尤其是被判成 HTML 的那部分。
- 不支持 zstd，Codex 需要另外处理（§5）。
- 对话判别不处理一行一事件的会话（B1′）。
- SJV 没有“路径 → 节点”的解析，`payload_ref.pointer` 的解析要自己写（A1，§7 改动 3）。
- 复制以后 SJV 上游的修复不会自动进来，要按 `UPSTREAM.md` 手动对照。
- 事件流提示只看前 200 条，只看顶层键（§2.3）。
- 本机数据只有 Claude Code 一种格式，pi、opencode 等格式下的表现靠读源码推断，没有实测。
