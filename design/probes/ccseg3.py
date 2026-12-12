# Counts-only: the exact 03 v0.2 §5.1 rule (revised). Prints only aggregates.
import sys, json, runpy, io, contextlib
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    g = runpy.run_path(sys.argv[1])
bash_class, text_of, WRAP, pct = g['bash_class'], g['text_of'], g['WRAP'], g['pct']
LOOK, EDIT, SUB, META = g['LOOK_TOOLS'], g['EDIT_TOOLS'], g['SUB_TOOLS'], g['META_TOOLS']
files = [l.strip() for l in open(sys.argv[2])]
turns = []
for f in files:
    sub = '/subagents/' in f
    cur = None; failed = False; kind = {}
    for line in open(f, 'rb'):
        try: r = json.loads(line)
        except Exception: continue
        if r.get('isSidechain') and not sub: continue
        t = r.get('type'); m = r.get('message') if isinstance(r.get('message'), dict) else {}
        if t == 'user':
            c = m.get('content'); tx = text_of(c)
            if tx is None:
                for b in c:
                    if isinstance(b, dict) and b.get('type') == 'tool_result' and b.get('is_error'):
                        if kind.get(b.get('tool_use_id')) not in ('look', None): failed = True
                continue
            if r.get('isCompactSummary') or r.get('isMeta') or 'Request interrupted' in tx: continue
            w = WRAP.match(tx)
            if w and w.group(1).lower() not in ('task-notification', 'scheduled-task'): continue
            if sub and cur is not None: continue
            cur = []; turns.append((sub, cur)); failed = False
        elif t == 'assistant' and cur is not None:
            for b in m.get('content') or []:
                if not isinstance(b, dict) or b.get('type') != 'tool_use': continue
                n = b.get('name') or ''
                if n in LOOK: a = 'look'
                elif n in EDIT: a = 'edit'
                elif n in SUB: a = 'sub'
                elif n in META: a = 'meta'
                elif n == 'Bash':
                    k = bash_class((b.get('input') or {}).get('command'))
                    a = 'look' if k == 'ro' else ('run' if k in ('test', 'lint', 'build') else 'cmd')
                else: a = 'cmd'
                kind[b.get('id')] = a
                if a == 'edit': failed = False
                if a in ('look', 'cmd'): a = 'debug' if failed else 'look'
                cur.append(a)

def segs(seq):
    seq = [a for a in seq if a != 'meta']
    lab = list(seq)
    for i in range(len(lab)):  # absorb look/debug sandwiched between edits
        if lab[i] in ('look', 'debug') and i > 0 and lab[i - 1] == 'edit':
            j = i
            while j < len(lab) and lab[j] in ('look', 'debug'): j += 1
            if j < len(lab) and lab[j] == 'edit':
                for k in range(i, j): lab[k] = 'edit'
    out, last = [], None
    for a in lab:
        if a == last and a != 'sub': out[-1] += 1
        else: out.append(1); last = a
    return out, lab

def rounds(lab):
    n, out, prev = 0, [], None
    for a in lab:
        if prev == 'run' and a != 'run': out.append(n); n = 0
        n += 1
        if a == 'sub': out.append(n); n = 0; prev = None; continue
        prev = a
    if n: out.append(n)
    return out

for name, sel, mn in (('main >=10', lambda s: not s, 10), ('main >=30', lambda s: not s, 30), ('sub >=10', lambda s: s, 10)):
    rows = [ev for s, ev in turns if sel(s) and len(ev) >= mn]
    S_ = [segs(ev) for ev in rows]
    n = [len(x[0]) for x in S_]; single = sum(1 for x in S_ for y in x[0] if y == 1); tot = sum(n)
    R = [len(rounds(x[1])) for x in S_]
    over12 = sum(1 for x in n if x > 12)
    print(f'{name}: turns={len(rows)} segs p50={pct(n,.5)} p90={pct(n,.9)} single {single/tot:.0%}; turns with >12 segs {over12}; rounds p50={pct(R,.5)} p90={pct(R,.9)}')
