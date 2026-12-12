"""Read-timeline: the timeline tab. Four lanes (你 / 模型 / 工具 / 子代理) over 10:02-11:31; the 19-minute absence
11:10-11:29 is compressed into a short break. Turn 3 (selected in the outline) gets a faint band; the failing test run
(turn 3, step 38) is selected. Bars are neutral; red only for failed tool runs; accent only for the selection."""
import sys
from look import *
from convo import TITLE, CRUMB, TURNS

TRACK = 960          # px
BREAK = 24           # px for the compressed absence
T0, GAP0, GAP1, T1 = 2, 70, 89, 91   # minutes after 10:00
K = (TRACK - BREAK) / ((GAP0 - T0) + (T1 - GAP1))


def x(t):
    if t <= GAP0:
        return (t - T0) * K
    if t >= GAP1:
        return (GAP0 - T0) * K + BREAK + (t - GAP1) * K
    return (GAP0 - T0) * K + BREAK * (t - GAP0) / (GAP1 - GAP0)


def m(hm):
    h, mm = hm.split(':')
    return (int(h) - 10) * 60 + float(mm)


TURN_SPANS = [('1', '10:02', '10:07'), ('2', '10:09', '10:11'), ('3', '10:14', '10:55'), ('4', '10:58', '11:10'), ('5', '11:29', '11:31')]

MODEL = [('10:02.3', '10:03.4'), ('10:05', '10:06.2'), ('10:09.2', '10:10.8'), ('10:14.2', '10:16'), ('10:18', '10:19.5'),
         ('10:23.2', '10:24.6'), ('10:27.2', '10:28.4'), ('10:30', '10:31.4'), ('10:33.6', '10:34.3'), ('10:35.8', '10:37.5'),
         ('10:38.4', '10:41.5'), ('10:45.2', '10:45.9'), ('10:47.2', '10:49.5'), ('10:55', '10:55.6'), ('10:58.3', '10:59.4'),
         ('11:04.2', '11:06'), ('11:29.2', '11:29.9')]
# (start, end, failed)
TOOLS = [('10:03.5', '10:04.9', 0), ('10:06.3', '10:06.9', 0), ('10:16.1', '10:17.9', 0), ('10:19.6', '10:21', 0), ('10:21.1', '10:23.1', 1),
         ('10:24.7', '10:25.5', 0), ('10:25.6', '10:27.1', 1), ('10:28.5', '10:29.9', 0), ('10:31.67', '10:33.47', 1),
         ('10:34.4', '10:35.7', 1), ('10:41.6', '10:42', 0), ('10:42.1', '10:45.1', 0), ('10:46', '10:47.1', 1), ('10:49.6', '10:50.3', 0),
         ('10:50.4', '10:54.9', 0), ('11:06.1', '11:07.3', 0), ('11:07.4', '11:09.8', 0), ('11:30', '11:30.6', 0)]
SELECTED = '10:31.67'
SUBAGENT = [('10:59.5', '11:04', '查路由写法')]


def mins(s):
    hh, rest = s.split(':')
    return (int(hh) - 10) * 60 + float(rest)


def bar(a, b, color, top=15, h=14, outline=None, title=''):
    l, r = x(mins(a)), x(mins(b))
    w = max(r - l, 3)
    ol = f'; outline: 2px solid {outline}; outline-offset: 2px' if outline else ''
    t = f' title="{title}"' if title else ''
    return f'<span{t} style="position: absolute; left: {l:.1f}px; top: {top}px; width: {w:.1f}px; height: {h}px; border-radius: 3px; background: {color}{ol}"></span>'


def lane(name, total, inner):
    return (f'<div style="display: flex; align-items: center; height: 56px; border-bottom: 1px solid {C.line}">'
            f'<div style="flex: none; width: 120px; display: flex; flex-direction: column; line-height: 1.35">'
            f'<span>{name}</span><span style="font-size: 13px; color: {C.faint}">{total}</span></div>'
            f'<div style="position: relative; width: {TRACK}px; height: 44px">{inner}</div></div>')


