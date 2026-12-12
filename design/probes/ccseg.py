# Counts-only probe: how the 03 v0.2 §5.1 segmentation rules (甲) behave on real Claude Code sessions.
# Reads local session JSONL (paths on stdin). Prints only aggregate counts and percentiles, never content.
import json, sys, re, collections

TEST = re.compile(r'\b(cargo\s+(nextest|test)|pytest|py\.test|go\s+test|(npm|pnpm|yarn|bun)\s+(run\s+)?test|jest|vitest|mvn\s+test|gradle\w*\s+test|ctest|make\s+(test|check)|rspec|phpunit|tox\b|nox\b|node\s+--test|deno\s+test|python3?\s+-m\s+(pytest|unittest))')
LINT = re.compile(r'\b(cargo\s+(clippy|fmt)|clippy|tsc\b(?!\s+-b)|ruff|eslint|prettier\s+--check|black\s+--check|mypy|pyright|flake8|golangci-lint|go\s+vet|shellcheck|biome)')
BUILD = re.compile(r'\b(cargo\s+(build|check)|go\s+build|(npm|pnpm|yarn|bun)\s+(run\s+)?build|make\b|cmake|tsc\s+-b|gcc|g\+\+|clang\b|javac|mvn\s+(package|compile)|gradle\w*\s+build)')
RO_FIRST = {'cat', 'ls', 'rg', 'grep', 'egrep', 'find', 'fd', 'head', 'tail', 'wc', 'awk', 'tree', 'file', 'stat', 'du', 'df',
            'pwd', 'echo', 'which', 'jq', 'less', 'diff', 'realpath', 'readlink', 'nl', 'sort', 'uniq', 'cut', 'xxd', 'od', 'type'}
RO_GIT = re.compile(r'^git\s+(-C\s+\S+\s+)?(status|log|diff|show|branch|blame|ls-files|rev-parse|remote|describe|shortlog|grep)\b')
LOOK_TOOLS = {'Read', 'Grep', 'Glob', 'LS', 'WebFetch', 'WebSearch', 'NotebookRead'}
EDIT_TOOLS = {'Edit', 'MultiEdit', 'Write', 'NotebookEdit'}
SUB_TOOLS = {'Agent', 'Task'}
META_TOOLS = {'TodoWrite', 'TaskCreate', 'TaskUpdate', 'TaskList', 'TaskGet'}
WRAP = re.compile(r'^\s*<(command-name|command-message|local-command-stdout|local-command-caveat|system-reminder|task-notification|bash-input|bash-stdout|user-memory-input|scheduled-task)', re.I)


def strip_cmd(c):
    c = c.strip()
    c = re.sub(r'^(cd\s+\S+\s*(&&|;)\s*)+', '', c)
    c = re.sub(r'^((\w+=\S*)\s+)+', '', c)
    c = re.sub(r'^(timeout\s+\S+\s+|time\s+|env\s+)', '', c)
    return c


def bash_class(cmd):
    c = strip_cmd(cmd or '')
    if TEST.search(c): return 'test'
    if LINT.search(c): return 'lint'
    if BUILD.search(c): return 'build'
    first = c.split()[0] if c.split() else ''
    if RO_GIT.match(c): return 'ro'
    if first == 'sed' and re.search(r'\s-n\b', c) and ' -i' not in c: return 'ro'
    if first in RO_FIRST and not re.search(r'(^|[^2&])>\s*[^&\s]', c): return 'ro'
    return 'cmd'


def text_of(c):
    if isinstance(c, str): return c
    if isinstance(c, list):
        if any(isinstance(b, dict) and b.get('type') == 'tool_result' for b in c): return None
        return ''.join(b.get('text', '') for b in c if isinstance(b, dict) and b.get('type') == 'text')
    return None


def pct(v, q):
    v = sorted(v)
    return v[min(len(v) - 1, int(len(v) * q))] if v else 0


