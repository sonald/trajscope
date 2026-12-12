> 调研子代理原始报告（各 harness 本地会话存储；本机未安装这些 harness，结论来自源码阅读，未用真实文件验证），2026-12-11 生成。厂商功能为其文档/changelog 自述；论文与链接未逐条人工核实，引用前请点开确认。

# 各 coding-agent 本地会话存储调研（2026-12-11）

**置信度标记**：[S] 表示我在源码里核实过，[D] 表示来自官方文档或 changelog，[I] 表示推断（来自第三方解析器的源码，或者我自己的推理）。

**来源写法**：`repo@sha` 指的是 `https://github.com/<repo>/tree/<sha>`，所有仓库都是 2026-12-11 浅克隆的。

**两点前提**：
- 本机没有装任何一个 harness，所以下面的结论都没有拿真实数据文件验证过。
- Cursor、Amp 和 Copilot CLI 本体是闭源的，这三个最高只能到 [D] 或 [I]。

报告草稿另存了一份：`/tmp/claude-1000/-home-deepin-work-experiments/ad5d1ad0-7ec0-5e26-98d2-cb7506860065/scratchpad/draft.txt`。

## 总览

| harness | macOS / Linux 路径 | 格式 | 写入方式 | 怎么判断会话结束 |
|---|---|---|---|---|
| opencode V2 | `~/.local/share/opencode/opencode.db`（两个系统一样） | SQLite WAL | 原地 INSERT/UPDATE | `idle` 消息，或 `time_idle`/`idle_outcome` |
| Gemini CLI | `~/.gemini/tmp/<slug>/chats/session-*.jsonl` | JSONL，带 `$set`/`$patch`/`$rewindTo` 操作记录 | 追加 | 没有标记 |
| Cursor CLI | `~/.cursor/projects/<enc-cwd>/agent-transcripts/`，另有 `~/.cursor/chats/*/*/store.db` | txt/jsonl，外加 SQLite | 追加 [I] | 没有标记 [I] |
| Cursor IDE | `…/Cursor/User/globalStorage/state.vscdb` | SQLite KV | 覆写 blob | 没有标记 |
| Cline Legacy | VS Code globalStorage `saoudrizwan.claude-dev/tasks/<id>/` | JSON 数组 | 整文件重写 [I] | 没有标记 |
| Cline SDK | `~/.cline/data/{db/sessions.db, sessions/<id>/}` | SQLite 加 JSON | JSON 整文件重写 | `sessions.status`、`ended_at` |
| Roo Code | globalStorage `rooveterinaryinc.roo-cline/tasks/<id>/` | JSON | 整文件重写 [I] | `status` |
| Aider | 每个仓库的 `.aider.chat.history.md` | Markdown | 追加 | 下一个 header |
| Amp | `~/.local/share/amp/threads/T-*.json` | 每个 thread 一个 JSON | 整文件重写 | 没有标记 |
| Goose | `~/.local/share/goose/sessions/sessions.db` | SQLite WAL | INSERT/UPDATE | 没有标记，只能看 `updated_at` |
| Crush | `<proj>/.crush/crush.db`，索引在 `~/.local/share/crush/projects.json` | SQLite WAL | INSERT/UPDATE | `finished_at`、`finish` part |
| Copilot CLI | `~/.copilot/session-state/<id>/events.jsonl` | JSONL 事件流 | 追加 | `session.shutdown` |
| Qwen Code | `~/.qwen/projects/<cwd>/chats/<id>.jsonl` | JSONL（uuid 树） | 追加 | 没有标记 |
| Kimi Code | `~/.kimi-code/sessions/<key>/<id>/agents/*/wire.jsonl` | JSONL | 追加 | `turn.ended` |
| OpenHands | `~/.openhands/conversations/<id>/events/*.json` | 每个事件一个 JSON 文件 | 新增文件 | `base_state.json` 里的 `execution_status` |

---

## 1. opencode（优先级 #1）[S anomalyco/opencode@b01366c]

**发行现状**：
- README 和官方安装脚本 `opencode.ai/v2/install` 装的是 **V2**，也就是 npm 上的 `@opencode/cli`，当前 2.5.1（2026-12-09）。
- `v2.0.0` 的 tag 打在 2026-09-11；仓库从 `sst/opencode` 改名成了 `anomalyco/opencode`。
- V1 的 npm 包 `opencode-ai` 还在出版本，最新 1.19.6（2026-11-17）[D npm]。
- V2 同时提供 `opencode` 和 `opencode2` 两个命令，所以一台机器上可能 V1、V2 都有。

