"""v4 reader mocks: the session strip on top, panes side by side, input/output always beside.

python3 design/gen/v4/reader.py OUTDIR   -> OUTDIR/*.html (render with scripts in render.sh)

Budget kept from v0.3 (03 §12.1): body 15px/1.6, rows >= 44px, spacing over boxes, one accent,
red only for failure. New in v4: use the whole window (panes, not a fixed column), and draw
time / failure / structure instead of writing them out.
"""
import html
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from data import (DIFF_BEFORE, HIGHLIGHTS, MODEL_TEXT, ROUND2_STEPS, SESSION, TEST_CMD, TEST_OUT, TURNS,
                  dur, hm)

e = html.escape

LIGHT = dict(bg='#FAF9F7', side='#F2F0EC', card='#FFFFFF', sel='#E9EEF8', line='#E6E2DB', line2='#D3CDC3',
             ink='#1D1C1A', muted='#57534C', faint='#6F6A62', accent='#2D59B5', bad='#B23A25',
             bad_soft='#FBECE8', code='#F3F1ED', model='#6F6A62', tool='#B8B0A3', away='#ECE8E1',
             bar='#CFC8BC', add='#2D59B5')
DARK = dict(bg='#17181B', side='#1C1D21', card='#1F2125', sel='#252E40', line='#2B2D33', line2='#3A3D45',
            ink='#E9E7E2', muted='#B0ACA4', faint='#99948C', accent='#93B2F2', bad='#F2907B',
            bad_soft='#352220', code='#24262B', model='#A29D95', tool='#5E5A54', away='#25272C',
            bar='#4A4740', add='#93B2F2')
C = dict(LIGHT)

SANS = "'Source Han Sans SC', 'Noto Sans CJK SC', sans-serif"
MONO = "'Source Han Mono SC', 'Noto Sans Mono CJK SC', monospace"


def css():
    return f'''
*{{box-sizing:border-box}}
body{{margin:0;background:{C["bg"]};color:{C["ink"]};font-family:{SANS};font-size:15px;line-height:1.6;
 -webkit-font-smoothing:antialiased}}
.mono{{font-family:{MONO}}}
.faint{{color:{C["faint"]}}} .muted{{color:{C["muted"]}}} .bad{{color:{C["bad"]}}}
.small{{font-size:13px}}
.key{{display:inline-block;min-width:18px;padding:0 5px;border:1px solid {C["line2"]};border-radius:4px;
 font-size:12px;line-height:18px;text-align:center;color:{C["faint"]}}}
.ell{{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}}
'''


# ---------------- top bar ----------------

def topbar(W, tab):
    tabs = ''.join(
        f'<span style="padding:0 2px;height:56px;display:flex;align-items:center;'
        f'{"color:"+C["ink"]+";font-weight:600;box-shadow:inset 0 -2px 0 "+C["ink"] if t == tab else "color:"+C["muted"]}">{t}</span>'
        for t in ['概览', '对话', '改动', '原文'])
    return f'''<div style="height:56px;display:flex;align-items:center;padding:0 24px;gap:18px;border-bottom:1px solid {C["line"]}">
<span class="faint">‹ 主页</span><span class="faint">{SESSION["project"]}</span>
<span style="font-size:17px;font-weight:600">{SESSION["title"]}</span>
<span class="faint small">{SESSION["harness"]} · 12月12日 {hm(SESSION["start"])}–{hm(SESSION["end"])}</span>
<span style="flex:1"></span>
<span class="faint" style="display:flex;align-items:center;gap:8px;margin-right:18px"><span class="key">/</span>搜索这条会话</span>
<div style="display:flex;gap:28px">{tabs}</div></div>'''


# ---------------- session strip ----------------

def short_gap(s):
    return f'{s // 3600}时' if s >= 3600 else f'{s // 60}分'


