"""Shared tokens and helpers for TrajScope v0.2 artboards (static .dc.html markup)."""
import html, os

ROOT = os.path.join(os.path.dirname(__file__), '..', 'canvas')

# palette (dark desktop app)
BG = '#0F1115'      # window ground
PANEL = '#14171C'   # side panels
RAISED = '#1B1F26'  # cards / selected rows
LINE = '#272C35'    # borders
INK = '#E6E8EB'
MUTED = '#A3AAB4'
FAINT = '#8A919C'
ACCENT = '#7AA7FF'  # selection / focus
ACCENT_BG = '#1C2840'
OK = '#62D394'
BAD = '#FF8A80'
BAD_BG = '#2B1A1C'
HUMAN = '#F2A65A'   # human intervention (interrupt / correction)
HUMAN_BG = '#2A2117'
SYS = '#C9A6FF'

SANS = "Inter, 'Noto Sans SC', system-ui, sans-serif"
MONO = "'JetBrains Mono', 'Noto Sans SC', ui-monospace, monospace"
FONTS = ('<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600;700'
         '&amp;family=JetBrains+Mono:wght@400;600&amp;family=Noto+Sans+SC:wght@400;500;700&amp;display=swap">')

e = html.escape


def page(title, body, w, h, extra_css=''):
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
body{{margin:0;background:{BG}}}
a{{color:{ACCENT}}}a:hover{{color:#A9C6FF}}
button{{font:inherit;cursor:pointer}}
{extra_css}
</style>
</helmet>
{body}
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


def tag(text, fg=MUTED, bg=RAISED, mono=False):
    fam = MONO if mono else SANS
    return (f'<span style="display: inline-flex; align-items: center; padding: 1px 7px; border-radius: 4px; '
            f'background: {bg}; color: {fg}; font-family: {fam}; font-size: 12px; line-height: 18px; white-space: nowrap">{text}</span>')