**路径**：
- 默认是 `$XDG_DATA_HOME/opencode`，即 `~/.local/share/opencode`；macOS 也是这里，**不在 `~/Library`** [S `util/src/global-roots.ts`]。
- 文件名会变：
  - 非正式渠道用 `opencode-<channel>.db`；
  - 环境变量 `OPENCODE_DB` 可以直接覆盖；
  - 旧 beta 的 `opencode-next.db` 会被导入正式库 [S `cli/src/database-path.ts`]。

**存储演变**：
1. **1.1.x 及之前**：每个对象一个 JSON 文件。
   - 路径形如 `storage/session/<projID>/<id>.json`、`storage/message/<sesID>/<msgID>.json`、`storage/part/<msgID>/<prtID>.json`。
   - 依据是 v1.2.0 的 `json-migration.ts`。
2. **1.2.0（2026-02-14）起**：改成 `opencode.db`（WAL）。
   - 三张表：`session`、`message`（列 `data` 是 JSON）、`part`（列 `data` 是 JSON）。
   - JSON 目录只在首次启动时导入一次。
   - 之后的 1.x 版本给 `session` 表加过列，比如 `cost`、`tokens_*`、`model`、`agent`、`metadata`。读的时候要先探测有哪些列。
3. **V2**：还是同一个库文件，新增表 `session_v2`、`session_message`、`session_part`。

**V2 表结构** [S `core/src/session/sql.ts`、`schema/src/session-message.ts`]：

- **`session_v2`**：
  - 标识与位置：`id`、`project_id`、`directory`、`title`。
  - 父子关系：`parent_id` 指向父会话，用于子 agent。
  - fork：`fork_session_id` 加 `fork_boundary`，后者形如 `{type:"before"|"through", messageID}`。
  - 模型：`model` 是 `{id, providerID, variant}`。
  - 累计用量：`cost`、`tokens_input`、`tokens_output`、`tokens_reasoning`、`tokens_cache_read`、`tokens_cache_write`。
  - 时间：`time_created`、`time_updated`、`time_busy`、`time_idle`，都是毫秒。
  - 结束状态：`idle_outcome`，取值 `succeeded`、`failed`、`interrupted`。
- **`session_message`**：
  - 列：`id`（`msg_` 开头）、`session_id`、`type`、`seq`、`data`（JSON）。`seq` 是持久事件序号，在同一会话内唯一。
  - `type` 的取值：`user`、`assistant`、`synthetic`、`system`、`skill`、`shell`、`compaction`、`idle`、`agent-switched`、`model-switched`、`location-switched`。
- **`user` 消息**：字段 `text`、`files`、`agents`、`skills`。
- **`assistant` 消息**：
  - 字段：`agent`、`model`、`content[]`、`finish`、`cost`、`error`、`retry`、`native`。
  - 用量：`tokens{input, output, reasoning, cache{read, write}}`。
  - 时间：`time{created, firstToken, streamed, completed}`。
  - `content` 里每一项是下面三种之一：
    - 文本：`text{text, native}`；
    - 推理：`reasoning{text, native, time}`；
    - 工具：`tool{id, name, state, time{created, ran, completed}}`。其中 `state` 是 `{status: streaming|running|completed|error, input, content[], metadata, error}`；流式阶段 `input` 是字符串。
- **`compaction` 消息**：
  - `status` 为 `running`、`completed` 或 `failed`；`reason` 为 `auto` 或 `manual`。
  - 内容：`summary`，以及这次压缩本身的 `cost` 和 `tokens`。
  - provider 原生压缩的结果放在 `native.messages`。
  - 2.1 之前的压缩和从 V1 导入的会话，保留下来的文本在 `metadata.recent`。
- **`idle` 消息**：字段 `outcome`，标志一个 turn 结束。
- **`session_part`**（2.4.0 起，2026-11-23）：
  - 主键是 `(message_id, ordinal)`，其他列 `type`、`call_id`、`data`。
  - assistant 消息的内容拆到这张表后，消息行里只剩 `content:[]`。
  - 2.4.0 之前，或者设置了 `experimental.part_rows:false`，内容仍内联在消息里。
  - 读法：有 part 行就用 part 行，没有就读内联的 [S `session/projector.ts`]。
