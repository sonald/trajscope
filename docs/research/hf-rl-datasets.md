> 调研子代理原始报告（HuggingFace 上的 agent / RL 轨迹数据集、远程读取方式、交换格式；数据集信息来自 HF Hub API 与 datasets-server，主线程已对全部 44 个 repo id 复核存在），2026-12-11 生成。厂商功能为其文档/changelog 自述；论文与链接未逐条人工核实，引用前请点开确认。

# 轨迹数据源调研（2026-12-11，Hub API / datasets-server / 源码 HEAD 实测）

## 先说结论

- **规模**：最大的两个数据集已到千万行级。`AlienKevin/SWE-ZERO-12M-trajectories` 有 1229 万行、36 GB parquet；`nvidia/Nemotron-Post-Training-Dataset-v1` 有 2566 万行、203 GB。
- **形态**：至少 9 种，没有一种占主导。
- **ATIF 已是事实上的汇合点**：Harbor 默认 `ATIF-v1.8`，ADP 的代码也改用了 ATIF；但 ADP 放在 HF 上的旧数据仍是 `class_` 格式。
- **远程读取有两个坑**：
  - 行组大、又没有页索引的 parquet，不适合远程随机读。实测（经代理）：从一个 2 GB 文件里取同一 instance 的 3 条轨迹的嵌套列，用了 367 s；只聚合元数据列只要 9.5 s。
  - `/statistics` 不支持嵌套列。
- 标"未确认"的条目只来自数据集卡片，没有用实际数据核对。

## A. HF 数据集

所有 repo id 都已通过 `/api/datasets/{id}` 确认存在。

**口径说明**
- **行数**：取自 datasets-server `/size`。标 `≥` 的是 `partial:true`，即只转换了前 5 GB，不是全量。
- **大小**：默认是 parquet 字节数；非 parquet 数据集取的是转换后的 parquet。标 `stor` 的是 `usedStorage`，含历史版本，只能当上限。
- **门控**：`auto` 表示需要先点同意并带 token 访问，datasets-server 对这类数据集返回 401。

