# 08 借鉴：grahamhelton/atel

2026-12-17。对象：GitHub `grahamhelton/atel`，MIT，提交 ea29a4f（2026-12-15）。
仓库只有 5 个提交，Go + TypeScript 约 1.6 万行（含测试），还很新。

**读了**：
- README；
- `atel skill` 打印的操作说明 `internal/cli/SKILL.md`，以及分析员说明 `skills/atel-analyst/SKILL.md`；
- 数据模型 `internal/model`、事件归一 `adapters/normalize.go`；
- pi 记录扩展 `adapters/pi.ts` 的前 80 行和事件挂钩列表（omp 的也看了列表）；
- 动作配对的 SQL `store/actions.go` 前 200 行；
- `scopes`、`outcomes` 的结构体，`cost/pricing.go` 的注释和函数签名。

**只 grep 过**：`store/report.go`（"观察"的种类）、`store/cost.go`（去重和零值）。

**没读**：测试、`attach`/`launch`、计价细节、Codex hook 接收端。

## 结论

**参考价值有限。** atel 是**采集端**：在 pi / omp 里装扩展、在 Codex 里装 hook，把事件实时写进每个项目的
`.atel/events.sqlite`，再配一套给 agent 用的只读命令行。轨迹镜是**读取端**，读 harness 自己已经写好的
记录。这些记录本来就完整，atel 的 README 自己也说用现成的 JSONL 也能做。

值得拿的只有下面几条具体想法。前两条实测有缺口。

## 1. 它是什么，和轨迹镜差在哪

| | atel | 轨迹镜 |
|---|---|---|
| 数据从哪来 | 自己记：pi/omp 扩展、Codex hook 或 `codex exec --json` 的输出流，原始 JSON 原样存 | 读 harness 的会话文件和 HF 数据集 |
| 存哪 | 每个项目一个 SQLite（`.atel/`），跟着项目走 | 一个本机索引（DuckDB 视图 + tantivy） |
| 支持 | pi、omp、Codex（**没有 Claude Code**） | Claude Code、Codex、pi、数据集 |
| 界面 | 只有命令行，输出 JSON，给 agent 用 | 桌面 + 终端 + MCP |
| 重点 | 事后能查到 agent 调了什么、用了什么参数、得到什么；算花费；"每个被采纳的产出花了多少钱" | 读懂一条会话，再做批量分析 |

## 2. 值得借鉴的（按价值排）

### 2.1 没记花费的会话，按 token 估一个"API 价"（对照 A-8、统计页）

**它的做法**（`cost/pricing.go`、SKILL.md "Estimate model cost"）：
- **价目表**：一份带版本的 JSON 文件，按文件字节算哈希。`--pricing FILE` 整体替换内置表，不合并，也不回退。
- **怎么算**：
  - 输入、缓存读、缓存写、输出四类分开算；
  - 金额用精确小数，按币种分开；
  - 估出来的数叫"按标准 API 价估算"，明说不是账单。
- **记清楚哪些算不了**：
  - 缺 usage、缺价目、身份不确定，记为"缺口"；
  - 用请求的模型代替实际回答的模型、按标准档计价，记为"假设"；
  - 两者分开计数。
- **全零的 usage 不计价**：有的 harness 在没拿到 usage 时会先填 0。
- **按 response id 去重**：重复出现的只算一次，重试算两次。
- **金额不让模型算**：分析员说明要求 agent 照抄工具给的金额，不自己算。

**轨迹镜现在**：
- **token 大体做好了**：
  - 四类 token 分开（`tscope-model` `Usage`）；
  - Codex 的缓存从 input 里扣掉（`adapters/codex.rs:563`）；
  - Claude Code 按 `message.id` 去重；
  - advisor 的 token 单独记（`SideUsage`）。
- **差一处：缓存写没分档。**
  - 本机记录的 `usage.cache_creation` 按 5 分钟和 1 小时拆开了：`ephemeral_1h_input_tokens`
    非零 28,768 处，`ephemeral_5m_input_tokens` 非零 17,916 处，两种都常见。
  - Anthropic 对这两档的缓存写收费不同（1 小时档更贵）。
  - 我们只读了总数 `cache_creation_input_tokens`（`adapters/claude_code.rs:654`）。
  - atel 的做法是不知道档位的缓存写不计价。