- **子 agent**：工具名是 `subagent`，它的 `state.metadata.sessionID` 是子会话 id。
- **媒体**：消息里引用写成 `media:<hash>`，对应 `blob_v2` 表，实际文件在 `<data>/blobs/<sha256>`。

**V1 的数据**（在 `message.data` 和 `part.data` 里）[S `schema/src/v1/session.ts`]：
- assistant 消息：
  - 字段：`parentID`、`modelID`、`providerID`、`mode`、`agent`、`path{cwd, root}`、`cost`、`tokens{…}`、`finish`、`time{created, completed}`。
  - `summary:true` 表示这是一条压缩摘要。
- part 的类型：
  - `text`，可能带 `synthetic`/`ignored`；
  - `reasoning`，签名在 `metadata` 里；
  - `tool{callID, tool, state{status, input, output, metadata, time}}`；
  - `step-start` 和 `step-finish{cost, tokens}`；
  - `compaction{auto, overflow, tail_start_id}`；
  - 另有 `subtask`、`file`、`patch`、`snapshot`、`retry`。
- **注意**：`step-finish` 里的 token 和消息总量是重复的，不要两边都加。

**V1→V2 迁移的坑** [S `database/v1-migration.bun.ts`；agentsview 的 `opencode_v2.go` 结论一致]：
- V2 只导入一次，KV 里记 `phase:"completed"` 后就不再导。
- 导入时用**相同的 id** 复制进 `session_v2`，**V1 原来的行保留**；同时会清空 `event` 表。
- 迁移完成后，如果用户还在用 1.19 新建会话，这些会话只在 `session` 表里 [I]。
- 所以读的时候：两边取并集，按 id 去重，优先 `session_v2`。

**怎么跟读**：
- 只读打开，不要用 `immutable`。
- 轮询三样东西：某会话的 `seq > N`、`session_part.time_updated`、`time_idle`。part 在流式输出时是原地改的。
- agentsview 指出，会话进入 idle 时 `time_updated` 不会变 [I]。
- V2 还有后台服务和 HTTP/SSE 接口，可以作为另一条订阅途径 [I]。

**其他**：
- `native` 里是加密推理或签名一类的数据，原样存，不要渲染。
- `session_search*` 是 FTS5 索引表，可以忽略。
- Kilo Code 是同一套 schema [I]。

## 2. Gemini CLI [S google-gemini/gemini-cli@3b93d2a，0.75 nightly]

**路径**：
- 会话文件：`~/.gemini/tmp/<slug>/chats/session-<YYYY-MM-DDTHH-MM>-<id8>.jsonl`。
- slug 由 `~/.gemini/projects.json` 决定，内容形如 `{projects:{绝对路径: slug}}`。
- 旧版目录名是 `tmp/<sha256(path)>/`，会被自动迁移成 slug 目录。
- 子 agent 的文件在 `chats/<父sessionId>/<sessionId>.jsonl`，记录里带 `kind:"subagent"`。
- 同一个 tmp 目录下还有 `logs.json`，记录用户的 prompt。

**记录种类**：
- 普通消息记录，带 `id`。同一个 id 后出现的那条会覆盖前面的。
- `{$set:{…}}`：更新元数据。
- `{$patch:{id, content, toolCalls[{id, result}], updates[], removeIds[], orderIds[]}}`：修改已有消息。
- `{$rewindTo:"<id>"}`：从这一条起截断。被截掉的内容仍留在文件里。

**旧格式**：整个文件是一个 `session-*.json`，结构为 `{sessionId, projectHash, startTime, lastUpdated, messages[]}`，恢复时会被转成 `.jsonl`。**新旧两种格式都要支持。**

**消息字段**：
- 通用：`id`、`timestamp`（ISO）、`type`（`user`、`gemini`、`info`、`error`、`warning`）、`content`（genai 的 `PartListUnion`）。
- `gemini` 类型消息额外有：
  - `model`；
  - `tokens{input, output, cached, thoughts, tool, total}`；
  - `thoughts[{subject, description, timestamp}]`，**只有摘要**；
  - `toolCalls[{id, name, args, result, status, timestamp, agentId}]`。
- 没有 cost。工具输出上限 50KB。

## 3. Cursor [I，依据 wesm/agentsview@e1151c2]