| repo | 类别 | 行数 / 大小 | 格式 | 轨迹形态 | 标签列 | 门控 |
|---|---|---|---|---|---|---|
| `nebius/SWE-agent-trajectories` | SWE | 80,036 / 1.1 GB | parquet | `trajectory: list<{role,text,system_prompt,mask,cutoff_date}>`（SWE-agent 文本动作） | `target`(=resolved), `exit_status`, `generated_patch`, `eval_logs`, `model_name`, `instance_id` | 否 |
| `nebius/SWE-rebench-openhands-trajectories` | SWE | 67,074 / 2.08 GB；单文件 17 个 RG，最大 RG 压缩后 128 MB、解压后 1 GB | parquet | OpenAI 消息 + `tool_calls[{id,type,function{name,arguments}}]`，另有 `tools` 列 | `resolved`(int), `exit_status`, `gen_tests_correct`, `pred_passes_gen_tests`, `model_patch` | 否 |
| `nebius/SWE-rebench-leaderboard-trajectories` | SWE 排行榜 | 27,348（2 个 config）/ 0.67 GB | parquet | `trajectory` 是 JSON 字符串，Nebius 自定 schema `1.1.0`：`events[]{seq,type}`，type 取值见注①；另有 `usage{tokens{input,cached_input,cache_creation,output,reasoning},cost_usd}` 和 `normalization{truncated_tool_results,…}` | `resolved`, `exit_status`, `model`/`canonical_model`/`company`/`scaffold`/`reasoning_effort`, `run_index`, `task_month` | 否 |
| `SWE-bench/SWE-smith-trajectories` | SWE | 76,002 / 3.2 GB；分三个 split：tool 24,100、xml 26,076、ticks 25,826 | parquet | `messages` 是 JSON 字符串，消息多出 `agent`, `message_type`, `thought` 键；`content` 可能是 str，也可能是 `[{type,text}]`。三个 split 推测是三种工具调用渲染方式，卡片没有说明 | `resolved`, `model`, `traj_id`, `instance_id`, `patch` | 否 |
| `SWE-Gym/OpenHands-Sampled-Trajectories` | SWE | 6,055 / 0.3 GB | parquet | OpenAI tool-calls + `tools` | `resolved`, `run_id`（编码了模型和温度）, `test_result{git_patch,report{resolved,…}}` | 否 |
| `R2E-Gym/R2EGym-SFT-Trajectories` | SWE | 3,231 / 56 MB | parquet | `messages[{role,content}]`，工具调用以 XML 写在文本里 | 无（只收成功轨迹） | 否 |
| `AlienKevin/SWE-ZERO-12M-trajectories` | SWE（免执行环境） | 12,290,800 / 36 GB；1,230 个分片，抽查的 1 个分片是 1 万行、1 个 RG | parquet | `messages[{role,content}]` | `exit_status`, `duration_sec`, `trajectory_format`；没有 reward | 否 |
| `OpenHands/CodeScout_Training_Rollouts` | RL rollout | 54,845（14B 和 4B 两个 config）/ 0.6 GB | parquet（`optimized-parquet`） | `chat_messages{messages[{content:[{type,text,cache_control}],role,tool_calls,tool_call_id,name}],tools}` | `reward_dict{file_reward,module_reward,entity_reward,multilevel_localization_f1_reward,…}`, `step`, `rollout_number` | 否 |
| `sweagent/iter2-rl-rollouts` | RL rollout（GRPO） | 训练轨迹文件 23,139 个，其中已评分 20,248 个；另有评测轨迹 5,330 条；共 3.1 GB | tar.gz，每条轨迹一个 JSON | `<instance_id>_<sample_index>.json`，含 messages, `model_patch`, `exit_status`, `token_ids`, `loss_mask` | 同名的 `_rewards.json`：`resolved`, `tests_run/passed`, f2p/p2p（来自卡片，未解包核对） | 否 |
| `OpenHands/openhands-feedback` | SWE（OpenHands V0 事件流） | 275 / 117 MB | parquet | `trajectory[{id,timestamp,source,action,observation,message,content,extras(JSON str)}]` | `feedback`(正/负), `version`, `permissions` | 否 |
| `harborframework/terminal-bench-2-leaderboard` | 终端 | 超过 10 万个文件（Hub 列表被截断）/ stor 122 GB；viewer 只显示 445 行任务元数据 | 原始目录树 | 每个 trial 一个目录，含 `agent/trajectory.json`（如 `ATIF-v1.2`）、`result.json`、`verifier/ctrf.json` 和原始 agent 日志（例如 Claude Code 的 `sessions/projects/*.jsonl`）。不是每个 trial 都有 ATIF，见注② | `result.json` 里的 `verifier_result.rewards.reward`、`agent_result.{n_input_tokens,n_output_tokens,cost_usd}`、各阶段时间 | 否（`harborframework/terminal-bench` 是 auto） |
| `open-thoughts/AgentTrove` | 终端（terminus-2） | 1,696,847 / 19.6 GB | parquet | `conversations[{role,content}]`，动作是写在文本里的 JSON | `agent`, `model`, `task`, `episode`, `run_id`, `trial_name`, `result`, `verifier_output`, `judgment`, `original_teacher` | 否 |
| `nvidia/Nemotron-RL-Agentic-Terminal-Pivot-v1`（同系列还有 `-SWE-`、`-Function-Calling-`、`-Conversational-Tool-Use-Pivot-v1`） | RL 提示集（NeMo Gym） | 31,111 / 107 MB（stor 1.5 GB）。SWE 版的行数有矛盾，见注③ | jsonl | `responses_create_params{input[],tools}`，即 Responses API 的输入，内容是截到某个 pivot 步为止的轨迹前缀 | `expected_answer` 或 `expected_action`, `pass_rate(_total/_passed)`, `metadata{harness,teacher_model,pivot_agent_turn_index}` | 否 |
| `Salesforce/APIGen-MT-5k` | 工具调用（τ 风格） | 5,000 / 单个 JSON | json | ShareGPT `conversations[{from∈human/gpt/function_call/observation,value}]`；`tools` 和 `system` 是字符串 | 无 | 否 |
| `Salesforce/xlam-function-calling-60k` | 工具调用 | 60k（卡片数字） | json | 单轮，`query`/`answers`/`tools` 都是 JSON 字符串（未确认：viewer 返回 401） | 无 | auto |
| `AgentSuite/tau-bench-trajectories` | τ-bench | 30 个模型 × 165 个任务，约 4,950 行 | 30 个 jsonl，viewer 读不了 | `messages[{role,content,turn_idx,…}]`，另有 `sampling_params` 和 `user_sampling_params` | `eval_result{score,db_match}`, `meta{is_correct,finish_reason,reward_details{db_reward},agent_cost,user_cost,task_description{actions}}` | 否 |
| `nvidia/Nemotron-Agentic-v1` | 工具调用 / 交互 | 19,028 + 316,094（卡片数字） | jsonl | OpenAI `messages` + `tools[{type,function{…},strict}]` | `reasoning`(on/off), `used_in`；judge 只用于过滤，没有存成列 | 否 |
| `tuandunghcmut/toolbench-v1`（非官方镜像） | ToolBench | 188,304 / 0.54 GB | parquet | 列式 ShareGPT：`conversations{from:list<str>, value:list<str>}` | 无 | 否 |
| `osunlp/Mind2Web` | Web | ≥1,009 个任务（partial）/ stor 16 GB | json | `actions[{action_uid,raw_html,cleaned_html,operation{op,value},pos_candidates,neg_candidates}]`, `action_reprs` | 无（人类示范） | 否（`Online-Mind2Web` 是 auto） |
| `xlangai/AgentTrek` | Web | 52,594 / 单个 1.8 GB JSON | json | `messages[{role,content}]`，AXTree 和动作写在文本里 | 无 | 否 |
| `xlangai/aguvis-stage2` | GUI | 每个来源一个 JSON 数组，图片打成 zip 分卷 / stor 168 GB | json + zip | LLaVA 式 `{image, conversations[{from,value}]}`，用 `<image>` 占位，动作是 pyautogui 代码文本 | 无 | 否（`xlangai/osworld2.0-trajectory` 是 auto） |
| `webarena-x/webarena-infinity-trajectories` | Web | 2,329 条轨迹；viewer 只当作 23,622 张图片显示 | 目录 + png | browser-use 格式 `history[{model_output{thinking,next_goal,action[]},result[],state{url,screenshot_path},metadata{step_start_time}}]` | `result.json{passed,verifier_message,elapsed,steps}` | 否 |
| `open-r1/OpenR1-Math-220k` | 推理 | 225,129（all）/ 93,733（default）/ 8.4 GB | parquet | 每题多次采样：`generations: list<str>`，与 `correctness_math_verify: list<bool>`、`is_reasoning_complete`、`finish_reasons` 按下标对齐 | `correctness_count`，可直接算 pass@k | 否 |
| `PrimeIntellect/SYNTHETIC-2` | 推理（多模型） | ≥5,363（partial）；66 个分片 | parquet | 宽表：每个模型一组列，`{model}_responses: list<str>` 和 `{model}_avg_reward` | `verification_info`（测试用例，JSON 字符串） | 否 |
| `open-thoughts/OpenThoughts3-1.2M` | 推理 SFT | 1.2M / 28 GB | parquet | ShareGPT，`<think>` 写在 `value` 里 | `difficulty`, `source`, `domain` | 否 |
| `nvidia/Nemotron-Post-Training-Dataset-v1` | 后训练 | 25,659,642 / 203 GB | parquet，每个 RG 1000 行 | `messages[{role,content,tool_calls}]`，`metadata` 是 JSON 字符串 | `generator`, `reasoning`, `category` | 否（v2 是 auto） |
| `zai-org/AgentInstruct`（原 THUDM） | 通用 agent SFT | 1,866 | parquet | ShareGPT `{from,value,loss}`，每轮带 loss 标记 | 无 | 否 |
| `internlm/Agent-FLAN` | 通用 agent SFT | 7 个 jsonl / stor 0.2 GB | jsonl | `{conversation[{role,content,loss?}], id}` | 无 | 否 |
| `neulab/agent-data-collection`（ADP） | 汇总，23 个子集 | stor 649 GB | jsonl | 每个子集有 `full_raw`、`full_std`、`full_sft_{openhands,sweagent,agentlab}`。std 是 `{id, content[{class_,…}], details}`，在 db 和 webshop 子集里实际只见到 `text_observation`、`message_action`、`code_action`、`api_action` 四种 | 无 | 否 |
| `ibm-research/codex_swebenchpro_traces_Otel` | OTel | 610 个 jsonl | jsonl | `{trace_id, spans[{span_id,parent_span_id,name,kind,attributes{gen_ai.input.messages(parts JSON),gen_ai.output.messages,gen_ai.tool.definitions},resource_attributes}]}`。每次 LLM 调用一个 span，带累积历史；assistant 内容已打码 | 无 | 否 |