def strip(W, focus_turn=2, left_pad=24, turns=None, highlights=None):
    """The whole session on one time axis. Idle gaps are cut and labelled; lanes are named.

    Long sessions: a turn label needs 90px (else only its number, from 18px; else nothing); a
    clock time is written only where it does not touch the previous one; with more than four
    long gaps each gap gets 44px and one line.
    """
    TURNS = turns or globals()['TURNS']
    HL = HIGHLIGHTS if highlights is None else highlights
    label_w = 64
    x0 = left_pad + label_w
    x1 = W - 24
    gaps = sum(1 for a, b in zip(TURNS, TURNS[1:]) if b['start'] - a['end'] > 300)
    gap_px = 74 if gaps <= 4 else 44
    small_gap = 10 if len(TURNS) < 20 else 3
    active = sum(t['end'] - t['start'] for t in TURNS)
    n_small = len(TURNS) - 1 - gaps
    k = (x1 - x0 - gaps * gap_px - n_small * small_gap) / active

    pos = []
    x = x0
    for i, t in enumerate(TURNS):
        w = (t['end'] - t['start']) * k
        pos.append((x, w))
        x += w
        if i + 1 < len(TURNS):
            x += gap_px if TURNS[i + 1]['start'] - t['end'] > 300 else small_gap

    def tx(t_abs):
        for (px, w), t in zip(pos, TURNS):
            if t['start'] <= t_abs <= t['end']:
                return px + (t_abs - t['start']) * k
        return None

    H = 118
    y_turn, y_you, y_model, y_tool = 6, 34, 62, 84
    parts = []
    # lane labels
    for y, name in [(y_you, '你'), (y_model, '模型'), (y_tool, '工具')]:
        parts.append(f'<div class="faint small" style="position:absolute;left:{left_pad}px;top:{y - 4}px">{name}</div>')
    for i, ((px, w), t) in enumerate(zip(pos, TURNS)):
        focus = t['n'] == focus_turn
        # focus bracket
        if focus:
            parts.append(f'<div style="position:absolute;left:{px - 6}px;top:2px;width:{w + 12}px;height:{H - 4}px;'
                         f'background:{C["sel"]};border-radius:8px"></div>')
        # turn label
        col = C['ink'] if focus else C['muted']
        label = f'{t["n"]}&nbsp; {e(t["prompt"])}' if w >= 90 else (str(t['n']) if w >= 18 else '')
        parts.append(f'<div class="ell" style="position:absolute;left:{px}px;top:{y_turn}px;width:{max(w, 10)}px;'
                     f'font-size:13px;color:{col};{"font-weight:600" if focus else ""}">{label}</div>')
        # you: prompt marker
        parts.append(f'<div style="position:absolute;left:{px}px;top:{y_you - 1}px;width:3px;height:16px;'
                     f'background:{C["ink"]};border-radius:2px"></div>')
        # model / tool segments per round: model thinks first, then tools run
        for (rs, re_, summary, verify, steps) in t['rounds']:
            a, b = tx(rs), tx(re_)
            m = a + (b - a) * 0.42
            parts.append(f'<div style="position:absolute;left:{a + 1}px;top:{y_model}px;width:{max(m - a - 2, 1)}px;height:10px;'
                         f'background:{C["model"]};border-radius:2px"></div>')
            bad = verify and verify.startswith('✗')
            tool_w = max(b - m - 2, 1)
            parts.append(f'<div style="position:absolute;left:{m}px;top:{y_tool}px;width:{tool_w}px;height:10px;'
                         f'background:{C["tool"]};border-radius:2px"></div>')
            if bad:
                parts.append(f'<div style="position:absolute;left:{b - 9}px;top:{y_tool - 3}px;width:8px;height:16px;'
                             f'background:{C["bad"]};border-radius:2px"></div>')
    # highlights on the "you" lane: failures as red ticks, corrections as a red ring
    for kind, text, turn, step, t_abs in HL:
        x = tx(t_abs)
        if kind == '测试失败':
            pass
        else:
            parts.append(f'<div style="position:absolute;left:{x + 6}px;top:{y_you - 4}px;font-size:13px;color:{C["bad"]}">你纠正</div>')
    # idle gaps
    for i, t in enumerate(TURNS[:-1]):
        nxt = TURNS[i + 1]
        if nxt['start'] - t['end'] > 300:
            gx = pos[i][0] + pos[i][1]
            gtxt = f'离开<br>{dur(nxt["start"] - t["end"])}' if gap_px > 60 else short_gap(nxt["start"] - t["end"])
            parts.append(f'<div style="position:absolute;left:{gx + 2}px;top:{y_model - 2}px;width:{gap_px - 4}px;'
                         f'text-align:center;font-size:13px;color:{C["faint"]};line-height:1.25;white-space:nowrap">{gtxt}</div>')
            parts.append(f'<div style="position:absolute;left:{gx + 8}px;top:{y_tool + 12}px;width:{gap_px - 16}px;height:0;'
                         f'border-top:1px dashed {C["line2"]}"></div>')
    # time ticks under the lanes
    last_tick = -999
    for t in TURNS:
        px, w = pos[TURNS.index(t)]
        if px - last_tick > 64 and px < x1 - 80:
            last_tick = px
            parts.append(f'<div class="faint" style="position:absolute;left:{px}px;top:{y_tool + 13}px;font-size:13px">{hm(t["start"])}</div>')
    parts.append(f'<div class="faint" style="position:absolute;right:24px;top:{y_tool + 13}px;font-size:13px">{hm(TURNS[-1]["end"])}</div>')
    return (f'<div style="position:relative;height:{H}px;border-bottom:1px solid {C["line"]};margin-top:10px">'
            + ''.join(parts) + '</div>')


