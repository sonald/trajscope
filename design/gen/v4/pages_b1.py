"""Batch B1: the rest of the reader. python3 pages_b1.py OUTDIR -> OUTDIR/b1-*.html

改动: files | this file's edits, each with what came after | the change side by side.
原文: where in the file (records drawn in the strip's colours) | the records around it | the record.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
import look4 as L
import strip as S
from data import at, BG_TASKS, FILE_EDITS, MOD_NET, RAW_LINES, SESSION, TURNS, hm
from look4 import C, e

W, H = 1920, 1003


def reader_top(active):
    S_ = SESSION
    left = (f'<span class="faint">‹ 主页</span><span class="faint">{S_["project"]}</span>'
            f'<span style="font-size:17px;font-weight:600">{S_["title"]}</span>'
            f'<span class="faint small">{S_["harness"]} · 12月12日 {hm(S_["start"])}–{hm(S_["end"])}</span>')
    right = '<span class="faint" style="display:flex;align-items:center;gap:8px;margin-right:18px"><span class="key">/</span>搜索这条会话</span>'
    return L.topbar(left, ['概览', '对话', '改动', '原文'], active, right)


def strip_(focus_turn=None, marks=(), focus_all=False):
    h, _ = S.strip(W, C, 'dark' if L.is_dark() else 'light', turns=TURNS, focus_turn=focus_turn, bg_tasks=BG_TASKS,
                   marks=marks, focus_all=focus_all)
    return h


STRIP_H = 97


# ---------------- 改动 ----------------

FILES = [('src/config/', 'layers.rs', 118, 0, 3), ('src/config/', 'mod.rs', 7, 10, 4), ('src/', 'main.rs', 6, 9, 2),
         ('src/', 'env.rs', 12, 7, 2), ('tests/', 'config.rs', 36, 4, 3), ('', 'README.md', 14, 3, 1)]


def changes():
    maxf = max(a + d for *_, a, d, n in FILES)
    rows, cur = [], None
    for d, f, a, dl, n in FILES:
        if d != cur:
            cur = d
            rows.append(f'<div class="faint small mono" style="margin:14px 0 2px">{e(d or "./")}</div>')
        sel = f == 'mod.rs'
        bw = 90 if W >= 1600 else 56
        bar = (f'<span style="display:flex;width:{bw}px"><span style="height:7px;width:{a / maxf * bw:.0f}px;background:{C["add_bar"]};border-radius:2px 0 0 2px"></span>'
               f'<span style="height:7px;width:{dl / maxf * bw:.0f}px;background:{C["del_bar"]};border-radius:0 2px 2px 0"></span></span>')
        rows.append(f'''<div style="display:flex;align-items:center;gap:10px;min-height:44px;padding:0 10px;margin:0 -10px;border-radius:8px;
{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}">
<span class="mono ell" style="flex:1;font-size:14px;{"font-weight:600" if sel else ""}">{e(f)}</span>{bar}
<span class="small" style="width:66px;text-align:right">+{a} <span class="faint">−{dl}</span></span>
{f'<span class="faint small" style="width:34px;text-align:right">{n} 次</span>' if W >= 1600 else ''}</div>''')
    left = (f'<div style="width:{400 if W >= 1600 else 300}px;flex:none;padding:16px 24px;background:{C["side"]};overflow:hidden">'
            f'<div style="display:flex;align-items:center"><span style="font-weight:600">改了 6 个文件</span>'
            f'<span class="faint small" style="margin-left:10px">+193 −33</span><span style="flex:1"></span>'
            f'<span class="faint small" style="display:flex;gap:10px;align-items:center"><span style="width:14px;height:7px;border-radius:2px;background:{C["add_bar"]}"></span>加'
            f'<span style="width:14px;height:7px;border-radius:2px;background:{C["del_bar"]}"></span>删</span></div>{"".join(rows)}</div>')

    # where in the file each edit landed (fraction ranges of the file)
    HITS = {9: [(0, .06), (.55, .95)], 17: [(.16, .2), (.62, .7)], 24: [(.6, .74)], 3: [(.68, .72)]}

    def fmap(turn, step):
        segs = ''.join(f'<span style="position:absolute;left:{a * 100:.0f}%;width:{max((b - a) * 100, 1.2):.1f}%;top:0;bottom:0;'
                       f'background:{C["ink"]};border-radius:1px"></span>' for a, b in HITS[step])
        return (f'<div style="position:relative;height:5px;margin-top:8px;border-radius:2px;background:{C["track"]}">{segs}</div>')

    # this file's edits
    er = [f'''<div style="display:flex;gap:12px;align-items:center;min-height:56px;padding:0 12px;margin:0 -12px;border-radius:8px;background:{C["sel"]};box-shadow:inset 3px 0 0 {C["ink"]}">
<div style="flex:1"><div style="font-weight:600">合起来看</div><div class="faint small">这条会话对它的净改动</div></div>
<span class="small">+7 <span class="faint">−10</span></span></div>''']
    for (turn, step, t, kind, a, d, (res, txt)) in FILE_EDITS:
        col = C['bad'] if res == '✗' else (C['muted'])
        mark = {'✗': '✗', '✓': '通过', None: '—'}[res]
        er.append(f'''<div style="display:flex;gap:12px;align-items:flex-start;min-height:64px;padding:10px 0;border-top:1px solid {C["line"]}">
<span style="width:10px;height:10px;border-radius:50%;background:{C["ink"]};margin-top:7px;flex:none"></span>
<div style="flex:1;min-width:0"><div>第 {turn} 回合 · 第 {step} 步 <span class="faint small">{hm(t)}</span></div>
<div class="small ell" style="color:{col}">之后：{e(txt)}</div>{fmap(turn, step)}</div>
<span class="small" style="padding-top:2px">+{a} <span class="faint">−{d}</span></span></div>''')
    middle = (f'<div style="width:{420 if W >= 1600 else 360}px;flex:none;padding:16px 28px;border-right:1px solid {C["line"]};overflow:hidden">'
              f'<div style="display:flex;align-items:center;margin-bottom:10px"><span style="font-weight:600">mod.rs 改了 4 次</span>'
              f'<span style="flex:1"></span><span class="faint small" style="display:flex;gap:8px;align-items:center">'
              f'<span style="width:3px;height:10px;border-radius:1px;background:{C["ink"]}"></span>时刻'
              f'<span style="width:16px;height:5px;border-radius:2px;background:{C["track"]};position:relative"><span style="position:absolute;left:5px;width:5px;top:0;bottom:0;background:{C["ink"]}"></span></span>文件里的位置</span></div>{"".join(er)}'
              f'<div class="faint small" style="margin-top:18px;line-height:1.7"><span class="key">Tab</span> 换栏　<span class="key">j</span> <span class="key">k</span> 上下　<span class="key">Enter</span> 在对话里看这一步</div></div>')

    # side by side
    def cell(no, text, kind, side):
        bg = 'transparent'
        if kind == 'chg' or (kind == 'del' and side == 'old') or (kind == 'add' and side == 'new'):
            bg = C['del_bg'] if side == 'old' else C['add_bg']
        if (kind == 'add' and side == 'old') or (kind == 'del' and side == 'new'):
            bg = C['bg']
            return (f'<div style="display:flex;min-height:22px;background:repeating-linear-gradient(135deg,{C["line"]} 0 1px,transparent 1px 7px)">'
                    f'<span style="width:46px"></span></div>')
        bar = ''
        if side == 'new' and kind in ('add', 'chg'):
            bar = f'box-shadow:inset 3px 0 0 {C["add_bar"]};'
        if side == 'old' and kind in ('del', 'chg'):
            bar = f'box-shadow:inset 3px 0 0 {C["del_bar"]};'
        tcol = C['faint'] if side == 'old' and kind in ('del', 'chg') else C['ink']
        return (f'<div style="display:flex;min-height:22px;background:{bg};{bar}"><span class="faint" style="width:46px;text-align:right;padding-right:12px;flex:none">{no or ""}</span>'
                f'<span class="ell" style="white-space:pre;color:{tcol};">{e(text)}</span></div>')
    tail = ['', 'impl Config {', '    pub fn validate(&self) -> Result<()> {', '        if self.port == 0 {',
            '            return Err(Error::Port("端口不能是 0".into()));', '        }', '        Ok(())', '    }', '}']
    fold = (f'<div class="faint" style="display:flex;min-height:30px;align-items:center;margin:4px 0;background:{C["side"]}">'
            f'<span style="width:46px"></span><span style="font-family:inherit">⋯ 没变的 34 行</span></div>')
    def side(which):
        rows = [cell(o, ot, k, 'old') if which == 'old' else cell(n, nt, k, 'new') for o, ot, n, nt, k in MOD_NET]
        base = 58 if which == 'old' else 55
        rows.append(fold)
        rows += [cell(base + i, t, 'same', which) for i, t in enumerate(tail)]
        return ''.join(rows)
    oldc, newc = side('old'), side('new')
    if W < 1600:  # narrow window: one column, removed line above the line that replaced it
        uni, dels, adds = [], [], []
        for o, ot, n, nt, k in MOD_NET + [(None, '', None, '', 'same')]:
            if k in ('chg', 'del'):
                dels.append(cell(o, ot, 'del', 'old'))
            if k in ('chg', 'add'):
                adds.append(cell(n, nt, 'add', 'new'))
            if k == 'same':  # a run of changes ends: removed lines first, then what replaced them
                uni += dels + adds
                dels, adds = [], []
                if n is not None:
                    uni.append(cell(n, nt, 'same', 'new'))
        uni.append(fold)
        uni += [cell(55 + i, t, 'same', 'new') for i, t in enumerate(tail)]
        body = (f'<div class="mono" style="margin-top:14px;font-size:13.5px;line-height:22px;background:{C["code"]};border-radius:8px;padding:8px 0;overflow:hidden">'
                + ''.join(uni) + '</div>')
        mode = '<span style="color:' + C['ink'] + '">上下</span>　并排'
    else:
        body = f'''<div style="display:flex;margin-top:14px" class="faint small"><span style="flex:1;padding-left:46px">之前</span><span style="flex:1;padding-left:58px">之后</span></div>
<div class="mono" style="display:flex;gap:12px;margin-top:4px;font-size:13.5px;line-height:22px">
<div style="flex:1;min-width:0;background:{C["code"]};border-radius:8px;padding:8px 0;overflow:hidden">{oldc}</div>
<div style="flex:1;min-width:0;background:{C["code"]};border-radius:8px;padding:8px 0;overflow:hidden">{newc}</div></div>'''
        mode = f'<span style="color:{C["ink"]}">并排</span>　上下'
    diff = f'''<div style="flex:1;min-width:0;padding:16px 32px;overflow:hidden">
<div style="display:flex;align-items:baseline;gap:14px"><span class="mono" style="font-size:17px;font-weight:500">src/config/mod.rs</span>
<span class="small" style="white-space:nowrap">+7 <span class="faint">−10</span></span><span class="faint small">{"合起来看 · 会话开始前 → 会话结束后" if W >= 1600 else "合起来看"}</span><span style="flex:1"></span>
<span class="faint small">{mode}　<span class="key">c</span> 复制</span></div>
{body}</div>'''
    marks = [(t, f'第 {s} 步') for (_, s, t, *_r) in FILE_EDITS]
    return L.page(W, H, reader_top('改动') + strip_(focus_turn=None, marks=marks) +
                  f'<div style="display:flex;height:{H - 56 - STRIP_H}px">{left}{middle}{diff}</div>')


# ---------------- 原文 ----------------

def raw():
    kc = {'model': C['model'], 'tool': C['tool'], 'fail': C['fail'], 'meta': C['line2'], 'you': C['ink']}
    kn = {'model': '模型', 'tool': '工具结果', 'fail': '工具结果', 'meta': '其他', 'you': '你'}
    # where in the file: the strip turned on its side. One band per turn (height = its records),
    # runs of model / tool records in the strip's colours, ✗ where a result failed, ink for what you wrote.
    import random
    rnd = random.Random(3)
    n_lines = 402
    hmap = H - 56 - STRIP_H - 70
    k = hmap / n_lines
    turns_ln = [(1, 0, 40), (2, 41, 322), (3, 323, 368), (4, 369, 401)]
    fails = {214: '✗', 251: '✗', 279: '✗'}
    mm = []
    for (tn, a, b) in turns_ln:
        y0 = a * k
        mm.append(f'<div class="small" style="position:absolute;left:0;top:{y0 - 2:.0f}px;width:22px;height:18px;line-height:18px;text-align:center;'
                  f'border-radius:9px;font-size:12px;font-weight:600;background:{C["ink"] if tn == 2 else C["line"]};color:{C["bg"] if tn == 2 else C["ink"]}">{tn}</div>')
        mm.append(f'<div style="position:absolute;left:32px;top:{y0:.1f}px;width:14px;height:3px;background:{C["ink"]};border-radius:1px"></div>')
        i = a + 1
        while i <= b:
            kind = 'model' if rnd.random() < .55 else 'tool'
            ln = rnd.randint(3, 9) if kind == 'model' else rnd.randint(2, 6)
            ln = min(ln, b - i + 1)
            mm.append(f'<div style="position:absolute;left:32px;top:{i * k:.1f}px;width:14px;height:{max(ln * k - 1, 1):.1f}px;'
                      f'background:{C[kind]};border-radius:2px;{"" if tn == 2 else "opacity:.45"}"></div>')
            i += ln
    for ln, m in fails.items():
        mm.append(f'<div style="position:absolute;left:32px;top:{ln * k - 2:.0f}px;width:14px;height:5px;background:{C["fail"]};border-radius:1px"></div>'
                  f'<div style="position:absolute;left:54px;top:{ln * k - 10:.0f}px;font-size:12px;font-weight:700;color:{C["bad"]}">✗</div>')
    vy0, vy1 = 208 * k, 220 * k
    mm.append(f'<div style="position:absolute;left:26px;width:26px;top:{vy0 - 3:.0f}px;height:{vy1 - vy0 + 6:.0f}px;'
              f'border:2px solid {C["ink"]};border-radius:5px"></div>')
    left = f'''<div style="width:150px;flex:none;padding:16px 24px;background:{C["side"]}">
<div class="faint small">402 行 · 1.8 MB</div>
<div style="position:relative;height:{hmap}px;margin-top:14px">{"".join(mm)}</div></div>'''

    extra_before = [(203, 'model', '18:08:31', '文字 · 先确认能编译，再跑这个包的测试', 702),
                    (204, 'model', '18:08:32', '调用 Bash · cargo check -p config', 420),
                    (205, 'tool', '18:08:40', '结果 · Finished dev profile in 7.9s', 611),
                    (206, 'meta', '18:08:40', '附件 · 文件快照', 5120),
                    (207, 'model', '18:08:44', '思考 · 64 字', 640)]
    extra_after = [(220, 'model', '18:09:14', '调用 Bash · cargo test -p config', 431),
                   (221, 'meta', '18:09:20', '进度 · bash_progress', 220)]
    rows = []
    for (ln, k, t, summ, b) in extra_before + RAW_LINES + extra_after:
        sel = ln == 214
        rows.append(f'''<div style="display:flex;align-items:center;gap:14px;min-height:44px;padding:0 12px;margin:0 -12px;border-radius:8px;
{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}">
<span class="faint small mono" style="width:34px;text-align:right">{ln}</span>
<span style="width:8px;height:8px;border-radius:2px;background:{kc[k]};flex:none"></span>
<span class="small" style="width:60px;color:{C["bad"] if k == "fail" else C["muted"]}">{kn[k]}</span>
<span class="ell" style="flex:1;{"font-weight:600" if sel else ""}">{e(summ)}</span>
<span class="faint small" style="width:64px;text-align:right">{t}</span>
<span class="faint small" style="width:56px;text-align:right">{b / 1024:.1f} KB</span></div>''')
    middle = f'''<div style="width:{720 if W >= 1600 else 600}px;flex:none;padding:16px 32px;border-right:1px solid {C["line"]}">
<div style="display:flex;align-items:baseline;margin-bottom:8px"><span style="font-weight:600">session.jsonl</span><span class="faint small" style="margin-left:10px">第 214 行前后 · 都在第 2 回合第 2 轮</span></div>
{"".join(rows)}
<div class="faint small" style="margin-top:16px">j / k 上下一行　Enter 展开　Backspace 回到对话</div></div>'''

    tree = [
        (0, 'type', 'string', '"user"'), (0, 'timestamp', 'string', '"2026-12-12T10:09:04.120Z"'),
        (0, 'message', 'object', '{2}'), (1, 'role', 'string', '"user"'), (1, 'content', 'array', '[1]'),
        (2, '[0]', 'object', '{4}'), (3, 'type', 'string', '"tool_result"'), (3, 'tool_use_id', 'string', '"toolu_000041"'),
        (3, 'is_error', 'bool', 'true'), (3, 'content', 'string', '23 行，2.1 KB'),
        (0, 'toolUseResult', 'object', '{4}'), (1, 'stdout', 'string', '23 行'), (1, 'stderr', 'string', '""'),
        (1, 'interrupted', 'bool', 'false'), (0, 'uuid', 'string', '"u000214"'), (0, 'parentUuid', 'string', '"u000213"'),
    ]
    tr = ''.join(f'''<div style="display:flex;gap:14px;min-height:34px;align-items:center;padding-left:{d * 22}px">
<span class="mono" style="font-size:13.5px;{"color:"+C["bad"]+";font-weight:600" if k == "is_error" else ""}">{e(k)}</span>
<span class="faint small">{t}</span><span class="mono ell" style="font-size:13.5px;color:{C["muted"]}">{e(v)}</span></div>''' for d, k, t, v in tree)
    right = f'''<div style="flex:1;min-width:0;padding:16px 32px;background:{C["card"]}">
<div style="display:flex;align-items:baseline;gap:12px"><span style="font-weight:600">第 214 行</span>
<span class="faint small">字节 104,872–107,182 · 有效 JSON · 第 2 回合第 12 步的结果</span><span style="flex:1"></span>
<span class="faint small">结构　源文本　<span class="key">c</span> 复制</span></div>
<div style="margin-top:12px">{tr}</div>
<div class="faint small" style="margin:16px 0 6px">这一行原样</div>
<div class="mono" style="background:{C["code"]};border-radius:8px;padding:10px 14px;font-size:13px;line-height:1.65;color:{C["muted"]};
overflow-wrap:anywhere;max-height:150px;overflow:hidden">{{"parentUuid":"u000213","isSidechain":false,"type":"user","message":{{"role":"user","content":[{{"tool_use_id":"toolu_000041","type":"tool_result","content":"   Compiling shop-config v0.4.0 (/work/shop-api/crates/config)\\n    Finished `test` profile [unoptimized + debuginfo] target(s) in 9.81s\\n…","is_error":true}}]}},"uuid":"u000214","timestamp":"2026-12-12T10:09:04.120Z","toolUseResult":{{"stdout":"…</div></div>'''
    return L.page(W, H, reader_top('原文') + strip_(focus_turn=2, marks=[(at(18, 9, 4), '第 214 行')]) +
                  f'<div style="display:flex;height:{H - 56 - STRIP_H}px">{left}{middle}{right}</div>')


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    for (w, h, suf) in [(1920, 1003, ''), (1440, 900, '-1440')]:
        W, H = w, h
        for name, fn in [('b1-changes', changes), ('b1-raw', raw)]:
            for dark in (False, True):
                L.set_theme(dark)
                with open(os.path.join(out, f'{name}{suf}{"-dark" if dark else ""}.html'), 'w', encoding='utf-8') as f:
                    f.write(fn())
    print('ok')