**表注**
- ① Nebius `events[].type` 的取值：`prompt`、`attempt_start`、`tool_call`、`tool_result`、`assistant_message`、`background_task`、`attempt_end`、`final_message`。
- ② Harbor 排行榜：列出的文件里 `trajectory.json` 只有 2,115 个，而 `result.json` 有 6,516 个，所以不是每个 trial 都有 ATIF，读取时要能回退到原始日志。
- ③ Nemotron SWE-Pivot：viewer 显示 ≥50,308 行，卡片却写 6,436，两者矛盾，没有核实哪个对。

**其他已核实的仓库**
- **与表中形态相同的**：
  - `nvidia/SWE-Zero-openhands-trajectories`：318k 行 / 12.2 GB，OpenAI tool-calls。
  - `open-thoughts/OpenThoughts-Agent-v1-SFT`：15k 行，schema 同 AgentTrove。
  - `Kwai-Klear/SWE-smith-mini_swe_agent_plus-trajectories-66k`：66k 行，`{role,content}`。
  - `nvidia/Llama-Nemotron-Post-Training-Dataset`：≥1.13M 行 jsonl，`input[]` + `output` 字符串，另有 `generator`、`reasoning`。
- **只有题目、没有 rollout**：
  - `agentica-org/DeepScaleR-Preview-Dataset`：40k 题。
  - `Skywork/Skywork-OR1-RL-Data`：119k 题，采用 verl 输入格式（`prompt`, `reward_model{ground_truth,style}`, `extra_info`）。
- **基准或定位数据，不是轨迹**：
  - `gorilla-llm/Berkeley-Function-Calling-Leaderboard`：viewer 报 "No supported data files"。
  - `OS-Copilot/OS-Atlas-data`：viewer 被关闭，816 GB。
