# TrajScope 轨迹镜

一个用来**查看、查找、分析、统计** agent 轨迹的原生应用。当前处于**设计阶段**：已有调研、需求、架构、UI/UX 方案、三个技术验证，还没有产品代码。

- **数据来源**：
  - coding agent 的本地会话：Claude Code、Codex、pi、opencode 首批支持，其余十几种 harness 排在后面；
  - HuggingFace 上的开源 RL / agent 轨迹数据集：调研梳理并复核了 44 个，首批 14 个做成预设；
  - RL 训练框架的 rollout 日志：首批 prime-rl、verifiers、verl、TRL。
- **两个前端，共用一个 Rust 核心**：
  - 桌面版：GPUI（GPUI Kit），支持 macOS 和 Linux；
  - 终端版：vercel-labs/tui，用 scriptc 编译成原生可执行文件。
- **设计原则**：厚核心、薄皮肤。数据、查询、分析、ViewModel 都在核心里，两个前端只负责画。

## 文档

| 文档 | 内容 |
|---|---|
| [docs/00-调研报告.md](docs/00-调研报告.md) | 综合稿：本机数据盘点、各 harness 存储格式、HF 与 RL 数据、现有工具格局、技术栈、调研如何推出设计决定；全文带置信度标记 |
| [docs/01-需求分析.md](docs/01-需求分析.md) | 首要用户（开发者、研究员）和其他角色的具体问题；角色 × 层级矩阵；功能需求（含 LLM）、非功能需求、创新点、MVP 范围 |
| [docs/02-架构设计.md](docs/02-架构设计.md) | 设计约束、统一数据模型 TSM、适配器、存储、查询语言 TQL、分析与检测器、服务层与协议、两个前端、性能预算、隐私、测试、里程碑、风险 |
| [docs/03-UIUX方案.md](docs/03-UIUX方案.md) | v0.3：§12 是从主页开始的完整链路和新样式（密度上限、浅色）；§0–§11 是 v0.2 的单条会话阅读器规则。目录 / 对话 / 详情三栏，概览 / 对话 / 改动 / 时间线 / 原文五个标签页；回合内分段、"值得看的地方"、时间计算的规则；Claude Code、pi 和带评分的 RL 轨迹；终端版和快捷键；LLM 放在哪 |
| [docs/archive/03-v0.1-方案A-D.md](docs/archive/03-v0.1-方案A-D.md) | v0.1 的四个方案 A–D，2026-12-12 搁置，原文照存 |
| [docs/04-吸收semantic-json-viewer.md](docs/04-吸收semantic-json-viewer.md) | 从 llm-tools 的 semantic-json-viewer 吸收什么：payload 解析、字符串语义渲染、JSONL 索引、阅读器交互、搜索、安全、预算；含 Linux 实测；已定为复制进 `crates/tscope-payload` |
| [docs/05-实现计划.md](docs/05-实现计划.md) | 实现计划：P0 准备和 M1–M6，每个工作包写明改哪里、依赖、对应的需求和画板、验收命令、大小；画板和 MVP 各项的对照；测试和基准；风险；先做哪一端待你定 |
| [docs/research/](docs/research/) | 子代理的原始调研报告，保留全部链接和细节 |

## 设计画布

全部样稿在一张画布上（只有你能看到）：<https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv>。画布分三页：

**"v0.3 完整链路"页**（现行，见 03 §12。样式改松了，默认浅色；画板里的行和按钮可以在播放模式里点着走）

