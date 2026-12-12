"""Flow-Map: the v0.3 chain from the home page to every feature, as a canvas diagram (separate placed elements)."""
from look import *

W, H = 192, 64
COL = [64, 320, 576, 832, 1088, 1344]
ROW = {1: 176, 2: 320, 3: 464, 4: 608, 5: 752}
STROKE = C.faint
_n = [0]


def card(c, r, text, href=None, sub='', grey=False):
    x, y = COL[c], ROW[r]
    if grey:
        st = f'background: transparent; border: 1px dashed {C.line2}; color: {C.faint}'
    else:
        st = f'background: {C.card}; border: 1px solid {C.line2}; color: {C.ink}'
    inner = text + (f'<br><span style="font-size: 12.5px; color: {C.faint}">{sub}</span>' if sub else '')
    lab = f'<a href="{href}" style="color: inherit; text-decoration: none">{inner}</a>' if href else f'<span>{inner}</span>'
    return (f'<div style="position: absolute; left: {x}px; top: {y}px; width: {W}px; height: {H}px; box-sizing: border-box; padding: 8px; '
            f'display: flex; align-items: center; justify-content: center; text-align: center; font-size: 15px; line-height: 20px; '
            f'border-radius: 10px; {st}">{lab}</div>')


def seg(x1, y1, x2, y2, head=True, name='', dashed=False):
    """One straight segment from (x1,y1) to tip (x2,y2); horizontal or vertical."""
    _n[0] += 1
    i = _n[0]
    dash = '; stroke-dasharray: 6 6' if dashed else ''
    h = 4 if head else 0
    if y1 == y2:
        n = abs(x2 - x1)
        left = min(x1, x2)
        top = y1 - 4
        d = f'M 0 4 L {n - h} 4' if x2 > x1 else f'M {n} 4 L {h} 4'
        w_, h_ = n, 8
    else:
        n = abs(y2 - y1)
        left = x1 - 4
        top = min(y1, y2)
        d = f'M 4 0 L 4 {n - h}' if y2 > y1 else f'M 4 {n} L 4 {h}'
        w_, h_ = 8, n
    a11y = f'role="img" aria-label="{name}"' if name else 'aria-hidden="true"'
    defs = (f'<defs><marker id="dc-arrow-head-filled-{i}" orient="auto" markerWidth="5" markerHeight="5" refX="2" refY="2" overflow="visible">'
            f'<path d="M0 0 L4 2 L0 4 Z" fill="{STROKE}" stroke="none" style="stroke: none; fill: {STROKE}; fill: context-stroke"/></marker></defs>') if head else ''
    me = f' marker-end="url(#dc-arrow-head-filled-{i})"' if head else ''
    return (f'<svg {a11y} width="{w_}" height="{h_}" viewBox="0 0 {w_} {h_}" preserveAspectRatio="none" style="position: absolute; left: {left}px; top: {top}px; '
            f'width: {w_}px; height: {h_}px; overflow: visible; fill: none; stroke: {STROKE}; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round{dash}">'
            f'{defs}<path d="{d}"{me}></path></svg>')


def right(c1, c2, r, name, dashed=False):
    y = ROW[r] + H // 2
    return seg(COL[c1] + W, y, COL[c2] - 1, y, name=name, dashed=dashed)


def down(c, r1, r2, name, dashed=False):
    x = COL[c] + W // 2
    return seg(x, ROW[r1] + H, x, ROW[r2] - 1, name=name, dashed=dashed)


def note(x, y, text, w=60):
    return (f'<div style="position: absolute; left: {x}px; top: {y}px; width: {w}px; text-align: center; font-size: 13px; '
            f'line-height: 16px; color: {C.faint}">{text}</div>')


arrows = [
    # developer line
    seg(COL[1] + W // 2, ROW[3], COL[1] + W // 2, ROW[1] + H // 2, head=False),
    seg(COL[1] + W // 2, ROW[1] + H // 2, COL[2] - 1, ROW[1] + H // 2, name='从主页到会话和搜索'),
    right(2, 3, 1, '从会话到阅读器'),
    right(3, 4, 1, '从阅读器到选中一步'),
    right(4, 5, 1, '从选中一步到原文，按 o'),
    # LLM line
    down(3, 1, 2, '从阅读器到发送前的清单，按 a'),
    right(2, 3, 2, '从设置里的模型到发送前的清单，先填 key'),
    right(3, 4, 2, '从发送前的清单到问这条会话'),
    # researcher line
    right(0, 1, 3, '从第一次打开到主页'),
    right(1, 2, 3, '从主页到打开数据集'),
    right(2, 3, 3, '从打开数据集到题目表'),
    right(3, 4, 3, '从题目表到一道题的采样'),
    right(4, 5, 3, '从一道题的采样到读一条采样'),
    down(1, 3, 4, '从主页到统计'),
    down(3, 3, 4, '从题目表到判定列'),
    down(4, 3, 4, '从一道题的采样到两条对比，还没画', dashed=True),
]

cards = [
    card(2, 1, '会话 · 搜索', 'Sessions.dc.html'),
    card(3, 1, '阅读器', 'Read-convo.dc.html', '概览 · 对话 · 改动 · 时间线'),
    card(4, 1, '选中一步', 'Read-step.dc.html'),
    card(5, 1, '原文', 'Read-raw.dc.html'),
    card(2, 2, '设置 · 模型', 'Settings.dc.html'),
    card(3, 2, '发送前的清单', 'Ask-send.dc.html'),
    card(4, 2, '问这条会话', 'Ask-answer.dc.html'),
    card(0, 3, '第一次打开', 'Home-first.dc.html'),
    card(1, 3, '<b style="font-weight: 600">主页</b>', 'Home.dc.html'),
    card(2, 3, '打开数据集', 'Data-open.dc.html'),
    card(3, 3, '题目表', 'Data-tasks.dc.html'),
    card(4, 3, '一道题的采样', 'Data-group.dc.html'),
    card(5, 3, '读一条采样', 'Data-rollout.dc.html'),
    card(1, 4, '统计', 'Stats.dc.html'),
    card(3, 4, '判定列', 'Data-judge.dc.html'),
    card(4, 4, '两条对比', grey=True),
    card(0, 5, '标注', grey=True),
    card(1, 5, '导出和分享', grey=True),
    card(2, 5, '实时详情', grey=True),
    card(3, 5, '自然语言查询', grey=True),
]

labels = [
    note(COL[4] + W + 2, ROW[1] + H // 2 - 28, '按 o'),
    note(COL[3] + W // 2 + 12, ROW[1] + H + 32, '按 a', w=40),
    note(COL[2] + W + 2, ROW[2] + H // 2 + 12, '先填 key'),
]

title = (f'<div style="position: absolute; left: 64px; top: 64px; font-size: 28px; font-weight: 600; line-height: 36px">从主页开始的链路</div>'
         f'<div style="position: absolute; left: 64px; top: 104px; font-size: 15px; color: {C.muted}">点格子打开对应的画板。虚线是还没画的。</div>'
         f'<div style="position: absolute; left: 64px; top: {ROW[5] - 32}px; font-size: 13px; color: {C.faint}">还没画</div>')

body = (f'<div style="position: relative; width: 1600px; height: 880px; background: {C.bg}; color: {C.ink}; font-family: {SANS}">'
        + title + ''.join(arrows) + ''.join(cards) + ''.join(labels) + '</div>')

# Flow-Map is a diagram, not an app screen: bypass screen()'s flex column wrapper via a plain page shell.
html_ = page('链路图', '', 1600, 880).replace(screen('', 880), body)
write('Flow-Map.dc.html', html_)
