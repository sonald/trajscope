# Per-turn counts from the reference probe (design/probes/ccseg3.py), as TSV:
#   file  turn  calls  segments  rounds
# Same turn splitting and rules as ccseg3.py; prints counts only, never content.
# usage: python3 -I seg_counts.py design/probes/ccseg.py FILES.txt < /dev/null
import sys, json, runpy, io, contextlib
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    g = runpy.run_path(sys.argv[1])
bash_class, text_of, WRAP = g['bash_class'], g['text_of'], g['WRAP']
LOOK, EDIT, SUB, META = g['LOOK_TOOLS'], g['EDIT_TOOLS'], g['SUB_TOOLS'], g['META_TOOLS']

def turns_of(f):
    sub = '/subagents/' in f
    turns = []; cur = None; failed = False; kind = {}
    for line in open(f, 'rb'):
        try: r = json.loads(line)
        except Exception: continue
        if not isinstance(r, dict): continue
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
            cur = []; turns.append(cur); failed = False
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
    return turns

def segs(seq):
    seq = [a for a in seq if a != 'meta']
    lab = list(seq)
    for i in range(len(lab)):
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

print('file\tturn\tcalls\tsegments\trounds')
for f in (l.strip() for l in open(sys.argv[2])):
    if not f: continue
    for i, ev in enumerate(turns_of(f), 1):
        s, lab = segs(ev)
        print(f'{f}\t{i}\t{len(ev)}\t{len(s)}\t{len(rounds(lab))}')