| 画板 | 内容 |
|---|---|
| [Flow-Map](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Flow-Map) | 链路图：从主页开始到各个功能，灰色是还没画的 |
| [Look-compare](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Look-compare) | 同一个长回合：v0.2、v0.3 浅色、v0.3 深色并排 |
| [Home-first](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Home-first) | 第一次打开：找到的会话目录、索引进度 |
| [Home](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Home) | 主页：搜索、接着看、正在运行和最近的会话、数据集、这一周 |
| [Sessions](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Sessions) | 跨会话搜索"时区"，结果按会话分组，写明第几回合第几步 |
| [Stats](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Stats) | 统计：这一周按项目和日期的花费，上面是可以改的查询 |
| [Read-overview](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Read-overview) | 阅读器 · 概览 |
| [Read-convo](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Read-convo) | 阅读器 · 对话：长回合按轮折叠 |
| [Read-step](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Read-step) | 阅读器 · 选中一次失败的测试，右边是这一步的详情 |
| [Read-changes](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Read-changes) | 阅读器 · 改动：每段改动注明是哪一步改的 |
| [Read-timeline](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Read-timeline) | 阅读器 · 时间线：你、模型、工具、子代理四条泳道 |
| [Read-raw](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Read-raw) | 阅读器 · 原文：记录树、源文本、位置 |
| [Data-open](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Data-open) | 打开数据集：认出的格式、下载大小 |
| [Data-tasks](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Data-tasks) | 题目表：按"有对有错 / 全对 / 全错 / 未评测"筛 |
| [Data-group](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Data-group) | 一道题的 4 条采样并排，从第几步开始走岔 |
| [Data-rollout](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Data-rollout) | 读一条采样：选中一次被环境拒绝的编辑 |
| [Data-judge](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Data-judge) | 判定列：先在人工标过的几十条上校准，再对全部运行 |
| [Settings](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Settings) | 设置 · 模型：服务、地址、API key、默认模型 |
| [Ask-send](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Ask-send) | 发送前的清单：发什么、多少 token、多少钱、发给谁 |
| [Ask-answer](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Ask-answer) | 问这条会话：回答带步骤号 |


**"会话阅读器 v0.2"页**（规则仍然有效，画法已被 v0.3 取代）

