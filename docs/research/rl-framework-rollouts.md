> 调研子代理原始报告（RL 训练框架的 rollout 持久化格式；依据各仓库 HEAD 源码；子代理原文为英文，未翻译），2026-12-11 生成。厂商功能为其文档/changelog 自述；论文与链接未逐条人工核实，引用前请点开确认。

RL frameworks: what each one persists per rollout, read from source at HEAD (Dec 2026)

**Canonical repos.** `gh` is not logged in and the unauthenticated API hit its rate limit, so these come from github.com HTTP 301 redirects:
- volcengine/verl → **verl-project/verl**
- NovaSky-AI/SkyRL → **skyrl-project/SkyRL**
- inclusionAI/AReaL → **areal-project/AReaL**

The other 8 repos returned 200, so no redirect was seen; that is not API-confirmed.

**HEAD dates:** verl 12-11 · OpenRLHF 11-27 · TRL 12-11 · prime-rl 12-10 · verifiers 12-10 · SkyRL 12-10 · rLLM 11-25 · ART 12-10 · AReaL 12-11 · slime 12-04 · NeMo-RL 12-10.

All citations are relative to each clone.

## 1. verl (verl-project/verl)
HEAD only has the v1 TransferQueue trainer; `ray_trainer.py` is gone.

**(a) On disk**
- **Flags:** `trainer.rollout_data_dir` and `trainer.validation_data_dir`, both `null` (off) by default (verl/trainer/config/ppo_trainer.yaml:201,204).
- **Path:** `{dir}/{global_steps}.jsonl`, one line per trajectory (verl/trainer/ppo/v1/trainer_base.py:1316-1349).
- **Keys:** `input, output, gts, score, step`, plus extras (trainer_base.py:1322-1331).
  - Train: the only extra is `uid` (trainer_base.py:1387-1424).
  - Val: also every `reward_extra_info` key, plus `uid` (trainer_base.py:1257-1287).
- **What `uid` holds:** the full key `{uid}_{session_id}_{index}`, so the group id is the part before the first `_` (verl/trainer/ppo/v1/tq_schema.py:16-19,46-48).
- **What `score` holds:** `rm_scores.sum(dim=1)` (trainer_base.py:1398).
- **Text only:** decoded with `skip_special_tokens=True`. No token ids or logprobs.

**(b) Tracker:** `trainer.log_val_generations` (default 0, ppo_trainer.yaml:198) logs a wide, val-only table with columns `step, input_1, output_1, score_1, …` (verl/utils/logger/tracking.py:817).

**(c) In memory**
- `AgentLoopOutput` (verl/experimental/agent_loop/agent_loop.py:88-112): `prompt_ids, response_ids, response_mask, response_logprobs, routed_experts, multi_modal_data, reward_score, num_turns, metrics, extra_fields`.
- In TQ these become `prompts/responses/response_mask/rollout_log_probs/loss_mask/input_ids/position_ids`, with tags `global_steps, min_global_steps, max_global_steps` (verl/trainer/ppo/v1/agent_loop_tq.py:233-270).
- Training adds `old_log_probs, ref_log_prob, values, advantages, returns` (trainer_base.py:1771,1815,1906).

`scripts/rollout_viewer.py` already reads these `.jsonl` directories (scripts/rollout_viewer.py:39).

## 2. OpenRLHF (OpenRLHF/OpenRLHF)
**(a) No per-rollout dump found.** The only jsonl, parquet, `torch.save` or `json.dump` writers under `openrlhf/` are for datasets and checkpoints.

**(b) Tracker**
- A wandb table with columns `["global_step","text","reward"]` (openrlhf/utils/logging_utils.py:84).
- It gets **one** row per step: the decoded `experiences[0].sequences[0]` and its reward (openrlhf/trainer/ppo_trainer.py:219-222,263).
- TensorBoard logs the same sample as text under `train/generated_samples` (logging_utils.py:128).