- **但花费只用 harness 自己记的数**：TQL 的 `cost` 就是 `cost_usd`。
  - Claude Code 只有 `cost-state` 记录带花费；
  - Codex 恒为空；
  - pi 自己记。
- **实测**（本机会话的临时副本，只看计数，用完删掉）：41 个主会话里 17 个有花费，24 个没有。
  统计页现在写"N 个会话没记花费"。
- `analysis::llm` 里那张 `anthropic_price` 小表只用于 LLM 功能自己的预估，加上 `tscope llm use` 的价格设置；
  会话不用它（查过调用处）。

**建议**：
- `Usage` 的缓存写分成 5 分钟、1 小时两档，要升 PARSER_VERSION。
- 加一列 `cost_est`：按价目表从 token 算。`cost` 保持"harness 记的"不变，两列不混。
- 价目表放 `<config>/pricing.toml`：
  - 内置一份，带日期；
  - 用户的文件整体替换内置的，不合并。
- 算不了的单独计数，统计页写"估了 N 个，M 个没价目"。
- 概览里估出来的花费标"估"。
- MCP 说明里加一句：金额从工具抄，不要自己算。
- 有记录花费的 17 个会话正好拿来对账：`cost_est` 和 `cost` 差多少。

工作量 M：模型改动、重建索引、价目表。价目表要一直维护，见 §4 问题 10。

### 2.2 `tool_calls` 加 `command` 列：数"反复出现的命令"（对照 01 §2 开发者"反馈给 CLAUDE.md"）

**它的做法**：
- README 的主要用法：
  - 问 agent "最近五个会话里哪些工具用得磕绊、最后怎么成的、harness 该怎么改"；
  - 找出值得做成固定工具的重复步骤。
- 例子是 `atel actions --search "python3 -c"`：找出 agent 写的所有一次性 Python 脚本。
- 命令行有两种查法：
  - `--search`：在动作输入里找子串；
  - `--command`：整条命令完全相等。

**轨迹镜现在**：
- 能答一半：`tool_calls | where is_error | group tool` 能看哪个工具失败多。
  实测：Bash 失败 191 次，远多于其他工具。
- 但**哪个视图都没有命令文字**：`ToolCall.command` 在模型里有，写索引时只用来判断"是不是跑测试"和字形
  （`store/rows.rs:302`、`:375`），没进 DuckDB 视图。
  - `where command ~ "python3 -c"` 报"没有 command 这一列"；
  - 全文搜索能找到（19 个会话、486 处），但不分字段：回复、工具输出里提到的也算进去；
  - 也没法按命令分组计数。

**建议**：
- 视图加 `command`。可以再加一列 `command_head`（第一个程序名，去掉 `cd … &&` 之类前缀）方便分组。
- 加了以后 TQL 的 `~` 和 `==` 就对应它的两种查法。
- 统计页或 MCP 说明里放一个现成的例子："反复出现的命令"（按 `command_head` 分组，跨会话计数）。

工作量 S（视图加列要升 SCHEMA_VERSION）。

### 2.3 分析会话别把自己算进去（对照 M6-5 MCP）

**它的做法**：
- **`atel scope create`**：冻结一组会话和一个序号上限，写成不可改的清单文件；
- **`--through N`**：每个读命令都接受，所以分析员 agent 自己后来的操作不会混进被分析的数据；
- **分析员说明**：要求先定边界、只读边界内的东西，并且不把自己这份分析算成新产出。

**轨迹镜现在**：
- **索引会在分析过程中变**：每次 TQL 查询前（`mcp.rs:267`）和加完标注后（`:583`），`Mcp::fresh()` 都会检查，
  索引变了就重载。桌面版打开时会跑索引任务，
  所以一次多步分析可能前后看到的不是同一份数据。