| 画板 | 内容 |
|---|---|
| [Session-gpui](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Session-gpui) | 桌面版对话页：一条 Claude Code 会话的第 2 回合，选中失败的测试，右边是步骤详情 |
| [Overview-gpui](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Overview-gpui) | 桌面版概览页：做了什么、值得看的地方、改了哪些文件、时间花在哪、上下文、工具 |
| [Session-tui](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Session-tui) | 终端版，和 Session-gpui 同一状态 |
| [Fold-options](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Fold-options) | 一个回合 31 步怎么折叠：甲 按阶段分段 / 乙 逐条列出 / 丙 只看结果（已选甲） |
| [Pi-gpui](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Pi-gpui) | 一条 pi 会话：分叉卡片、换模型、命令当标题、编辑的前后对比 |
| [Rollout-gpui](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-Rollout-gpui) | 一条带评分的 RL 轨迹（虚构，套用 HF 样本里的模式）：一道题一个回合，目录按轮列出；同组一行；选中一次被环境拒绝的编辑 |
| [LongTurn-gpui](https://claude.ai/artifact/3FbYvc9MpgjKzzCVZLsETv#artboard-LongTurn-gpui) | 甲 + "轮"：64 步、19 段的长回合折成 7 轮，只展开最后一轮和点开的一轮；按 v 切成逐条 |

**"v0.1 搁置：方案 A–D"页**：Main（A）、A-tui、B-gpui、B-tui、C-gpui、C-tui、D-gpui、D-tui、Reader-gpui，原样保留。

样稿里的所有会话、数据集、数字都是**合成的**，不来自真实会话。样稿源码另存在 [design/canvas/](design/canvas/)；v0.2 的画板由 [design/gen/](design/gen/) 里的 Python 脚本生成（`python3 design/gen/session.py` 等），改数据后重跑即可。

## 技术验证（spike）

详见 [spike/README.md](spike/README.md)。

| spike | 结论 |
|---|---|
| `spike/scriptc-bridge` | scriptc 原生产物能通过 stdio 管道（NDJSON 1000 次往返 15 ms）和 Unix socket 连到外部进程；tui 和子进程能放在同一个程序里 → TUI 走 sidecar 连 Rust 核心 |
| `spike/duckdb-ingest` | 本机 454 MB Claude Code 会话，0.89 s 抽出骨架写成 1.61 MB 的 Parquet；骨架上的聚合查询各 ≤ 10 ms → 骨架与正文分开存 |
| `spike/sjv-core-extract` | semantic-json-viewer 的 14 个核心模块脱离 Tauri 编译，Linux 上 211/211 测试通过；本机 46.7k 条会话全部可读，按条打开 p50 22 µs → 这些模块复制进 TrajScope 的 payload 层（已定，见 04 §7 和 [其 README](spike/sjv-core-extract/README.md)） |

## 目录

```
trajscope/
  README.md
  docs/            调研、需求、架构、UI/UX
  docs/research/   原始调研报告
  docs/archive/    搁置的旧版本
  design/canvas/   画布样稿源码（.dc.html + canvas.json）
  design/gen/      画板的生成脚本（v0.2 在根目录，v0.3 在 v3/，样式在 v3/look.py）
  design/probes/   分段规则探测（只出计数）、HF 样本核对脚本
  design/samples/hf/  HF 上 RL 和评测数据集的样本行（每个数据集第 1 行）
  spike/           技术验证
  prototype/       （空，留给后续原型）
```

## 待决定

现在没有要你决定的。以后考虑：

1. **轨迹里的隐私数据怎么处理**：LLM 现在可以发所有内容；密钥、个人信息、别人的代码出现在轨迹里时怎么办，以后再定（02 §10.1）。
2. **主题**：浅色、深色之外，让用户换配色（03 §12.1）。

**已定**：

- **先做桌面版**（GPUI），再做终端版；GPUI 验证不过时再改（2026-12-12，见 05 §0）。代码推到 GitHub，用 Actions 跑 CI（05 §11）。
- LLM **可以发轨迹里的所有内容**，不限字段、不截断；第一次在某个项目里用时，仍先显示发什么、多少 token、多少钱、发给谁（2026-12-12，见 01 §4.9）。
- 样式：v0.3 的密度可以；**默认浅色，支持深色**，以后考虑支持主题（主题只换颜色和字体，不改布局和密度）（2026-12-12，见 03 §12.1、02 §8.3）。
- 名字沿用 **TrajScope / 轨迹镜**（2026-12-12）。
- LLM **走 API**：用你自己的 key，服务地址可以改（Anthropic，或 OpenAI 兼容的接口）；本地模型以后再说（2026-12-12，见 01 §4.9）。
- 主场景两个都是：开发者读本机会话，研究员读 HF 上的评测和 RL 轨迹。因此 HF 数据集的读取和题目列表提前到 MVP（2026-12-12，见 01 §7、05 M3）。
- 首要用户是**开发者和研究员**；产品经理、交互设计师降为次要（2026-12-12，见 01 §2.1）。
- **LLM 可以融入**：记录整理的内容是底线，模型写的另放、带标记、带步骤号，发送前先确认（2026-12-12，见 01 §4.9、03 §11）。
- 一个回合几十步的折叠方式：**甲（按阶段分段）**，长回合再按"轮"分组，键 `v` 切成逐条列出（2026-12-12，见 03 §4）。
- semantic-json-viewer 的核心模块**复制**进 `crates/tscope-payload/src/sjv/`，不做依赖（2026-12-12，见 04 §7）。
- v0.1 的 UI 方案 A–D 搁置，先把单条会话阅读做清楚；数据集的题目列表跟阅读器一起做，组对比和统计接着做（2026-12-12）。

## 已知局限

- 真正的 RL 训练 rollout 只看了很少：`OpenHands/CodeScout_Training_Rollouts` 前 24 行和一道题的 4 条采样；`sweagent/iter2-rl-rollouts` 只读了说明，轨迹本身没下载；verl、TRL 等框架自己落盘的 rollout 一条没看过。其余 HF 样本每个数据集只有第 1 行（12-11 取）。
- pi 和 opencode 的适配器设计依据文档和源码，**本机没有这两种数据，没有用真实文件验证**。pi 可以先用 HF 上的 `MaxDevv/real-pi-coding-agent-traces-sessions` 补验。
- HF 远程读取的耗时（367 s / 9.5 s）是调研代理经网络代理测的，只说明数量级。
- GPUI Kit 和 tui / scriptc 都在快速迭代，版本号以 2026-12-11 为准，实现时要重新核对。
