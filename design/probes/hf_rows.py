# Re-check the observations in 03 §6.4 on the saved HF sample rows (design/samples/hf/).
# Usage: python3 -I design/probes/hf_rows.py design/samples/hf
import json, os, re, sys, collections

D = sys.argv[1]


def load(name):
    return json.load(open(os.path.join(D, name), encoding='utf-8'))


def as_obj(v):
    return json.loads(v) if isinstance(v, str) else v


# 1. SWE-agent text actions: edits rejected by the environment, exit status, patch files, eval result
r = load('nebius__SWE-agent-trajectories.row0.json')['row']
tr = as_obj(r['trajectory'])
ai = [x['text'] for x in tr if x['role'] == 'ai']
obs = [x['text'] for x in tr if x['role'] == 'user'][1:]
edits = sum(1 for t in ai if re.search(r'```\n?edit ', t))
rejected = sum(1 for o in obs if 'Your proposed edit has introduced new syntax error' in o)
print(f'[SWE-agent] actions={len(ai)} edits={edits} rejected_by_env={rejected} exit_status={r["exit_status"]!r} target={r["target"]}')
print('  patch files:', re.findall(r'^diff --git a/(\S+)', r['generated_patch'] or '', re.M))
print('  eval tail:', re.findall(r'=+ (\d+ failed[^=]*) =+', r['eval_logs'] or ''))

# 2. OpenHands sampled: identical repeated calls, empty generation
r = load('SWE-Gym__OpenHands-Sampled-Trajectories.row0.json')['row']
calls = [(tc['function']['name'], tc['function']['arguments']) for m in r['messages'] for tc in (m.get('tool_calls') or [])]
print(f'[OpenHands sampled] run_id={r["run_id"]} calls={len(calls)} distinct={len(set(calls))} report={r["test_result"]["report"]}')

# 3. Nebius normalized Claude Code run: event types, timing granularity, evaluation
r = load('nebius__SWE-rebench-leaderboard-trajectories.row0.json')['row']
t = as_obj(r['trajectory'])
ev = t['events']
print('[Nebius CC] event types:', dict(collections.Counter(e['type'] for e in ev)))
print('  per-event timestamp keys present:', sorted({k for e in ev for k in e if 'time' in k or k.endswith('_at')}) or 'none')
print('  usage:', {k: t['usage'][k] for k in ('steps', 'tool_calls', 'wall_time_seconds', 'cost_usd')}, 'evaluation:', t['evaluation'])
bash = [e for e in ev if e['type'] == 'tool_call' and e.get('tool') == 'Bash']
print(f'  Bash with description: {sum(1 for e in bash if e["input"].get("description"))}/{len(bash)}; run_index={r["run_index"]}')

# 4. terminus-2 (AgentTrove): actions are JSON written in assistant text
r = load('open-thoughts__AgentTrove.row0.json')['row']
conv = r['conversations']
keys = collections.Counter()
for m in conv:
    if m['role'] == 'assistant':
        try: keys.update(json.loads(m['content']).keys())
        except Exception: keys['(not json)'] += 1
print(f'[terminus-2] messages={len(conv)} assistant JSON keys={dict(keys)} result={r["result"]!r} verifier_output={r["verifier_output"]!r}')

# 5. OpenR1-Math: several samples of one problem with per-sample correctness
r = load('open-r1__OpenR1-Math-220k.row0.json')['row']
print(f'[OpenR1] generations={len(r["generations"])} lengths={[len(g) for g in r["generations"]]} correct={r["correctness_math_verify"]}')

# 6. RL training rollouts we could not read rows of: columns from metadata only
m = load('OpenHands__CodeScout_Training_Rollouts.meta.json')
feats = m['info']['dataset_info']['CodeScout_14B']['features']
print('[CodeScout] columns:', list(feats), 'reward_dict keys:', list(feats['reward_dict']))
m = load('sweagent__iter2-rl-rollouts.meta.json')
print('[sweagent iter2] files:', m['siblings'], 'rows:', m['rows_error'])

# 7. CodeScout rows 0-23 and all rollouts of one task (fetched 2026-12-12 after the network came back)
p = os.path.join(D, 'OpenHands__CodeScout_Training_Rollouts.rows0-23.json')
if os.path.exists(p):
    rows = [x['row'] for x in json.load(open(p, encoding='utf-8'))['rows']]
    zero = sum(1 for x in rows if all((v or 0) == 0 for v in x['reward_dict'].values()))
    nofin = sum(1 for x in rows if not any(tc['function']['name'] == 'localization_finish'
                                           for m in x['chat_messages']['messages'] for tc in (m.get('tool_calls') or [])))
    per_msg = collections.Counter(len(m.get('tool_calls') or []) for x in rows for m in x['chat_messages']['messages'] if m['role'] == 'assistant')
    tools = collections.Counter(tc['function']['name'] for x in rows for m in x['chat_messages']['messages'] for tc in (m.get('tool_calls') or []))
    sums = sum(1 for x in rows if abs((x['reward_dict']['file_reward'] or 0) + (x['reward_dict']['module_reward'] or 0) + (x['reward_dict']['entity_reward'] or 0)
                                      - (x['reward_dict']['multilevel_localization_f1_reward'] or 0)) < 0.02)
    print(f'[CodeScout rows 0-23] steps={sorted({x["step"] for x in rows})} rollout_numbers={sorted({x["rollout_number"] for x in rows})} '
          f'all_zero_reward={zero} no_finish_call={nofin} tools={dict(tools)} calls_per_assistant_msg={dict(per_msg)} multilevel=file+module+entity in {sums}/{len(rows)}')
    g = json.load(open(os.path.join(D, 'OpenHands__CodeScout_Training_Rollouts.one-task.json'), encoding='utf-8'))
    print('  one task, all rollouts:', sorted((x['row']['step'], x['row']['rollout_number'], x['row_idx'], round(x['row']['reward_dict']['multilevel_localization_f1_reward'] or 0, 2)) for x in g['rows']))
