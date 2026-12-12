"""TrajScope v0.3 look: calm, roomy, light by default (dark via set_theme(True)).

Density budget (03 §12.1):
- body 15px / 1.6, rows >= 44px, titles 20-24px;
- a row shows a title and at most one fact;
- separate with space and hairlines, not boxes; at most two nesting levels;
- one accent (selection, links, focus) and one failure colour; success is plain text;
- nothing explains the mockup inside the UI; when it doesn't fit, show less.
"""
import html, os

ROOT = os.path.join(os.path.dirname(__file__), '..', '..', 'canvas')
e = html.escape

LIGHT = dict(bg='#FAF9F7', side='#F2F0EC', card='#FFFFFF', sel='#E9EEF8', line='#E6E2DB', line2='#D3CDC3',
             ink='#1D1C1A', muted='#57534C', faint='#6F6A62', accent='#2D59B5', accent_hover='#234894',
             bad='#B23A25', bad_soft='#FBECE8', code='#F3F1ED', scrim='rgba(29,28,26,0.28)')
DARK = dict(bg='#17181B', side='#1C1D21', card='#212328', sel='#252E40', line='#2B2D33', line2='#3A3D45',
            ink='#E9E7E2', muted='#B0ACA4', faint='#99948C', accent='#93B2F2', accent_hover='#B5CBF6',
            bad='#F2907B', bad_soft='#352220', code='#1F2125', scrim='rgba(0,0,0,0.5)')


class _C(dict):
    __getattr__ = dict.__getitem__


C = _C(LIGHT)


def set_theme(dark=False):
    C.clear()
    C.update(DARK if dark else LIGHT)


SANS = "Inter, 'Noto Sans SC', 'PingFang SC', system-ui, sans-serif"
MONO = "'JetBrains Mono', 'Noto Sans SC', ui-monospace, monospace"
FONTS = ('<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600'
         '&amp;family=JetBrains+Mono:wght@400;500&amp;family=Noto+Sans+SC:wght@400;500;600&amp;display=swap">')


def screen(body, h=900):
    return (f'<div style="min-height: {h}px; height: {h}px; display: flex; flex-direction: column; background: {C.bg}; color: {C.ink}; '
            f'font-family: {SANS}; font-size: 15px; line-height: 1.6; overflow: hidden">{body}</div>')


def page(title, body, w=1440, h=900, extra_css=''):
    return f'''<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<title>{e(title)}</title>
<script src="./support.js"></script>
</head>
<body>
<x-dc>
<helmet>
{FONTS}
<style>
body{{margin:0;background:{C.bg}}}
a{{color:{C.accent};text-decoration:none}}a:hover{{color:{C.accent_hover}}}
button{{font:inherit;cursor:pointer}}
input{{font:inherit}}
{extra_css}
</style>
</helmet>
{screen(body, h)}
</x-dc>
<script type="text/x-dc" data-dc-script data-props='{{"$preview":{{"width":{w},"height":{h}}}}}'>
class Component extends DCLogic {{
renderVals() {{
return {{}};
}}
}}
</script>
</body>
</html>
'''


def write(name, text):
    p = os.path.join(ROOT, name)
    with open(p, 'w', encoding='utf-8') as f:
        f.write(text)
    print(name, len(text.encode()), 'bytes')


# ---------- small pieces ----------

def icon(kind, size=18, color=None):
    color = color or C.muted
    paths = {
        'back': '<path d="M15 18l-6-6 6-6"/>',
        'chev': '<path d="M9 6l6 6-6 6"/>',
        'down': '<path d="M6 9l6 6 6-6"/>',
        'search': '<circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/>',
        'plus': '<path d="M12 5v14M5 12h14"/>',
        'close': '<path d="M6 6l12 12M18 6L6 18"/>',
        'home': '<path d="M4 11l8-7 8 7v9h-5v-6H9v6H4z"/>',
        'list': '<path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01"/>',
        'data': '<ellipse cx="12" cy="6" rx="7" ry="3"/><path d="M5 6v12c0 1.7 3.1 3 7 3s7-1.3 7-3V6M5 12c0 1.7 3.1 3 7 3s7-1.3 7-3"/>',
        'chart': '<path d="M4 20V10M10 20V4M16 20v-7M22 20H2"/>',
        'gear': '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1"/>',
        'ask': '<path d="M4 5h16v11H9l-5 4z"/>',
        'dot': '',
        'download': '<path d="M12 4v11M7 10l5 5 5-5M5 20h14"/>',
        'check': '<path d="M5 12l5 5 9-10"/>',
        'x': '<path d="M7 7l10 10M17 7L7 17"/>',
        'filter': '<path d="M4 5h16l-6 8v6l-4-2v-4z"/>',
        'external': '<path d="M14 4h6v6M20 4l-9 9M18 14v6H4V6h6"/>',
    }
    return (f'<svg aria-hidden="true" width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="{color}" '
            f'stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" style="flex: none">{paths[kind]}</svg>')