**(c) In memory:** `Experience` (openrlhf/trainer/ppo_utils/experience.py:28-70) holds `sequences, attention_mask, action_mask, action_log_probs, base_action_log_probs, rollout_log_probs, values, returns, advantages, kl, rewards, scores, response_length, truncated, total_length, index, prompts, labels, images, mm_train_inputs, info`. There is no `Samples` class at HEAD.

## 3. TRL (huggingface/trl)
**(a) On disk:** GRPOTrainer with `log_completions` (default False, trl/trainer/grpo_config.py:1024-1025).
- **Path:** `{output_dir}/completions/completions_{global_step:05d}.parquet` (trl/trainer/grpo_trainer.py:1370,3644-3661).
- **When:** on every `log()` call, with or without wandb.
- **Columns:** `step, prompt, completion`, one column per reward-function name, any user `log_extra` columns, and `advantage`.
- **Which rows:** only the last `generation_batch_size` rows, held in a deque (grpo_trainer.py:1184-1191).
- **Hub upload:** optional, via `log_completions_hub_repo` (grpo_trainer.py:1371-1392).

**(b) Tracker**
- GRPO logs the same dataframe as the wandb/trackio Table `"completions"`, plus an `image` column (grpo_trainer.py:3685).
- RLOO logs the tracker table only, with no parquet (trl/trainer/rloo_trainer.py:2056-2063).
- AsyncGRPO only prints with rich (trl/trainer/async_grpo_trainer.py:1534-1542).

**(c) In memory** (grpo_trainer.py:3076-3092): `prompt_ids, prompt_mask, completion_ids, completion_mask, advantages, num_items_in_batch, old_per_token_logps, sampling_per_token_logps, sampling_mask, ref_per_token_logps`.

## 4. verifiers (PrimeIntellect-ai/verifiers)
Paths below are under `verifiers/v1/`.

The repo is v1-only; the CLIs are `vf-run`, `vf-validate` and `vf-debug` (pyproject.toml:150-152). I found no `vf-eval`, `GenerateOutputs`, `RolloutOutput` or `metadata.json`.

**(a) On disk:** `vf-run` always writes.
- **Path:** `{output_dir}/{run.dir}/traces.jsonl`. `output_dir` defaults to `outputs` and `run.dir` to the run name (configs/cli/run.py:71-74,88-89; utils/trace_store.py:21).
- **Format:** one Episode per line, appended as each one finishes (cli/run.py:86). Per-trace artifacts go to `artifacts/{trace_id}/`.

**Schema** (prime-rl reuses it):
- **Episode** (episode.py:45-68): `id, attempt, env{id,name}, task, group{id}, run, ok, is_timeout, errors, traces`, plus computed `usage, num_input_tokens, num_output_tokens, num_total_tokens, num_turns`.
- **Trace** (trace.py:696-759): `version, id, attempt, verifiers, task{type,data,key,hash}, run, agent, tools, nodes, calls, mm_token_type_id_map, request_rewrites, response_rewrites, checkpoints, rewards{name:{score,weight}}, metrics, info, root_reply, extra_usage, is_completed, ok, stop_condition, stop_info, is_timeout, errors, dropped, timing`, plus computed `reward, num_branches, num_turns, is_truncated, last_reply…`.
- **MessageNode** (graph.py:129-212): a tree via `parent`. Fields: `parent, tools, semantic_parents, message, sampled, timestamp, token_ids, mask, is_content, logprobs, advantages, reference_logprobs, trainer_logprobs, entropies, loss_weights, weight_versions`.
  - Token streams are written as JSON lists, and `exclude_none` drops unset ones (graph.py:113-123).
  - `routed_experts` and `sampler_support` are never written (delta.py:49; trace.py:55-62).

## 5. prime-rl (PrimeIntellect-ai/prime-rl)
Paths below are under `src/prime_rl/` unless noted.