- **读不了**：`agent-evals/hal_traces` 有 380 个 zip，每个里只有一个约 1.2 GB 的 `*.json.encrypted`，需要 HAL 的解密工具。
- **编码 agent 会话日志**：
  - `MaxDevv/real-pi-coding-agent-traces-sessions`：pi 会话 jsonl。`type∈session/message`，`message.role∈user/assistant/toolResult`，parts 为 `text/toolCall`，带 `usage` 和 `stopReason`。
  - `nlile/misc-merged-claude-code-traces-v1`：32k 行，每次 API 请求一行；`messages_json`、`tools_json`、`claude_log`、`chatml` 都是字符串。
  - `ChrisDing1105/unified-agent-trajectories`：`messages`、`tools`、`metadata` 是 JSON 字符串，另有 `score`、`termination_reason`、`images`。
- **名不副实**：`microsoft/orca-agentinstruct-1M-v1`，1M 行，`messages` 是 JSON 字符串，内容不是 agent 轨迹。
- **SWE-bench experiments**：Hub 上没有，只在 GitHub `SWE-bench/experiments` 和 S3 上，需要单独写适配器。

## B. 不下载全量数据的读取方法

### 1. Parquet 转换
- **两个入口**：
  - `GET https://huggingface.co/api/datasets/{id}/parquet`，返回 `{config:{split:[url]}}`。
  - `datasets-server.huggingface.co/parquet?dataset=`，返回 `parquet_files[{url,size}]`；文件在 `refs%2Fconvert%2Fparquet/{config}/{split}/0000.parquet`。
- **只转前 5 GB 的情况**：非 parquet 数据集，或大于 5 GB 的数据集，只转换前 5 GB，放在 `partial-{split}` 目录，并标 `partial:true`。
- **大行组改写规则未必触发**：按文档，原生 parquet 的行组过大时会被改写（建议每个行组解压后 100–300 MB）。但实测 nebius openhands 的行组解压后有 1 GB，转换结果仍是原文件、`partial:false`，规则没有触发。
- 转换后的分片每个约 500 MB。

### 2. datasets-server 各端点
- `/is-valid`：返回能力位。nebius openhands 的结果是 `{"search":true,"filter":true,"statistics":false}`。
- `/rows`：`offset`、`length≤100`。
- `/first-rows`：内容会截断。
- `/search`：DuckDB 全文检索（BM25），超过 5 GB 只索引前 5 GB。
- `/filter`：`where` 支持 `"col"=v` 与 AND/OR/NOT 组合，`orderby` 支持 `"col" DESC`，`length≤100`。
- `/statistics`：每列 10 个 bin 的直方图、`string_label` 频次、`string_text` 长度分布。
- 另有 `/size`、`/info`、`/splits`、`/croissant`。

**实测**
- SWE-smith 的 `tool` split：
  - filter `"resolved"=true` 返回 9,427 行。
  - search `django` 返回 1,041 行。
  - statistics 给出了 model 频次（claude-3-7 17,715 / claude-3-5 5,751 / gpt-4o 634）。
- nebius openhands：
  - filter 和 search 第一次都返回 "the dataset index is loading"；之后 filter 重试成功，search 没有重试。
  - statistics 直接报错 `Nested data conversions not implemented for chunked array outputs`，原因是 list<struct> 列。

**结论**：这些端点只适合做预览或兜底，不能当主查询路径。

### 3. `hf://` 路径
- **DuckDB**（≥0.10.3）原生支持 `hf://datasets/{id}/{glob}`；用 `@~parquet` 指向转换分支，用 `CREATE SECRET (TYPE HUGGINGFACE, TOKEN …)` 提供 token。hub-docs 还提到 `hf_dataset('id')` 表函数和 `hf datasets sql` CLI，这两项未测。
- **Polars**：`pl.scan_parquet("hf://datasets/…")`。
- **Python**：`huggingface_hub.HfFileSystem`（fsspec）。
- **新出现的 `hf://buckets/…`**：Storage Buckets，S3 式对象存储、无版本控制，用来放训练日志或 rollout。

**实测**（DuckDB 2.0.1，全部经代理）
- 对 2 GB 单文件算 `count/sum(resolved)/count distinct repo`：9.5 s（67,074 行 / 32,161 resolved / 1,823 个 repo）。
- 在 `@~parquet` 某个 split 上 `GROUP BY model`：11 s。
- 按 `instance_id` 取 3 条轨迹的 `trajectory` 列：367 s，相当于把约 2 GB 的嵌套列整列扫了一遍。这次的过滤条件是子查询，所以没法判断 RG 统计能否剪枝；改用字面量重测时 SSL 出错，没有拿到结果。

### 4. Range 请求与 Xet
- **跳转**：`resolve/main/{file}` 返回 302，跳到 `us.aws.cdn.hf.co/xet-bridge-us/…`。响应头带 `accept-ranges: bytes`、`x-xet-hash`、`x-linked-size`。
- **按字节读**：`Range: bytes=-8` 返回 206，内容以 `PAR1` 结尾，所以 footer、行组、列块都能按字节范围读取。
- **缓存键**：`POST /api/datasets/{id}/paths-info/main` 返回 `xetHash`、size、lastCommit，可以用作缓存键。
- **去重**：Xet 用约 64 KB 的内容定义分块（CDC）做去重。
- **"optimized parquet"**：HF 推荐的写法，标签为 `format:optimized-parquet`。写入参数是 `use_content_defined_chunking=True` + `write_page_index=True`（pyarrow ≥21），带页索引，可以按页随机访问。
- **页索引实测**：抽查的 4 个文件都没有页索引。
  - nebius：17 个 RG。
  - SWE-ZERO：1 个 RG，28 MB。
  - AgentTrove：每个 RG 约 1000 行、约 15 MB。
  - Nemotron-v1：每个 RG 1000 行、约 2 MB。