**CLI**：
- transcript 文件 `~/.cursor/projects/<enc-cwd>/agent-transcripts/<id>.{txt,jsonl}`。
  - 也可能嵌套成 `<id>/<id>.jsonl`。
  - 子 agent 在 `<parent>/subagents/<id>.*`。
  - `.txt` 是用 `user:`/`assistant:` 标出角色的纯文本。
- `~/.cursor/chats/<hash>/<agentId>/store.db`：SQLite，有 `meta` 和 `blobs` 两张表，blob 像是 protobuf；agentsview 只拿它来补充信息。

**IDE**：
- 数据库文件：macOS 是 `~/Library/Application Support/Cursor/User/globalStorage/state.vscdb`，Linux 是 `~/.config/Cursor/User/globalStorage/state.vscdb`。
- 数据在 `cursorDiskKV` 表里，按 key 存 JSON：
  - `composerData:<composerId>` 是一个会话（`_v:16`），字段有 `name`、`createdAt`、`lastUpdatedAt`、`workspaceIdentifier`、`trackedGitRepos`，以及按顺序排好的 `fullConversationHeadersOnly[{bubbleId, type}]`；顺序也可能放在 `composerConvHeaders:` 的分块里。
  - `bubbleId:<composerId>:<bubbleId>` 是一个 turn（`_v:3`），字段有 `type`（1 表示 user，2 表示 assistant）、`text`、`toolFormerData{toolCallId, rawArgs, result}`。
  - `conversationMap` 实测是空的。
- **`ItemTable` 里有 `cursorAuth/accessToken`，必须排除，不能导出。**

**用量**：本地数据不可靠，tokscale 改为调 Cursor 的 API 取用量。

## 4. Cline / Roo Code

**Cline** [S cline/cline@271201e，4.1.28]：正在灰度发布，“Legacy” 和 “Next(SDK)” 两套存储**同时存在**。

**Legacy**：
- 位置：VS Code globalStorage，macOS 是 `~/Library/Application Support/Code/User/globalStorage/saoudrizwan.claude-dev/`，Linux 是 `~/.config/Code/User/globalStorage/…`；其他 VS Code 分支版本同理。旧 CLI 用 `~/.cline/data`。
- 每个任务一个目录 `tasks/<id>/`，里面有：
  - `api_conversation_history.json`：Anthropic `MessageParam[]`。
  - `ui_messages.json`：`ClineMessage[]`，字段 `ts`、`type`（`ask` 或 `say`）、`say`、`text`、`reasoning`、`partial`。`say=api_req_started` 时，`text` 是一段 JSON：`{tokensIn, tokensOut, cacheWrites, cacheReads, cost}`。
  - `task_metadata.json`。
- 任务索引 `state/taskHistory.json`，字段有 `id`、`ts`、`task`、`totalCost`、`cwdOnTaskInitialization`、`modelId`。

**SDK**：
- 会话表：`~/.cline/data/db/sessions.db` 里的 `sessions`，字段 `session_id`、`status`、`started_at`、`ended_at`、`model`、`cwd`、`parent_session_id`、`is_subagent`、`messages_path`。
- 消息文件：`sessions/<id>/<id>.messages.json`，结构 `{version:1, agent, sessionId, messages[]}`。
  - 子 agent 的文件是同目录下的 `<agentId>.messages.json`。
- 每条消息：
  - 外层：`role`、`modelInfo{id, provider}`、`metrics{inputTokens, outputTokens, cacheReadTokens, cacheWriteTokens, cost}`、`ts`。
  - `content` 里的块：`thinking{thinking, signature, summary}`、`redacted_thinking`、`tool_use`、`tool_result{tool_use_id, is_error}`。
- 消息文件每次整个重写（`writeFileSync`）。
- Legacy 任务会被迁移成 SDK 会话，同一个任务可能在两套存储里各有一份。

**Roo Code** [S RooCodeInc/Roo-Code@b867ec9，3.53.0；最后提交在 2026-05，团队已转做 Roomote，**可能已停滞**]：
- 目录和文件结构与 Cline Legacy 相同，多了 `history_item.json`，索引在 `tasks/_index.json`。
- `ApiMessage` 额外有：
  - `condenseId`、`condenseParent`：非破坏性压缩；
  - `truncationParent`：截断；
  - `encrypted_content`、`reasoning_details`：推理。
- 父子任务的关系：`parentTaskId`、`rootTaskId`、`childIds`。
- 可以用设置项 `customStoragePath` 改存储位置。