**(a) On disk:** the file monitor is **on by default** (`monitors.file`; turn it off with `--no-monitors.file`; packages/prime-rl-configs/src/prime_rl/configs/blocks/monitors.py:88). Output goes under `{output_dir}/monitors/file/` (utils/pathing.py:320-323).
- **`traces/stream/{NNNNN}.jsonl`** (monitors/file/traces/chunks.py:28-29):
  - Sealed to seekable `.jsonl.zst` when `compress=True` (the default) after 5 GiB (configs monitors.py:38,42).
  - One line per episode, written when the episode lands (monitors/file/monitor.py:250-276; env/heads.py:248).
  - Each line is a verifiers Episode JSON (§4) with node `token_ids, mask, is_content, logprobs`, plus `reference_logprobs`/`loss_weights` if set.
  - Trainer-side values are **not** in these lines.
- **`traces/stream.index.jsonl`**, one row per episode: `line, offset, chunk, id, kind, trace_ids, env, group, ok, num_errors, reward, advantage, input_tokens, output_tokens, turns, branches, stop_condition, truncated, timeout, dispatch, arrival, duration, cost` (monitors/file/traces/index.py:86-112,127-134). `advantage` may be null at write time.
- **`traces/annotations/{producer}/NNNNN.jsonl` (+ `.bin`)**, one record per update: `{version, trace_id, info, branches[{index, …streams}]}` (monitors/file/traces/update.py:30-42).
  - Orchestrator records carry `info{effective, ship{step,time}, advantage, advantage_branches, kind…}` and inline `token_advantages` per branch (orchestrator/annotations.py:52-67).
  - Trainer records carry `trainer_logprobs` and `entropies`, stored as `{bin,offset,count}` references to float32 data in `.bin` (trainer/rl/annotations.py:81; monitor.py:81-92; update.py:19).
  - Streams align to the concatenated root-to-leaf branch tokens (update.py:125-137).
- **Sampling:** `trace_sample` (default 1.0, configs monitors.py:62) keeps a hash-based subset of train groups.
- **Uncertain:** `deps/verifiers` is pinned at 0f8c7f7, not the clone's 12f7617.

**(c) In memory:** `TrainingSample` (transports/batch/types.py:143-182) holds `token_ids, mask, logprobs, temperatures, env_name, ref_logprobs, mm_refs, mm_token_type_ids, rl_weights, ce_weights, ref_kl_weights, advantages, trace_id, branch_index, staleness, routed_experts, sampler_support`.

## 6. SkyRL (skyrl-project/SkyRL)
Paths below are under `skyrl/`.

**(a1) Eval dump**
- **Flag:** `trainer.dump_eval_results`, **default True** (train/config/config.py:2057).
- **Path:** `{export_path}/dumped_evals/global_step_{N}_evals/{data_source}.jsonl` (or `eval_only/`), plus `aggregated_results.jsonl`. `export_path` defaults to `~/exports/` (config.py:1940; train/evaluate.py:259-273; train/utils/trainer_utils.py:359,377).
- **Keys:** `input_prompt, output_response, score, stop_reason, env_class, env_extras, data_source` (trainer_utils.py:363-371). Decoded text only.

**(a2) Train batch dump**
- **Flag:** `trainer.dump_data_batch`, default False (config.py:2053).
- **Path:** `{export_path}/dumped_data/global_step_{N}_training_input.pkl` (train/trainer.py:483-488,1289-1295).
- **Format:** a pickled `TrainingInputBatch` instance (backends/skyrl_train/training_batch.py:470-473).
- **Missing:** written after `rewards` and `metadata.uids` are popped (trainer.py:477-481), so it has **no reward and no group id**.
- **Fields left:** `real_sample_mask, sequences, attention_mask, loss_mask, response_mask, action_log_probs, base_action_log_probs, values, returns, advantages, kl, rollout_logprobs, rollout_expert_indices, router_padding_mask, rollout_sample_support, pixel_values, image_grid_thw` (training_batch.py:553-572).

