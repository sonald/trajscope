"""The session strip, v4.1: one row.

On the main line the model and the tools take turns (never at the same time); only background
tasks run alongside (real CC data 12-21: 115 background calls in 16 of 38 sessions). So one track:
blue = the model is working, teal = a tool is running (hatched while a subagent runs), red = a
check that did not pass (with a ✗ above it, so colour is not the only sign); a thin line under the
track = a background task. Idle gaps are cut and written. Colours validated with the dataviz
validator (light on #FAF9F7, dark on #17181B, all pairs).

Every segment carries data-a / data-b (seconds from the session start) so motion.html can grow,
replay and pulse it.
"""
import html

e = html.escape

import look4

CHART = dict(
    light=dict(model=look4.LIGHT['model'], tool=look4.LIGHT['tool'], bad=look4.LIGHT['fail'], bgtask=look4.LIGHT['bgtask']),
    dark=dict(model=look4.DARK['model'], tool=look4.DARK['tool'], bad=look4.DARK['fail'], bgtask=look4.DARK['bgtask']),
)


def hm(t):
    return f'{t // 3600:02d}:{t % 3600 // 60:02d}'


def dur(s):
    if s < 60:
        return f'{s} 秒'
    if s < 3600:
        return f'{s // 60} 分钟'
    h, m = divmod(s // 60, 60)
    return f'{h} 小时 {m} 分' if m else f'{h} 小时'


def short_gap(s):
    return f'{s // 3600} 时' if s >= 3600 else f'{s // 60} 分'


def rounds(turn):
    """Per round: the model's share first, then the tools' (the strip summarises; hover and the
    rows below show the real order). A check that did not pass is the red end of its round.
    Mock only: the app sums recorded model / tool time per round."""
    out = []
    if 'cells' in turn:  # no clock times: one cell per step, coloured by who acted, red for a failed result
        for i, kind in enumerate(turn['cells']):
            a, b = turn['start'] + i, turn['start'] + i + 1
            out.append((a, b, '', '✗' if kind == 'bad' else None, [(kind, a, b)]))
        return out
    for (rs, re_, summary, verify, steps) in turn['rounds']:
        m = rs + (re_ - rs) * 0.56
        bad = bool(verify and verify.startswith('✗'))
        parts = [('model', rs, m)]
        if bad:
            cut = re_ - max((re_ - m) * 0.35, 1)
            parts += [('tool', m, cut), ('bad', cut, re_)]
        else:
            parts += [('sub' if '子代理' in summary else 'tool', m, re_)]
        out.append((rs, re_, summary, verify, parts))
    return out


def strip(W, C, theme='light', turns=(), highlights=(), focus_turn=None, bg_tasks=(), left_pad=24,
          legend=True, ids=False, marks=(), focus_all=False, abandoned=(), live=False, tick_fmt=None, bracket=None):
    """abandoned: turn numbers on a route the session did not go on with (drawn grey, hatched);
    live: the file is still being written (a breathing dot after the last round);
    tick_fmt: f(turn) -> axis text, for sessions without clock times (drawn on a step axis);
    bracket: (t_a, t_b, label) an ink bracket over the track, e.g. the subagent you are inside."""
    P = CHART[theme]
    x0, x1 = left_pad, W - 24
    gaps = sum(1 for a, b in zip(turns, turns[1:]) if b['start'] - a['end'] > 300)
    gap_px = 84 if gaps <= 4 else 46
    small = 6 if len(turns) < 20 else 3
    active = sum(t['end'] - t['start'] for t in turns)
    n_small = len(turns) - 1 - gaps
    k = (x1 - x0 - gaps * gap_px - n_small * small) / active
    pos, x = [], x0
    for i, t in enumerate(turns):
        w = (t['end'] - t['start']) * k
        pos.append((x, w))
        x += w
        if i + 1 < len(turns):
            x += gap_px if turns[i + 1]['start'] - t['end'] > 300 else small

    def tx(ta):
        for (px, w), t in zip(pos, turns):
            if t['start'] <= ta <= t['end']:
                return px + (ta - t['start']) * k
        return None

    T0 = turns[0]['start']
    y_lab, y_trk, h_trk, y_bg, y_ax = 2, 40, 14, 60, 66
    H = 88
    p = []
    # legend, top right
    step_axis = any('cells' in t for t in turns)
    if legend and step_axis:
        sw = lambda c: f'<span style="display:inline-block;width:12px;height:12px;border-radius:3px;background:{c}"></span>'
        p.append(f'<div style="position:absolute;right:24px;top:{y_ax}px;display:flex;gap:18px;align-items:center;'
                 f'font-size:13px;color:{C["muted"]};background:{C["bg"]};padding-left:16px">'
                 f'<span style="display:flex;gap:6px;align-items:center">{sw(P["model"])}模型的一步</span>'
                 f'<span style="display:flex;gap:6px;align-items:center">{sw(P["tool"])}工具的一步</span>'
                 f'<span style="display:flex;gap:6px;align-items:center">{sw(P["bad"])}工具报错</span></div>')
    elif legend:
        sw = lambda c, extra='': f'<span style="display:inline-block;width:12px;height:12px;border-radius:3px;background:{c};{extra}"></span>'
        hatch = (f'background:repeating-linear-gradient(135deg,{P["tool"]} 0 3px,{C["bg"]} 3px 5px)')
        p.append(f'<div style="position:absolute;right:24px;top:{y_ax}px;display:flex;gap:18px;align-items:center;'
                 f'font-size:13px;color:{C["muted"]};background:{C["bg"]};padding-left:16px">'
                 f'<span style="display:flex;gap:6px;align-items:center">{sw(P["model"])}模型在想</span>'
                 f'<span style="display:flex;gap:6px;align-items:center">{sw(P["tool"])}跑工具</span>'
                 f'<span style="display:flex;gap:6px;align-items:center"><span style="display:inline-block;width:12px;height:12px;border-radius:3px;{hatch}"></span>子代理</span>'
                 f'<span style="display:flex;gap:6px;align-items:center">{sw(P["bad"])}没通过</span>'
                 f'<span style="display:flex;gap:6px;align-items:center"><span style="display:inline-block;width:16px;height:3px;border-radius:2px;background:{P["bgtask"]}"></span>后台任务</span></div>')
    legend_left = W - 560 if legend else W
    label_right = x1
    for (px, w), t in zip(pos, turns):
        focus = t['n'] == focus_turn
        dim = focus_turn is not None and not focus and not focus_all
        # turn label: number always if there is room, title where it fits
        room = min(w, label_right - px)
        if room >= 18:
            title = f'&nbsp; {e(t["prompt"])}' if room >= 110 else ''
            tag = '&nbsp; <span style="color:%s">你纠正</span>' % C['bad'] if t.get('corrected') and room >= 80 else ''
            if t.get('tag') and room >= 80:
                tag = '&nbsp; <span style="color:%s">%s</span>' % (C['muted'], t['tag'])
            p.append(f'<div class="ell lab" data-n="{t["n"]}" style="position:absolute;left:{px}px;top:{y_lab}px;max-width:{room:.0f}px;'
                     f'font-size:13px;line-height:20px;color:{C["ink"] if focus else C["muted"]};{"font-weight:600" if focus else ""}">'
                     f'<span class="badge" style="display:inline-block;min-width:18px;height:18px;line-height:18px;border-radius:9px;text-align:center;'
                     f'background:{C["ink"] if focus else C["line"]};color:{C["bg"] if focus else C["ink"]};font-size:12px;font-weight:600;padding:0 4px">{t["n"]}</span>'
                     f'{tag}{title}</div>')
        # the track: one capsule per round, 2px of surface between rounds
        for (rs, re_, summary, verify, parts) in rounds(t):
            L = (rs - t['start']) * k + px
            Wd = max((re_ - rs) * k - 2, 2)
            outside = bracket is not None and (re_ <= bracket[0] or rs >= bracket[1])
            p.append(f'<div class="round" style="position:absolute;left:{L:.1f}px;width:{Wd:.1f}px;top:{y_trk}px;height:{h_trk}px;'
                     f'border-radius:4px;overflow:hidden;display:flex;{"opacity:.32" if dim or outside else ""}">')
            for kind, a, b in parts:
                col = {'model': P['model'], 'tool': P['tool'], 'bad': P['bad'], 'sub': P['tool']}[kind]
                bgc = (f'repeating-linear-gradient(135deg,{col} 0 3px,{C["bg"]} 3px 5px)' if kind == 'sub' else col)
                if t['n'] in abandoned:
                    bgc = f'repeating-linear-gradient(135deg,{C["line2"]} 0 2px,{C["bg"]} 2px 5px)'
                p.append(f'<div class="seg" data-a="{a - T0:.0f}" data-b="{b - T0:.0f}" data-kind="{kind}" '
                         f'style="flex:none;width:{(b - a) / (re_ - rs) * 100:.2f}%;height:100%;background:{bgc}"></div>')
            p.append('</div>')
            if verify and verify.startswith('✗'):
                xm = (re_ - t['start']) * k + px - 6
                p.append(f'<div class="fail" data-a="{re_ - T0:.0f}" style="position:absolute;left:{xm - 7:.0f}px;top:{y_trk - 16}px;'
                         f'width:14px;height:14px;line-height:14px;text-align:center;font-size:12px;font-weight:700;color:{P["bad"]};{"opacity:.5" if dim else ""}">✗</div>')
    if live:
        lx = pos[-1][0] + pos[-1][1] + 4
        p.append(f'<div class="live" style="position:absolute;left:{lx - 4:.0f}px;top:{y_trk + 1}px;width:12px;height:12px;border-radius:50%;'
                 f'background:{P["model"]};box-shadow:0 0 0 5px {P["model"]}33"></div>')
    if bracket:
        ba, bb, blab = bracket
        xa, xb = tx(ba), tx(bb)
        p.append(f'<div style="position:absolute;left:{xa:.0f}px;width:{xb - xa:.0f}px;top:{y_trk - 6}px;height:{h_trk + 12}px;'
                 f'border:2px solid {C["ink"]};border-radius:6px" title="{e(blab)}"></div>')
    # background tasks: thin line under the track
    for (a, b, name) in bg_tasks:
        xa, xb = tx(a), tx(b)
        p.append(f'<div class="bg" title="{e(name)}" style="position:absolute;left:{xa:.0f}px;width:{xb - xa:.0f}px;top:{y_bg}px;height:3px;'
                 f'border-radius:2px;background:{P["bgtask"]}"></div>')
    # marks: what this page points at (e.g. the edits to one file), ink ticks under the track
    for (ta, label) in marks:
        xm = tx(ta)
        if xm is None:
            continue
        p.append(f'<div title="{e(label)}" style="position:absolute;left:{xm - 1:.0f}px;top:{y_trk + h_trk + 2}px;width:3px;height:9px;'
                 f'border-radius:1px;background:{C["ink"]}"></div>')
    # gaps: cut, with a break mark and the time away
    for i, t in enumerate(turns[:-1]):
        nxt = turns[i + 1]
        if nxt['start'] - t['end'] > 300:
            gx = pos[i][0] + pos[i][1]
            txt = f'离开 {short_gap(nxt["start"] - t["end"])}' if gap_px > 60 else short_gap(nxt['start'] - t['end'])
            p.append(f'<div style="position:absolute;left:{gx + 8}px;top:{y_trk + h_trk // 2}px;width:{gap_px - 16}px;'
                     f'border-top:1.5px dotted {C["line2"]}"></div>')
            p.append(f'<div style="position:absolute;left:{gx}px;top:{y_trk + 1}px;width:{gap_px}px;text-align:center;'
                     f'font-size:12px;line-height:20px;color:{C["faint"]};white-space:nowrap"><span style="background:{C["bg"]};padding:0 4px">{txt}</span></div>')
    # clock times under the track, never touching
    last = -999
    for (px, w), t in zip(pos, turns):
        if px - last > 64 and px < legend_left - 60:
            last = px
            p.append(f'<div style="position:absolute;left:{px}px;top:{y_ax}px;font-size:13px;color:{C["faint"]}">{tick_fmt(t) if tick_fmt else hm(t["start"])}</div>')
    if not legend:
        p.append(f'<div style="position:absolute;right:24px;top:{y_ax}px;font-size:13px;color:{C["faint"]}">{hm(turns[-1]["end"])}</div>')
    return (f'<div class="strip" style="position:relative;height:{H}px;border-bottom:1px solid {C["line"]};margin-top:6px">'
            + ''.join(p) + '</div>'), H + 6 + 1