- **zip / tar 的差别**：
  - zip 和 Inspect 的 `.eval`（也是 zip）可以先用 range 读中央目录，再按成员读取；已在 HAL 的 zip 上实测。
  - tar.gz 没有中央目录，不能随机访问，必须整包流式读取。`sweagent/iter2-rl-rollouts` 属于这种情况。

### 5. 建议
- 打开数据集时，先用 `paths-info` 加 parquet footer 建一个"文件 → RG → 行区间"的索引。
- 元数据列（id、标签、模型、长度）走远程列投影。
- 大文本和嵌套列按 RG 懒加载，本地缓存以 `xetHash` 为键。
- jsonl、json、tar、目录树这类没法按列读的，在后台流式转成本地 parquet：每个 RG 解压后约 64–128 MB，并写页索引。
- 门控数据集要带 HF token，访问 datasets-server 也一样。

## C. RL 框架的 rollout 落盘格式（源码 HEAD，2026-12）

| 框架（规范仓库） | 开关（默认值） | 路径与格式 | 每条记录的字段 | 是否有 token 级数据 |
|---|---|---|---|---|
| verl（`verl-project/verl`） | `trainer.rollout_data_dir` / `validation_data_dir`（默认 null） | `{dir}/{global_steps}.jsonl` | `input, output, gts, score, step, uid`；组 id 是 `uid` 第一个 `_` 之前的部分；val 另含 `reward_extra_info` 的各个键 | 没有，只存解码后的文本；仓库自带 `scripts/rollout_viewer.py` |
| OpenRLHF | 没有逐条 rollout 落盘 | 只有 wandb 表 `global_step,text,reward`，每步 1 行 | 内存里的 `Experience`：`sequences, action_log_probs, rollout_log_probs, advantages, rewards…` | 仅在内存中 |
| TRL GRPO | `log_completions`（默认 False） | `{output_dir}/completions/completions_{step:05d}.parquet`，可选推到 Hub | `step, prompt, completion`、每个 reward 函数一列、`advantage` 等；只保留最近 `generation_batch_size` 行 | 没有 |
| verifiers v1 | `vf-run` 一定会写 | `outputs/{run}/traces.jsonl`，每行一个 Episode | `Episode{id,group{id},task,traces[]}`；`Trace{rewards{name:{score,weight}},metrics,nodes,…}`；`MessageNode` 通过 `parent` 组成树 | 有：`token_ids, mask, logprobs, advantages, reference_logprobs…` |
| prime-rl | `monitors.file`（默认开） | 三类文件，见注④ | 记录内容就是 verifiers 的 Episode；trainer 侧数据以 `{bin,offset,count}` 引用 float32 | 有，并且自带随机访问索引 |
| SkyRL（`skyrl-project/SkyRL`） | `trainer.dump_eval_results`（默认 True）；`dump_data_batch`（默认 False） | `~/exports/dumped_evals/global_step_N_evals/{data_source}.jsonl`；`dumped_data/global_step_N_training_input.pkl` | eval：`input_prompt, output_response, score, stop_reason, env_class, env_extras, data_source`；pkl 里已去掉 reward 和 uid | 只有 pkl 里有 |
| rLLM | 训练用 `log_episodes`（默认 false）；`rllm eval --save-episodes`（默认开） | `…/episodes/{mode}_step_{s}_epoch_{e}/episode_hash…_id….json`；`~/.rllm/eval_results/…/episode_{idx}.json` | `Episode{trajectories[{uid,reward,steps[{observation,thought,action,reward,done,chat_completions}]}],is_correct,termination_reason}` | 模型里有 `prompt_ids/response_ids/logprobs/advantage` 字段，但要推理引擎填了才有 |
| ART（OpenPipe） | 调用 `model.log(groups, split)` 时写入 | `.art/{project}/models/{name}/trajectories/{split}/{step:04d}.parquet`（zstd） | `group_index, trajectory_index, reward, metrics, metadata, messages[{role,content,tool_calls,trainable}], trajectory_json, group_json` | 请求时要了 logprobs 才会保留 |
| AReaL（`areal-project/AReaL`） | `rollout.dump_to_file`（默认 False，还需要设 `fileroot`） | `{fileroot}/logs/{user}/{exp}/{trial}/rollout/{weight_version}/{task_id}.jsonl` | `task_id, sample_idx, seqlen, prompt_len, head_version, tail_version, reward, prompt, completion, segments[]` | 没有 |
| slime（THUDM） | `--save-debug-rollout-data PATH`（路径模板带 `{rollout_id}`），或 `--dump-details DIR` | `torch.save` 写的 `.pt`，内容 `{"rollout_id","samples":[Sample.to_dict()]}`；也可选 `.straw.json` 带索引归档 | `group_index, index, prompt, tokens, response, response_length, label, reward, loss_mask, rollout_log_probs, rollout_topk_*, status, metadata, weight_versions…` | 有（pickle 格式，需要用 Python 转换） |
| NeMo-RL | GRPO 始终写入 | `logs/train_data_step{N}.jsonl`；若开 `async_rl.log_full_train_data`，另写 `train_data_parquet/step-N/*.parquet` 和 `_manifest.json` | jsonl：`content, rewards, token_ids, token_loss_mask, advantages, generation_logprobs, prev_logprobs…`；parquet 另有 `group_id, sample_id, reference_logprobs, values, returns` | 有 |