**(b) Tracker:** `num_logger_train_samples` / `num_logger_eval_samples` (default -1, off; config.py:2064,2070) write a wandb-only table `trajectories/train`. Columns are `step, idx, reward, num_turns, trajectory`, with `idx` dropped for train (train/utils/trajectory_logging.py:118,157-195).

**(c) In memory:** `GeneratorOutput` (train/generators/base.py:59-88) holds `prompt_token_ids, response_ids, rewards, loss_masks, stop_reasons, rollout_metrics, rollout_logprobs, trajectory_ids` (`TrajectoryID{instance_id, repetition_id}`, base.py:36-41), `trajectory_generation_times, trajectory_time_splits, rollout_expert_indices, rollout_sample_support, is_last_step, env_metrics, pixel_values, image_grid_thw`.

## 7. rLLM (rllm-org/rllm)
Paths below are under `rllm/`.

**(a1) Training episode log**
- **Flag:** `episode_logging.log_episodes`, default false (trainer/config/rllm/base.yaml:180-182). On the verl backend it is `trainer.log_episodes` (trainer/config/agent_ppo_trainer.yaml:86-87).
- **Path:** `{episode_log_dir}/episodes/{mode}_step_{step}_epoch_{epoch}/episode_hash{task_hash8}_id{episode_id}.json`, plus `batch_summary.json`. The default directory is `logs/{project}/{experiment}` (utils/episode_logger.py:24,56,76,191).
- **Keys:** `training_step, epoch, episode_id, session_id, task, task_hash, is_correct, termination_reason, metrics, metadata, timing, trajectories[{name, uid, reward, num_steps, timing, steps[{observation, thought, action, reward, done, model_response, chat_completions, timing}]}]` (episode_logger.py:88-124).
- **Missing:** token ids, logprobs and advantages.

**(a2) Eval episodes**
- **Flag:** `rllm eval --save-episodes`, **default on** (cli/eval.py:572).
- **Path:** `~/.rllm/eval_results/{bench}_{model}_{ts}/episodes/episode_{idx:06d}_{task_id}.json` plus `meta.json` (cli/eval.py:393; eval/episode_store.py:94-105).
- **Content:** the full `Episode.model_dump` plus `eval_idx`. The schema carries Step `prompt_ids/response_ids/logprobs/advantage`, but only if the engine filled them.

**(b) Tracker:** the UI logger POSTs episodes to rllm-ui, with steps cut down to `id, input, output, action, reward, done, metadata` (utils/tracking.py:519-528).

**(c) In memory**
- **Step** (types.py:116-136): `id, input, output, action, reward, done, metadata, prompt_ids, response_ids, logprobs, routing_matrices, chat_completions, observation, thought, model_response, model_output, mc_return, advantage, weight_version`.
- **Trajectory** (types.py:246-254): `uid, name, task, steps, reward, input, output, signals, metadata`.
- **Episode** (types.py:322-330): `id, task, termination_reason, is_correct, session_id, trajectories, artifacts, metrics, metadata`.
- **TrajectoryGroup** (types.py:398-401): `trajectories, group_id, metadata, weight_version`.

## 8. ART (OpenPipe/ART)
Paths below are under `src/art/`.

**(a) On disk:** written by `model.log(groups, split=…)`.
- **When:** the user must call it (local/backend.py:1332 docstring). PipelineTrainer calls it automatically (pipeline_trainer/trainer.py:1176).
- **Path:** `{art_path}/{project}/models/{name}/trajectories/{split}/{step:04d}.parquet`. `art_path` defaults to `<repo_root>/.art` (model.py:1354-1375; utils/output_dirs.py:7-10). Megatron stages to `trajectories/.staging/{generation_id}.parquet` first (megatron/backend.py:668-673).
- **Format:** zstd parquet, format v2, one row per trajectory (utils/trajectory_logging.py:17,230-308).
- **Columns:** `format_version, group_index, trajectory_index, group_json, trajectory_json, group_metadata, group_metrics, group_logs, reward, metrics, metadata, tools, logs, messages[{role,content,tool_calls,tool_call_id,trainable}]` (trajectory_logging.py:207-225).
- **`trajectory_json`** (trajectories/__init__.py:605-623): `exchanges{chat_completions,completions,responses,messages}, messages_and_choices, tools, additional_histories, reward, initial_policy_version, final_policy_version, metrics, metadata, logs`.
- **`group_json`:** `exceptions, metadata, metrics, logs`.
- **Logprobs:** responses and choices are dumped in full, so logprobs are kept if requested (`utils/strip_logprobs.py` is never called).
- **Uncertain:** token ids appear only if the server returned them.