# ---------------- left: where to look + turns ----------------

def left_pane(w, sel_turn=2):
    rows = []
    rows.append(f'<div class="faint small" style="margin:18px 0 6px">值得看的地方 · {len(HIGHLIGHTS)}</div>')
    for i, (kind, text, turn, step, t_abs) in enumerate(HIGHLIGHTS):
        sel = i == 0
        rows.append(f'<div style="display:flex;gap:10px;align-items:center;min-height:44px;padding:0 10px;margin:0 -10px;border-radius:8px;'
                    f'{"background:"+C["sel"] if sel else ""}">'
                    f'<span class="bad" style="flex:none;font-size:14px">{kind}</span>'
                    f'<span class="ell" style="flex:1;font-size:14px">{e(text.split(" · ")[-1])}</span>'
                    f'<span class="faint small" style="flex:none">{f"第 {step} 步" if step else f"第 {turn} 回合"}</span></div>')
    rows.append(f'<div style="height:1px;background:{C["line"]};margin:16px 0 4px"></div>')
    rows.append(f'<div class="faint small" style="margin:12px 0 6px">回合</div>')
    longest = max(t['end'] - t['start'] for t in TURNS)
    for t in TURNS:
        sel = t['n'] == sel_turn
        bw = (t['end'] - t['start']) / longest * (w - 190)
        fails = ''.join(f'<span style="width:7px;height:7px;border-radius:50%;background:{C["bad"]};display:inline-block;margin-left:3px"></span>'
                        for _ in range(t['fails']))
        rows.append(f'''<div style="padding:10px 10px 12px;margin:0 -10px;border-radius:8px;{"background:"+C["sel"] if sel else ""}">
<div style="display:flex;gap:10px"><span class="faint" style="width:14px">{t["n"]}</span>
<span style="flex:1;{"font-weight:600" if sel else ""};display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical;overflow:hidden">{e(t["prompt"])}</span></div>
<div style="display:flex;align-items:center;gap:8px;margin:6px 0 0 24px">
<span style="height:6px;width:{bw:.0f}px;background:{C["bar"]};border-radius:3px"></span>
<span class="faint small" style="white-space:nowrap">{dur(t["end"] - t["start"])}</span>{fails}</div></div>''')
    return (f'<div style="width:{w}px;flex:none;padding:0 24px;background:{C["side"]};overflow:hidden">'
            + ''.join(rows) + '</div>')


# ---------------- center: the turn, rounds drawn on the turn's own time axis ----------------