**表注**
- ④ prime-rl 的三类文件：
  - `monitors/file/traces/stream/NNNNN.jsonl`：超过 5 GiB 后封存为 `.jsonl.zst`。
  - `stream.index.jsonl`：字段为 `line, offset, chunk, id, group, reward, advantage, tokens…`。
  - `annotations/{producer}/*.jsonl` 加 `.bin`。

**横向结论**
- **共同底线**：文本 + 标量 reward + step。step 有时只体现在目录名或文件名里；AReaL 用权重版本代替 step。
- **显式组 id**：verl、verifiers/prime-rl、ART、slime、NeMo parquet 有；TRL、SkyRL eval、NeMo jsonl 没有。
- **token 级数据落盘**：prime-rl/verifiers、slime、NeMo、SkyRL pkl。verl、TRL、AReaL 只存文本。
- **核对说明**：verl、TRL、NeMo、prime-rl、ART 的关键路径都已对源码 grep 抽查；仓库改名是靠 github 的 301 跳转确认的（gh 没有登录）。

## D. 交换格式与标准（对照源码 HEAD）

### ATIF（`harbor-framework/harbor`，原 laude-institute）
- **版本**：`schema_version` 从 `ATIF-v1.0` 到 `v1.8`，默认 v1.8。规范在 `rfcs/0001-trajectory-format.md`。单个 JSON 文件，模型设 `extra=forbid`。
- **Trajectory 字段**：`schema_version, session_id, trajectory_id, agent{name,version,model_name,tool_definitions,extra}, steps[], notes, final_metrics{total_prompt_tokens,total_completion_tokens,total_cached_tokens,total_cost_usd,total_steps}, continued_trajectory_ref, subagent_trajectories, extra`。
- **Step 字段**：`step_id, timestamp, source∈system|user|agent, model_name, reasoning_effort, message(str|ContentPart[]), reasoning_content, tool_calls[{tool_call_id,function_name,arguments,extra}], observation{results[{source_call_id,content,subagent_trajectory_ref[]}]}, metrics{prompt_tokens,completion_tokens,cached_tokens,cost_usd,prompt_token_ids,completion_token_ids,logprobs}, is_copied_context, llm_call_count, extra`。
- **版本演进**：
  - v1.3、v1.4：加入 token id。
  - v1.6：图片。
  - v1.7：subagent 和 `trajectory_id`，有破坏性变更。
  - v1.8：音频。
- **奖励不在 ATIF 里**：在 trial 的 `result.json` 中，字段为 `verifier_result.rewards{name:float}`。同一文件还有 `agent_result.rollout_details[{prompt_token_ids,completion_token_ids,logprobs,extra}]`，供 RL 使用。
- **周边**：
  - Harbor 自带 `harbor-atif2otel`，经由 OpenInference 属性转成 OTLP。
  - ADP 的代码锁定 `ATIF-v1.7`，并用 `Metrics.cost` 而不是 `cost_usd`。
- **贴近度**：高，适合作为 steps 的骨架。

### OpenTelemetry GenAI
- **仓库与稳定性**：已迁到独立仓库 `open-telemetry/semantic-conventions-genai`（v0.1.0 是首个独立版本）。稳定性为 development。
- **span**：
  - `gen_ai.client.inference`，名字为 `"{gen_ai.operation.name} {gen_ai.request.model}"`。
  - 另有 `invoke_agent`、`create_agent`、`execute_tool`、`plan`。
- **operation 取值**：`chat, invoke_agent, execute_tool, invoke_workflow, retrieval, *_memory` 等。
- **属性**：
  - `gen_ai.provider.name`（仓库里已经没有 `gen_ai.system`）
  - `gen_ai.request.model`、`gen_ai.response.{id,model,finish_reasons}`
  - `gen_ai.usage.{input_tokens,output_tokens,cache_read.input_tokens,cache_write.input_tokens,reasoning.output_tokens}`
  - `gen_ai.conversation.id`、`gen_ai.agent.{id,name,version}`
  - `gen_ai.tool.{name,call.id,call.arguments,call.result,definitions}`
  - `gen_ai.system_instructions`、`gen_ai.input.messages`、`gen_ai.output.messages`
- **消息格式**：`{role, parts[], name, finish_reason}`；part 类型有 `text, tool_call{id,name,arguments}, tool_call_response{id,response}, reasoning, server_tool_call, blob, file, uri, compaction`。
- **评估**：用 event `gen_ai.evaluation.result{name,score.value,score.label,explanation}`。
- **实例**：IBM 的 OTel 数据集就是这种格式。
- **贴近度**：中。它是线协议，适合做导入导出层；没有 token id 和 logprob，schema 也还在变。