## 5. Aider [S Aider-AI/aider@5dc9490；最后提交在 2026-05，基本停更]

- 位置：git 根目录下的 `.aider.chat.history.md`，以追加方式实时写入。可选的 `--llm-history-file` 默认关闭。
- 格式：
  - `# aider chat started at <本地时间，无时区>` 是会话的开头；
  - `#### ` 开头的行是用户输入；
  - `> ` 开头的引用块是工具输出。
- 用量只能用正则从文本里抠，例如 `> Tokens: 1.2k sent, … received. Cost: $0.01 message, $0.05 session.`。
- 没有结构化的工具调用和推理。
- 一个文件里有多个会话；这些文件分散在各个仓库，需要扫描才能找到。

## 6. Amp [I，依据 agentsview 和 ccusage@2637e8e 的 `rust/adapters/amp`]

- 路径：`~/.local/share/amp/threads/T-*.json`（macOS 也是这里），每个 thread 一个 JSON 文件。以服务端为准，本地副本可能不全 [I]。
- 字段：
  - 基本：`id`、`created`（毫秒）、`title`。
  - 项目：`env.initial.trees[].displayName`。
  - 消息：`messages[{role, content（Anthropic 块）, usage{model, inputTokens, outputTokens, cacheCreationInputTokens, cacheReadInputTokens, credits, timestamp}}]`。
  - 用量账本：`usageLedger.events[{timestamp, model, tokens{input, output, total}, toMessageId, credits}]`。
- **坑**：用 GPT 系列模型的 thread 里，`cacheCreationInputTokens` 实际是“未缓存的输入”。

## 7. Goose [S block/goose@bcf2177，1.63.0]

- 路径：用 XDG 规则（etcetera 库），所以 macOS 也在 `~/.local/share/goose/sessions/sessions.db`；老安装可能在 `~/Library/Application Support/Block/goose/`。1.10 之前存成 `<id>.jsonl`，新版会导入这些旧文件 [D]。
- 数据库：SQLite WAL，`schema_version` 当前是 18。
- 表结构：
  - `sessions`：`working_dir`、`provider_name`、`model_config_json`、`accumulated_*_tokens`、`accumulated_cost`、`parent_session_id`。
  - `messages`：`message_id`、`role`、`content_json`、`created_timestamp`（**秒**）、`metadata_json`。
  - `usage_ledger`：每次调用一行，字段 `model`、`cost`、`cost_source`、`is_compaction`。
- `content_json` 的块用 `type` 区分：
  - `text`；
  - `toolRequest{id, toolCall:{status:"success", value:{name, arguments}}}`；
  - `toolResponse{id, toolResult}`；
  - `thinking{thinking, signature}`；
  - `redactedThinking`、`systemNotification`。
- `metadata_json` 里有 `userVisible`、`agentVisible`，以及 `inference{provider, requestedModel, resolvedModel}`。压缩生成的消息会被标成 `agent_only`。

## 8. Crush [S charmbracelet/crush@e833ada]

- 路径：每个项目一个 `.crush/crush.db`。要先读 `~/.local/share/crush/projects.json`（或 `CRUSH_GLOBAL_DATA` 指定的位置）找到所有项目。
- `sessions` 表：
  - `parent_session_id`；
  - `prompt_tokens`、`completion_tokens`、`cost`，**只有会话级的汇总**；
  - `summary_message_id`、`summary_cut_message_id`；
  - 时间用 **unix 秒**。
- `messages` 表：`role`、`model`、`provider`、`finished_at`、`is_summary_message`，以及 `parts`。
- `parts` 是 `[{type, data}]` 形式的 JSON，`type` 有：
  - `text`；
  - `reasoning{thinking, signature, responses_data}`；
  - `tool_call{id, name, input(字符串), finished}`；
  - `tool_result{tool_call_id, content, is_error}`；
  - `finish{reason, time}`；
  - `sub_agent_report`。
- 子 agent 会话的 id 是 `"<messageID>$$<toolCallID>"`。

## 9. GitHub Copilot CLI [D changelog：github/copilot-cli@10bd9d3；S github/copilot-sdk@89c98b3 里生成的事件类型]