def center_pane(wf=220, show_text=True):
    t = TURNS[1]
    span = t['end'] - t['start']

    def bx(a, b, s0=t['start'], s1=t['end']):
        L = (a - s0) / (s1 - s0) * wf
        return L, max((b - a) / (s1 - s0) * wf, 6)

    out = []
    out.append(f'''<div class="faint small" style="margin-top:22px">第 2 回合 · 你 · {hm(t["start"])}</div>
<div style="font-size:20px;font-weight:600;line-height:1.5;margin:4px 0 6px">{e(t["prompt"])}</div>
<div class="muted">做了 {dur(span)} · {len(t["rounds"])} 轮 · {t["steps"]} 步 · <span class="bad">测试失败 3 次</span>，最后通过</div>''')
    # axis
    ticks = ''.join(f'<span style="position:absolute;left:{(m * 60 + t["start"] - t["start"] - (t["start"] % 300) + (300 if t["start"] % 300 else 0)) / span * wf:.0f}px"></span>' for m in [])
    out.append(f'''<div style="display:flex;margin-top:18px;height:22px;align-items:flex-end">
<span style="flex:1"></span><span class="faint" style="width:{wf}px;display:flex;justify-content:space-between;font-size:13px">
<span>{hm(t["start"])}</span><span>18:10</span><span>18:15</span><span>{hm(t["end"])}</span></span><span style="width:76px"></span></div>''')

    for i, (rs, re_, summary, verify, steps) in enumerate(t['rounds'], 1):
        bad = verify and verify.startswith('✗')
        opened = i == 2
        L, Wd = bx(rs, re_)
        vtxt = ''
        if verify:
            vtxt = f' <span class="{"bad" if bad else "muted"}">{e(verify)}</span>'
        if show_text and (2, i) in MODEL_TEXT and i == 2:
            out.append(f'<div class="muted" style="padding:10px 0 2px 64px;border-top:1px solid {C["line"]}">{e(MODEL_TEXT[(2, 1)])}</div>')
        out.append(f'''<div style="display:flex;align-items:center;min-height:48px;gap:0;{"" if (opened or i == 1) and show_text and i == 2 else "border-top:1px solid "+C["line"]}">
<span class="faint" style="width:64px;flex:none">第 {i} 轮</span>
<span class="ell" style="flex:1;{"font-weight:600" if opened else ""}">{e(summary)}{vtxt}</span>
<span style="position:relative;width:{wf}px;height:14px;flex:none;background:{C["away"]};border-radius:3px">
<span style="position:absolute;left:{L:.1f}px;width:{Wd:.1f}px;top:0;height:14px;border-radius:3px;background:{C["bad"] if bad else (C["accent"] if opened else C["bar"])}"></span></span>
<span class="faint small" style="width:76px;text-align:right;flex:none">{dur(re_ - rs)}</span></div>''')
        if opened:
            # steps on the round's own axis
            for (n, kind, title, detail, a, b, st) in ROUND2_STEPS:
                sel = n == 12
                sL, sW = bx(a, b, rs, re_)
                dcol = C['bad'] if st == 'fail' else C['muted']
                out.append(f'''<div style="display:flex;align-items:center;min-height:44px;margin-left:40px;padding-left:24px;
{"background:"+C["sel"]+";border-radius:8px;box-shadow:inset 3px 0 0 "+C["accent"] if sel else ""}">
<span class="faint small" style="width:30px;flex:none">{n}</span>
<span class="muted" style="width:40px;flex:none;font-size:14px">{kind}</span>
<span class="mono ell" style="flex:1;font-size:13.5px">{e(title)} <span style="color:{dcol};font-family:{SANS};font-size:13px">{e(detail)}</span></span>
<span style="position:relative;width:{wf}px;height:8px;flex:none">
<span style="position:absolute;left:{sL:.1f}px;width:{sW:.1f}px;top:0;height:8px;border-radius:2px;background:{C["bad"] if st == "fail" else C["tool"]}"></span></span>
<span class="faint small" style="width:76px;text-align:right;flex:none">{dur(b - a)}</span></div>''')
            out.append(f'<div class="muted" style="padding:8px 0 10px 64px">{e(MODEL_TEXT[(2, 2)])}</div>')
    out.append(f'''<div style="border-top:1px solid {C["line"]};padding-top:14px;margin-top:2px">
<div class="faint small">回复</div><div style="margin-top:4px">改好了：新增 <span class="mono" style="font-size:13.5px">layers.rs</span>，三层按 默认值 → 文件 → 环境变量 合并；52 项测试全过。</div></div>''')
    return ''.join(out)


# ---------------- right: the selected step, input and output side by side with the reading ----------------

