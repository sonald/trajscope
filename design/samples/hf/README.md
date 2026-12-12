# HuggingFace 样本（RL 和评测轨迹）

03 §6.4 的依据。全部是 HF 上的公开数据，通过 datasets-server 取得。前五个数据集各只有第 1 行（2026-12-11 调研时取）；CodeScout 的前 24 行、一道题的全部采样和 sweagent 的数据集说明是 2026-12-12 取的（当天本机出站请求曾在 5 秒处断开一阵，恢复后补取）。样本太少，不能用来算占比或分位数。

核对脚本：`python3 -I design/probes/hf_rows.py design/samples/hf`

| 文件 | 数据集 | 内容 |
|---|---|---|
| `nebius__SWE-agent-trajectories.row0.json` | nebius/SWE-agent-trajectories | 整行：SWE-agent 文本动作、`target`、`exit_status`、补丁、评测日志 |
| `SWE-Gym__OpenHands-Sampled-Trajectories.row0.json` | SWE-Gym/OpenHands-Sampled-Trajectories | 整行：OpenHands 工具调用、`resolved`、`test_result` |
| `nebius__SWE-rebench-leaderboard-trajectories.row0.json` | nebius/SWE-rebench-leaderboard-trajectories | 整行：归一化事件流（这一行是 Claude Code）、`usage`、`evaluation` |
| `open-thoughts__AgentTrove.row0.json` | open-thoughts/AgentTrove | 整行：terminus-2 对话 |
| `open-r1__OpenR1-Math-220k.row0.json` | open-r1/OpenR1-Math-220k | 整行：同一题的 2 次采样和各自对错 |
| `OpenHands__CodeScout_Training_Rollouts.meta.json` | OpenHands/CodeScout_Training_Rollouts | 元数据（列结构、文件列表），12-11 取 |
| `OpenHands__CodeScout_Training_Rollouts.rows0-23.json` | 同上 | 前 24 行（CodeScout_14B），12-12 取 |
| `OpenHands__CodeScout_Training_Rollouts.one-task.json` | 同上 | 一道题的全部采样（按 instance_id 过滤），12-12 取 |
| `sweagent__iter2-rl-rollouts.meta.json` | sweagent/iter2-rl-rollouts | 元数据（文件列表）；数据在 tar.gz 里，datasets-server 读不了（501） |
| `sweagent__iter2-rl-rollouts.README.md` | 同上 | 数据集说明原文，12-12 取 |

许可证以各数据集卡片为准。这些样本只用于设计参考，不要原样放进对外的样稿；样稿里的 RL 轨迹（Rollout-gpui）是照这些模式虚构的。