- 路径：`~/.copilot/session-state/<id>/events.jsonl`，SDK 的 e2e 测试断言过这个路径。同一目录下还有 `session.db`。可以用 `COPILOT_HOME` 改位置。旧版存在 `history-session-state/`。
- 每行的外层：`{type, id, parentId, timestamp, data, ephemeral?, agentId?}`。ccusage 的适配器就是按这个结构读文件的，所以磁盘格式和 SDK 类型一致基本可信。
- 事件类型：
  - 会话：`session.start{copilotVersion, context}`、`session.idle`、`session.shutdown{modelMetrics, codeChanges}`。
  - 对话：`user.message`、`assistant.message`、`assistant.reasoning`。
  - 用量：`assistant.usage{model, inputTokens, outputTokens, cacheReadTokens, cacheWriteTokens, cost}`。
  - 工具：`tool.execution_start` 和 `tool.execution_complete`，字段 `toolCallId`、`toolName`、`arguments`、`success`、`result`。
  - 子 agent：`subagent.started`、`subagent.completed`。
  - 压缩：`session.compaction_start`、`session.compaction_complete`。
  - 回退：`session.snapshot_rewind`。
- `parentId` 把事件连成树；`*_delta` 一类事件通常带 `ephemeral` 标记。

## 10. Qwen Code / Kimi（简要）

- **Qwen Code** [S QwenLM/qwen-code@0d631a69]：`~/.qwen/projects/<sanitized-cwd>/chats/<id>.jsonl`。
  - 每行是一个 `ChatRecord`：`uuid`、`parentUuid`、`type`（`user`、`assistant`、`tool_result`、`system`）、`subtype`（如 `chat_compression`、`rewind`）、`cwd`、`gitBranch`、`message`（genai Content）、`usageMetadata`、`model`。
  - 结构和 Claude Code 很像。
- **Kimi CLI（Python 版）已归档**：`~/.kimi/sessions/<md5(cwd)>/<id>/context.jsonl`，里面有特殊行 `_checkpoint` 和 `_usage`。
- **Kimi Code**（取代 Kimi CLI）[D docs，MoonshotAI/kimi-code@fa8797a]：
  - 目录 `~/.kimi-code/sessions/<workDirKey>/<id>/`，下有 `state.json` 和 `agents/<main|subagentId>/wire.jsonl`。
  - wire 的记录类型有 `metadata{protocol_version}`、`turn.prompt`、`turn.ended`、`token_counting.measured`。

## 11. OpenHands [S OpenHands/software-agent-sdk@943ad37]

- 仓库变化：`All-Hands-AI/OpenHands` 现在是另一个产品 “Agent Canvas”。agent 本身在 `openhands-sdk` 加 OpenHands-CLI 里（CLI 最后一次提交是 2026-10-22）。
- 路径：`~/.openhands/conversations/<id>/` 下有：
  - `base_state.json`；
  - `events/event-<idx:05d>-<event_id>.json`，每个事件一个文件，idx 至少 5 位。
- 事件字段：
  - 每个事件都有：`kind`（类名，如 `MessageEvent`、`ActionEvent`、`ObservationEvent`、`AgentErrorEvent`、`SystemPromptEvent`、`Condensation`）、`id`、`timestamp`、`source`（`agent`、`user`、`environment`）、`parent_id`。
  - `ActionEvent` 另有：`thought`、`reasoning_content`、`thinking_blocks`、`responses_reasoning_item`（加密）、`tool_name`、`tool_call_id`。
  - `ObservationEvent` 另有：`observation`、`action_id`。
  - `Condensation` 另有：`forgotten_event_ids`、`summary`。
- `base_state.json` 的字段：
  - `agent.llm.model`；
  - `execution_status`，取值 `idle`、`running`、`paused`、`finished`、`error`、`stuck`、`deleting`；
  - `stats.usage_to_metrics`；
  - `leaf_event_id`，表示当前分支的头。
- 旧的 V0 版本存在 `~/.openhands/sessions/<sid>/events/<n>.json` [I，未核实]。

---

## 已有的开源工具