def inspector(w, out_lines=None):
    lines = TEST_OUT.split('\n')
    if out_lines:
        lines = lines[:out_lines]
    rows = []
    for ln in lines:
        hot = ('FAILED' in ln or 'panicked' in ln or 'left:' in ln or 'right:' in ln or 'assertion' in ln)
        rows.append(f'<div style="padding:0 14px 0 30px;text-indent:-16px;white-space:pre-wrap;overflow-wrap:break-word;{"background:"+C["bad_soft"]+";color:"+C["bad"] if hot else ""}">{e(ln) or "&nbsp;"}</div>')
    diff = []
    for sign, n, text in DIFF_BEFORE:
        bg = {'-': C['away'], '+': C['sel'], ' ': 'transparent'}[sign]
        diff.append(f'<div style="display:flex;background:{bg};padding:0 14px;white-space:pre">'
                    f'<span class="faint" style="width:34px">{n}</span><span class="faint" style="width:16px">{sign}</span>{e(text)}</div>')
    return f'''<div style="width:{w}px;flex:none;border-left:1px solid {C["line"]};background:{C["card"]};padding:20px 28px;overflow:hidden">
<div style="display:flex;align-items:center;gap:14px" class="small"><span class="faint">第 2 回合 · 第 2 轮 · 第 12 步</span><span style="flex:1"></span>
<span class="faint">‹ 上一步</span><span class="faint">下一步 ›</span><span class="key">Esc</span></div>
<div style="display:flex;align-items:baseline;gap:12px;margin:10px 0 2px"><span class="muted">测试</span>
<span class="mono" style="font-size:17px;font-weight:500">{TEST_CMD}</span></div>
<div><span class="bad">✗ 1 项失败 · 退出码 101</span> <span class="faint">· 14 秒 · {hm(18*3600+8*60+50)}:50</span></div>

<div class="faint small" style="margin:18px 0 6px;display:flex"><span>输出 · 23 行</span><span style="flex:1"></span><span>渲染　源文本　<span class="key">c</span> 复制</span></div>
<div class="mono" style="background:{C["code"]};border-radius:8px;padding:10px 0;font-size:13px;line-height:1.65">{"".join(rows)}</div>

<div class="faint small" style="margin:20px 0 6px;display:flex"><span>失败前最后一次改这里 · 第 9 步 · <span class="mono">src/config/mod.rs</span> +22 −41</span><span style="flex:1"></span><span>去改动页 <span class="key">3</span></span></div>
<div class="mono" style="background:{C["code"]};border-radius:8px;padding:10px 0;font-size:13px;line-height:1.65">{"".join(diff)}</div>

<div class="faint small" style="margin-top:16px">原文 · session.jsonl 第 214 行　<span class="key">o</span> 打开</div>
</div>'''


def page(W, H, body):
    return f'''<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><style>{css()}</style></head>
<body style="width:{W}px;height:{H}px;overflow:hidden">{body}</body></html>'''


def convo(W, H):
    if W >= 1700:
        lw, iw, wf = 320, 700, 200
        body_left = left_pane(lw)
    else:
        lw, iw, wf = 0, 600, 150
        body_left = ''
    cw = W - lw - iw
    return page(W, H, topbar(W, '对话') + strip(W) + f'''
<div style="display:flex;height:{H - 56 - 129}px">{body_left}
<div style="width:{cw}px;flex:none;padding:0 36px;overflow:hidden">{center_pane(wf=wf)}</div>
{inspector(iw, None if H > 950 else 17)}</div>''')


# ---------------- overview ----------------