def build():
    gx = x(GAP0)
    brk = (f'<span aria-hidden="true" style="position: absolute; left: {gx + 6:.1f}px; top: 0; bottom: 0; width: 12px; '
           f'border-left: 1px dashed {C.line2}; border-right: 1px dashed {C.line2}"></span>')
    # band for turn 3
    b0, b1 = x(m('10:14')), x(m('10:55'))
    band = (f'<div aria-hidden="true" style="position: absolute; left: {120 + b0:.1f}px; top: 0; width: {b1 - b0:.1f}px; bottom: 0; '
            f'background: {C.sel}; opacity: 0.55; border-radius: 6px"></div>')

    you = ''.join(
        f'<span style="position: absolute; left: {x(m(s)) - 1:.1f}px; top: 10px; width: 3px; height: 24px; border-radius: 2px; background: {C.ink}"></span>'
        f'<span style="position: absolute; left: {x(m(s)) + 6:.1f}px; top: 11px; font-size: 13px; color: {C.muted}">{n}</span>'
        for n, s, _ in TURN_SPANS) + brk
    model = ''.join(bar(a, b, C.line2) for a, b in MODEL) + brk
    tools = ''.join(bar(a, b, C.bad if f else C.muted, outline=(C.accent if a == SELECTED else None)) for a, b, f in TOOLS) + brk
    sub = ''.join(bar(a, b, C.muted) + f'<span style="position: absolute; left: {x(mins(b)) + 8:.1f}px; top: 11px; font-size: 13px; color: {C.muted}; white-space: nowrap">{t}</span>'
                  for a, b, t in SUBAGENT) + brk

    ticks = ''
    for hm in ['10:15', '10:30', '10:45', '11:00']:
        ticks += f'<span style="position: absolute; left: {x(m(hm)):.1f}px; top: 0; font-size: 13px; color: {C.faint}; transform: translateX(-50%)">{hm}</span>'
    ticks += f'<span style="position: absolute; left: {x(m("11:10")) - 4:.1f}px; top: 0; font-size: 13px; color: {C.faint}; transform: translateX(-100%)">11:10</span>'
    ticks += f'<span style="position: absolute; left: {x(m("11:29")) + 4:.1f}px; top: 0; font-size: 13px; color: {C.faint}">11:29</span>'
    axis = (f'<div style="display: flex; height: 28px"><div style="flex: none; width: 120px"></div>'
            f'<div style="position: relative; width: {TRACK}px">{ticks}</div></div>')

    lanes = (f'<div style="position: relative; border-top: 1px solid {C.line}">{band}'
             + lane('你', '5 次提问', you)
             + lane('模型', '19 分钟', model)
             + lane('工具', '43 分钟', tools)
             + lane('子代理', '1 个 · 5 分钟', sub)
             + '</div>')

    sel = (f'<div style="display: flex; align-items: baseline; gap: 16px; padding: 16px 20px; border-radius: 10px; background: {C.card}; border: 1px solid {C.line}">'
           f'<span style="color: {C.faint}; font-size: 13.5px; white-space: nowrap">第 3 回合 · 第 38 步</span>'
           f'<span style="flex: 1; min-width: 0">运行测试 {fail("✗ 2 项失败")}<span style="color: {C.muted}"> · 10:31 起，1 分 48 秒</span></span>'
           f'<a href="Read-step.dc.html" style="white-space: nowrap">在对话里看</a></div>')

    head = (f'<div style="display: flex; align-items: baseline; gap: 14px">'
            f'<h2 style="margin: 0; font-size: 20px; font-weight: 600">1 小时 29 分</h2>'
            f'<span style="color: {C.muted}">12月12日 10:02–11:31，离开的 19 分钟已压缩</span></div>')

    center = head + f'<div style="display: flex; flex-direction: column; gap: 6px">{axis}{lanes}</div>' + sel
    return f'''{reader_bar(TITLE, CRUMB, '时间线')}
<div style="flex: 1; display: flex; min-height: 0">
<nav aria-label="目录" style="flex: none; width: 264px; background: {C.side}; display: flex; flex-direction: column; overflow: hidden">{outline_turns(TURNS, '3')}</nav>
<main style="flex: 1; min-width: 0; overflow: hidden; display: flex; justify-content: center">
<div style="width: 100%; max-width: 1176px; padding: 36px 48px; box-sizing: border-box; display: flex; flex-direction: column; gap: 28px">{center}</div>
</main>
</div>'''


if __name__ == '__main__':
    set_theme('--dark' in sys.argv)
    write('Read-timeline.dc.html', page('会话阅读器 · 时间线', build()))