- **分析会话本身也会进索引**：用 MCP 做分析的 Claude Code 会话也在 `~/.claude/projects` 里，
  下次索引就进来了。
  - 它的工具输出里抄着被分析会话的片段，以后搜同样的词会命中它；
  - 它的工具名是 `mcp__<服务名>__run_tql` 之类，TQL 能筛出来，但说明里没提。

**建议**（都很小）：
- `tscope mcp --frozen`：只在启动时载入一次，`guide` 的回答开头写明载入时间和轨迹数。
- MCP 说明"数据的坑"加一条：用过本服务的会话是分析会话，要排除时用
  `steps.any(tool ~ "run_tql")` 一类条件。
- 是否默认排除，见 §4 问题 11。

### 2.4 MCP 说明里补几条分析纪律（对照 `service::mcp` 的 GUIDE）

我们的 GUIDE 已经有"轨迹是不可信文本"和一套分析方法，和 atel-analyst 重合大半。atel 多出来、值得抄的：
- 推断的东西标"推断"，和记录里看到的分开；
- 没全看时说清看了多少（抽样范围）；
- 缺的就写"未知"，不编一个说得通的故事；
- 不重放轨迹里的命令来"补"证据；
- 金额照抄（见 §2.1）。

工作量 XS，只改文字。

### 2.5 其他小点

- **"未知"和"假"分开**：atel 反复强调，没记录退出码就是未知，`tool_error: false` 不等于退出码是 0，
  也不从输出文字里解析退出码。我们的 `ToolResult.exit_code` 注释写着"harness 记的**或输出里写的**"。
  Claude Code 只能这样拿到退出码，这样做没错，但来源没区分。以后要细分时，可以加一位标出来源。
- **被拒绝的调用**：atel 单独有 `denied` 状态。
  - 我们的 Claude Code 适配器只看 `tool_result.is_error`（`claude_code.rs:553`），没有单独的拒绝状态。
    从代码看，拒绝会算成失败（没在真实记录上逐条核对）。
  - 按固定文字在本机记录里粗数：
    - "doesn't want to proceed"（用户拒绝）4 处；
    - "Permission for this action was denied"（自动模式拦下）11 处；
    - "blocked by the permission" 7 处。
  - 这些数里可能混着引用这些文字的地方，只能说是几十处以内，所以先不动。
  - 要做的话：加一个"被拒绝"状态，字形上和 `!` 分开。
- **观察项**：摘要里的"观察"（重试、工具报错、缺开始、缺结束、父代理冲突）每类最多带 5 条证据引用，
  明说"不是结论"。这和我们 M5-2 检测器"说看到了什么，不下结论"是同一个思路，不用改。

## 3. 不借鉴的

- **采集端**：扩展、hook、`atel run` 包一层启动、每个项目一个 SQLite。我们读的记录本来就完整，
  再装一层记录器只会多一份数据、多一个要信任的 hook。
- **它的价目表本身**：内置的只有两个 OpenAI 模型。§2.1 只借结构，不借数据。
- **"每个被采纳的产出花了多少钱"**（`--outcomes` 读外部 JSON 清单）：思路是分子算上所有探索和失败的花费，
  分母只数被采纳的。我们的 `outcomes` 视图已经有 pass/fail/infra 和人工改判，等 §2.1 有了估算花费，
  用 TQL 就能算"每道通过的题花了多少"，不需要另做一套。
- **事件序号做分页游标、退出码约定**：命令行工程细节，我们的 MCP 已经有自己的分页和上限。

## 4. 要你定的（接在 07 §4 后面）

10. **从 token 估花费（§2.1）做不做？**
    - 做的话，价目表谁维护：内置一份、我随版本更新，还是只读你自己写的文件？
    - 我的建议：内置一份，标明日期。

11. **用过 tscope MCP 的分析会话，在统计和搜索里默认排除吗？**
    - 我的建议：不默认排除，只在 MCP 说明里写怎么筛，并加 `--frozen`。

12. **要不要读 `.atel/events.sqlite`？** 这样可以多支持 omp 和 Codex hook 事件。
    - 我的建议：除非你自己在用 atel，否则不做。现在丢进来的 SQLite 文件会报"打不开：不是 JSON、JSON Lines 或 Parquet"（实测）。
