"""Look-compare: the same long turn in the v0.2 look, the v0.3 light look and the v0.3 dark look.
Top row: whole screens scaled down (density at a glance). Bottom row: the same region at 1:1."""
import importlib, os, sys
from look import *
import convo

sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
old = importlib.import_module('longturn')   # re-writes LongTurn-gpui.dc.html unchanged; we only need its markup

set_theme(False)
new_light = screen(convo.build())
set_theme(True)
new_dark = screen(convo.build())
set_theme(False)

SCALE = 0.31
SW, SH = int(1440 * SCALE), int(900 * SCALE)
CW, CH = 446, 420


def scaled(markup):
    return (f'<div style="width: {SW}px; height: {SH}px; overflow: hidden; border-radius: 8px; border: 1px solid {C.line}">'
            f'<div style="width: 1440px; height: 900px; transform: scale({SCALE}); transform-origin: 0 0">{markup}</div></div>')


def crop(markup, x, y):
    return (f'<div style="width: {CW}px; height: {CH}px; overflow: hidden; border-radius: 8px; border: 1px solid {C.line}; position: relative">'
            f'<div style="position: absolute; left: {-x}px; top: {-y}px; width: 1440px; height: 900px">{markup}</div></div>')


cols = [
    ('v0.2（现在的样稿）', old.body, 330, 150),
    ('v0.3 浅色', new_light, 520, 250),
    ('v0.3 深色', new_dark, 520, 250),
]
col_html = ''.join(
    f'<div style="display: flex; flex-direction: column; gap: 14px">'
    f'<h2 style="margin: 0; font-size: 17px; font-weight: 600">{t}</h2>{scaled(m)}{crop(m, x, y)}</div>'
    for t, m, x, y in cols)

body = f'''<div style="padding: 48px 56px; display: flex; flex-direction: column; gap: 28px">
<h1 style="margin: 0; font-size: 26px; font-weight: 600">同一个长回合，三种样子</h1>
<div style="display: flex; gap: 28px; align-items: flex-start">{col_html}</div>
</div>'''

write('Look-compare.dc.html', page('样式对比', body, 1500, 960))