**(c) In memory:** `TokenizedResult` (preprocessing/tokenize.py:367-384) holds `advantage, chat, token_ids, input_pos, assistant_mask, logprobs, …, weight, prompt_id, prompt_length`. LocalBackend also writes packed tensors to `{model_dir}/tensors/{key}.pt` (local/backend.py:1821-1823; preprocessing/pack.py:877-878). These are transient, overwritten each step, and packed, not per rollout.

## 9. AReaL (areal-project/AReaL)
Paths below are under `areal/`.

**(a) On disk**
- **Flag:** `rollout.dump_to_file` (`InferenceEngineConfig`), default False (api/cli_args.py:3476,3551-3554). It also needs `fileroot` (default None, cli_args.py:3481), `experiment_name` and `trial_name`.
- **Path:** `{fileroot}/logs/{user}/{experiment}/{trial}/{rollout|eval-rollout}/{version}/{task_id}.jsonl` (utils/logging.py:375; infra/workflow_executor.py:983-995,1145,1157).
  - The directory level is the batch's maximum **weight version**, not the training step.
  - Files are opened in append mode (workflow_executor.py:1158).
- **Keys:** `task_id, sample_idx, seqlen, prompt_len, head_version, tail_version, version_rle, reward, prompt, completion`. Optional: `segments[{role,len,text}]`, `metadata, session_id, arena_task_id, arena_status, harness_outcome_code, original_reward` (workflow_executor.py:1182-1213).
- **Text only:** decoded with special tokens kept. No token ids or logprobs.

**(c) In memory:** the RLVR trajectory dict (workflow/rlvr.py:176-187) holds `input_ids, loss_mask, logprobs, versions, turn_ids, attention_mask, rewards, is_truncated`. Training adds `ref_logp, prox_logp` (trainer/rl_trainer.py:1087,1168) and `advantages` (trainer/ppo/loss_functions.py:58).

## 10. slime (THUDM/slime)
Paths below are under `slime/`.

**(a) On disk**
- **Flag:** `--save-debug-rollout-data PATH`, a template with `{rollout_id}`, default None (utils/arguments.py:1381-1388). `--dump-details DIR` sets it to `DIR/rollout_data/{rollout_id}.pt` and sets `--save-debug-train-data` to `DIR/train_data/{rollout_id}.pt` (arguments.py:2092-2094).
- **Eval files:** named with `eval_{id}`.
- **Format:**
  - Default: `torch.save({"rollout_id", "samples":[Sample.to_dict()]})` (observability/rollout_data_utils.py:136-163).
  - A `.straw.json` suffix writes an indexed straw archive (data/archive.py:25-27).
  - Reload with `--load-debug-rollout-data`.
- **Sample keys** (utils/types.py:110-251): `group_index, index, rollout_id, prompt, tokens, multimodal_inputs, multimodal_train_inputs, multimodal_train_input_id, apply_chat_template_kwargs, response, response_length, label, reward, loss_mask, weight_versions, rollout_log_probs, rollout_topk_token_ids, rollout_topk_log_probs, rollout_top_p_token_ids, rollout_top_p_token_offsets, rollout_top_p_log_probs, rollout_routed_experts, remove_sample, teacher_log_probs, status (pending|completed|truncated|aborted|failed), metadata, generate_function_path, custom_rm_path, train_metadata, session_id, non_generation_time, spec_info{…}, prefix_cache_info{cached_tokens,total_prompt_tokens}`.
- **No advantage** in the rollout file.
- **Train `.pt`:** `{format_version:2, rollout_id, rank, samples, dp_shards}` (observability/train_data_utils.py:243-249). Its per-sample keys were not fully traced.