### OpenInference（semconv 0.1.48）
- **span 类型**：`openinference.span.kind∈LLM/CHAIN/TOOL/AGENT/RETRIEVER/…/EVALUATOR`。
- **扁平索引属性**：例如 `llm.input_messages.0.message.tool_calls.1.tool_call.function.name`。
- **其他属性**：`llm.token_count.{prompt,completion,total,…}`、`session.id`、`evaluations.N.evaluation.{name,score,label,explanation}`。
- **读取**：需要先反扁平化。
- **贴近度**：中低，适合作为导入源。

### Inspect AI `.eval`
- **容器**：ZIP，成员默认用 zstd 压缩。成员有：
  - `header.json`：不含 samples 的 EvalLog
  - `summaries.json`
  - `reductions.json`
  - `samples/{id}_epoch_{n}.json`
  - `_journal/*`
- **新的分块布局**：`samples/{id}_epoch_{n}/{sample,skeleton,metadata}.json`、`events/{start}.json`、`messages/{start}.json`。
- **随机访问**：先读中央目录，再按成员发 range 请求，所以可以只读 header 和 summaries 生成列表，样本按需加载。允许重名成员，以最后一个为准。
- **EvalSample 字段**：`id, epoch, input, target, messages, output, scores{name:Score{value,answer,explanation,metadata}}, events, model_usage, total_time, working_time, error, attachments…`。
- **events**：约 27 种，包括 `model/tool/score/state/span_begin/span_end/subtask/compaction/branch…`。
- **token 数据**：有 logprob，没有 token id。
- **贴近度**：高，是评测场景里最完整的格式，但 schema 庞大，且偏向 Python。

### SWE-agent `.traj`（v1.1）与 mini-swe-agent
- **SWE-agent 结构**：JSON，顶层为：
  - `trajectory[{action,observation,response,thought,state,execution_time,query,extra_info}]`
  - `history[{role,content,message_type,…}]`
  - `info{exit_status,submission,model_stats{instance_cost,tokens_sent,tokens_received,api_calls}}`
  - `replay_config`（JSON 字符串）
  - `environment`
- **mini-swe-agent**：`{trajectory_format:"mini-swe-agent-1.1", info{model_stats,exit_status,submission,mini_version,config}, messages[]}`。
- **奖励**：两者都没有。
- **贴近度**：低。

### OpenHands
- **V0 事件流**（即 openhands-feedback 的格式）：`id, timestamp, source, action|observation, args|extras, message, content, cause, tool_call_metadata, llm_metrics`。
- **V1**：在 `OpenHands/software-agent-sdk` 仓库。
  - 事件用 `kind` 区分类型，基础字段为 `{id,timestamp,source,parent_id}`。
  - `ActionEvent{thought,reasoning_content,thinking_blocks,action,tool_name,tool_call_id,tool_call,llm_response_id,critic_result}`
  - `ObservationEvent{tool_name,tool_call_id,observation,action_id}`
  - `MessageEvent{llm_message…}`
  - `TokenEvent{prompt_token_ids,response_token_ids}`
- **存储**：一个事件一个文件，`events/event-{idx:05d}-{event_id}.json`，另有 `base_state.json`。
- **贴近度**：中。V1 事件内容丰富，但文件很碎，用量是累计值。

### Docent
- **结构**：`AgentRun{id,name,description,transcripts[],transcript_groups[],metadata}`；`Transcript{messages[],metadata}`。
- **树形分组**：`TranscriptGroup` 通过 `parent_transcript_group_id` 组成树。
- **消息**：与 Inspect 同构，content 只有 text 和 reasoning。
- **得分与用量**：得分放在 `metadata.scores`；没有用量字段。
- **导入**：支持 Inspect 和 OTLP（`/v1/traces`）。
- **贴近度**：中，树形分组有用，但缺用量和多模态。

### 在 HF 上实际见到的私有格式
- Nebius `1.1.0` 的 `events[]`。
- Claude Code 和 pi 的会话 JSONL：每行 `type` + `message`，content blocks 是 `text/tool_use/tool_result/thinking` 或 `text/toolCall`。
- browser-use 的 `history[]`。
- NeMo Gym 的 `responses_create_params`。

### 评价
- **基座**：选 ATIF。它简单，带 token id 和 logprob，支持 subagent，Harbor 和 ADP 都已采用。
- **ATIF 缺的**：reward/score、多组件奖励、组 id、分支、span 树、工具耗时、loss mask 和 advantage。
- **从其他格式补**：
  - Inspect：span 树、分支，以及 zip 分块随机访问。
  - OTel：类型化的 parts 和 evaluation 事件。
  - verifiers/prime-rl：消息树，以及 token 流旁置（`.bin` + offset + 索引）。

## 规范模型必须吸收的 schema 变体