def dot(color=None, size=7):
    return (f'<span aria-hidden="true" style="flex: none; width: {size}px; height: {size}px; border-radius: 50%; '
            f'background: {color or C.bad}; display: inline-block"></span>')


def fail(text):
    return f'<span style="color: {C.bad}">{text}</span>'


def faint(text, size=13):
    return f'<span style="color: {C.faint}; font-size: {size}px">{text}</span>'


def muted(text, size=14):
    return f'<span style="color: {C.muted}; font-size: {size}px">{text}</span>'


def mono(text, size=13.5, color=None):
    return f'<code style="font-family: {MONO}; font-size: {size}px; color: {color or C.ink}">{text}</code>'


def kbd(k):
    return (f'<kbd style="font-family: {MONO}; font-size: 12px; color: {C.muted}; border: 1px solid {C.line2}; '
            f'border-bottom-width: 2px; border-radius: 5px; padding: 0 5px; line-height: 18px">{k}</kbd>')


def button(text, primary=False, href=None, small=False):
    pad = '6px 12px' if small else '9px 16px'
    if primary:
        st = f'background: {C.ink}; color: {C.bg}; border: 1px solid {C.ink}'
    else:
        st = f'background: transparent; color: {C.ink}; border: 1px solid {C.line2}'
    css = f'{st}; border-radius: 8px; padding: {pad}; font-size: 14px; font-weight: 500; line-height: 20px; display: inline-flex; align-items: center; gap: 8px; white-space: nowrap'
    if href:
        return f'<a href="{href}" style="{css}; text-decoration: none">{text}</a>'
    return f'<button style="{css}">{text}</button>'


def icon_button(kind, label, href=None):
    css = (f'width: 36px; height: 36px; display: inline-flex; align-items: center; justify-content: center; '
           f'border-radius: 8px; border: none; background: transparent')
    if href:
        return f'<a href="{href}" aria-label="{label}" style="{css}">{icon(kind)}</a>'
    return f'<button aria-label="{label}" style="{css}">{icon(kind)}</button>'


def label(text):
    """Section label: small, muted, sentence case."""
    return f'<h2 style="margin: 0; font-size: 13px; font-weight: 500; color: {C.faint}; letter-spacing: 0">{text}</h2>'


def model_block(inner, model='claude-sonnet-5.5'):
    """Model-written content: dashed outline + plain label; no extra hue."""
    return (f'<section aria-label="模型写的" style="border: 1px dashed {C.line2}; border-radius: 10px; padding: 14px 18px; '
            f'display: flex; flex-direction: column; gap: 8px">'
            f'<div style="font-size: 12.5px; color: {C.faint}">模型写的 · {model}</div>{inner}</section>')


def cite(*steps, href=None):
    t = '、'.join(str(s) for s in steps)
    return f'<a href="{href or "#"}" style="font-size: 13px; white-space: nowrap">第 {t} 步</a>'


# ---------- app shell ----------

NAV = [('home', '主页', 'Home.dc.html'), ('list', '会话', 'Sessions.dc.html'), ('data', '数据集', 'Data-tasks.dc.html'),
       ('chart', '统计', 'Stats.dc.html')]


def app_shell(active, content, title_bar=''):
    items = []
    for ic, name, href in NAV:
        on = name == active
        items.append(
            f'<a href="{href}" style="display: flex; align-items: center; gap: 12px; height: 40px; padding: 0 12px; border-radius: 8px; '
            f'background: {C.sel if on else "transparent"}; color: {C.ink if on else C.muted}; font-weight: {500 if on else 400}; text-decoration: none">'
            f'{icon(ic, 18, C.ink if on else C.faint)}{name}</a>')
    nav = ''.join(items)
    st = active == '设置'
    return f'''<div style="flex: 1; display: flex; min-height: 0">
<nav aria-label="主导航" style="flex: none; width: 220px; background: {C.side}; display: flex; flex-direction: column; padding: 20px 12px; gap: 4px">
<div style="display: flex; align-items: baseline; gap: 8px; padding: 0 12px 20px"><span style="font-size: 16px; font-weight: 600">TrajScope</span><span style="font-size: 13px; color: {C.faint}">轨迹镜</span></div>
{nav}
<div style="flex: 1"></div>
<a href="Settings.dc.html" style="display: flex; align-items: center; gap: 12px; height: 40px; padding: 0 12px; border-radius: 8px; background: {C.sel if st else "transparent"}; color: {C.ink if st else C.muted}; text-decoration: none">{icon("gear", 18, C.faint)}设置</a>
</nav>
<main style="flex: 1; min-width: 0; display: flex; flex-direction: column; overflow: hidden">
{title_bar}
{content}
</main>
</div>'''