**(c) In memory:** `train_data` (data/batch_builder.py:278-441) holds `tokens, response_lengths, rewards, raw_reward, truncated, sample_indices, rollout_ids, loss_masks, rollout_log_probs, …`.

## 11. NeMo-RL (NVIDIA-NeMo/RL)
Paths below are under `nemo_rl/`.

**(a1) Per-step JSONL**
- **Flag:** none; it is always on. It is skipped only if `env.should_log_nemo_gym_responses` is set (algorithms/grpo.py:3236-3240,4883).
- **Paths:** `{logger.log_dir}/train_data_step{N}.jsonl` and `val_data_step{N}.jsonl`. `log_dir` is `"logs"` in examples/configs/grpo_math_1B.yaml:704 (grpo.py:4902,5323).
- **Format:** one line per sample plus an `idx` key, with values in a singleton-batch shape (utils/logger.py:1409-1440).
- **GRPO keys:** `[agent_ref], [attribution_key], content, rewards, input_lengths, token_ids, token_loss_mask, sample_loss_mask, advantages, generation_logprobs, prev_logprobs` (grpo.py:4883-4903; async path grpo.py:6852-6871).
- **PPO:** the same keys without `agent_ref` and `attribution_key` (algorithms/ppo.py:3176-3189).
- **Distillation:** `content, input_lengths`.
- **Val:** `content, rewards`.

**(a2) Single-controller full dump**
- **Flag:** `async_rl.log_full_train_data`, default False (algorithms/single_controller_utils/config.py:512; the YAML parent is `async_rl:`).
- **Writer:** `debug_writer.target` defaults to **"parquet"** in code (single_controller_utils/debug_writer.py:43). The comment at config.py:513 says JSONL is the default, but the code and example YAML use parquet.
- **Path:** `{log_dir}/train_data_parquet/step-{N:08d}/step-{N:08d}-shard-{id}-{uuid}.parquet` plus `_manifest.json` (debug_writer.py:379-381,478).
- **Columns:** `step, sample_id, group_id, input_lengths, metadata, token_ids, prompt_ids, token_loss_mask, advantages, generation_logprobs, prev_logprobs, teacher_logprobs, reference_logprobs, values, returns, sample_loss_mask, pre_seq_error_sample_loss_mask, rewards` (debug_writer.py:334-354).

**(b) Tracker:** a generic wandb `log_table` with a leading `step` column (utils/logger.py:652-675). The columns are set by each caller and were not traced.

## Cross-framework summary
- **Common on-disk fields:** prompt/response text plus a scalar reward/score plus a step everywhere except OpenRLHF. The step is a dir or filename level in verl, SkyRL, rLLM and ART; AReaL uses the weight version instead.
- **Group id:**
  - Explicit in verl (`uid` prefix), verifiers/prime-rl (`group.id`), ART (`group_index`), slime (`group_index`) and NeMo parquet (`group_id`).
  - AReaL has `task_id` + `sample_idx` (one file per task; I did not verify that a task equals a GRPO group).
  - Missing from TRL, SkyRL and NeMo JSONL.
- **Advantage on disk:** TRL (scalar), NeMo-RL (token-level), the SkyRL pkl, and prime-rl (annotations only, not the stream line).
- **Token-level data on disk:** prime-rl/verifiers, slime `.pt`, NeMo-RL jsonl/parquet, SkyRL `dump_data_batch`; rLLM eval and ART only if populated or requested.
- **Text-only dumps:** verl, TRL, AReaL, SkyRL eval and rLLM training episodes.
- **No dump:** OpenRLHF (one wandb row per step only).
- **Richest tree-structured source:** verifiers/prime-rl. slime `.pt` and NeMo parquet are the cleanest flat token-level formats.