"""v4 look: one place for colours and shared pieces (desktop mocks; tui.py mirrors DARK).

Colour language (approved 12-21):
- blue  = the model is working, teal = a tool is running (hatched teal: a subagent), red = a
  check that did not pass (always with a ✗ or text too); these three are data colours, validated
  with the dataviz validator on both surfaces;
- ink   = selection / where you are (no accent blue for selection any more: blue means the model);
- greys = tracks, removed lines, time away; a diff's added lines are dark grey bars / a warm tint,
  never blue or green (green would sit next to teal).
Budget (03 §12.1): body 15px/1.6, rows >= 44px, small text 13px, spacing over boxes.
"""
import html

e = html.escape

LIGHT = dict(bg='#FAF9F7', side='#F2F0EC', card='#FFFFFF', sel='#ECEAE5', line='#E6E2DB', line2='#D3CDC3',
             ink='#1D1C1A', muted='#57534C', faint='#6F6A62', bad='#B23A25', bad_soft='#FBECE8', code='#F3F1ED',
             away='#ECE8E1', track='#ECE8E1',
             model='#2f6fd6', tool='#00917a', tool2='#7cc4b4', fail='#c8402a', bgtask='#7fb8ab',
             add_bar='#57534C', del_bar='#D3CDC3', add_bg='#F1ECE0', del_bg='#F3F1ED')
DARK = dict(bg='#17181B', side='#1C1D21', card='#1F2125', sel='#2A2C31', line='#2B2D33', line2='#3A3D45',
            ink='#E9E7E2', muted='#B0ACA4', faint='#99948C', bad='#F2907B', bad_soft='#352220', code='#24262B',
            away='#25272C', track='#25272C',
            model='#4a90ee', tool='#1aa88c', tool2='#2f6f62', fail='#f0705e', bgtask='#3f7f72',
            add_bar='#B0ACA4', del_bar='#3A3D45', add_bg='#2A2A24', del_bg='#202226')
C = dict(LIGHT)

SANS = "'Source Han Sans SC', 'Noto Sans CJK SC', sans-serif"
MONO = "'Source Han Mono SC', 'Noto Sans Mono CJK SC', monospace"


def set_theme(dark=False):
    C.clear()
    C.update(DARK if dark else LIGHT)


def is_dark():
    return C['bg'] == DARK['bg']


def hatch(col=None):
    col = col or C['tool']
    return f'repeating-linear-gradient(135deg,{col} 0 3px,{C["bg"]} 3px 5px)'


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


def page(W, H, body):
    return f'''<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><style>{css()}</style></head>
<body style="width:{W}px;height:{H}px;overflow:hidden">{body}</body></html>'''


def mix(rounds, width, height=8, span=None, gap=2, radius=3, sel=None):
    """A duration bar in the strip's language: one piece per round, the model's share in blue then
    the tools' in teal (hatched for a subagent), a red end where a check did not pass.
    rounds: [(start, end, summary, verify, steps)]; span: (t0, t1) to place them on an axis,
    else they are packed left to right. sel: index of a round drawn with an ink ring."""
    if not rounds:
        return ''
    t0 = span[0] if span else rounds[0][0]
    t1 = span[1] if span else rounds[-1][1]
    k = width / max(t1 - t0, 1)
    out = []
    for i, (rs, re_, summary, verify, steps) in enumerate(rounds):
        L = (rs - t0) * k
        w = max((re_ - rs) * k - gap, 2)
        bad = bool(verify and verify.startswith('✗'))
        m = 0.56
        tool_bg = hatch() if '子代理' in summary else C['tool']
        parts = f'<span style="flex:none;width:{m * 100:.0f}%;background:{C["model"]}"></span>'
        if bad:
            parts += (f'<span style="flex:none;width:{(1 - m) * 65:.0f}%;background:{tool_bg}"></span>'
                      f'<span style="flex:1;background:{C["fail"]}"></span>')
        else:
            parts += f'<span style="flex:1;background:{tool_bg}"></span>'
        ring = f'box-shadow:0 0 0 2px {C["bg"]},0 0 0 3.5px {C["ink"]};' if sel == i else ''
        out.append(f'<span style="position:absolute;left:{L:.1f}px;width:{w:.1f}px;top:0;height:{height}px;display:flex;'
                   f'border-radius:{radius}px;overflow:hidden;{ring}">{parts}</span>')
    return (f'<span style="position:relative;display:inline-block;flex:none;width:{width}px;height:{height}px;'
            f'vertical-align:middle">{"".join(out)}</span>')


def topbar(left, tabs=(), active=None, right=''):
    t = ''.join(
        f'<span style="padding:0 2px;height:56px;display:flex;align-items:center;'
        f'{"color:"+C["ink"]+";font-weight:600;box-shadow:inset 0 -2px 0 "+C["ink"] if x == active else "color:"+C["muted"]}">{x}</span>'
        for x in tabs)
    return f'''<div style="height:56px;display:flex;align-items:center;padding:0 24px;gap:18px;border-bottom:1px solid {C["line"]}">
{left}<span style="flex:1"></span>{right}<div style="display:flex;gap:28px">{t}</div></div>'''