TABS = [('概览', 'Read-overview.dc.html'), ('对话', 'Read-convo.dc.html'), ('改动', 'Read-changes.dc.html'),
        ('时间线', 'Read-timeline.dc.html'), ('原文', 'Read-raw.dc.html')]


def reader_bar(title, crumb, tab, back='Home.dc.html', right_extra=''):
    tabs = ''.join(
        f'<a href="{h}" style="height: 56px; display: inline-flex; align-items: center; color: {C.ink if t == tab else C.muted}; '
        f'font-weight: {500 if t == tab else 400}; border-bottom: 2px solid {C.ink if t == tab else "transparent"}; box-sizing: border-box; text-decoration: none">{t}</a>'
        for t, h in TABS)
    return f'''<header style="flex: none; height: 56px; display: flex; align-items: center; gap: 12px; padding: 0 20px 0 12px; border-bottom: 1px solid {C.line}">
{icon_button("back", "返回", back)}
<div style="display: flex; align-items: baseline; gap: 10px; min-width: 0; flex: 1">
<span style="color: {C.faint}; font-size: 13px; white-space: nowrap">{crumb}</span>
<h1 style="margin: 0; font-size: 16px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{title}</h1>
</div>
<nav aria-label="视图" style="display: flex; gap: 28px; align-self: stretch">{tabs}</nav>
<div style="display: flex; align-items: center; gap: 4px; margin-left: 16px">{icon_button("search", "在这条会话里搜索")}{right_extra or icon_button("ask", "问这条会话", "Ask-send.dc.html")}</div>
</header>'''


def reader_shell(title, crumb, tab, outline, center, detail=None, back='Home.dc.html', right_extra=''):
    det = ''
    if detail:
        det = (f'<aside aria-label="步骤详情" style="flex: none; width: 440px; border-left: 1px solid {C.line}; background: {C.card}; '
               f'display: flex; flex-direction: column; overflow: hidden">{detail}</aside>')
    return f'''{reader_bar(title, crumb, tab, back, right_extra)}
<div style="flex: 1; display: flex; min-height: 0">
<nav aria-label="目录" style="flex: none; width: 264px; background: {C.side}; display: flex; flex-direction: column; overflow: hidden">{outline}</nav>
<main style="flex: 1; min-width: 0; overflow: hidden; display: flex; justify-content: center">
<div style="width: 100%; max-width: 760px; padding: 36px 40px; box-sizing: border-box; display: flex; flex-direction: column; gap: 20px">{center}</div>
</main>
{det}
</div>'''


def outline_turns(turns, selected, moments=5, foot=True):
    """turns: list of (num, title, sub, failed:bool, children:list[(label, href|None, selected)])"""
    out = [f'<a href="#" style="display: flex; align-items: center; justify-content: space-between; margin: 16px 12px 8px; padding: 10px 12px; '
           f'border-radius: 8px; color: {C.ink}; text-decoration: none; background: {C.card}; border: 1px solid {C.line}">'
           f'<span style="display: flex; align-items: center; gap: 10px">{dot()}值得看的地方 {moments} 处</span>'
           f'<span style="display: flex; gap: 4px">{kbd("n")}{kbd("p")}</span></a>',
           f'<div style="padding: 8px 24px 4px">{label("回合")}</div>']
    for num, title, sub, failed, children in turns:
        on = num == selected
        mark = f'<span style="flex: none; margin-left: auto; padding-left: 8px; display: inline-flex; align-items: center; height: 24px">{dot()}</span>' if failed else ''
        out.append(
            f'<a href="#" style="display: flex; gap: 12px; margin: 0 12px; padding: 10px 12px; border-radius: 8px; text-decoration: none; '
            f'background: {C.sel if on else "transparent"}; color: {C.ink}">'
            f'<span style="flex: none; width: 16px; color: {C.faint}; font-size: 13px; line-height: 24px; text-align: right">{num}</span>'
            f'<span style="flex: 1; display: flex; flex-direction: column; min-width: 0">'
            f'<span style="font-weight: {500 if on else 400}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{title}</span>'
            f'<span style="font-size: 13px; color: {C.faint}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{sub}</span></span>{mark}</a>')
        if on and children:
            for lab, href, sel in children:
                out.append(
                    f'<a href="{href or "#"}" style="display: block; margin: 0 12px 0 52px; padding: 5px 12px; border-radius: 6px; font-size: 13.5px; '
                    f'color: {C.ink if sel else C.muted}; background: {C.sel if sel else "transparent"}; text-decoration: none; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{lab}</a>')
    out.append('<div style="flex: 1"></div>')
    if foot:
        out.append(f'<div style="padding: 14px 24px; font-size: 12.5px; color: {C.faint}; display: flex; align-items: center; gap: 6px">{kbd("?")} 全部快捷键</div>')
    return ''.join(out)


