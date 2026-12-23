"""The B3 datasets as files the app imports (synthetic, no real data), from the numbers in data_b3.py:

  swe-mini.jsonl          nebius/SWE-agent-trajectories rows: 117 tasks x 4 samples (one task has 1), 41% of
                          evaluated samples pass; endings submitted / exit_context / exit_cost / exit_step_limit,
                          environment errors as exit_environment_error (import with --infra exit_environment_error);
                          task 37 is the hand-written jinja__loop-depth-1147 of the 一道题的采样 page.
  swe-mini.judge.json     per row: the answer of the judge column 改对文件了吗 (true / false / null), for judges_b3.py.
  code-contests-rl.jsonl  verl rollout dump: 300 prompts x 8 samples over 30 training steps, score 0-1 with no pass
                          line (above 0 passes: 63% of samples).
  codescout-6.jsonl       OpenHands/CodeScout_Training_Rollouts rows: 6 tasks x 4 rollouts, reward file + module +
                          entity, 3 passes (25% of samples).

usage: python3 datasets_b3.py OUTDIR
"""
import json
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import data_b3 as d  # noqa: E402

out = sys.argv[1]
os.makedirs(out, exist_ok=True)

EXIT = {'提交': 'submitted', '上下文用尽': 'exit_context', '花费用尽': 'exit_cost', '步数用尽': 'exit_step_limit',
        '环境出错': 'exit_environment_error'}
OK = ['找到 3 处', '打开 412 行', 'ok', '已改 3 行', '12 passed', '没有输出', '+4 −1', '找到 2 个文件']
ERR = 'Traceback (most recent call last):\n  File "reproduce.py", line 7, in <module>\nAssertionError: expected 2, got 1'


def commands(t, k, n, ending):
    """The sample's commands: the first three the same for every sample of a task, then its own."""
    repo = t['id'].split('__')[0]
    word = t['id'].split('__')[1].split('-')[0]
    mod = f'src/{repo}/{word}.py'
    head = [f'grep -rn "{word}" src', f'open {mod}', 'python reproduce.py']
    own = [f'edit {mod} {{a}}:{{b}}', 'python reproduce.py', f'pytest tests/test_{word}.py -q', f'open tests/test_{word}.py',
           f'grep -rn "{word}" tests', 'git diff', f'find . -name "*{word}*"', 'cat setup.cfg']
    cmds = head[:n]
    for s in range(len(cmds), n):
        cmds.append(own[(s + 3 * k) % len(own)].format(a=40 + 7 * s, b=44 + 7 * s))
    if ending == '提交' and n > 3:
        cmds[-1] = 'submit'
    return cmds


def said(output, kind):
    """A hand-written step's output as the command would print it: pytest's count of failures as it
    is ("1 failed", "2 failed, 56 passed"), any other failure as a traceback ending in its error."""
    if kind != 'err':
        return output
    if output[:1].isdigit():
        return output
    last = output if ':' in output else f'{output}: depth 1 != 2'
    return 'Traceback (most recent call last):\n  File "reproduce.py", line 7, in <module>\n' + last


def trajectory(prompt, steps, written=False):
    traj = [{'role': 'system', 'text': 'You are an autonomous programmer working in a repository.'},
            {'role': 'user', 'text': prompt}]
    for i, (cmd, output, kind) in enumerate(steps):
        traj.append({'role': 'ai', 'text': f'Step {i + 1}.\n```\n{cmd}\n```'})
        if written:
            text = said(output, kind)
        else:
            text = ERR if kind == 'err' else (output or OK[i % len(OK)])
        traj.append({'role': 'user', 'text': text})
    return traj