1. **消息容器**：
   - OpenAI 格式：`role, content, tool_calls[{id,type,function{name,arguments}}], tool_call_id, name`。
   - ShareGPT：`{from,value}`，`from` 取 human/gpt/system/function_call/observation，有的带 `loss`。
   - 列式 ShareGPT：`{from:[…],value:[…]}`。
   - OTel 的 `parts[]`。
   - Anthropic content blocks。
   - pi 的 `toolCall` 和 `toolResult`。
   - Responses API 的 input items。
   - ADP 的 `class_`。
2. **content 形态**：
   - 字符串，或 parts 列表。
   - 推理内容的四种位置：内联 `<think>`、`reasoning_content`、`thinking_blocks`、ATIF 的 `reasoning_content`。
   - 图片的三种表示：`<image>` 占位加旁置文件、相对路径、HF Image 特征。
3. **工具调用**：
   - 结构化调用里，`arguments` 有时是 JSON 字符串，有时是对象。
   - 也可能写在文本里：XML、bash 代码块、terminus 的 JSON、pyautogui 代码、SWE-agent 命令。
   - 调用与结果的配对方式各不相同：`tool_call_id`、`source_call_id`、`action_id`、`cause`，或按 `seq` 相邻。
4. **嵌套数据存成 JSON 字符串**：`messages`、`trajectory`、`tools`、`metadata`、`extras`、`replay_config`、`verification_info` 都有这种情况。需要按需解析，并能物化成列。
5. **一行代表什么不统一**：
   - 一行一条轨迹。
   - 一行一个问题加 N 个采样：`generations[]` 加 `correctness[]`，或 SYNTHETIC-2 那样每个模型一组列。
   - 一行一次 API 调用，带累积历史（Claude Code 请求日志、OTel span），需要做前缀去重。
   - 一行一个 pivot 前缀（NeMo Gym）。
   - 一个文件或目录一条轨迹（Harbor、webarena、tar、`.eval` 成员）。
   - 一个 episode 含多条轨迹（rLLM、ART group）。
6. **标签**：
   - `resolved`（bool 或 int）、`reward`/`score`（float）。
   - 多组件奖励：`reward_dict`、`rewards{name:{score,weight}}`。
   - 逐样本的 correctness 列表、`pass_rate`。
   - judge 或 verifier 的文本、`exit_status`/`termination_reason`、正负反馈。
   - 奖励放在单独文件里、按文件名 join（Harbor 的 `result.json`、sweagent 的 `_rewards.json`）。
   - 得分放在 metadata 里（Docent）。
7. **RL 的 token 级数组**：
   - prompt/response 的 token id，`loss_mask`/`response_mask`。
   - 多套 logprob：rollout、old、ref、trainer。
   - 标量或逐 token 的 advantage、entropy、`routed_experts`、top-k logprob。
   - 存放方式：内联、旁置 `.bin` 加 offset、`.pt`/`.pkl`、parquet 的 `list<int>` 列。
8. **分组与时间**：
   - 组 id 的来源：`uid` 前缀、`group_index`、`group.id`、`group_id`、`instance_id+run_index`、`task_id+sample_idx`。
   - 进度标记：step、epoch、`rollout_number`、权重或策略版本，有时只出现在目录名里。
   - attempt 和 retry。
   - 时间信息：有的是逐步时间戳，有的只有总时长。
9. **树与续接**：
   - subagent：ATIF 引用，或直接嵌入。
   - 分支：verifiers 的 `parent`、Inspect 的 branch。
   - 上下文压缩或 condensation 事件。
   - `continued_trajectory_ref`。
10. **容器与版本**：
    - parquet：行组从 1 到 17 个、2 MB 到 128 MB 不等，大多没有页索引。
    - jsonl 或 `.jsonl.zst`、单个巨大的 JSON 数组。
    - zip：`.eval`、加密的 HAL。
    - tar.gz、`.pt`、pickle、目录树、imagefolder。
    - 多版本并存：ATIF v1.0–v1.8、Nebius 1.1.0、mini-swe-agent-1.1、Inspect v2，ADP 的 `class_` 与 ATIF-v1.7 两套。
11. **元数据命名**：
    - 模型：`model`、`model_name`、`generator`、`canonical_model`，或编码在 `run_id`、列名里。
    - 脚手架：`scaffold`、`harness`、`agent`。
    - 用量与成本：`instance_cost`、`tokens_sent`、`n_input_tokens`、`usage{…}`、`gen_ai.usage.*`。
12. **脱敏与截断标记**：应作为一等字段建模。实例有：
    - Nebius 的 `normalization`：截断的工具结果、打码计数。
    - IBM 数据集用 lorem ipsum 替换了 assistant 输出。
    - Claude Code 把工具结果外置到 `tool-results/` 文件。

原始探测数据在 `/tmp/claude-1000/-home-deepin-work-experiments/ad5d1ad0-7ec0-5e26-98d2-cb7506860065/scratchpad/`：
- `hf/*.json`：各 repo 的 Hub、size、info、rows 响应。
- `summary.txt`：schema 汇总。
- `notes.md`：实测记录。
- `draft_A_B_D.md`：本报告。
- `src/`：各框架和标准的浅克隆。