| 工具 | repo@sha（日期） | 支持的 harness | 特点 |
|---|---|---|---|
| **agentsview** | wesm/agentsview@e1151c2（12-11） | 涵盖本清单全部，外加 Cursor IDE、Kiro、Windsurf、Zed 等几十种 | Go 写的，解析器最全，处理边界情况的最佳参考；支持搜索和成本统计 |
| **cass** | Dicklesworthstone/coding_agent_session_search@154df16（12-10） | 本清单大部分（含 Cursor、Aider、Crush、Goose、OpenHands、Kimi Code） | Rust TUI，带全文索引，代码在 `src/connectors/*.rs`，跟你的技术栈最接近 |
| **ccusage** | ryoppippi/ccusage@2637e8e（12-11） | Claude、Codex、OpenCode、Amp、Droid、pi、Copilot、Gemini，以及 `rust/adapters` 下的 cline、goose、kimi、qwen | 只统计用量和成本；核心已有 Rust 实现 [I] |
| **tokscale** | junhoyeo/tokscale@292f84c（12-08） | 约 60 个客户端（按 README 计） | token 和成本排行榜；Cursor 的数据走 API |
| **agent-sessions** | jazzyalex/agent-sessions@00b0922（12-10） | 以 Antigravity 为主，另有 Codex、Claude、Gemini、OpenCode、Copilot、Cursor | macOS 原生应用 |
| **SpecStory** | specstoryai/getspecstory@56b2cee（12-09） | Cursor、Claude、Codex、Copilot、Gemini、OpenCode、Qwen | 把会话导出成 markdown |
| **splitrail** | Piebald-AI/splitrail@5ab50a2（12-10） | Claude、Codex、Gemini、OpenCode、Cline、Roo、Copilot、Qwen、pi | Rust 写的用量追踪工具 |
| claude-code-log | daaain/claude-code-log@669c29d（12-06） | 主要是 Claude Code | 把会话转成 HTML 和 MD |
| sniffly | chiphuyen/sniffly@a237d7e（**2025-08，已停滞**） | Claude Code | 仪表盘 |

---

## 统一 schema 要处理的问题

1. **同一 harness 有多代格式并存**：opencode 有三代，Gemini 有 json 和 jsonl，Cline 有 Legacy 和 SDK，Goose 有 jsonl 和 sqlite。同一会话的 id 可能在两处出现，要去重，并记下数据来自哪一代。
2. **写入方式多样，不能假设只追加**：原地 UPDATE、整文件重写、带补丁或回退操作的 JSONL、每个事件一个文件，各家都有。统一模型要支持“替换事件”和保存修订版本。
3. **工具调用和结果的配对方式不同**：有的在同一条记录里用状态机表示（opencode、Gemini），有的是两条记录按 id 配对（Anthropic、Copilot、OpenHands、Goose），有的只能从文本里解析（Aider）。另外，`input` 可能是字符串，也可能是对象。
4. **token 的粒度不同**：有按步、按消息、按会话汇总三种（Crush、Goose）。还要注意几处坑：opencode V1 的 step 用量会重复计算；Amp 和 Gemini 的 cache/total 含义与常规不同。成本要标明是记录下来的，还是按价格表算出来的，用 `cost_source` 字段区分。
5. **推理内容有几种形态**：明文；只有摘要（Gemini）；加密或签名数据（`native`、`encrypted_content`、`redacted_thinking`、`signature`）。最后一种原样保存，不要渲染。
6. **时间格式五花八门**：毫秒（opencode、Amp）、秒（Crush、Goose）、ISO 字符串（Gemini、Copilot、OpenHands、Qwen）、不带时区的本地时间（Aider）。
7. **层级关系有三种表达方式**：用父 id 列（opencode、Goose、Crush、Cline、Roo），用目录嵌套（Gemini、Cursor、Kimi Code、Cline），用事件树（Copilot、Qwen、OpenHands）。此外还有 fork（opencode）。rewind 和截断只是把消息隐藏起来，并不删除，所以要同时支持“当前分支”和“完整历史”两种视图。
8. **压缩时摘要和原文共存**，原文只是被标成对模型不可见。各家的标法：`agentVisible`、`condenseParent`、`summary_cut_message_id`、`forgotten_event_ids`、compaction 消息。统一模型要能分别给出“UI 历史”和“模型上下文”。
9. **项目归属的标识方式不同**：slug 注册表、sha256、md5、清洗过的 cwd、编码后的路径、`projects.json`；cwd 还可能是相对路径。
10. **读 SQLite**：只读打开、保留 WAL、处理 `SQLITE_BUSY`；按列和表是否存在来判断 schema 版本。
11. **隐私**：Cursor 的 `state.vscdb` 里有 token，Cline 的数据目录里有 `secrets.json`，都要排除。
12. **媒体**：有的是内联 base64（Cline、Gemini），有的是外部 blob 文件（opencode）。要设大小上限，并懒加载。