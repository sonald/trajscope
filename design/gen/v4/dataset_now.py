# "Now" screenshots for B3: a synthetic SWE-agent-shaped dataset (12 tasks x 4 samples), no real data.
# Import it into the scratch index with HOME pointing at the synthetic home -- the tscope CLI reads $HOME
# (TSCOPE_HOME is only honoured by tscope-gpui), otherwise it indexes the real ~/.claude:
#   env HOME=/tmp/tsr/home2 TSCOPE_CONFIG_DIR=/tmp/tsr/config2 tscope dataset add /tmp/tsr/ds/swe-mini.jsonl --name swe-mini --data /tmp/tsr/data2
import json, random
rnd = random.Random(3)
tasks = ['flask__cli-flag', 'requests__retry-after', 'click__echo-color', 'httpx__timeout-merge', 'pydantic__alias-gen',
         'rich__table-wrap', 'attrs__frozen-slots', 'jinja__loop-depth', 'black__magic-comma', 'pytest__tmp-cleanup',
         'sqlparse__nested-case', 'toml__inline-array']
cmds = ['grep -rn "{w}" src', 'open src/{f}.py', 'python reproduce.py', 'edit {a}:{b}', 'pytest tests/test_{f}.py -q', 'find . -name "*{f}*"', 'cat setup.cfg']
rows = []
for i, t in enumerate(tasks):
    w, f = t.split('__')[1].split('-')[0], t.split('__')[0]
    p = [0.9, 0.5, 0.1, 0.0, 0.6, 0.75, 0.3, 0.5, 0.95, 0.2, 0.5, 0.0][i]
    for k in range(4):
        n = rnd.randint(5, 26)
        traj = [{'role': 'system', 'text': 's'}, {'role': 'user', 'text': f'Fix issue in {f}: {t.split("__")[1].replace("-", " ")}.'}]
        for s in range(n):
            c = cmds[(s + (k if s > 2 else 0)) % len(cmds)].format(w=w, f=f, a=10 + s, b=12 + s)
            traj.append({'role': 'ai', 'text': f'Next.\n```\n{c}\n```'})
            traj.append({'role': 'user', 'text': 'ok' if rnd.random() > .15 else 'Traceback (most recent call last):\n  Error'})
        ex = 'submitted' if rnd.random() > .2 else rnd.choice(['exit_context', 'exit_cost'])
        rows.append({'instance_id': t, 'model_name': 'demo-model', 'target': rnd.random() < p and ex == 'submitted',
                     'exit_status': ex, 'generated_patch': '', 'eval_logs': '', 'trajectory': traj})
with open('/tmp/tsr/ds/swe-mini.jsonl', 'w') as fo:
    for r in rows: fo.write(json.dumps(r) + '\n')
print(len(rows))