def overview(W, H):
    S = SESSION
    total_add = sum(a for _, a, _ in S['files'])
    total_del = sum(d for _, _, d in S['files'])
    wall = S['end'] - S['start']
    away = dict(S['time_split'])['你离开']

    def metric(big, small):
        return (f'<div><div style="font-size:28px;font-weight:600;line-height:1.3">{big}</div>'
                f'<div class="faint small">{small}</div></div>')

    head = f'''<div style="display:flex;align-items:flex-end;gap:56px;padding:26px 0 22px;border-bottom:1px solid {C["line"]}">
<div style="flex:1"><div style="font-size:24px;font-weight:600;line-height:1.45">改了 6 个文件，测试失败 3 次后全部通过。你纠正了一次。没有提交。</div>
<div class="faint small" style="margin-top:4px">根据记录整理，没有用模型</div></div>
{metric(dur(wall), f"其中你离开 {dur(away)}")}{metric("56 步", "4 个回合 · 11 轮")}{metric(f"${S['cost']:.2f}", S['tokens'] + " token")}
{metric(f'+{total_add} <span class="faint" style="font-weight:400">−{total_del}</span>', "6 个文件")}</div>'''

    # each turn: rounds as blocks on one shared minute scale
    longest = max(t['end'] - t['start'] for t in TURNS)
    lane_w = 520
    k = lane_w / longest
    trs = []
    for t in TURNS:
        blocks = []
        for (rs, re_, summary, verify, steps) in t['rounds']:
            bad = verify and verify.startswith('✗')
            blocks.append(f'<span title="{e(summary)}" style="height:18px;width:{max((re_ - rs) * k - 3, 4):.0f}px;margin-right:3px;border-radius:3px;'
                          f'background:{C["bad"] if bad else C["bar"]};display:inline-block"></span>')
        oc = e(t['outcome'])
        if t['fails']:
            oc = f'<span class="bad">测试失败 {t["fails"]} 次</span>，最后通过'
        if t.get('corrected'):
            oc = '<span class="bad">你纠正</span> · 改 2 个文件，测试通过'
        trs.append(f'''<div style="display:flex;align-items:center;gap:20px;min-height:84px;border-top:1px solid {C["line"]}">
<span class="faint" style="width:18px">{t["n"]}</span>
<div style="flex:1;min-width:0"><div class="ell" style="font-size:16px">{e(t["prompt"])}</div><div class="muted small" style="margin-top:2px">{oc}</div></div>
<div style="width:{lane_w}px;flex:none;display:flex;align-items:center">{"".join(blocks)}</div>
<span class="faint small" style="width:120px;text-align:right;flex:none">{dur(t["end"] - t["start"])} · {t["steps"]} 步</span></div>''')
    maxf = max(a + d for _, a, d in S['files'])
    frows = ''.join(f'''<div style="display:flex;align-items:center;gap:12px;min-height:44px"><span class="mono ell" style="flex:1;font-size:13.5px">{f}</span>
<span style="width:150px;display:flex;justify-content:flex-start"><span style="height:8px;width:{a / maxf * 150:.0f}px;background:{C["add"]};border-radius:2px 0 0 2px"></span><span style="height:8px;width:{d / maxf * 150:.0f}px;background:{C["line2"]};border-radius:0 2px 2px 0"></span></span>
<span class="small" style="width:76px;text-align:right"><span>+{a}</span> <span class="faint">−{d}</span></span></div>''' for f, a, d in S['files'])
    # time split
    split = [x for x in S['time_split']]
    tot = sum(s for _, s in split)
    cols = {'模型': C['model'], '跑命令': C['tool'], '读写文件': C['bar'], '子代理': C['line2'], '你离开': C['away']}
    seg = ''.join(f'<span style="height:16px;width:{s / tot * 100:.2f}%;background:{cols[n]};display:inline-block"></span>' for n, s in split)
    srows = ''.join(f'<div style="display:flex;align-items:center;gap:10px;min-height:44px"><span style="width:10px;height:10px;border-radius:2px;background:{cols[n]};{"border:1px solid "+C["line2"] if n == "你离开" else ""}"></span>'
                    f'<span style="flex:1">{n}</span><span class="muted small">{dur(s)}</span><span class="faint small" style="width:40px;text-align:right">{s * 100 // tot}%</span></div>' for n, s in split)
    turns = f'''<div style="flex:1;min-width:0"><div style="display:flex;align-items:baseline;margin:22px 0 8px">
<span style="font-weight:600">每个回合做了什么</span><span class="faint small" style="margin-left:12px">一格是一轮（看 → 改 → 验证），宽度是用时，红色是验证没过</span></div>
{"".join(trs)}<div style="border-top:1px solid {C["line"]}"></div>
<div style="font-weight:600;margin:26px 0 8px">改了哪些文件 <span class="faint small" style="font-weight:400">蓝色是加的行，灰色是删的行</span></div>
<div style="columns:2;column-gap:64px">{frows}</div></div>'''

    hl = ''.join(f'''<div style="display:flex;gap:12px;align-items:center;min-height:44px"><span class="bad" style="flex:none">{k_}</span>
<span class="ell" style="flex:1">{e(t_.split(" · ")[-1])}</span><span class="faint small">第 {tn} 回合{f" · 第 {st} 步" if st else ""}</span></div>''' for k_, t_, tn, st, _ in HIGHLIGHTS)
    right = f'''<div style="width:560px;flex:none">
<div style="font-weight:600;margin:22px 0 10px">值得看的地方 <span class="faint small" style="font-weight:400">n / p 逐个跳</span></div>{hl}
<div style="font-weight:600;margin:26px 0 10px">时间花在哪 <span class="faint small" style="font-weight:400">共 {dur(wall)}</span></div>
<div style="display:flex;border-radius:4px;overflow:hidden">{seg}</div><div style="margin-top:8px">{srows}</div></div>'''
    return page(W, H, topbar(W, '概览') + strip(W, focus_turn=None) + f'''<div style="padding:0 40px">{head}
<div style="display:flex;gap:64px">{turns}{right}</div></div>''')


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    os.makedirs(out, exist_ok=True)
    for name, fn, W, H in [('convo-1920', convo, 1920, 1003), ('convo-1440', convo, 1440, 900),
                           ('overview-1920', overview, 1920, 1003)]:
        for dark in (False, True):
            C.clear()
            C.update(DARK if dark else LIGHT)
            p = os.path.join(out, f'{name}{"-dark" if dark else ""}.html')
            with open(p, 'w', encoding='utf-8') as f:
                f.write(fn(W, H))
    print('ok')