files = [l.strip() for l in sys.stdin if l.strip()]
bash_cls = collections.Counter()
act_calls = collections.Counter()
# per turn: list of events: ('call', activity, failed_before) or ('text',)
turns = []  # (is_sub, events)
for f in files:
    sub = '/subagents/' in f
    cur = None
    failed = False
    pending = {}
    for line in open(f, 'rb'):
        try: r = json.loads(line)
        except Exception: continue
        if r.get('isSidechain') and not sub: continue
        t = r.get('type')
        m = r.get('message') if isinstance(r.get('message'), dict) else {}
        if t == 'user':
            c = m.get('content')
            tx = text_of(c)
            if tx is None:
                for b in c:
                    if isinstance(b, dict) and b.get('type') == 'tool_result' and b.get('is_error'):
                        failed = True
                continue
            if r.get('isCompactSummary') or r.get('isMeta') or 'Request interrupted' in tx: continue
            w = WRAP.match(tx)
            if w and w.group(1).lower() not in ('task-notification', 'scheduled-task'): continue
            if sub and cur is not None: continue  # a subagent file is one turn
            cur = []
            turns.append((sub, cur))
            failed = False
        elif t == 'assistant' and cur is not None:
            for b in m.get('content') or []:
                if not isinstance(b, dict): continue
                if b.get('type') == 'text' and (b.get('text') or '').strip():
                    cur.append(('text',))
                elif b.get('type') == 'tool_use':
                    n = b.get('name') or ''
                    if n in LOOK_TOOLS: a = 'look'
                    elif n in EDIT_TOOLS: a = 'edit'
                    elif n in SUB_TOOLS: a = 'sub'
                    elif n in META_TOOLS: a = 'meta'
                    elif n == 'Bash':
                        k = bash_class((b.get('input') or {}).get('command'))
                        bash_cls[k] += 1
                        a = {'test': 'run', 'lint': 'run', 'build': 'run', 'ro': 'look', 'cmd': 'cmd'}[k]
                        if k == 'lint': a = 'run'
                    else: a = 'other'
                    if a == 'edit': failed = False
                    if failed and a in ('look', 'cmd'): a2 = 'debug'
                    else: a2 = a
                    act_calls[a2] += 1
                    cur.append(('call', a2))


def segments(events, cut_on_text=True, meta_transparent=True):
    segs = []
    last = None
    for e in events:
        if e[0] == 'text':
            if cut_on_text: last = None
            continue
        a = e[1]
        if meta_transparent and a == 'meta':
            continue
        if a == last and a not in ('sub',):
            segs[-1] += 1
        else:
            segs.append(1); last = a
    return segs


def report(name, sel, min_calls):
    rows = [ev for s, ev in turns if sel(s)]
    rows = [ev for ev in rows if sum(1 for e in ev if e[0] == 'call') >= min_calls]
    if not rows:
        print(name, 'no turns'); return
    calls = [sum(1 for e in ev if e[0] == 'call') for ev in rows]
    texts = [sum(1 for e in ev if e[0] == 'text') for ev in rows]
    print(f'== {name}: turns={len(rows)} calls p50={pct(calls,.5)} p90={pct(calls,.9)} max={max(calls)}; text blocks per turn p50={pct(texts,.5)} p90={pct(texts,.9)}')
    for cut in (True, False):
        segs = [segments(ev, cut) for ev in rows]
        n = [len(s) for s in segs]
        single = sum(1 for s in segs for x in s if x == 1)
        total = sum(n)
        ratio = [c / max(len(s), 1) for c, s in zip(calls, segs)]
        print(f'   cut_on_text={cut!s:5} segments/turn p50={pct(n,.5)} p90={pct(n,.9)} max={max(n)}; calls per segment p50={pct(ratio,.5):.1f}; single-call segments {single}/{total} = {single/max(total,1):.0%}')


report('main human/system turns, all', lambda s: not s, 1)
report('main turns with >=10 calls', lambda s: not s, 10)
report('main turns with >=30 calls', lambda s: not s, 30)
report('subagent runs, all', lambda s: s, 1)
tot = sum(bash_cls.values())
print('bash class share:', ', '.join(f'{k} {v} ({v/tot:.0%})' for k, v in bash_cls.most_common()))
tot = sum(act_calls.values())
print('activity share (all calls):', ', '.join(f'{k} {v} ({v/tot:.0%})' for k, v in act_calls.most_common()))
