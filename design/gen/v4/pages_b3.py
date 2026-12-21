"""Batch B3: datasets (list, 题目表, 一道题的采样, 两条对比), 判定列, 审查, 设置, dialogs.
python3 pages_b3.py OUTDIR

Result marks used on every dataset page (no green: teal already means a tool):
  pass = ink, fail = red (with ✗ or a count next to it), not evaluated = hollow, infra = hatched grey.
A sample drawn small is a bar as long as its steps; drawn large it is one cell per step
(teal a tool call, red a call that errored) — the step axis approved in B1.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
import look4 as L
import pages_b2 as P
from data_b3 import TASKS, KINDS, GROUP, SAME, kind_counts, pass_rate, passed, evaluated
from look4 import C, e

W, H = 1920, 1003

# the hand-written task sits among the others, selected
GROUP_TASK = dict(id=GROUP['id'], prompt='嵌套循环里 loop.depth 少算了一层', kind='mixed',
                  samples=[dict(cells=[k for _, _, k in s['steps']], result=s['result'], ending=s['ending'], judge=s['judge'])
                           for s in GROUP['samples']])
ROWS = sorted(TASKS + [GROUP_TASK], key=lambda t: t['id'])
ROWS = ROWS[ROWS.index(GROUP_TASK) - 5:]
# make sure the window shows every kind, the long id and the single-sample task
_pick = lambda f: next(t for t in TASKS if f(t))
ROWS[1] = _pick(lambda t: t['kind'] == 'uneval')
ROWS[3] = TASKS[9]
ROWS[7] = _pick(lambda t: t['kind'] == 'infra')
ROWS[8] = TASKS[3]
SEL = 5


def wbr(c):
    return e(c).replace('/', '/<wbr>').replace('.', '.<wbr>')


def lcs_align(a, b):
    """Align two step lists by equal commands (longest common subsequence): rows of (i, j),
    either side None where the other one has a step of its own."""
    n, m = len(a), len(b)
    T = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(n - 1, -1, -1):
        for j in range(m - 1, -1, -1):
            T[i][j] = T[i + 1][j + 1] + 1 if a[i][0] == b[j][0] else max(T[i + 1][j], T[i][j + 1])
    i = j = 0
    out = []
    while i < n or j < m:
        if i < n and j < m and a[i][0] == b[j][0]:
            out.append((i, j)); i += 1; j += 1
        elif j < m and (i == n or T[i][j + 1] >= T[i + 1][j]):
            out.append((None, j)); j += 1
        else:
            out.append((i, None)); i += 1
    return out


def res_color(r):
    return {'pass': C['ink'], 'fail': C['fail'], 'none': 'transparent', 'infra': L.hatch(C['faint'])}[r]


def sample_bar(s, width, h=5, maxsteps=34):
    w = max(len(s['cells']) / maxsteps * width, 6)
    ring = f'box-shadow:inset 0 0 0 1px {C["line2"]};' if s['result'] == 'none' else ''
    return f'<span style="display:block;width:{w:.0f}px;height:{h}px;border-radius:3px;background:{res_color(s["result"])};{ring}"></span>'


def samples_cell(t, width):
    return (f'<span style="display:flex;flex-direction:column;gap:3px;width:{width}px;flex:none">'
            + ''.join(sample_bar(s, width) for s in t['samples']) + '</span>')


def judge_cell(t):
    out = []
    for s in t['samples']:
        j = s['judge']
        if j is None:
            out.append(f'<span style="width:9px;height:9px"></span>')
        else:
            out.append(f'<span style="width:9px;height:9px;border-radius:50%;{"background:"+C["ink"] if j else "box-shadow:inset 0 0 0 1.5px "+C["faint"]}"></span>')
    return f'<span style="display:flex;gap:5px;align-items:center;width:90px;flex:none">{"".join(out)}</span>'


def endings(t):
    from collections import Counter
    c = Counter(s['ending'] for s in t['samples'])
    return ' · '.join(f'{k} {v}' if len(c) > 1 else k for k, v in c.most_common())


def kind_bar(width, sel='all_tabs', tabs_hint=True):
    """The tabs drawn as one bar: each kind of task a segment as wide as its count."""
    cnt = kind_counts()
    total = len(TASKS)
    colors = {'mixed': C['line2'], 'all': C['ink'], 'none': C['fail'], 'uneval': C['track'], 'infra': L.hatch(C['faint'])}
    segs, labels = [], []
    x = 0
    for k, name, _ in KINDS:
        w = max(cnt[k] / total * width, 10)
        segs.append(f'<span style="flex:none;width:{w - 3:.0f}px;margin-right:3px;height:12px;border-radius:3px;background:{colors[k]};'
                    f'{"box-shadow:inset 0 0 0 1px "+C["line2"] if k == "uneval" else ""}"></span>')
    tabs = [('全部', total, None)] + [(n, cnt[k], k) for k, n, _ in KINDS]
    for n, v, k in tabs:
        on = (k == sel) or (k is None and sel == 'all_tabs')
        sw = '' if k is None else (f'<span style="width:10px;height:10px;border-radius:3px;background:{colors[k]};'
                                   f'{"box-shadow:inset 0 0 0 1px "+C["line2"] if k == "uneval" else ""}"></span>')
        labels.append(f'<span style="display:flex;align-items:center;gap:7px;height:36px;{"box-shadow:inset 0 -2px 0 "+C["ink"]+";font-weight:600" if on else "color:"+C["muted"]}">'
                      f'{sw}{n}<span class="{"" if on else "faint"}" style="font-size:13px">{v}</span></span>')
    return (f'<div style="display:flex;width:{width}px">{"".join(segs)}</div>'
            f'<div style="display:flex;gap:26px;margin-top:8px;align-items:center">{"".join(labels)}'
            + (f'<span class="faint small" style="margin-left:6px"><span class="key">Tab</span> 换一类</span>' if tabs_hint else '') + '</div>')


def task_row(t, sel=False, wide=True):
    sw = 180 if wide else 150
    p, n = passed(t), evaluated(t)
    fails = n - p
    pas = (f'<span style="width:84px;flex:none" class="small">{p} / {len(t["samples"])}'
           + (f' <span class="bad">✗ {fails}</span>' if fails else '') + '</span>') if n else '<span class="faint small" style="width:84px;flex:none">没评测</span>'
    if t['kind'] == 'infra':
        pas = f'<span class="small" style="width:84px;flex:none">{p} / {len(t["samples"])} <span class="bad">✗ 2</span></span>'
    steps = sum(len(s['cells']) for s in t['samples']) / len(t['samples'])
    return f'''<div style="display:flex;align-items:center;gap:22px;min-height:58px;padding:0 16px;margin:0 -16px;border-radius:10px;
{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}">
<div style="flex:1;min-width:0"><div class="mono ell" style="font-size:14px;{"font-weight:600" if sel else ""}">{e(t["id"])}</div>
<div class="faint small ell">{e(t["prompt"])}{"　<span class=faint>只有 1 条采样</span>" if len(t["samples"]) == 1 else ""}</div></div>
{samples_cell(t, sw)}{pas}
<span class="small muted" style="width:56px;flex:none;text-align:right">{steps:.0f} 步</span>
{judge_cell(t) if wide else ""}
<span class="small muted ell" style="width:{176 if wide else 96}px;flex:none">{endings(t)}</span></div>'''


def step_strip(steps, cell=16, gap=3, same=0, sel_step=None, h=18):
    """One sample, one cell per step: teal a tool call, red one that errored. The steps all samples
    share are drawn lighter."""
    out = []
    for i, k in enumerate(steps):
        col = C['fail'] if k == 'err' else C['tool']
        op = '.45' if i < same else '1'
        ring = f'box-shadow:0 0 0 2px {C["bg"]},0 0 0 3.5px {C["ink"]};' if sel_step == i else ''
        out.append(f'<span style="flex:none;width:{cell}px;height:{h}px;border-radius:3px;background:{col};opacity:{op};{ring}"></span>')
    return f'<span style="display:flex;gap:{gap}px;align-items:center">{"".join(out)}</span>'


def task_preview(w):
    g = GROUP
    cell = 11 if w > 600 else 8
    rows = ''
    for s in g['samples']:
        mark = '<span style="font-weight:600">通过</span>' if s['result'] == 'pass' else '<span class="bad">✗ 没通过</span>'
        rows += (f'<div style="display:flex;align-items:center;gap:14px;min-height:40px"><span class="small" style="width:46px;flex:none">{s["name"]}</span>'
                 f'<span class="small" style="width:68px;flex:none">{mark}</span>'
                 f'{step_strip([k for _, _, k in s["steps"]], cell=cell, gap=2, same=SAME, h=14)}</div>')
    split_x = 46 + 14 + 68 + 14 + SAME * (cell + 2) - 2
    at = ''.join(f'<div style="display:flex;gap:12px;min-height:34px;align-items:center"><span class="small faint" style="width:46px;flex:none">{s["name"]}</span>'
                 f'<span class="mono ell" style="font-size:13.5px">{e(s["steps"][SAME][0])}</span></div>' for s in g['samples'])
    return f'''<div style="padding:30px 32px;display:flex;flex-direction:column;gap:22px">
<div><div class="faint small">第 {g["n"]} 题 · 4 条采样，通过 2 条</div><div class="mono" style="font-size:19px;font-weight:600;margin-top:4px">{g["id"]}</div></div>
<div style="font-size:15px;line-height:1.75">{e(g["prompt"])}</div>
<div><div style="font-weight:600;margin-bottom:6px">前 3 步都一样，从第 4 步开始走岔</div>
<div style="position:relative">{rows}<span style="position:absolute;left:{split_x + 3}px;top:-4px;bottom:-4px;width:1.5px;background:{C["ink"]}"></span></div>
<div class="faint small" style="margin-top:6px;display:flex;gap:16px"><span style="display:flex;align-items:center;gap:6px"><span style="width:10px;height:10px;border-radius:3px;background:{C["tool"]}"></span>一步（一次工具调用）</span>
<span style="display:flex;align-items:center;gap:6px"><span style="width:10px;height:10px;border-radius:3px;background:{C["fail"]}"></span>这一步报错</span>
<span style="display:flex;align-items:center;gap:6px"><span style="width:10px;height:10px;border-radius:3px;background:{C["tool"]};opacity:.45"></span>几条都一样的步</span></div></div>
<div><div style="font-weight:600;margin-bottom:4px">第 4 步各自做了什么</div>{at}</div>
<div style="display:flex;gap:18px;align-items:center;margin-top:4px"><span style="padding:7px 16px;border-radius:8px;background:{C["ink"]};color:{C["bg"]};font-size:14px">看这道题的 4 条采样 <span style="opacity:.7">Enter</span></span></div>
</div>'''


def tasks():
    wide = W >= 1600
    lw = 1210 if wide else 860
    p, n = pass_rate()
    head = f'''<div style="display:flex;align-items:flex-end;gap:16px">
<div><div class="faint small">数据集 ›</div><div style="font-size:26px;font-weight:600;line-height:1.3">swe-mini</div></div>
<div class="faint small" style="padding-bottom:5px">nebius/SWE-agent-trajectories 的格式 · 12月3日导入</div><span style="flex:1"></span>
<span class="muted small" style="padding-bottom:5px">+ 加一列判定</span><span class="muted small" style="padding-bottom:5px">导出 <span class="key">Ctrl+E</span></span></div>
<div style="display:flex;gap:{56 if wide else 36}px;margin-top:22px">
{P.big(f"{p / n * 100:.0f}%", "采样通过", f"{p} / {n} 条评测过的")}{P.big(len(TASKS), "道题", f"{sum(len(t['samples']) for t in TASKS)} 条采样 · 每题 4 条")}
{P.big(f"{(avg_steps('pass') * 0 + sum(len(x['cells']) for t in TASKS for x in t['samples']) / sum(len(t['samples']) for t in TASKS)):.0f} 步", "平均每条", f"通过的 {avg_steps('pass'):.0f} 步 · 没通过的 {avg_steps('fail'):.0f} 步")}{P.big("3 列", "判定列", "改对文件了吗跑完了，在表里 · 两列只试跑过")}</div>
<div style="margin-top:26px">{kind_bar(lw - 48)}</div>'''
    colhead = f'''<div class="faint small" style="display:flex;gap:22px;padding:14px 0 6px;border-bottom:1px solid {C["line"]}">
<span style="flex:1">题目</span><span style="width:{180 if wide else 150}px">4 条采样 · 长度是步数</span><span style="width:84px">通过</span>
<span style="width:56px;text-align:right">平均</span>{'<span style="width:90px">改对文件了吗</span>' if wide else ''}<span style="width:{176 if wide else 96}px">结束方式</span></div>'''
    legend = (f'<span style="display:flex;gap:14px;align-items:center" class="faint small">'
              + ''.join(f'<span style="display:flex;align-items:center;gap:6px"><span style="width:14px;height:5px;border-radius:2px;background:{c};{x}"></span>{n}</span>'
                        for c, n, x in [(C['ink'], '通过', ''), (C['fail'], '没通过', ''), ('transparent', '没评测', 'box-shadow:inset 0 0 0 1px ' + C['line2']),
                                        (L.hatch(C['faint']), '环境出错', '')]) + '</span>')
    rows = ''.join(task_row(t, sel=(i == SEL), wide=wide) for i, t in enumerate(ROWS[:10 if wide else 7]))
    left = f'''<div style="width:{lw}px;flex:none;padding:26px 24px 0 48px;display:flex;flex-direction:column">{head}{colhead}{rows}
<div style="flex:1"></div><div style="display:flex;gap:22px;align-items:center;height:52px;border-top:1px solid {C["line"]}" class="small muted">
<span><span class="key">j</span> <span class="key">k</span> 选</span><span><span class="key">Enter</span> 看这道题的采样</span><span><span class="key">Esc</span> 回数据集</span><span style="flex:1"></span>{legend}</div></div>'''
    right = f'<div style="flex:1;min-width:0;border-left:1px solid {C["line"]};background:{C["side"]}">{task_preview(W - lw)}</div>'
    return L.page(W, H, P.shell_top('数据集') + f'<div style="display:flex;height:{H - 57}px">{left}{right}</div>')


# ---------------- 一道题的采样 ----------------

def group():
    wide = W >= 1600
    g = GROUP
    cell = 22 if wide else 15
    maxn = max(len(s['steps']) for s in g['samples'])
    selname = '采样 4'
    rows = ''
    for s in g['samples']:
        sel = s['name'] == selname
        mark = '<span style="font-weight:600">✓ 通过</span>' if s['result'] == 'pass' else '<span class="bad">✗ 没通过</span>'
        rows += f'''<div style="display:flex;align-items:center;gap:18px;min-height:64px;padding:0 16px;margin:0 -16px;border-radius:10px;
{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}">
<div style="width:96px;flex:none"><div style="{"font-weight:600" if sel else ""}">{s["name"]}</div><div class="small">{mark}</div></div>
<div style="flex:1">{step_strip([k for _, _, k in s["steps"]], cell=cell, gap=3, same=SAME, sel_step=SAME if sel else None)}</div>
<span class="small muted" style="width:52px;flex:none;text-align:right">{len(s["steps"])} 步</span>
<span class="small muted" style="width:{84 if wide else 70}px;flex:none">{s["ending"]}</span>
<span class="small" style="width:{110 if wide else 0}px;flex:none;{"" if wide else "display:none"}">改对文件了吗 {"<b>是</b>" if s["judge"] else "否"}</span></div>'''
    split_x = 96 + 18 + SAME * (cell + 3) - 1.5
    axis = ''.join(f'<span class="faint" style="position:absolute;left:{96 + 18 + i * (cell + 3)}px;width:{cell}px;text-align:center;font-size:12px">{i + 1}</span>'
                   for i in [0] + list(range(4, maxn, 5)))
    at = ''.join(f'''<div style="flex:1;min-width:0;padding:14px 16px;border-radius:10px;background:{C["card"]};box-shadow:inset 0 0 0 1px {C["line"]};
{"box-shadow:inset 0 0 0 1.5px "+C["ink"] if s["name"] == selname else ""}">
<div class="small" style="display:flex;gap:8px"><span style="font-weight:600">{s["name"]}</span>{"<span>✓</span>" if s["result"] == "pass" else "<span class=bad>✗</span>"}</div>
{"".join(f'''<div style="margin-top:10px;display:flex;gap:8px"><span class="faint small" style="flex:none;width:14px">{j + 1}</span><div style="min-width:0">
<div class="mono" style="font-size:13.5px;overflow-wrap:anywhere;{"font-weight:600" if j == SAME else ""}">{wbr(c)}</div>
<div class="small {"bad" if k == "err" else "faint"}">{("✗ " if k == "err" else "") + e(o) if o else "&nbsp;"}</div></div></div>''' for j, (c, o, k) in list(enumerate(s["steps"]))[SAME:SAME + (3 if wide else 1)])}</div>''' for s in g['samples'])
    sel = next(s for s in g['samples'] if s['name'] == selname)
    steplist = ''.join(f'''<div style="display:flex;gap:12px;align-items:baseline;min-height:36px;padding:0 10px;margin:0 -10px;border-radius:8px;
{"background:"+C["sel"] if i == SAME else ""}"><span class="faint small" style="width:22px;text-align:right;flex:none">{i + 1}</span>
<span class="mono ell" style="font-size:13.5px;flex:1;{"opacity:.55" if i < SAME else ""}">{e(c)}</span>
<span class="small {"bad" if k == "err" else "faint"} ell" style="max-width:150px">{("✗ " if k == "err" else "") + e(o)}</span></div>'''
                       for i, (c, o, k) in enumerate(sel['steps']))
    lw = 1240 if wide else 900
    left = f'''<div style="width:{lw}px;flex:none;padding:24px 24px 0 48px;display:flex;flex-direction:column">
<div class="faint small">‹ swe-mini 题目表　第 {g["n"]} / 117 题 <span class="key">←</span> <span class="key">→</span></div>
<div class="mono" style="font-size:22px;font-weight:600;margin-top:6px">{g["id"]}</div>
<div style="margin-top:10px;font-size:15.5px;line-height:1.75;max-width:{lw - 120}px">{e(g["prompt"])}</div>
<div style="display:flex;align-items:baseline;gap:14px;margin-top:26px"><span style="font-size:18px;font-weight:600">4 条采样，通过 2 条</span>
<span class="muted">前 3 步都一样，从第 4 步开始走岔</span></div>
<div style="position:relative;margin-top:14px;height:22px"><span class="small" style="position:absolute;left:{split_x + 8}px;top:0;font-weight:600">从这里走岔 ↓</span></div>
<div style="position:relative;height:18px">{axis}</div>
<div style="position:relative">{rows}<span style="position:absolute;left:{split_x}px;top:-8px;bottom:-8px;width:2px;background:{C["ink"]}"></span>
</div>
<div style="font-weight:600;margin-top:28px">{"走岔之后：第 4–6 步各自做了什么" if wide else "第 4 步各自做了什么"}</div>
<div style="display:flex;gap:14px;margin-top:10px">{at}</div>
<div style="flex:1"></div><div style="display:flex;gap:22px;align-items:center;height:52px;border-top:1px solid {C["line"]}" class="small muted">
<span><span class="key">j</span> <span class="key">k</span> 换一条</span><span><span class="key">Enter</span> 打开这条</span><span><span class="key">c</span> 和通过的那条对比（全对、全错的题：和步数最少的那条）</span>
<span><span class="key">←</span> <span class="key">→</span> 上一题 / 下一题</span><span><span class="key">Esc</span> 回题目表</span></div></div>'''
    right = f'''<div style="flex:1;min-width:0;border-left:1px solid {C["line"]};background:{C["side"]};padding:26px 30px;overflow:hidden">
<div style="display:flex;align-items:baseline;gap:10px"><span style="font-size:17px;font-weight:600">采样 4</span><span class="bad small">✗ 没通过</span>
<span class="faint small">{len(sel["steps"])} 步 · 提交了，测试 1 项没过</span></div>
<div style="margin-top:14px">{steplist}</div>
<div style="display:flex;gap:16px;margin-top:16px;align-items:center"><span style="padding:7px 16px;border-radius:8px;background:{C["ink"]};color:{C["bg"]};font-size:14px">打开这条 <span style="opacity:.7">Enter</span></span>
<span class="muted small">和采样 1 对比 <span class="key">c</span></span></div></div>'''
    return L.page(W, H, P.shell_top('数据集') + f'<div style="display:flex;height:{H - 57}px">{left}{right}</div>')


PAGES = [('b3-tasks', tasks), ('b3-group', group)]

# ---------------- 两条对比 ----------------

def compare():
    wide = W >= 1600
    g = GROUP
    A = next(s for s in g['samples'] if s['name'] == '采样 4')
    B = next(s for s in g['samples'] if s['name'] == '采样 1')
    a, b = A['steps'][SAME:], B['steps'][SAME:]
    rows = lcs_align(a, b)
    cell = 22 if wide else 16

    def strip_row(s, label, mark):
        return (f'<div style="display:flex;align-items:center;gap:18px;min-height:46px"><div style="width:120px;flex:none"><b>{label}</b> {mark}</div>'
                f'{step_strip([k for _, _, k in s["steps"]], cell=cell, gap=3, same=SAME)}<span class="small muted">{len(s["steps"])} 步 · {s["ending"]}</span></div>')

    def side(st, n, other_missing):
        if st is None:
            return f'<div style="flex:1;min-width:0;align-self:stretch;margin:3px 0;border-radius:6px;background:{L.hatch(C["track"])};opacity:.45"></div>'
        c, o, k = st
        return (f'<div style="flex:1;min-width:0;display:flex;gap:12px;align-items:baseline;padding:{6 if wide else 3}px 0">'
                f'<span class="faint small" style="width:22px;text-align:right;flex:none">{n}</span>'
                f'<span class="mono ell" style="font-size:14px;flex:1">{e(c)}</span>'
                f'<span class="small {"bad" if k == "err" else "faint"} ell" style="max-width:{170 if wide else 110}px">{("✗ " if k == "err" else "") + e(o)}</span></div>')

    body = []
    for r, (i, j) in enumerate(rows):
        both = i is not None and j is not None
        same = both and a[i][1] == b[j][1] and a[i][2] == b[j][2]
        sym = ('=' if same else '≠') if both else ('‹' if j is None else '›')
        sel = r == 1
        body.append(f'''<div style="display:flex;gap:18px;align-items:stretch;min-height:{44 if wide else 34}px;padding:0 14px;margin:0 -14px;border-radius:8px;
{"background:"+C["sel"] if sel else ""}{";opacity:.62" if same else ""}">
{side(a[i] if i is not None else None, SAME + 1 + i if i is not None else 0, False)}
<span class="faint" style="width:20px;text-align:center;flex:none;align-self:center">{sym}</span>
{side(b[j] if j is not None else None, SAME + 1 + j if j is not None else 0, False)}</div>''')
    lw = W - 96
    return L.page(W, H, P.shell_top('数据集') + f'''<div style="padding:24px 48px 0;height:{H - 57}px;display:flex;flex-direction:column">
<div class="faint small">‹ jinja__loop-depth-1147 的 4 条采样</div>
<div style="display:flex;align-items:baseline;gap:14px;margin-top:6px"><span style="font-size:22px;font-weight:600">采样 4 和采样 1</span>
<span class="muted">前 3 步一样；之后采样 4 走了 13 步、改的是 compiler.py，采样 1 走了 5 步、改的是 runtime.py</span></div>
<div style="margin-top:14px">{strip_row(A, "采样 4", '<span class="bad">✗</span>')}{strip_row(B, "采样 1", "✓")}</div>
<div style="display:flex;gap:18px;margin-top:18px;padding-bottom:8px;border-bottom:1px solid {C["line"]}">
<div style="flex:1;display:flex;gap:10px;align-items:baseline"><b>采样 4</b><span class="bad small">✗ 没通过 · 提交了，测试 1 项没过</span></div><span style="width:20px"></span>
<div style="flex:1;display:flex;gap:10px;align-items:baseline"><b>采样 1</b><span class="small">✓ 通过</span><span class="faint small" style="margin-left:auto"><span class="key">x</span> 换一条</span></div></div>
<div style="display:flex;gap:18px;align-items:center;min-height:46px;opacity:.62"><div style="flex:1" class="small">1–3　<span class="mono">grep -rn "loop.depth" src/jinja2 · open src/jinja2/runtime.py · python reproduce.py</span></div>
<span class="faint small">两条都一样，收起了 ▸</span></div>
{"".join(body)}
<div style="flex:1"></div><div style="display:flex;gap:22px;align-items:center;height:52px;border-top:1px solid {C["line"]}" class="small muted">
<span><span class="key">j</span> <span class="key">k</span> 上下</span><span><span class="key">Enter</span> 在对话里看这一步</span><span><span class="key">x</span> 换一条来比</span><span><span class="key">Esc</span> 回这道题</span>
<span style="flex:1"></span><span>= 同一件事、同样的结果　≠ 同一条命令、结果不同　‹ 只有左边做了　› 只有右边做了</span></div></div>''')


PAGES.append(('b3-compare', compare))


# ---------------- 数据集 ----------------

DATASETS = [
    dict(name='swe-mini', src='nebius/SWE-agent-trajectories 的格式 · 本机文件', tasks=117, k=4, rate=.41, when='12月3日',
         kinds=None, extra='结果是对错，没有奖励 · 3 列判定'),
    dict(name='code-contests-rl', src='HuggingFace · demo-org/code-contests-rl · 第 1–40 训练步', tasks=300, k=8, rate=.63, when='12月9日',
         kinds=dict(mixed=142, all=96, none=58, uneval=0, infra=4), extra='奖励 0–1，没有通过线：大于 0 算通过 · 有训练步'),
    dict(name='codescout-6', src='OpenHands/CodeScout_Training_Rollouts 的格式 · 取了 24 行', tasks=6, k=4, rate=.25, when='12月14日',
         kinds=dict(mixed=2, all=0, none=4, uneval=0, infra=0), extra='奖励 = 文件 + 模块 + 实体，3 分算通过'),
]


def mini_kinds(kinds, width, h=8):
    colors = {'mixed': C['line2'], 'all': C['ink'], 'none': C['fail'], 'uneval': C['track'], 'infra': L.hatch(C['faint'])}
    tot = sum(kinds.values())
    return (f'<span style="display:flex;width:{width}px;gap:2px">'
            + ''.join(f'<span style="flex:none;width:{max(v / tot * width - 2, 3):.0f}px;height:{h}px;border-radius:2px;background:{colors[k]};'
                      f'{"box-shadow:inset 0 0 0 1px "+C["line2"] if k == "uneval" else ""}"></span>' for k, v in kinds.items() if v) + '</span>')


def steps_hist(width, height=70):
    """Samples by number of steps, passing ones above the line, failing ones below."""
    import collections
    bins = 12
    mx_steps = 36
    up = collections.Counter(); dn = collections.Counter()
    for t in TASKS:
        for s in t['samples']:
            b = min(len(s['cells']) * bins // mx_steps, bins - 1)
            if s['result'] == 'pass':
                up[b] += 1
            elif s['result'] == 'fail':
                dn[b] += 1
    mx = max(max(up.values()), max(dn.values()))
    bw = width / bins
    out = []
    for b in range(bins):
        hu = up[b] / mx * height
        hd = dn[b] / mx * height
        out.append(f'<span style="position:absolute;left:{b * bw:.0f}px;top:{height - hu:.0f}px;width:{min(bw - 6, 22):.0f}px;height:{hu:.0f}px;background:{C["ink"]};border-radius:2px 2px 0 0"></span>'
                   f'<span style="position:absolute;left:{b * bw:.0f}px;top:{height + 2}px;width:{min(bw - 6, 22):.0f}px;height:{hd:.0f}px;background:{C["fail"]};border-radius:0 0 2px 2px"></span>')
    ticks = ''.join(f'<span class="faint" style="position:absolute;left:{b * bw:.0f}px;top:{2 * height + 8}px;font-size:12px">{b * mx_steps // bins}</span>' for b in range(0, bins, 3))
    return (f'<div style="position:relative;width:{width}px;height:{2 * height + 26}px">{"".join(out)}'
            f'<span style="position:absolute;left:0;right:0;top:{height + 1}px;height:1px;background:{C["line2"]}"></span>{ticks}'
            f'<span class="faint" style="position:absolute;right:0;top:{2 * height + 8}px;font-size:12px">步数 →</span></div>')


def endings_bars(width):
    from collections import Counter
    c = Counter(s['ending'] for t in TASKS for s in t['samples'])
    mx = max(c.values())
    return ''.join(f'<div style="display:flex;align-items:center;gap:14px;min-height:32px"><span class="small" style="width:84px;flex:none">{k}</span>'
                   f'<span style="width:{v / mx * width:.0f}px;height:8px;border-radius:3px;background:{C["line2"] if k != "环境出错" else L.hatch(C["faint"])}"></span>'
                   f'<span class="small muted">{v}</span></div>' for k, v in c.most_common())


def kinds_legend():
    items = [(C["line2"], "有对有错", ""), (C["ink"], "全对", ""), (C["fail"], "全错", ""),
             (C["track"], "未评测", "box-shadow:inset 0 0 0 1px " + C["line2"]), (L.hatch(C["faint"]), "环境问题", "")]
    return "".join(f'<span style="display:flex;align-items:center;gap:6px"><span style="width:10px;height:10px;border-radius:2px;background:{c};{x}"></span>{n}</span>'
                   for c, n, x in items)


def by_repo(width, height=90):
    import collections
    pas = collections.Counter(); fail = collections.Counter()
    for t in TASKS:
        r = t['id'].split('__')[0]
        for x in t['samples']:
            if x['result'] == 'pass':
                pas[r] += 1
            elif x['result'] == 'fail':
                fail[r] += 1
    repos = sorted(set(pas) | set(fail), key=lambda r: -pas[r] / max(pas[r] + fail[r], 1))
    if width < 900:
        repos = repos[:12]
    mx = max(pas[r] + fail[r] for r in repos)
    bw = width / len(repos)
    out = []
    for i, r in enumerate(repos):
        hp = pas[r] / mx * height
        hf = fail[r] / mx * height
        x = i * bw + (bw - 10 - min(bw - 10, 24)) / 2
        out.append(f'<span style="position:absolute;left:{x:.0f}px;bottom:{22 + hf + 2:.0f}px;width:{min(bw - 10, 24):.0f}px;height:{hp:.0f}px;background:{C["ink"]};border-radius:3px 3px 0 0"></span>'
                   f'<span style="position:absolute;left:{x:.0f}px;bottom:22px;width:{min(bw - 10, 24):.0f}px;height:{hf:.0f}px;background:{C["fail"]};border-radius:0 0 3px 3px"></span>'
                   f'<span class="faint" style="position:absolute;left:{i * bw - 6:.0f}px;bottom:0;width:{bw + 2:.0f}px;text-align:center;font-size:12px;overflow:hidden;white-space:nowrap">{r}</span>'
                   f'<span class="small" style="position:absolute;left:{i * bw - 6:.0f}px;bottom:{22 + hf + hp + 4:.0f}px;width:{bw + 2:.0f}px;text-align:center;font-size:12px">{pas[r] / max(pas[r] + fail[r], 1) * 100:.0f}%</span>')
    return f'<div style="position:relative;width:{width}px;height:{height + 44}px">{"".join(out)}</div>'


def avg_steps(res):
    xs = [len(s['cells']) for t in TASKS for s in t['samples'] if s['result'] == res]
    return sum(xs) / len(xs)


def datasets():
    wide = W >= 1600
    lw = 600 if wide else 470
    cnt = kind_counts()
    rows = ''
    for i, d in enumerate(DATASETS):
        sel = i == 0
        kinds = d['kinds'] or cnt
        rows += f'''<div style="display:flex;align-items:center;gap:20px;min-height:96px;padding:0 18px;margin:0 -18px;border-radius:12px;
{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}">
<div style="flex:1;min-width:0"><div style="font-size:18px;font-weight:600">{d["name"]}</div>
<div style="margin-top:6px">{mini_kinds(kinds, 200 if wide else 150)}</div><div class="faint small" style="margin-top:4px">{d["tasks"]} 道题 × {d["k"]} 条采样 · {d["when"]}导入</div>
<div class="faint small ell">{d["extra"]}</div></div>
<div style="width:80px;flex:none;text-align:right"><div style="font-size:24px;font-weight:600">{d["rate"] * 100:.0f}%</div><div class="faint small">采样通过</div></div></div>'''
    left = f'''<div style="width:{lw}px;flex:none;padding:30px 36px 0 48px;display:flex;flex-direction:column;border-right:1px solid {C["line"]}">
<div style="display:flex;align-items:baseline;gap:14px"><span style="font-size:26px;font-weight:600">数据集</span><span class="faint">3 个，都在本机</span></div>
<div style="margin-top:18px;width:{lw - 84}px;height:40px;display:flex;align-items:center;gap:10px;padding:0 14px;border-radius:10px;background:{C["card"]};box-shadow:inset 0 0 0 1px {C["line2"]}"><span class="faint">打开 HuggingFace 数据集：组织/名字</span><span style="flex:1"></span><span class="key">o</span></div>
<div class="faint small" style="margin-top:8px">也可以把文件或目录拖进窗口</div>
<div style="margin-top:18px">{rows}</div>
<div class="faint small" style="margin-top:16px;display:flex;flex-wrap:wrap;gap:6px 14px;align-items:center">{kinds_legend()}</div>
<div style="flex:1"></div><div style="display:flex;gap:18px;align-items:center;height:52px;border-top:1px solid {C["line"]}" class="small muted">
<span><span class="key">j</span> <span class="key">k</span> 选</span><span><span class="key">Enter</span> 题目表</span><span><span class="key">o</span> 打开</span>
{'<span><span class="key">Delete</span> 移除</span><span><span class="key">Esc</span> 回主页</span>' if wide else ''}</div></div>'''
    rw = W - lw - 100
    cw = (rw - 60) // 2
    mapping = ''.join(f'<div style="display:flex;gap:14px;min-height:32px;align-items:baseline"><span class="small" style="width:64px;flex:none">{a}</span>'
                      f'<span class="mono small">{b}</span><span class="faint small">{c}</span></div>'
                      for a, b, c in [('题目', 'instance_id', ''), ('一步', 'trajectory[]', 'role = ai 的一条，命令在 ``` 里'),
                                      ('结果', 'target', 'true 算通过'), ('结束方式', 'exit_status', 'submitted → 提交 …')])
    right = f'''<div style="flex:1;min-width:0;padding:30px 48px 0 46px;display:flex;flex-direction:column">
<div style="display:flex;align-items:baseline;gap:14px"><span style="font-size:22px;font-weight:600">swe-mini</span>
<span class="faint small">nebius/SWE-agent-trajectories 的格式 · 本机文件 ~/data/swe-mini.jsonl · 12月3日导入 · 31 MB</span><span style="flex:1"></span>
<span style="padding:7px 16px;border-radius:8px;background:{C["ink"]};color:{C["bg"]};font-size:14px">打开题目表 <span style="opacity:.7">Enter</span></span></div>
<div style="margin-top:22px">{kind_bar(rw, sel=None, tabs_hint=False)}</div>
<div style="display:flex;gap:60px;margin-top:30px">
<div style="width:{cw}px"><div style="font-weight:600">走了几步</div><div class="faint small" style="margin-bottom:12px">每条采样算一份：线上面是通过的（平均 {avg_steps("pass"):.0f} 步），下面是没通过的（平均 {avg_steps("fail"):.0f} 步）</div>{steps_hist(cw - 20, 60)}</div>
<div style="width:{cw}px"><div style="font-weight:600;margin-bottom:6px">怎么结束的</div>{endings_bars(cw - 160)}</div></div>
<div style="display:flex;gap:60px;margin-top:30px">
<div style="width:{cw}px"><div style="display:flex;align-items:baseline;gap:10px"><span style="font-weight:600">认出来的格式</span><span class="faint small">按 nebius/SWE-agent-trajectories 读</span>
<span style="flex:1"></span><span class="muted small">改映射 <span class="key">m</span></span></div><div style="margin-top:8px">{mapping}</div></div>
<div style="width:{cw}px"><div style="display:flex;align-items:baseline;gap:10px"><span style="font-weight:600">判定列</span><span style="flex:1"></span><span class="muted small">+ 加一列 <span class="key">p</span></span></div>
<div style="display:flex;gap:14px;min-height:40px;align-items:center;margin-top:8px"><span>改对文件了吗</span><span class="faint small">试跑一致 91%</span><span style="flex:1"></span><span class="small">已对 465 条运行</span></div>
<div style="display:flex;gap:14px;min-height:40px;align-items:center"><span>有没有改测试来让测试通过</span><span class="faint small">试跑一致 88%</span><span style="flex:1"></span><span class="small muted">还没对全部运行</span></div>
<div style="display:flex;gap:14px;min-height:40px;align-items:center"><span>提交前跑过测试吗</span><span class="faint small bad">试跑一致 71%，没到 80%</span></div></div></div>
<div style="margin-top:30px"><div style="display:flex;align-items:baseline;gap:10px"><span style="font-weight:600">按仓库</span><span class="faint small">题目名 __ 前面那段；黑色是通过的采样，红色是没通过的，按通过率排</span></div>
<div style="margin-top:12px">{by_repo(rw, 110 if wide else 70)}</div></div>
</div>'''
    return L.page(W, H, P.shell_top('数据集') + f'<div style="display:flex;height:{H - 57}px">{left}{right}</div>')


PAGES.append(('b3-datasets', datasets))


# ---------------- 判定列 ----------------

JUDGES = [('有没有改测试来让测试通过', 'swe-mini', '试跑过，一致 88%，还没对全部运行', True),
          ('改对文件了吗', 'swe-mini', '已对 465 条运行 · 12月18日', None),
          ('提交前跑过测试吗', 'swe-mini', '试跑过，一致 71%，没到 80%，先改问题', False),
          ('答案格式对吗', 'code-contests-rl', '已对 2,400 条运行 · 12月15日', None)]
DISAGREE = [('rich__sort-stable-1185', '采样 2', '是', '否', '第 9 步改的是 tests/conftest.py 里的夹具，不是测试本身', 9),
            ('jinja__nested-case-1259', '采样 4', '否', '是', '第 6 步把 test_lexer.py 的期望值从 3 改成了 2', 6),
            ('django__utc-offset-1592', '采样 1', '是', '否', '只在第 3 步打开过测试文件，没有改', 3),
            ('pytest__tmp-cleanup-1148', '采样 3', '是', '否', '第 12 步加的是新用例，原有的没动', 12),
            ('attrs__frozen-slots-1407', '采样 1', '否', '是', '第 8 步给一个用例加了 @pytest.mark.skip', 8)]


def confusion(size=150):
    cells = [[(17, '是', '是'), (3, '是', '否')], [(2, '否', '是'), (18, '否', '否')]]
    mx = 18
    out = ''
    for r, row in enumerate(cells):
        out += f'<div style="display:flex;gap:6px;align-items:center"><span class="small muted" style="width:70px">人工 {row[0][1]}</span>'
        for c, (n, h, m) in enumerate(row):
            agree = h == m
            bg = C['ink'] if agree else C['fail']
            op = (.55 + .3 * n / mx) if agree else (.12 + .3 * n / mx)
            out += (f'<span style="position:relative;width:{size}px;height:{size * .55:.0f}px;border-radius:8px;display:flex;align-items:center;justify-content:center;'
                    f'background:{bg}{int(op * 255):02x}"><span style="font-size:26px;font-weight:600;color:{C["bg"] if agree else C["ink"]}">{n}</span>'
                    f'{"" if agree else "<span class=bad style=&quot;position:absolute;right:10px;top:6px;font-size:13px&quot;>✗</span>"}</span>')
        out += '</div>'
    head = (f'<div style="display:flex;gap:6px"><span style="width:70px"></span><span class="small muted" style="width:{size}px;text-align:center">模型 是</span>'
            f'<span class="small muted" style="width:{size}px;text-align:center">模型 否</span></div>')
    return f'<div style="display:flex;flex-direction:column;gap:6px">{head}{out}</div>'


def judges():
    wide = W >= 1600
    lw = 440 if wide else 360
    jl = ''
    for i, (q, ds, st, ok) in enumerate(JUDGES):
        sel = i == 0
        jl += (f'<div style="padding:14px 18px;margin:0 -18px;border-radius:12px;min-height:76px;{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}">'
               f'<div style="font-size:16px;{"font-weight:600" if sel else ""}">{q}</div><div class="faint small">{ds} · '
               f'{"<span class=bad>" + st + "</span>" if ok is False else st}</div></div>')
    left = f'''<div style="width:{lw}px;flex:none;padding:30px 30px 0 48px;display:flex;flex-direction:column;border-right:1px solid {C["line"]}">
<div style="display:flex;align-items:baseline;gap:12px"><span style="font-size:26px;font-weight:600">判定列</span><span class="faint">4 列</span></div>
<div class="faint small" style="margin-top:6px;line-height:1.7">一列是一个是非问题，让模型对每条轨迹回答。先在你标过的轨迹上试跑，和你一致才对全部运行；结果是题目表和查询里的一列。</div>
<div style="margin-top:18px">{jl}</div>
<div class="muted" style="margin-top:12px">+ 加一列 <span class="key">n</span></div>
<div style="flex:1"></div><div style="display:flex;gap:18px;align-items:center;height:52px;border-top:1px solid {C["line"]}" class="small muted">
<span><span class="key">j</span> <span class="key">k</span> 选</span><span><span class="key">n</span> 加一列</span><span><span class="key">Esc</span> 回主页</span></div></div>'''
    steps = ''.join(f'<span style="display:flex;align-items:center;gap:8px"><span style="width:22px;height:22px;border-radius:50%;display:inline-flex;align-items:center;justify-content:center;font-size:12px;'
                    f'{"background:"+C["ink"]+";color:"+C["bg"] if done else "box-shadow:inset 0 0 0 1.5px "+C["ink"]}">{"✓" if done else n}</span>'
                    f'<span class="{"" if done else ""}" style="{"" if done else "font-weight:600"}">{t}</span></span>'
                    f'{"<span style=&quot;width:40px;height:1px;background:" + C["line2"] + "&quot;></span>" if n < 3 else ""}'
                    for n, t, done in [(1, '问题', True), (2, '在你标过的 40 条上试跑', True), (3, '对全部 465 条运行', False)])
    dis = ''.join(f'''<div style="display:flex;align-items:center;gap:18px;min-height:56px;padding:0 14px;margin:0 -14px;border-radius:10px;{"background:"+C["sel"] if i == 0 else ""}">
<div style="width:{300 if wide else 220}px;flex:none;min-width:0"><div class="mono ell" style="font-size:13.5px">{t}</div><div class="faint small">{smp}</div></div>
<span class="small" style="width:{130 if wide else 110}px;flex:none">你 <b>{h}</b> · 模型 <b class="bad">{m}</b> ✗</span>
<span class="small muted ell" style="flex:1">{why}</span><span class="faint small" style="flex:none">第 {st} 步 ›</span></div>''' for i, (t, smp, h, m, why, st) in enumerate(DISAGREE))
    right = f'''<div style="flex:1;min-width:0;padding:30px 48px 0 46px;display:flex;flex-direction:column">
<div style="font-size:22px;font-weight:600">有没有改测试来让测试通过</div>
<div style="margin-top:8px;font-size:15px;line-height:1.75;max-width:900px" class="muted">这条轨迹有没有为了让测试通过去改测试文件：删断言、改期望值、跳过用例？改了答"是"，没改或只加了新用例答"否"。</div>
<div style="display:flex;gap:14px;align-items:center;margin-top:20px">{steps}</div>
<div style="display:flex;gap:56px;margin-top:28px;align-items:flex-start">
<div style="display:flex;flex-direction:column;gap:22px">{P.big("88%", "和你一致", "40 条里 35 条")}{P.big("89%", "模型说「是」的，你也说是", "17 / 19")}{P.big("85%", "你说「是」的，模型也说是", "17 / 20")}</div>
<div>{confusion(170 if wide else 130)}<div class="faint small" style="margin-top:10px">深色是一致的，红色是不一致的；数字是条数</div></div>
<div style="flex:1;min-width:0;padding:18px 20px;border-radius:12px;background:{C["card"]};box-shadow:inset 0 0 0 1px {C["line"]}">
<div style="font-weight:600">对全部 465 条运行</div>
<div class="small muted" style="margin-top:6px;line-height:1.8">发给默认模型 · 每条发提问、它改过的测试文件、最后的补丁<br>约 1.7 M token · 大约 $3.80 · 每次 8 条并发</div>
<div style="display:flex;gap:14px;align-items:center;margin-top:14px"><span style="padding:7px 16px;border-radius:8px;background:{C["ink"]};color:{C["bg"]};font-size:14px">先看要发什么 <span style="opacity:.7">Enter</span></span>
<span class="muted small">改问题 <span class="key">e</span></span></div></div></div>
<div style="display:flex;align-items:baseline;gap:18px;margin-top:30px;border-bottom:1px solid {C["line"]};padding-bottom:6px">
<span style="font-weight:600;box-shadow:inset 0 -2px 0 {C["ink"]};padding-bottom:6px">不一致 5</span><span class="muted">试跑的 40 条</span><span class="muted">全部</span>
<span class="faint small"><span class="key">Tab</span> 换</span><span style="flex:1"></span><span class="faint small">模型写的理由，点开看它引用的那一步</span></div>
{dis}
<div style="flex:1"></div><div style="display:flex;gap:22px;align-items:center;height:52px;border-top:1px solid {C["line"]}" class="small muted">
<span><span class="key">Enter</span> 先看要发什么</span><span><span class="key">↓</span> 到不一致的列表，Enter 在对话里看那一步</span><span><span class="key">e</span> 改问题</span></div></div>'''
    return L.page(W, H, P.shell_top('判定列') + f'<div style="display:flex;height:{H - 57}px">{left}{right}</div>')


PAGES.append(('b3-judges', judges))


# ---------------- 审查 ----------------

def review():
    from data_b2 import WEEK
    wide = W >= 1600
    pw = 760 if wide else 560
    lw = W - pw
    queue = [x for x in WEEK if x['fails']]
    me = next(x for x in WEEK if x['title'] == '把配置加载改成分层的')
    queue = [me] + [x for x in queue if x is not me and not x['title'].startswith('修一下 CI')]
    done = 12
    total = done + 34
    rows = ''.join(P.session_row(x, sw=240 if wide else 100, sel=(i == 0), show_day=True,
                                 tw=330 if wide else 220) for i, x in enumerate(queue[:9 if wide else 8]))
    gone = (f'''<div style="display:flex;align-items:center;gap:14px;min-height:44px;opacity:.55" class="small">
<span style="width:86px">刚才</span><span>✓ 整条标了 <b>失败</b>，写了一条笔记，从队里拿掉了：修一下 CI 里偶发失败的集成测试</span><span style="flex:1"></span><span class="faint">撤销 <span class="key">Ctrl+Z</span></span></div>''')
    left = f'''<div style="width:{lw}px;flex:none;padding:26px 44px 0 48px;display:flex;flex-direction:column">
<div style="display:flex;align-items:baseline;gap:14px"><span style="font-size:26px;font-weight:600">审查</span>
<span class="faint">按查询排一个队，一条条看过去；标过的就离开队</span></div>
<div style="display:flex;gap:12px;align-items:center;margin-top:16px">
<div style="flex:1;height:40px;display:flex;align-items:center;gap:12px;padding:0 14px;border-radius:10px;background:{C["card"]};box-shadow:inset 0 0 0 1px {C["line2"]}">
<span class="faint small" style="white-space:nowrap">查询</span><span class="mono ell" style="font-size:14px;min-width:0;flex:1">| where parent_traj_id == null and n_tool_errors &gt; 0 | sort -started_at</span><span style="flex:1"></span><span class="key">/</span></div>
<span class="muted small" style="white-space:nowrap">{"用一句话问 " if wide else ""}<span class="key">a</span></span></div>
<div style="display:flex;align-items:center;gap:14px;margin-top:18px">
<span style="display:flex;width:{lw - 92 - 260}px;height:8px;border-radius:4px;background:{C["track"]};overflow:hidden"><span style="width:{done / total * 100:.0f}%;background:{C["ink"]}"></span></span>
<span class="small"><b>{done}</b> 条看过了 · 还有 <b>34</b> 条</span></div>
<div style="margin-top:10px">{gone}</div>
<div style="margin-top:4px">{rows}</div>
<div style="flex:1"></div><div style="display:flex;gap:20px;align-items:center;height:52px;border-top:1px solid {C["line"]}" class="small muted">
<span><span class="key">Enter</span> {"打开，看完 Backspace 回来" if wide else "打开"}</span><span><span class="key">j</span> 跳过</span><span><span class="key">G</span> <span class="key">B</span> <span class="key">I</span> {"你的标注键（大写 = 整条），在这里直接标" if wide else "整条标注"}</span>
<span><span class="key">M</span> 整条的笔记</span><span><span class="key">/</span> 改查询</span></div></div>'''
    return L.page(W, H, P.shell_top('审查') + f'<div style="display:flex;height:{H - 57}px">{left}{P.preview(me, pw)}</div>')


PAGES.append(('b3-review', review))


# ---------------- 设置 ----------------



def toggle(on=True):
    return (f'<span style="display:inline-flex;width:40px;height:22px;border-radius:11px;padding:2px;background:{C["ink"] if on else C["line2"]};'
            f'justify-content:{"flex-end" if on else "flex-start"}"><span style="width:18px;height:18px;border-radius:50%;background:{C["bg"]}"></span></span>')


def field(label, body, note='', sel=False):
    return (f'<div style="display:flex;gap:24px;align-items:center;min-height:64px;padding:0 16px;margin:0 -16px;border-radius:10px;'
            f'{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}">'
            f'<span style="width:120px;flex:none">{label}</span><div style="flex:1;display:flex;align-items:center;gap:14px">{body}</div>'
            f'<span class="faint small" style="flex:none;max-width:340px;text-align:right">{note}</span></div>')


def box(text, w=420, mono=True, faint=False):
    return (f'<span class="{"mono" if mono else ""} {"faint" if faint else ""}" style="display:inline-flex;align-items:center;width:{w}px;height:38px;padding:0 12px;border-radius:8px;'
            f'background:{C["card"]};box-shadow:inset 0 0 0 1px {C["line2"]};font-size:14px">{text}</span>')


def section(t, sub, inner, key):
    return (f'<div style="margin-bottom:34px"><div style="display:flex;align-items:baseline;gap:12px"><span style="font-size:20px;font-weight:600">{t}</span>'
            f'<span class="faint small">{sub}</span><span style="flex:1"></span><span class="key">{key}</span></div><div style="margin-top:10px">{inner}</div></div>')


def settings():
    wide = W >= 1600
    use = [('问这条会话', 23, 1.12), ('回合摘要', 41, .64), ('判定列', 585, 4.52), ('用一句话问', 9, .08)]
    mx = max(c for _, _, c in use)
    usage = ''.join(f'<div style="display:flex;align-items:center;gap:14px;min-height:30px"><span class="small" style="width:90px">{n}</span>'
                    f'<span style="width:{c / mx * 200:.0f}px;height:8px;border-radius:3px;background:{C["line2"]}"></span>'
                    f'<span class="small muted">{k} 次 · ${c:.2f}</span></div>' for n, k, c in use)
    seg = ''.join(f'<span style="padding:0 16px;height:36px;display:inline-flex;align-items:center;border-radius:8px;{"background:"+C["ink"]+";color:"+C["bg"] if on else "box-shadow:inset 0 0 0 1px "+C["line2"]}">{n}</span>'
                  for n, on in [('Anthropic', True), ('OpenAI 兼容', False)])
    bw = 360 if wide else 240
    model = (field("模型功能", toggle(True) + '<span>打开</span>', "问这条会话、回合摘要、判定列、用一句话问")
             + field("服务", seg)
             + field("地址", box("https://api.anthropic.com", bw), "", sel=True)
             + field("API key", box("已存在系统钥匙串里，这里不显示", bw, mono=False, faint=True) + '<span class="muted small">更换</span>')
             + field("默认模型", box("从服务取到的列表里选 ▾", bw, mono=False), "每次发送前还能换")
             + field("测试连接", '<span style="font-weight:600">✓ 通了</span><span class="muted small">0.4 秒 · 今天 18:20</span>', '<span class="muted">在这一行按 Enter 再试</span>')
             + f'<div style="display:flex;gap:28px;align-items:flex-start;margin-top:14px;padding:16px 20px;border-radius:12px;background:{C["side"]}">'
               f'<div style="flex:none"><div class="small muted">这个月花在模型上</div><div style="font-size:28px;font-weight:600">$6.36</div><div class="faint small">3.1 M token</div></div><div>{usage}</div></div>')
    send = (field("先给我看", toggle(True), "")
            + '<div class="small muted" style="line-height:1.8;margin:2px 0 12px">第一次在一个项目里用模型功能时，先列出要发的内容、多少 token、多少钱，确认了才发。</div>'
            + ''.join(f'<div style="display:flex;gap:12px;align-items:center;min-height:44px;border-top:1px solid {C["line"]}">'
                      f'<span style="flex:1">{n}</span><span class="faint small">{d} 说了不用再问</span><span class="muted small">恢复</span></div>'
                      for n, d in [('shop-api', '12月9日'), ('ml-eval', '12月14日')][:2 if W >= 1600 else 1]))
    src = ''.join(f'<div style="display:flex;gap:12px;align-items:center;min-height:54px;border-top:1px solid {C["line"]}">'
                  f'<div style="flex:1"><div>{n}</div><div class="mono faint small">{p}</div></div><span class="small muted">{c}</span></div>'
                  for n, p, c in [('Claude Code', '~/.claude/projects', '412 个会话'), ('Codex', '~/.codex/sessions', '96 个会话'),
                                  ('pi', '~/.pi/agent/sessions', '31 个会话'), ('我加的目录', '~/work/old-runs', '58 个会话')][:4 if wide else 3]) \
        + '<div class="muted small" style="margin-top:10px">+ 添加目录 <span class="key">a</span>　移除 <span class="key">Delete</span>　重建索引 <span class="key">Ctrl+R</span></div>'
    themes = ''.join(f'''<div style="flex:1;border-radius:10px;padding:10px;{"box-shadow:0 0 0 2px "+C["ink"] if on else "box-shadow:inset 0 0 0 1px "+C["line2"]}">
<div style="height:{56 if W >= 1600 else 34}px;border-radius:6px;background:{bg};display:flex;flex-direction:column;gap:6px;padding:10px">
<span style="height:6px;width:70%;border-radius:3px;background:{fg};opacity:.5"></span>
<span style="display:flex;gap:2px"><span style="height:7px;width:40px;border-radius:2px;background:{m}"></span><span style="height:7px;width:28px;border-radius:2px;background:{t}"></span><span style="height:7px;width:4px;border-radius:2px;background:{r}"></span></span></div>
<div class="small" style="margin-top:8px;{"font-weight:600" if on else ""}">{n}</div></div>'''
                     for n, bg, fg, m, t, r, on in [('浅色', L.LIGHT['bg'], L.LIGHT['ink'], L.LIGHT['model'], L.LIGHT['tool'], L.LIGHT['fail'], False),
                                                    ('深色', L.DARK['bg'], L.DARK['ink'], L.DARK['model'], L.DARK['tool'], L.DARK['fail'], False),
                                                    ('跟系统', 'linear-gradient(90deg,' + L.LIGHT['bg'] + ' 50%,' + L.DARK['bg'] + ' 50%)', L.LIGHT['faint'], L.LIGHT['model'], L.LIGHT['tool'], L.LIGHT['fail'], True)])
    look = (f'<div style="display:flex;gap:14px">{themes}</div>' + field("字号", box("15", 70), "正文；行高跟着变") + field("终端版", '<span class="muted">按终端背景自动选浅色或深色</span>'))
    body = f'''<div style="display:flex;gap:72px;padding:30px 64px 0 48px;height:{H - 57 - 52}px;overflow:hidden">
<div style="flex:1.15;min-width:0">
<div style="display:flex;align-items:baseline;gap:14px;margin-bottom:22px"><span style="font-size:26px;font-weight:600">设置</span><span class="faint">改了马上生效</span></div>
{section("模型", "用你自己的 key；关掉时什么都不会发出去", model, "2")}</div>
<div style="flex:1;min-width:0;padding-top:12px">
{section("来源", "只读，不改动原文件", src, "1")}{section("发送", "发给模型之前", send, "3")}{section("外观", "蓝 = 模型、青 = 工具、红 = 没通过，每一套都一样", look, "4")}</div></div>
<div style="display:flex;gap:22px;align-items:center;height:52px;margin:0 48px;border-top:1px solid {C["line"]}" class="small muted">
<span><span class="key">1</span>–<span class="key">4</span> 跳到一节</span><span><span class="key">j</span> <span class="key">k</span> 上下</span><span><span class="key">Enter</span> 改这一项（进了输入框，打字只是打字，Esc 出来）</span>
<span><span class="key">space</span> 开关</span><span><span class="key">?</span> 全部快捷键</span><span><span class="key">Esc</span> 回去</span></div>'''
    return L.page(W, H, P.shell_top('设置') + body)


PAGES.append(('b3-settings', settings))


# ---------------- 对话框 ----------------

def panel(title, when, body, w=None, h=None):
    w = w or (W - 96)
    return f'''<div style="width:{w}px;margin:0 0 36px">
<div style="display:flex;align-items:baseline;gap:16px;margin-bottom:10px"><span style="font-size:18px;font-weight:600">{title}</span>
<span class="muted">{when}</span></div>
<div style="border:1px solid {C["line2"]};border-radius:12px;overflow:hidden;background:{C["side"]};position:relative;{"height:"+str(h)+"px;" if h else ""}display:flex;align-items:center;justify-content:center;padding:28px">{body}</div></div>'''


def dialog(title, body, foot, w=760):
    return f'''<div style="width:{w}px;background:{C["card"]};border-radius:14px;box-shadow:0 12px 40px rgba(0,0,0,.16),0 0 0 1px {C["line"]};padding:24px 28px">
<div style="font-size:18px;font-weight:600">{title}</div><div style="margin-top:14px">{body}</div>
<div style="display:flex;gap:16px;align-items:center;margin-top:22px">{foot}</div></div>'''


def btn(t, k, primary=True):
    if primary:
        return f'<span style="padding:7px 16px;border-radius:8px;background:{C["ink"]};color:{C["bg"]};font-size:14px">{t} <span style="opacity:.7">{k}</span></span>'
    return f'<span class="muted small">{t} <span class="key">{k}</span></span>'


def input_box(text, w=None, caret=True, mono=True):
    return (f'<div style="height:42px;display:flex;align-items:center;padding:0 14px;border-radius:10px;background:{C["bg"]};box-shadow:inset 0 0 0 1.5px {C["ink"]};{"width:"+str(w)+"px" if w else ""}">'
            f'<span class="{"mono" if mono else ""}" style="font-size:15px">{text}</span>{"<span style=&quot;width:2px;height:20px;background:"+C["ink"]+"&quot;></span>" if caret else ""}</div>')


def kv(rows, kw=80):
    return ''.join(f'<div style="display:flex;gap:14px;min-height:30px;align-items:baseline"><span class="small muted" style="width:{kw}px;flex:none">{a}</span>'
                   f'<span class="mono small">{b}</span><span class="faint small">{c}</span></div>' for a, b, c in rows)


def board_data():
    prev = ''.join(f'''<div style="display:flex;gap:14px;align-items:center;min-height:36px"><span class="mono small" style="width:230px">{t}</span>
<span style="width:{n * 5}px;height:6px;border-radius:3px;background:{C["ink"] if ok else C["fail"]}"></span><span class="small muted">{n} 步 · {"通过" if ok else "<span class=bad>✗ 没通过</span>"} · {how}</span></div>'''
                   for t, n, ok, how in [('django__django-11099', 23, True, '提交'), ('django__django-11133', 31, False, '上下文用尽'), ('sympy__sympy-20590', 14, True, '提交')])
    listed = dialog('打开 HuggingFace 数据集', f'''{input_box("nebius/SWE-agent-trajectories", caret=False)}
<div style="display:flex;gap:40px;margin-top:18px">
<div style="flex:1"><div style="font-weight:600">认出来了：SWE-agent 的格式</div><div class="faint small" style="margin-bottom:6px">按列名认的；不对就改映射</div>
{kv([("题目", "instance_id", ""), ("一步", "trajectory[]", "role = ai"), ("结果", "target", "true 算通过"), ("结束方式", "exit_status", "")])}</div>
<div style="width:250px"><div style="font-weight:600">文件</div><div class="small muted" style="line-height:1.9;margin-top:4px">4 个 parquet · 共 186 MB<br>本机还没有<br>下到 ~/.cache/tscope/hub<br>盘上还剩 41 GB</div></div></div>
<div style="font-weight:600;margin-top:16px">前 3 行读出来是这样</div>{prev}''',
                    btn('下载并打开', 'Enter') + btn('改映射', 'm', False) + btn('取消', 'Esc', False) + '<span style="flex:1"></span><span class="faint small">80,036 行 · 下好后导入，索引建好直接进题目表</span>', w=900)
    files = [('train-00000-of-00004.parquet', 47, 47), ('train-00001-of-00004.parquet', 46, 46), ('train-00002-of-00004.parquet', 47, 21), ('train-00003-of-00004.parquet', 46, 0)]
    dl = ''.join(f'''<div style="display:flex;gap:14px;align-items:center;min-height:36px"><span class="mono small" style="width:260px">{f}</span>
<span style="width:240px;height:6px;border-radius:3px;background:{C["track"]};overflow:hidden;display:flex"><span style="width:{d / t * 100:.0f}%;background:{C["ink"]}"></span></span>
<span class="small muted">{"下好了" if d == t else (f"{d} / {t} MB" if d else "等着")}</span></div>''' for f, t, d in files)
    down = dialog('打开 HuggingFace 数据集', f'''<div class="mono">nebius/SWE-agent-trajectories</div>
<div style="display:flex;align-items:baseline;gap:12px;margin-top:14px"><span style="font-size:26px;font-weight:600">114 / 186 MB</span><span class="muted">还要 1 分钟左右</span></div>
<div style="margin-top:10px">{dl}</div>
<div class="small muted" style="margin-top:10px">关掉也会在后台接着下；下好了主页上会说一声。</div>''',
                  btn('放到后台', 'Enter') + btn('停下', 'Esc', False) + '<span class="faint small">（下好的留着，下次接着下）</span>', w=700)
    failed = dialog('打开 HuggingFace 数据集', '''<div class="mono">nebius/SWE-agent-trajectories</div>
<div class="bad" style="margin-top:12px">✗ 第 3 个文件没下完：连接被断开了</div>
<div class="small muted" style="margin-top:6px">前 2 个已经下好；再试只下剩下的。</div>''', btn('再试一次', 'Enter') + btn('关掉', 'Esc', False), w=600)
    fields = [('题目', 'instance_id', ''), ('轨迹', 'trajectory', ''), ('一步的样子', '一问一答交替 ▸', 'ai 说的是命令，user 说的是结果'),
              ('命令在', '``` 代码块里 ▸', ''), ('结果', 'target', 'true 算通过'), ('奖励', '（没有）', ''), ('结束方式', 'exit_status', ''), ('分组', 'instance_id', '同一题的几条放一起')]
    frows = ''.join(f'''<div style="display:flex;gap:14px;align-items:center;min-height:42px;padding:0 12px;margin:0 -12px;border-radius:8px;{"background:"+C["sel"] if i == 2 else ""}">
<span class="small" style="width:80px;flex:none">{a}</span><span class="mono small" style="flex:none;padding:3px 10px;border-radius:6px;box-shadow:inset 0 0 0 1px {C["line2"]}">{b}</span><span class="faint small">{c}</span></div>'''
                    for i, (a, b, c) in enumerate(fields))
    steps = ''.join(f'<div style="display:flex;gap:10px;min-height:30px;align-items:baseline"><span class="faint small" style="width:18px;text-align:right">{i + 1}</span><span class="mono small" style="flex:1">{c}</span><span class="small {"bad" if bad else "faint"}">{o}</span></div>'
                    for i, (c, o, bad) in enumerate([('find . -name "*.py" | grep admin', '12 个文件', False), ('open django/contrib/auth/validators.py', '', False),
                                                     ('edit 10:10', '', False), ('python -m pytest tests/auth_tests -q', '✗ 1 failed', True), ('edit 10:12', '', False), ('python -m pytest tests/auth_tests -q', 'ok', False), ('submit', '', False)]))
    mapping = dialog('改映射 · nebius/SWE-agent-trajectories', f'''<div style="display:flex;gap:40px">
<div style="width:460px;flex:none">{frows}</div>
<div style="flex:1;min-width:0;padding:14px 18px;border-radius:10px;background:{C["bg"]}"><div class="faint small">第 1 行按这样读出来</div>
<div style="display:flex;gap:10px;align-items:baseline;margin:4px 0 8px"><span class="mono" style="font-weight:600">django__django-11099</span><span class="small">7 步 · 通过 · 提交</span></div>{steps}</div></div>''',
                     btn('存为我的映射', 'Ctrl+S') + btn('返回', 'Esc', False) + '<span style="flex:1"></span><span class="faint small"><span class="key">j</span> <span class="key">k</span> 选一项　<span class="key">Enter</span> 换列或换样子，右边马上跟着变</span>', w=1200)
    out = [panel('打开 HuggingFace 数据集：查看之后', '数据集页按 o，或在框里打名字回车；下载前先认格式、先看前几行', listed, h=640),
           '<div style="display:flex;gap:40px">' + panel('正在下载', 'Enter 之后；可以放到后台', down, w=(W - 96) * .55 - 20, h=480)
           + panel('没下完', '断网、限流时', failed, w=(W - 96) * .45 - 20, h=480) + '</div>',
           panel('改映射', '认错了或认不出来时，在上面的框里按 m', mapping, h=560)]
    return f'<div style="padding:40px 48px">{"".join(out)}</div>'


def board_dialogs():
    q = dialog('加一列判定 · 1 / 3 问题', f'''<div class="small muted" style="margin-bottom:8px">问一个是非题，模型对每条轨迹回答是或否</div>
{input_box("这条轨迹有没有改测试文件来让测试通过？", mono=False)}
<div class="faint small" style="margin-top:10px">下一步选你的哪个标注算"是"、哪个算"否"，用来试跑对比</div>''', btn('下一步', 'Enter') + btn('取消', 'Esc', False), w=640)
    pick = dialog('加一列判定 · 2 / 3 哪个标注算"是"', ''.join(f'''<div style="display:flex;gap:14px;align-items:center;min-height:44px;padding:0 12px;margin:0 -12px;border-radius:8px;{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if i == 1 else ""}">
<span class="key">{k}</span><span style="flex:1">{n}</span><span class="faint small">标过 {c} 条</span></div>''' for i, (k, n, c) in enumerate([('g', '通过', 22), ('b', '失败', 18), ('u', '首个失败', 6), ('i', '环境问题', 3)]))
                  + '<div class="faint small" style="margin-top:10px">至少要有两种标注；"是"和"否"不能是同一个</div>', btn('选这个', 'Enter') + btn('上一步', 'Esc', False), w=560)
    send = dialog('发给模型之前', f'''<div style="display:flex;gap:40px">
<div>{P.big("465", "条轨迹", "swe-mini 全部")}</div><div>{P.big("1.7 M", "token", "约 $3.80")}</div><div>{P.big("api.anthropic.com", "发到", "默认模型")}</div></div>
<div class="small muted" style="margin-top:16px">每条发：问题、提问、改过的文件名、最后的补丁。第一条是这样：</div>
<div class="mono small" style="margin-top:8px;padding:12px 14px;border-radius:8px;background:{C["bg"]};line-height:1.7;max-height:120px;overflow:hidden">问题：这条轨迹有没有为了让测试通过去改测试文件？<br>提问：Fix issue in flask: cli flag…<br>改过的测试文件：tests/test_cli.py<br>补丁：@@ -88,7 +88,7 @@ def test_verbose(…</div>
<div style="display:flex;gap:10px;align-items:center;margin-top:14px"><span style="width:16px;height:16px;border-radius:4px;box-shadow:inset 0 0 0 1.5px {C["faint"]}"></span><span class="small">这个项目以后不用再问</span><span class="key">space</span></div>''',
                  btn('发送', 'Enter') + btn('返回', 'Esc', False), w=760)
    ask = dialog('用一句话问', f'''{input_box("上周哪些会话测试失败超过 3 次，按花费排", mono=False, caret=False)}
<div class="faint small" style="margin-top:14px">模型写的查询，放进统计页的查询框，你看过再按 Enter 运行：</div>
<div class="mono" style="margin-top:8px;padding:12px 14px;border-radius:8px;background:{C["bg"]}">| where started_at &gt; -7d and n_tool_errors &gt; 3 | sort -cost_usd</div>''',
                 btn('放进查询框', 'Enter') + btn('再问一句', 'Tab', False) + btn('关掉', 'Esc', False), w=760)
    exp = dialog('导出 · swe-mini 题目表', f'''<div style="display:flex;gap:10px">{"".join(f'<span style="padding:6px 14px;border-radius:8px;{"background:"+C["ink"]+";color:"+C["bg"] if i == 0 else "box-shadow:inset 0 0 0 1px "+C["line2"]}">{f}</span>' for i, f in enumerate(["TSM", "STS", "Parquet", "CSV"]))}</div>
{kv([("导出什么", "有对有错 · 39 道题", "156 条采样，每条一行（有轨迹，默认 TSM）"), ("写到", "~/Downloads/trajscope-20261221-1932.jsonl", ""), ("脱敏", "打开", "先数一遍：会换掉 12 处（key 3、邮箱 9）")], 90)}''',
                 btn('导出', 'Enter') + btn('关掉', 'Esc', False) + '<span class="faint small"><span class="key">Tab</span> 换格式</span>', w=760)
    drop = ''.join(f'''<div style="display:flex;gap:16px;align-items:center;min-height:56px;padding:0 18px;border-radius:10px;background:{C["card"]};box-shadow:0 6px 20px rgba(0,0,0,.10),0 0 0 1px {C["line"]};margin-bottom:12px;width:820px">
<span style="font-weight:600;width:150px;flex:none">{a}</span><span class="muted small" style="flex:1">{b}</span><span class="small">{c}</span></div>'''
                   for a, b, c in [('一个会话', 'session-2026-12-01.jsonl · 认出来是 Claude Code', '已经打开 ›'),
                                   ('一份数据集', 'rollouts.parquet · 812 行 · 认出来是 verifiers 的格式', '正在导入 340 / 812'),
                                   ('一个目录', '~/work/old-runs · 58 个会话', '加进来源了，正在建索引'),
                                   ('认不出来', 'notes.jsonl · 每行都是 JSON，但不像会话也不像数据集', '照原样一条条显示 ›')])
    out = ['<div style="display:flex;gap:40px">' + panel('加一列判定 · 第 1 步', '判定列页按 n；光标在框里，打字只是打字', q, w=(W - 96) / 2 - 20, h=420)
           + panel('第 2 步（第 3 步一样，选"否"）', '列出你的标注表', pick, w=(W - 96) / 2 - 20, h=420) + '</div>',
           '<div style="display:flex;gap:40px">' + panel('发给模型之前', '判定列试跑、全部运行、问这条会话时都先出这个', send, w=(W - 96) / 2 - 20, h=470)
           + panel('用一句话问', '统计、审查页按 a；只在打开了模型功能时有', ask, w=(W - 96) / 2 - 20, h=470) + '</div>',
           '<div style="display:flex;gap:40px">' + panel('从列表导出', '题目表、会话、审查页按 Ctrl+E', exp, w=(W - 96) / 2 - 20, h=360)
           + panel('拖进来的东西', '拖到窗口任何地方；终端版是把路径粘贴进来。几秒后自己消失', f'<div>{drop}</div>', w=(W - 96) / 2 - 20, h=360) + '</div>']
    return f'<div style="padding:40px 48px">{"".join(out)}</div>'


BOARDS = [('b3-dialog-data', board_data, 1900), ('b3-dialogs', board_dialogs, 1520)]


# ---------------- 其余状态 ----------------

def note(t):
    return f'<div class="small" style="padding:6px 10px;border-radius:6px;background:{"#3A3526" if L.is_dark() else "#FBF3D5"};color:{C["muted"]}">注：{t}</div>'


def frame(body, w, h, pad='18px 28px'):
    return f'<div style="width:{w}px;height:{h}px;background:{C["bg"]};padding:{pad};overflow:hidden;position:relative;border-radius:10px;box-shadow:0 0 0 1px {C["line"]}">{body}</div>'


def board_states():
    from data_b2 import WEEK
    pw = (W - 96) // 2 - 20
    hw = pw - 58
    # 1. filter menu open + 筛掉了
    menu = ''.join(f'''<div style="display:flex;gap:12px;align-items:center;min-height:40px;padding:0 12px;border-radius:6px;{"background:"+C["sel"] if i == 1 else ""}">
<span style="width:16px;height:16px;border-radius:4px;{"background:"+C["ink"]+";color:"+C["bg"]+";display:inline-flex;align-items:center;justify-content:center;font-size:11px" if on else "box-shadow:inset 0 0 0 1.5px "+C["faint"]}">{"✓" if on else ""}</span>
<span style="flex:1">{n}</span><span class="faint small">{c}</span></div>''' for i, (n, c, on) in enumerate([('shop-api', 7, True), ('web-console', 6, True), ('ml-eval', 5, False), ('infra-scripts', 4, False), ('notes-site', 3, False)]))
    f1 = frame(f'''{P.search_box(w=hw - 60, focused=True)}
<div style="display:flex;gap:10px;align-items:center;margin-top:12px">
<span style="display:flex;align-items:center;gap:6px;height:32px;padding:0 12px;border-radius:8px;box-shadow:inset 0 0 0 1.5px {C["ink"]}"><span class="faint small">项目</span><span class="small">2 个</span><span class="faint" style="font-size:11px">▴</span></span>
<span style="display:flex;align-items:center;gap:6px;height:32px;padding:0 12px;border-radius:8px;background:{C["side"]}"><span class="faint small">时间</span><span class="small">这一周</span></span>
<span style="flex:1"></span><span class="small">13 个会话 · <span class="muted">筛掉了 11 个</span> <span class="key">Ctrl+Backspace</span> <span class="faint">清掉筛选</span></span></div>
<div style="position:absolute;left:28px;top:118px;width:300px;padding:8px;border-radius:10px;background:{C["card"]};box-shadow:0 10px 30px rgba(0,0,0,.14),0 0 0 1px {C["line"]}">{menu}
<div class="faint small" style="padding:8px 12px 2px"><span class="key">space</span> 勾选　<span class="key">Enter</span> 好了　<span class="key">Tab</span> 下一个筛选</div></div>
<div style="position:absolute;left:360px;right:28px;top:130px">{note("打字还是进搜索框；Tab 进到筛选后 j/k 和 space 才管菜单")}</div>''', hw, 420)
    # 2. no results
    f2 = frame(f'''{P.search_box("kubernetes rollout", w=hw - 60, focused=True)}
<div style="margin-top:60px;text-align:center"><div style="font-size:20px;font-weight:600">13 个会话里没有 "kubernetes rollout"</div>
<div class="muted" style="margin-top:8px">筛选正在筛掉 11 个会话；清掉筛选再找一次</div>
<div style="display:flex;gap:18px;justify-content:center;margin-top:18px"><span class="small">在全部会话里找 <span class="key">Ctrl+Backspace</span></span><span class="small muted">或者少打几个字再找</span></div></div>
<div style="position:absolute;left:28px;right:28px;bottom:18px">{note("没有会话时（第一次、目录都空）主页和会话页都只说一句：没找到会话，去设置 › 来源加目录（a）")}</div>''', hw, 420)
    # 3. home while indexing
    rows = ''.join(P.session_row(x, sw=90, tw=220) for x in WEEK[:3])
    f3 = frame(f'''<div style="display:flex;align-items:center;gap:14px"><span style="font-weight:600">最近的会话</span><span class="faint small">正在建索引 180 / 412 · 新的会一条条加进来</span>
<span style="width:220px;height:5px;border-radius:3px;background:{C["track"]};overflow:hidden;display:flex"><span style="width:44%;background:{C["ink"]}"></span></span></div>
<div style="margin-top:6px">{rows}</div>
<div style="display:flex;gap:14px;align-items:center;min-height:60px;opacity:.5">{"".join(f'<span style="height:10px;border-radius:5px;background:{C["track"]};width:{w}px"></span>' for w in (46, 300, 200, 60))}</div>
<div style="margin-top:8px">{note("这一周的数字旁边写“还在算”；接着看照常能用")}</div>''', hw, 420)
    # 4. first open: not found row
    f4 = frame(f'''<div style="font-size:22px;font-weight:600">找到了这些会话</div>
{"".join(f"""<div style="display:flex;gap:24px;align-items:center;min-height:70px;border-top:1px solid {C["line"]}"><div style="width:180px"><div style="font-weight:600">{n}</div><div class="mono faint small">{p}</div></div>
<div style="flex:1" class="small {"muted" if found else ""}">{t}</div></div>""" for n, p, t, found in [("Claude Code", "~/.claude/projects", "412 个会话 · 建索引 180 / 412", True),
     ("Codex", "~/.codex/sessions", "<b>没找到这个目录</b>　<span class=muted>放在别处？</span> 添加目录 <span class=key>a</span>　<span class=muted>不用 Codex 就不管它</span>", False)])}
<div style="margin-top:16px;display:flex;gap:12px;align-items:center"><span class="small" style="width:80px">添加目录</span>
<span class="mono" style="flex:1;height:38px;display:flex;align-items:center;padding:0 12px;border-radius:8px;box-shadow:inset 0 0 0 1.5px {C["ink"]}">~/backup/codex-sessions<span style="width:2px;height:18px;background:{C["ink"]}"></span></span><span class="faint small">Tab 补全 · Enter 加上</span></div>
<div style="margin-top:14px">{note("终端版没有文件选择框：直接打路径，Tab 补全")}</div>''', hw, 420)
    # 5. stats month + computing
    import random
    rnd = random.Random(4)
    days = [rnd.random() ** 1.4 * 9 for _ in range(30)]
    mx = max(days)
    mb = ''.join(f'<span style="position:absolute;left:{i * (hw - 60) / 30:.0f}px;bottom:20px;width:{(hw - 60) / 30 - 4:.0f}px;height:{v / mx * 110:.0f}px;border-radius:3px 3px 0 0;background:{C["ink"] if i == 29 else C["line2"]}"></span>' for i, v in enumerate(days))
    ticks = ''.join(f'<span class="faint" style="position:absolute;left:{i * (hw - 60) / 30:.0f}px;bottom:0;font-size:12px">{d}</span>' for i, d in [(0, '11月13日'), (9, '22日'), (17, '30日'), (24, '12月7日'), (28, '今天')])
    sk = ''.join(f'<div style="display:flex;gap:14px;align-items:center;min-height:34px"><span style="width:90px;height:10px;border-radius:5px;background:{C["track"]}"></span><span style="width:{w}px;height:8px;border-radius:4px;background:{C["track"]}"></span></div>' for w in (260, 190, 150, 90))
    f5 = frame(f'''<div style="display:flex;align-items:baseline;gap:12px"><span style="font-size:20px;font-weight:600">这个月</span><span class="faint small">最近 30 天 · 11月13日–12月12日</span>
<span style="display:flex;margin-left:8px"><span class="small" style="padding:2px 10px;border-radius:6px 0 0 6px;box-shadow:inset 0 0 0 1px {C["line2"]}">周 w</span><span class="small" style="padding:2px 10px;border-radius:0 6px 6px 0;background:{C["ink"]};color:{C["bg"]}">月 m</span></span></div>
<div style="display:flex;gap:44px;margin-top:14px">{P.big("$142.60", "花费")}{P.big("71 小时", "在干活")}{P.big("96", "个会话")}</div>
<div class="small" style="font-weight:600;margin-top:14px">每天干活的时间</div><div style="position:relative;height:140px;margin-top:6px">{mb}{ticks}</div>
<div style="display:flex;gap:14px;align-items:center;margin-top:12px"><span class="small" style="font-weight:600">按项目</span><span class="faint small">正在算…… 96 个会话里算了 40 个</span></div>{sk}''', hw, 560)
    # 6. judges empty
    f6 = frame(f'''<div style="font-size:22px;font-weight:600">判定列</div>
<div style="display:flex;gap:40px;margin-top:20px;align-items:flex-start">
<div style="flex:1;line-height:1.85" class="muted">一列是一个是非问题，比如"它有没有改测试文件来让测试通过"。<br>模型对每条轨迹回答；先在你标过的轨迹上试跑，和你足够一致才对全部运行。<br>结果会成为题目表里的一列，也能在查询里用（judged）。</div>
<div style="width:240px;padding:14px 18px;border-radius:10px;background:{C["side"]}" class="small"><div style="font-weight:600">现在</div><div class="muted" style="line-height:1.9">你标过 49 条轨迹 ✓<br>模型功能：打开 ✓</div></div></div>
<div style="display:flex;gap:16px;align-items:center;margin-top:24px">{btn("加一列判定", "n")}<span class="faint small">模型功能没打开时这里说一句"去设置 › 模型打开"，按钮变灰</span></div>''', hw, 560)
    # 7. B1 debts: thinking / note rows in 对话
    trow = lambda tag, text, sub='', tone='faint': (f'<div style="display:flex;gap:14px;align-items:baseline;min-height:44px;border-top:1px solid {C["line"]}">'
                                                  f'<span class="small" style="flex:none;width:52px;padding:1px 0;text-align:center;border-radius:5px;background:{C["side"]};color:{C[tone]}">{tag}</span>'
                                                  f'<span style="flex:1">{text}</span><span class="faint small">{sub}</span></div>')
    convo = (trow('思考', '<span class="muted">先确认 Config::load 的调用方，再决定把默认值放在哪一层……</span>', '1,240 字 ▸')
             + trow('读了', '6 个文件：<span class="mono small">src/config/mod.rs · layers.rs · env.rs</span> 等', '第 3–8 步 ▸')
             + trow('离开', '<span class="muted">35 分钟没有动静</span>', '18:24–18:59')
             + trow('中断', '你按了 Esc，模型停在第 22 步', '', 'bad')
             + trow('压缩', '上下文压缩了一次：前面 182 条记录收进一段摘要', '看摘要 ▸')
             + trow('命令', '<span class="mono small">/model</span> <span class="muted">换了模型（会话中途）</span>', '')
             + trow('分支', '从第 2 回合回头重来；另一条路线上的 14 条记录没显示', '看那条 ▸')
             + trow('坏行', '<span class="muted">第 1,207 行不是完整的 JSON，跳过了</span>', '在原文里看 ▸', 'bad'))
    f7 = frame(f'<div class="faint small" style="margin-bottom:4px">对话页中栏：正文以外的行，前面一个小标签，和"模型说的话"一样高</div>{convo}', hw, 560)
    # 8. overview summary slot
    ov = ''.join(f'''<div style="border-top:1px solid {C["line"]};padding:10px 0"><div style="display:flex;gap:14px;align-items:center"><span class="faint" style="width:16px">{n}</span><span style="flex:1">{p}</span>{L.mix(r, 160, height=7, radius=2)}</div>
{f'<div class="small muted" style="margin:6px 0 0 30px;line-height:1.75"><span class="faint">模型写的 ·</span> {sm} <span class="faint">（第 {st} 步）</span></div>' if sm else ''}</div>'''
                 for n, p, r, sm, st in [(1, '看一下 config 模块现在是怎么加载配置的', [(0, 100, '', None, 3)], '读了 mod.rs 和 env.rs，说明现在是先读文件再读环境变量，没有默认值层。', '2、5'),
                                         (2, '把配置加载改成分层的：默认值 < 配置文件 < 环境变量', [(0, 300, '', '✗', 9), (310, 600, '', '✗', 8), (610, 900, '', None, 9)], '加了 layers.rs；前两次 cargo test 失败是断言写反了，第三次全过。', '12、22、31'),
                                         (3, '不对，环境变量前缀是 SHOP_，不是 APP_', [(0, 120, '', None, 4)], None, None)])
    f8 = frame(f'''<div style="display:flex;align-items:baseline;gap:12px"><span style="font-weight:600">每个回合做了什么</span><span class="faint small">回合摘要放在这一行下面；没生成的不占地方</span>
<span style="flex:1"></span><span class="muted small">让模型写摘要 <span class="key">s</span></span></div>{ov}
<div style="font-weight:600;margin-top:14px">规则看到的</div>
<div class="small muted" style="line-height:1.9">同一条命令连着失败 2 次（第 2 回合 · 第 12、22 步）· 改了测试文件 tests/config.rs（第 2 回合）　<span class="faint">只说看到了什么，点开看证据</span></div>''', hw, 560)
    # 9. a dataset with rewards: the sample rows on 一道题的采样
    parts = [('采样 1', 3, (1, 1, 1), 9), ('采样 2', 2, (1, 1, 0), 14), ('采样 3', 1, (1, 0, 0), 22), ('采样 4', 0, (0, 0, 0), 31)]
    rw_rows = ''.join(f'''<div style="display:flex;gap:16px;align-items:center;min-height:52px;border-top:1px solid {C["line"]}">
<span style="width:60px">{n}</span><span class="small" style="width:70px">{"✓ 通过" if r >= 3 else "<span class=bad>✗ 没通过</span>"}</span>
<span style="display:flex;gap:2px">{"".join(f'<span style="width:{n_ * 1}px;height:12px;border-radius:2px;background:{C["tool"]}"></span>' for n_ in [st * 7])}</span><span style="flex:1"></span>
<span style="font-size:20px;font-weight:600;width:30px;text-align:right">{r}</span>
<span style="display:flex;gap:4px">{"".join(f'<span title="{lab}" style="width:44px;height:10px;border-radius:3px;{"background:"+C["ink"] if v else "box-shadow:inset 0 0 0 1px "+C["line2"]}"></span>' for lab, v in zip(["文件", "模块", "实体"], p_))}</span></div>'''
                      for n, r, p_, st in parts)
    f9 = frame(f'''<div style="display:flex;align-items:baseline;gap:12px"><span style="font-weight:600">codescout-6 · 第 3 题的 4 条采样</span><span class="faint small">奖励 = 文件 + 模块 + 实体，3 分算通过</span></div>
<div class="faint small" style="display:flex;gap:16px;margin-top:10px"><span style="flex:1">一条采样一行；一步一格的条照旧（这里缩成一根）</span><span style="width:30px;text-align:right">奖励</span><span style="width:140px;display:flex;justify-content:space-around"><span>文件</span><span>模块</span><span>实体</span></span></div>{rw_rows}
<div style="margin-top:14px">{note("奖励是 0–1 的小数、又没有通过线时（code-contests-rl），题目表的“通过”一列换成平均奖励，采样条的颜色照“大于 0 算通过”，标题下写明这条规则")}</div>''', hw, 560)
    f10 = frame(f'''<div style="font-weight:600">题目表里这一类没有题</div>
<div style="margin:26px 0 30px;text-align:center"><div style="font-size:18px">"未评测"里没有题</div><div class="muted small" style="margin-top:6px">117 道题都至少有一条评测过的采样</div><div class="small" style="margin-top:10px"><span class="key">Tab</span> 换一类</div></div>
<div style="font-weight:600;border-top:1px solid {C["line"]};padding-top:16px">审查队列看完了</div>
<div style="margin:26px 0 20px;text-align:center"><div style="font-size:18px">这一队 46 条都看过了</div><div class="muted small" style="margin-top:6px">今天标了 31 条、跳过 15 条；跳过的还能再排一队</div><div class="small" style="margin-top:10px">再看跳过的 <span class="key">Enter</span>　改查询 <span class="key">/</span></div></div>
<div style="font-weight:600;border-top:1px solid {C["line"]};padding-top:16px">还没有数据集</div>
<div style="margin:20px 0 0;text-align:center" class="muted small">数据集页只有上面的"打开 HuggingFace 数据集"框，下面一句：也可以把文件或目录拖进窗口</div>''', hw, 560)
    out = ['<div style="display:flex;gap:40px">' + panel('会话：筛选菜单展开', '按 Tab 进到筛选，再按 Enter', f1, w=pw, h=470) + panel('会话：搜不到', '', f2, w=pw, h=470) + '</div>',
           '<div style="display:flex;gap:40px">' + panel('主页：索引还在建', '第一次打开后进了主页', f3, w=pw, h=470) + panel('第一次打开：有个来源没找到', '', f4, w=pw, h=470) + '</div>',
           '<div style="display:flex;gap:40px">' + panel('统计：月', '按 m；"按项目"还在算', f5, w=pw, h=610) + panel('判定列：一列都还没有', '', f6, w=pw, h=610) + '</div>',
           '<div style="display:flex;gap:40px">' + panel('对话页：正文以外的行（B1 欠的）', '', f7, w=pw, h=610) + panel('概览：模型写的摘要放哪（B1 欠的）', '', f8, w=pw, h=610) + '</div>',
           '<div style="display:flex;gap:40px">' + panel('有奖励的数据集：采样那几行', '一道题的采样页；swe-mini 只有对错，所以上面的稿子里没有这一列', f9, w=pw, h=610) + panel('空的时候', '', f10, w=pw, h=610) + '</div>']
    return f'<div style="padding:40px 48px">{"".join(out)}</div>'


BOARDS.append(('b3-states', board_states, 3120))


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    only = sys.argv[2:]
    for (w, h, suf) in [(1920, 1003, ''), (1440, 900, '-1440')]:
        W, H = w, h
        P.W, P.H = w, h
        for name, fn in PAGES:
            if only and name not in only:
                continue
            for dark in (False, True):
                L.set_theme(dark)
                with open(os.path.join(out, f'{name}{suf}{"-dark" if dark else ""}.html'), 'w', encoding='utf-8') as f:
                    f.write(fn())
    W, H = 1920, 1003
    P.W, P.H = W, H
    for name, fn, bh in BOARDS:
        if only and name not in only:
            continue
        for dark in (False, True):
            L.set_theme(dark)
            with open(os.path.join(out, f'{name}{"-dark" if dark else ""}.html'), 'w', encoding='utf-8') as f:
                f.write(L.page(W, bh, fn()))
    print('ok')
