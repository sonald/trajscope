> 调研子代理原始报告（现有工具与角色需求），2026-12-11 生成。厂商功能为其文档/changelog 自述；论文与链接未逐条人工核实，引用前请点开确认。

# Agent 轨迹查看与分析工具调研（截至 2026-12-11）

说明：正文按记忆中的规则用中文写，工具名、功能名和 URL 保留英文。厂商功能大多来自 2026 年的官方 changelog 和文档，其中厂商自述的部分未经独立验证。标注"资料薄"或"状态未核实"的条目，我只写了亲眼读到的内容。

**结论先行：现有工具留下三个结构性空白，也就是我们的机会**
1. **没有 RL 原生工具。** 没有一个工具同时提供 GRPO 组内奖励分布、checkpoint 间同题对比、高奖励离群点审查队列。我找到的最接近的是 Relax 的 [Rollout Result Viewer](https://redai-infra.github.io/Relax/en/guide/rollout-result-viewer.html)（有 reward 和 group_index 字段）和教学工具 [UNIPO](https://arxiv.org/abs/2605.11549)。
2. **能读原始日志的工具不会分析，会分析的工具读不了原始日志。** 可观测性平台要靠 SDK/OTel 埋点，Laminar 也是通过插桩追踪 Claude Code/Codex。本地会话浏览器能直接读 `~/.claude`、`~/.codex`、`~/.pi`，但没有标注、分类法、对比和聚类。
3. **人类回合不是一等公民。** 中断、审批/拒绝、pushback、回滚目前只在论文里被测量（Anthropic 自主性研究、SWE-chat）。在产品里它们都只是普通的 user message。

---

## 1. 工具表

| 工具 | 是什么 | 亮点 | 对我们的缺口 |
|---|---|---|---|
| **Docent**（Transluce）[analysis plans](https://docs.transluce.org/analysis/analysis-plans)、[概念](https://docs.transluce.org/concepts/overview) | 托管的 agent-run 集合分析平台。数据模型是 Collection→AgentRun→Transcript(Group)，可挂任意 metadata | 用 DQL 做确定性查询，再接 LLM Reading 步骤，组成可缓存、可复现的 Analysis Plan，脚本由 Claude Code 插件生成。支持递归聚类。支持同一任务上"失败 vs 成功"配对：逐对解释、跨对综合，引用可点击跳到 transcript 的具体块。[T-Bench 案例](https://transluce.org/docent/blog/terminal-bench)不到 1 小时就定位出 GPT-5.1 Codex 的回退来自超时（49% vs 29%） | 托管，偏研究者。没有 group/checkpoint 视图，没有人类回合语义 |
| **Inspect `inspect view`** + **Scout** + **Transect**（UK AISI/Meridian）[viewer](https://inspect.aisi.org.uk/log-viewer.html)、[Scout](https://meridianlabs-ai.github.io/inspect_scout)、[Transect](https://www.aisi.gov.uk/blog/transect-making-large-scale-agentic-evaluations-easier-to-understand) | eval 日志查看器、批量 transcript 扫描器、活动标注时间轴三件套 | **view**：按分数过滤；按 epoch 或 sample 排序，同一题的多个 epoch 可以并排；运行中实时更新；`bundle` 打包成静态站；2026 年加了 Task Views 自定义渲染和 asciicast 回放（[changelog](https://inspect.aisi.org.uk/CHANGELOG.html)）。**Scout**：LLM 扫描器和 grep 扫描器；能读 Claude Code、Harbor、Phoenix、LangSmith、Weave；可以用**人工标注的 validation set 校准扫描器**；结果存 Parquet。**Transect**（2026-10）：按 turn 索引的活动标签时间轴，按活动拆分 token，显示多个 judge 之间的分歧 | 以单次 eval 为中心，跨日志对比弱。没有产品或交互指标。Codex 和 pi 不在来源列表里 |
| **Petri viewer** [docs](https://safety-research.github.io/petri/core-concepts/transcripts)、[Inspect Petri](https://meridianlabs-ai.github.io/inspect_petri/) | 对齐审计用的 transcript 查看器 | 回滚分支是一等结构，可以浏览替代分支 | 只服务审计场景 |
| **Harbor `harbor view`** + ATIF [docs](https://www.harborframework.com/docs/run-jobs/run-evals)、[ATIF](https://harborframework.com/docs/trajectory-format) | Terminal-Bench 运行框架自带的 web 查看器 | 可浏览 job→trial，逐步回放，按成败过滤。ATIF v1.7 支持嵌入子 agent 的轨迹，Phoenix 和 Langfuse 已接入 | 只看单个 trial，没有聚合分析或标注 |
| **SWE-agent inspector** [docs](https://swe-agent.com/latest/usage/inspector/)、**OpenHands trajectory-visualizer** [repo](https://github.com/OpenHands/trajectory-visualizer) | 单条轨迹的步进查看器 | SWE-agent 有 vim 键位的 TUI 和 web 两种界面，显示 ✅/❌ 评测结果，可接 gold patch（项目已转入维护模式）。OpenHands 版把 action 和 observation 分开排在时间轴上，可以用 URL 加载轨迹 | 没有对比，没有聚合 |
| **HF Hub Agent Traces** [docs](https://huggingface.co/docs/hub/agent-traces) | Hub 数据集页面内置的 trace 查看器 | 直接识别 Claude Code、Codex、Pi、Hermes、Factory Droid 的原始 JSONL。定义了 Session Traces Format，并接入 OpenRouter Broadcast。配套 [`pi-share-hf`](https://github.com/badlogic/pi-share-hf) 用 TruffleHog 加 LLM 审查做脱敏 | 只能浏览。没有统计、标注和对比 |
| **Zeno / Lilac / Nomic Atlas**（老一代工具，2026 年状态未核实）[Zeno](https://arxiv.org/abs/2302.04732)、[Atlas](https://docs.nomic.ai/atlas/release-notes) | 切片评测 / 数据集探索 / 嵌入地图 | Zeno 的切片指标和"报告直接绑定底层数据"值得借鉴。Atlas 能画百万级的嵌入地图 | 面向单条文本样本，不处理多步轨迹。Lilac 在 2024 年被 Databricks 收购 |
| **Langfuse** [新 trace 视图](https://langfuse.com/changelog/2026-11-20-redesigned-trace-view)、[图视图模式](https://langfuse.com/changelog/2026-07-13-graph-view-modes) | 开源 LLM 可观测性平台 | 2026-10：会话视图把多个 trace 拼成一段连续对话。2026-07：图视图分"聚合"和"展开 DAG"两种模式。2026-11：先看 timeline 全貌，再缩放到某一步，配聚焦的详情面板。annotation queue 支持 session 级标注 | 以 span 为中心，需要 SDK 埋点。没有 RL，没有聚类 |
| **Arize Phoenix/AX** [ATIF 支持](https://arize.com/docs/phoenix/release-notes/05-2026/05-15-2026-session-feedback-and-atif)、[Harbor 插件](https://arize.com/docs/phoenix/integrations/evaluation-integrations/harbor) | OTel 可观测性加评测 | 可上传 ATIF，子 agent 的 span 嵌在父 agent 的工具 span 下。有 Sessions 视图，可整段 session 标注并送进队列。AX 提供 trajectory eval | 同 Langfuse |
| **W&B Weave** [comparison](https://docs.wandb.ai/weave/guides/tools/comparison)、[agents 视图](https://docs.wandb.ai/weave/guides/tracking/view-agent-activity) | 追踪加评测 | 对比时拖拽 call token 增删重排，两方对比时有统一 diff。Agents 视图分 Dashboard、Agents、Conversations、Spans、Signals 几个标签 | diff 是对象级的，不做步骤对齐 |
| **Braintrust Topics/Loop** [docs](https://docs.braintrust.dev/observe/topics) | 生产 trace 聚类 | 用 facet（Task / Sentiment / Issues / 自定义）给每条 trace 写摘要，再嵌入，用 HDBSCAN 或 K-Means 聚类，画成主题散点图。能从主题直接建 eval 数据集。[Patterns](https://braintrust.dev/docs/observe/patterns) 用 Loop 找评分器没覆盖到的问题 | 至少 100 条摘要才开始聚类，按天出快照，不实时，小规模研究语料用不上 |
| **LangSmith Insights + Polly** [Insights](https://docs.langchain.com/langsmith/insights)、[Polly](https://blog.langchain.com/polly-langsmith-ga) | 持续聚类加单 trace 助手 | 持续把 trace 分成类别和子类别。Polly 在 trace 视图里解释单次执行 | 仅限付费计划，绑定 LangChain 生态 |
| **Logfire** [Agents 视图](https://pydantic.dev/articles/logfire-agents-llms-view) | OTel APM 平台 | 按 agent 列清单：runs、成本、时长、sparkline。支持 SQL。有 MCP server 让 coding agent 自己查 trace | 偏通用 APM 视角 |
| **Raindrop** [signals](https://www.raindrop.ai/docs/platform/signals.md)、[self-diagnostics](https://www.raindrop.ai/blog/agent-self-diagnostics) | 生产环境 agent 监控 | 预设信号有 User Frustration、Task Failure、Forgetting、Refusals。流程是：用 Deep Search 以自然语言找样例，标 Match/Not Match，生成分类器，再追踪发生率并告警。2026-02 推出 Self Diagnostics，让 agent 自己上报卡住的原因 | 闭源，面向产品，不适合离线的 RL 或研究分析 |
| **Laminar** [changelog](https://laminar.sh/docs/changelog) | 开源 agent 可观测性平台 | 默认按阅读顺序显示 transcript，可切换到 Tree/Timeline，子 agent 是可折叠卡片。有 render template（用 SQL 选出要渲染的 span）。Signals 聚类带严重度，频率图上标出 agent 版本。能追踪 Claude Code/Codex CLI。`lmnr-cli debug session summary` 让 coding agent 快速重新了解上下文 | 需要埋点，没有 RL |
| **PostHog LLM clusters** [原理文章](https://posthog.com/blog/llm-analytics-clustering-how-it-works) | 自动聚类 | trace 先转文本，用 LLM 写摘要，嵌入后 UMAP 降维加 HDBSCAN 聚类，再由 agent 给簇命名。远离所有簇的点就是异常 | 7 天内至少要 1000 条 trace |
| **AgentOps**（资料薄）[repo](https://github.com/agentops-ai/agentops) | agent 监控 | session replay、时间回溯调试 | 只找到二手资料 |
| **本地会话浏览器**：[Agent Sessions](https://github.com/jazzyalex/agent-sessions)、[agentsview](https://pypi.org/project/agentsview/0.27.0/)、[codlogs](https://github.com/tobitege/codlogs) | 跨 agent 的本地历史浏览 | Agent Sessions 是 macOS 原生应用，支持约 15 种 CLI，本地索引，可直接 resume 会话。agentsview 用 SQLite FTS5 做全文搜索，用 SSE 实时更新，有 activity/tools/velocity/成本仪表盘 | 没有标注、分类法、对比和聚类 |
| **Transcript 导出**：[claude-code-log](https://pypi.org/project/claude-code-log/)、[claude-code-transcripts](https://simonwillison.net/2025/Dec/25/claude-code-transcripts/)、[codex-transcripts](https://pypi.org/project/codex-transcripts/) | JSONL 转 HTML | claude-code-log 的 `serve` 提供全文搜索。claude-code-transcripts 的 `--gist` 一键分享 | 静态页面，只能单条看 |
| **用量/错误仪表盘**：[ccusage](https://npmjs.com/package/ccusage)、[sniffly](https://pypi.org/project/sniffly/) | token 与成本统计 | ccusage 按日、周、会话和 5 小时计费块统计，也支持 Codex。sniffly 有错误分类视图 | 只告诉你花了多少，不告诉你为什么 |
| **自省报告**：Claude Code `/insights`（[第三方描述](https://www.ssw.com.au/rules/use-claude-insights)）、[vibe-log](https://socket.dev/npm/package/vibe-log-cli) | 从会话生成改进建议 | `/insights` 分析 30 天会话，总结 friction pattern 并给出 CLAUDE.md 建议。vibe-log 用子 agent 并行分析会话 | 一次性报告，不能下钻回原始证据核对 |
| **SpecStory** [docs](https://docs.specstory.com) | 跨 agent 的会话捕获 | 提出 "work thread" 概念：跨会话、跨仓库的意图单元。Lore 从 transcript 提炼 skill | 偏文档化，不做分析 |
| **研究原型**：[AgentPProf](https://arxiv.org/pdf/2609.20301)、[Agent ATO](https://arxiv.org/pdf/2609.08301)、[AgentPrism](https://evilmartians.com/opensource/agent-prism) | 可视化原型 | AgentPProf 做语义火焰图：按意图分组，宽度表示 token、时间或成本。Agent ATO 针对 pi 日志画时间轴，把 token 拆成 LLM 输出和工具结果两部分。AgentPrism 是 OTel 的 React 组件 | 都是原型 |

---

## 2. 各角色的核心任务与具体问题

**RL 工程师**。核心任务：发现并量化 reward hacking；看清奖励分布和学习信号；比较 checkpoint；排除环境 bug。
- 高奖励 rollout 中，有多少改过 test、conftest 或 grader，或者用 `git log/show` 偷看了未来提交？这个比例随训练 step 怎么变？（[METR](https://metr.org/blog/2025-06-05-recent-reward-hacking)、[SWE-bench git 泄漏](https://arxiv.org/pdf/2601.02780)）
- 每个 prompt 组的奖励方差是多少？有多少组全对或全错，因而没有梯度信号？
- 同组最高分和最低分的 rollout，第一次分歧在第几步？
- ckpt N 和 N+k 在同一题上，哪些题翻转了？翻转原因是能力、超时还是格式？
- 奖励和长度、工具调用数、超时之间相关吗？"lucky pass"（过程有缺陷却通过）占多少？
- 有多少 0 分其实是环境故障造成的？

**Agent 研究者**。核心任务：建失败模式分类；做错误分析；在同一任务上比较不同 harness 或模型；验证 judge。
- 决定性错误（decisive error）出现在第几步？属于认知、能力还是环境类？agent 看到失败信号后有没有响应？（[Failure as a Process](https://arxiv.org/abs/2607.09510)：决定性错误中位数在第 7 步，放弃在第 12 步，首个可见信号在第 16 步；84.6% 的失败在回放时仍可解）
- Top-3 失败模式各占多少？各自的子类是什么？分类是否已经饱和？
- A 成功、B 失败的那些题，差异的解释是什么？汇总起来能解释总分差吗？
- 同分的 agent 在过程上有什么不同（探索、实现、验证各占多少，搜索循环，跳过验证）？
- 我的 LLM 扫描器在人工标注集上的 precision 和 recall 是多少？

**产品经理**。核心任务：理解用途和成本；看成功率和留存；找出用户干预和放弃的位置；给修复排优先级。
- 用户拿 agent 做什么？各类任务的成功率、成本、时长分别是多少？
- 哪类任务花费高但成功率低？
- 会话在哪里被放弃？放弃前有没有挫败信号？
- agent 写的代码最终进了 commit 的比例是多少？（[SWE-chat](https://arxiv.org/abs/2604.20779)：约 18k 个真实会话中只有 59%；用户在 50% 的回合里有 pushback）
- 版本更新（prompt、工具、模型）后，各个失败聚类的频率怎么变？

**交互设计师**。核心任务：理解人机轮转节奏；设计中断和审批；研究挫败与恢复；观察信任如何演化。
- 每回合的中断率、自动批准比例，随用户经验怎么变？（[Anthropic 2026-02](https://www.anthropic.com/research/measuring-agent-autonomy)：新用户约 20% 的会话全自动批准，到约 750 个会话时超过 40%；中断率从约 5% 的回合升到约 9%。也就是说，监督方式从"逐步审批"变成了"放手运行、出错再干预"）
- 人为什么中断？agent 为什么主动停下来问？（同一研究的分类结果：agent 停下最常见的原因是让用户在几种方案中选一个，占 35%；人中断最常见的原因是补充缺失的技术上下文，占 32%）
- 中断之后 agent 能否正确恢复？同一个纠正会不会在会话内反复出现（Raindrop 称之为 "Forgetting"）？
- 挫败信号（重复指令、"no"、rewind、撤销）出现之前发生了什么？
- 回合时长的分布如何影响人的等待或离开？（同一研究：中位回合约 45 秒，p99.9 超过 45 分钟）

---

## 3. 值得借鉴的功能点子（共 24 个）

标签：[RL] RL 工程师、[研] 研究者、[PM] 产品经理、[交] 交互设计师

1. **失败三锚点时间轴**：标出决定性错误、放弃点、首个可见信号，并给"修复窗口"和"观测滞后"两段区间上色。[研][RL]（来源：[Failure as a Process](https://arxiv.org/abs/2607.09510)）
2. **活动标注时间轴**：按 turn 索引，标出探索、编码、验证等活动带，按活动拆分 token，并单独画一条"多 judge 分歧带"，指示哪里需要人工细看。[研]（来源：[Transect](https://github.com/AI-Safety-Institute/transect)）
3. **语义火焰图**：把调用栈换成意图栈，宽度可在 token、时间、成本之间切换。可跨会话叠加，找出成本热点。[研][PM]（来源：[AgentPProf](https://arxiv.org/pdf/2609.20301)）
4. **同任务配对对比**：先用 LCS 对齐步骤，标出分歧区段；给每对失败/成功运行写一段 LLM 解释，再做跨对综合；所有结论带可跳转的引用。[研][RL]（来源：[Docent T-Bench](https://transluce.org/docent/blog/terminal-bench)、[TRACEPROBE Converge](https://arxiv.org/abs/2607.06184)）
5. **Lucky-pass 分级**：把同一题的多条成功轨迹合成参考结构，对每条通过的轨迹打分并分为 Lucky / Solid / Ideal 三档，再按过程质量给模型重新排名。[RL][研]（来源：[AgentLens](https://arxiv.org/abs/2605.12925)：10.7% 的通过属于 lucky pass，不同后端从 0.5% 到 23.2%）
6. **Reward-hack 透镜**：自动标出碰过 test、grader 或 conftest 的 rollout，以及运行 `git show` 查看未来提交、monkey-patch `__eq__`、读取答案文件等行为；把"高奖励 × 异常度"排成审查队列。[RL]（来源：[METR](https://metr.org/blog/2025-06-05-recent-reward-hacking)、[Verification Horizon](https://arxiv.org/pdf/2606.26300)、[MiMo 报告](https://arxiv.org/pdf/2601.02780)）
7. **双通道检测**：人工审查高分离群点和 LLM 标记两路并行，显示两者各自独有的命中。METR 发现这两种方法抓到的案例互不覆盖。[RL]
8. **金丝雀任务**：在评测里混入测试与规格互相矛盾的"不可能任务"，凡是通过的都算作弊，按 checkpoint 画出作弊率曲线。[RL]（来源：[ImpossibleBench](https://arxiv.org/html/2510.20270v1)）
9. **GRPO 组视图**：每个 prompt 一行组内奖励的点图，高亮零方差组，组内最好与最差的 rollout 一键做配对对比（复用第 4 条）。[RL]（这是空白；Relax 只记录了 group_index）
10. **Checkpoint 行为趋势线**：把超时率、改测试率、hack 率、各失败聚类频率画成随 checkpoint 或版本变化的曲线，并标出版本标记。[RL][PM]（来源：Laminar 在聚类频率图上标 agent 版本）
11. **开放编码 → 轴向编码工作台**：全键盘操作；二元 pass/fail；可标记"首个上游失败"；人工写满约 30 条笔记后，再由 LLM 提议轴向归类；显示饱和度计数，即每 10 条新轨迹新增了几个类别。[研][PM]（来源：[Hamel/Shreya](https://hamel.dev/blog/posts/evals-faq/why-is-error-analysis-so-important-in-llm-evals-and-how-is-it-performed.html)、[界面建议](https://hamel.dev/blog/posts/evals-faq/what-if-human-reviewers-approve-ai-outputs-without-checking-them-carefully.html)）
12. **状态转移失败矩阵**：行是最后一个成功的状态，列是第一个失败的状态，热力图格子可点击下钻。[研]（来源：[Hamel agentic FAQ](https://hamel.dev/blog/posts/evals-faq/how-do-i-evaluate-agentic-workflows.html)）
13. **扫描器配验证集**：每个 LLM 或 grep 扫描器都带一个人工标注集，precision 和 recall 不过线就不能用来下结论。[全部]（来源：[Inspect Scout](https://meridianlabs-ai.github.io/inspect_scout)）
14. **搜索 → 分类器 → 持续信号**：用自然语言搜索，逐条标 Match/Not Match，编译成分类器，之后持续追踪发生率并告警。[PM][研]（来源：[Raindrop](https://www.raindrop.ai/docs/platform/signals.md)）
15. **可复现的分析计划**：查询步骤和 LLM 阅读步骤组成按内容缓存的脚本，昂贵的步骤先审批再执行。支持递归聚类，从 Top-3 失败模式继续往下细分。[研]（来源：[Docent](https://docs.transluce.org/analysis/analysis-plans)）
16. **Facet 优先聚类，带隐私下限**：每个会话先抽取任务、结果、挫败程度、干预原因等 facet，再做层级聚类。簇内会话数低于阈值就不显示，方便把聚类结果分享给 PM。[PM]（来源：[Clio](https://arxiv.org/pdf/2412.13678)、[Braintrust Topics](https://docs.braintrust.dev/observe/topics)）
17. **人类回合事件层**：把每个用户回合分类为中断、批准、拒绝、pushback、纠正、新任务或放弃，画成每个会话的"监督节奏条带"。按用户经验分层统计中断率和自动批准比例。[交][PM]（来源：[Anthropic 自主性研究](https://www.anthropic.com/research/measuring-agent-autonomy)、[SWE-chat](https://arxiv.org/abs/2604.20779)）
18. **中断原因分类，并转成规则**：分别对人中断的原因和 agent 主动停下的原因做聚类；对反复出现的纠正，一键生成 CLAUDE.md 规则或 hook 草稿，之后再测量效果。[交][PM]（来源：同上，加上 `/insights`、[中断内容普查](https://neurips.cc/virtual/2026/169099)）
19. **代码存活率关联**：把会话和 git 历史 join 起来，计算 agent 写的代码最后进入 commit 的比例。[PM]（来源：SWE-chat）
20. **回滚分支树**：把 rewind、fork 和 Petri 式回滚画成树，而不是被压平的线性对话。[交][研]（来源：[Petri](https://safety-research.github.io/petri/core-concepts/transcripts)）
21. **领域化渲染模板**：diff 按 diff 显示，终端输出按 asciicast 回放，浏览器截图同步时间轴。用查询选择套哪个模板。[全部]（来源：Inspect Task Views 和 asciicast、Laminar render templates）
22. **面向 agent 的 CLI/MCP**：提供 `summarize session` 和查询接口，让 coding agent 自己做分析。[研]（来源：`lmnr-cli debug session summary`、Logfire MCP、Docent 的 Claude Code 插件）
23. **Agent 自报通道**：让 agent 主动发出"缺上下文"或"工具反复坏掉"之类的事件，然后汇总。[PM]（来源：[Raindrop Self Diagnostics](https://www.raindrop.ai/blog/agent-self-diagnostics)）
24. **脱敏后一键分享**：导出静态 bundle、gist 或 HF 数据集，导出前先跑密钥扫描和 LLM 审查。[全部]（来源：`inspect view bundle`、`--gist`、[pi-share-hf](https://github.com/badlogic/pi-share-hf)）

---

## 4. 有效的 UX 模式与反模式

**有效的模式**
- **默认显示 transcript**，tree 和 timeline 作为切换视图；子 agent 用可折叠卡片；把从轨迹中提取出的用户任务放在最上方（Laminar）。多个 trace 拼成一段连续对话（Langfuse 会话视图）。
- **先看全貌再缩放**：用 timeline 或图看整体形状，再进入聚焦的详情面板（Langfuse 2026-11）。
- **每个聚合数字都能点回原始 transcript**，每条结论都带跳转到具体块的引用（Docent、Raindrop 的事件表）。
- **按领域原生格式渲染**，配键盘操作和进度显示（Hamel、SWE-agent 的 vim 键位）。按结果过滤；同一题的多个 epoch 并排（Inspect）。
- **本地优先、默认私有**，带全文检索（agentsview、Agent Sessions、HF 默认私有）。
- **分析即代码**：可缓存、可复现，结果存成 Parquet 或 DataFrame（Docent、Scout）。
- **把 judge 的不确定性显示出来**：在验证集上的准确率、多个 judge 之间的分歧（Scout、Transect）。时间序列上标出版本。
- **统一 schema 并保留原始日志**：接受 Claude Code、Codex、pi、opencode 的 JSONL，以及 ATIF v1.7、HF Session Traces Format、Inspect 日志、OTel。

**反模式**
- **只有 OTel span 树**：人类回合被埋没。会话本质上是对话，不是调用栈。
- **只报通过率**：会把 lucky pass 和 hack 藏起来（AgentLens、TRACEPROBE）。
- **按日快照、要求最低量的聚类**（Braintrust 要至少 100 条摘要，PostHog 要至少 1000 条 trace）：不适合小规模的研究语料。簇没有计数和引用，就无法核实。
- **先写 rubric 再看数据，或使用 Likert 量表**（Hamel 明确反对）。
- **把 LLM 监控器当作唯一的 hack 检测手段，并拿它当训练惩罚**：会促使模型学会混淆（[OpenAI CoT 监控](https://arxiv.org/pdf/2503.11926)）。而且 hack 不只是指标问题，它可能泛化为更广的失配（[Anthropic 2025-11](https://www.anthropic.com/research/emergent-misalignment-reward-hacking)）。
- **只显示成本，不解释原因**（ccusage 这类用量计）。**一次性报告无法下钻验证**（`/insights` 这类）。
- **把中断当成错误**：有经验的用户中断更多，但自动批准也更多。中断是一种监督风格，不一定代表失败（Anthropic）。
- **必须依赖 SDK 埋点才能使用**：对 Claude Code、Codex、pi、opencode 的离线日志和公开 RL 数据集无效。

注：AgentOps 只有二手资料；Zeno、Lilac、Atlas 的 2026 年状态未核实；`/insights` 只有第三方描述。所有厂商功能都按其文档或 changelog 自述记录。本次没有创建任何文件。