def table(cls, head, rows, widths, extra=''):
    """Plain <table> per the canvas tables rules. head: list[str]; rows: list[list[str]]; widths: list[%]."""
    th = ''.join(f'<th scope="col" style="width: {w}%; text-align: {"right" if i and head[i].endswith("→") else "left"}">{h.rstrip("→")}</th>'
                 for i, (h, w) in enumerate(zip(head, widths)))
    body = ''.join('<tr>' + ''.join(c for c in r) + '</tr>' for r in rows)
    return f'<table class="{cls}" style="width: 100%"{extra}><thead><tr>{th}</tr></thead><tbody>{body}</tbody></table>'


def table_css(cls):
    return (f'.{cls}{{border-collapse:separate;border-spacing:0;overflow:clip;font-size:14.5px}}'
            f'.{cls} th{{font-weight:500;font-size:13px;color:{C.faint};padding:10px 14px;border-bottom:1px solid {C.line}}}'
            f'.{cls} td{{padding:13px 14px;border-bottom:1px solid {C.line};vertical-align:middle}}'
            f'.{cls} tbody tr:last-child td{{border-bottom:none}}')


# ---------- page body conventions (app screens) ----------

def content(inner, max_w=1080, gap=36):
    """Main area of an app screen: centred column, generous padding."""
    return (f'<div style="flex: 1; min-height: 0; overflow: hidden; display: flex; justify-content: center">'
            f'<div style="width: 100%; max-width: {max_w}px; padding: 40px 56px; box-sizing: border-box; display: flex; flex-direction: column; gap: {gap}px">'
            f'{inner}</div></div>')


def page_title(text, sub='', right=''):
    s = f'<p style="margin: 4px 0 0; color: {C.muted}">{sub}</p>' if sub else ''
    return (f'<div style="display: flex; align-items: flex-end; gap: 16px">'
            f'<div style="flex: 1; min-width: 0"><h1 style="margin: 0; font-size: 24px; font-weight: 600; line-height: 1.3">{text}</h1>{s}</div>'
            f'{right}</div>')


def search_box(placeholder, value='', big=False):
    h = 48 if big else 40
    v = f' value="{value}"' if value else ''
    return (f'<label style="display: flex; align-items: center; gap: 10px; height: {h}px; padding: 0 14px; border: 1px solid {C.line2}; '
            f'border-radius: 10px; background: {C.card}">{icon("search", 18, C.faint)}'
            f'<input aria-label="{placeholder}" placeholder="{placeholder}"{v} style="flex: 1; min-width: 0; border: none; outline: none; background: transparent; '
            f'color: {C.ink}; font-size: {16 if big else 15}px">{kbd("/")}</label>')


def list_row(title, sub='', right='', href='#', lead='', mark=''):
    """Two-line list row: title (+ one fact below), right-aligned time or number, optional red mark."""
    s = f'<span style="font-size: 13.5px; color: {C.faint}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{sub}</span>' if sub else ''
    m = f'<span style="flex: none; display: inline-flex">{mark}</span>' if mark else ''
    return (f'<a href="{href}" style="display: flex; align-items: center; gap: 14px; min-height: 56px; padding: 8px 0; '
            f'border-bottom: 1px solid {C.line}; color: {C.ink}; text-decoration: none">{lead}'
            f'<span style="flex: 1; min-width: 0; display: flex; flex-direction: column">'
            f'<span style="white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{title}</span>{s}</span>'
            f'{m}<span style="flex: none; color: {C.faint}; font-size: 13.5px">{right}</span></a>')


def overlay(under, dialog, width=560):
    """A modal dialog over a dimmed screen. `under` is a full screen body (as passed to page())."""
    return (f'<div style="position: relative; flex: 1; display: flex; flex-direction: column; min-height: 0">{under}'
            f'<div style="position: absolute; inset: 0; background: {C.scrim}; display: flex; align-items: center; justify-content: center">'
            f'<section role="dialog" aria-modal="true" style="width: {width}px; max-width: calc(100% - 48px); background: {C.card}; border-radius: 14px; '
            f'box-shadow: 0 20px 60px rgba(0,0,0,0.18); padding: 28px 32px; box-sizing: border-box; display: flex; flex-direction: column; gap: 20px">'
            f'{dialog}</section></div></div>')