def swe_mini():
    rows, judged = [], []
    for i, t in enumerate(d.TASKS):
        if i == d.GROUP['n'] - 1:
            g = d.GROUP
            t = dict(id=g['id'], prompt=g['prompt'], kind='mixed', samples=[
                dict(result=s['result'], ending=s['ending'], judge=s['judge'], steps=s['steps']) for s in g['samples']])
        if t['kind'] == 'infra':
            # The core counts a task under 环境问题 when none of its samples was scored and some broke.
            t = dict(t, samples=[dict(s, result=r, ending='环境出错' if r == 'infra' else '提交')
                                 for s, r in zip(t['samples'], ['infra', 'infra', 'none', 'none'])])
        for k, s in enumerate(t['samples']):
            if 'steps' in s:
                steps = s['steps']
            else:
                n = len(s['cells'])
                cells = list(s['cells'])
                cells[:3] = ['tool', 'tool', 'err'][:n]
                steps = [(c, '', kind) for c, kind in zip(commands(t, k, n, s['ending']), cells)]
            target = {'pass': True, 'fail': False, 'none': None, 'infra': False}[s['result']]
            rows.append({'instance_id': t['id'], 'model_name': 'demo-model', 'target': target,
                         'exit_status': EXIT[s['ending']], 'generated_patch': '', 'eval_logs': '',
                         'trajectory': trajectory(t['prompt'], steps, 'steps' in s)})
            judged.append(s['judge'])
    with open(os.path.join(out, 'swe-mini.jsonl'), 'w') as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + '\n')
    with open(os.path.join(out, 'swe-mini.judge.json'), 'w') as f:
        json.dump(judged, f)
    return rows


def code_contests():
    rnd = random.Random(23)
    rows = []
    for i in range(300):
        kind = rnd.choices(['mixed', 'all', 'none'], [57, 27, 16])[0]
        p = {'mixed': rnd.choice([.3, .5, .6, .75, .9]), 'all': 1.0, 'none': 0.0}[kind]
        step = i // 10 + 1
        scores = []
        for k in range(8):
            ok = rnd.random() < p if kind == 'mixed' else kind == 'all'
            scores.append(rnd.choice([1.0, 1.0, 0.75, 0.5]) if ok else 0.0)
        if kind == 'mixed' and len(set(s > 0 for s in scores)) < 2:
            scores[0], scores[1] = 1.0, 0.0
        mean = sum(scores) / 8
        for k, sc in enumerate(scores):
            rows.append({'input': f'Problem {i + 1}: read n numbers and print the length of the longest run '
                                  f'whose sum is divisible by {i % 7 + 2}.',
                         'output': f'```python\nimport sys\n# attempt {k + 1}\nprint({k})\n```',
                         'score': sc, 'step': step, 'uid': f'p{i:04d}_{step}_{k}', 'advantage': round(sc - mean, 4)})
    with open(os.path.join(out, 'code-contests-rl.jsonl'), 'w') as f:
        for r in rows:
            f.write(json.dumps(r) + '\n')
    return rows


def codescout():
    rnd = random.Random(31)
    ids = ['astropy__astropy-14365', 'django__django-16255', 'sympy__sympy-24152', 'pylint__pylint-7080',
           'sphinx__sphinx-10325', 'xarray__xarray-4094']
    rows = []
    for i, tid in enumerate(ids):
        for k in range(4):
            ok = i < 2 and k < 3
            parts = {'file_reward': 1.0, 'module_reward': 1.0, 'entity_reward': 1.0} if ok else \
                {'file_reward': rnd.choice([0.0, 1.0]), 'module_reward': rnd.choice([0.0, 0.5]), 'entity_reward': 0.0}
            msgs = [{'role': 'system', 'content': 'Find where the issue lives.'},
                    {'role': 'user', 'content': f'Locate the code for {tid}.'}]
            for s in range(rnd.randint(4, 12)):
                cid = f'c{s}'
                msgs.append({'role': 'assistant', 'content': '', 'tool_calls': [
                    {'id': cid, 'type': 'function',
                     'function': {'name': 'bash', 'arguments': json.dumps({'command': f'grep -rn "def " src | head -{s + 5}'})}}]})
                msgs.append({'role': 'tool', 'tool_call_id': cid, 'content': 'src/a.py:12: def run('})
            msgs.append({'role': 'assistant', 'content': 'src/a.py::run'})
            rows.append({'instance_id': tid, 'rollout_number': k, 'step': 40 + i, 'reward_dict': parts,
                         'chat_messages': {'messages': msgs}})
    with open(os.path.join(out, 'codescout-6.jsonl'), 'w') as f:
        for r in rows:
            f.write(json.dumps(r) + '\n')
    return rows


a, b, c = swe_mini(), code_contests(), codescout()
print(f'{len(a)} + {len(b)} + {len(c)} rows in {out}')
