# Generate shared/theme.tokens.json from the v0.3 look (design/gen/v3/look.py), so the desktop
# app and the mockups use the same colours (05 M1-6). Layout numbers are from 03 §12 and the
# v0.3 boards. usage: python3 -I scripts/gen-tokens.py
import json, os, re, sys

here = os.path.dirname(os.path.abspath(__file__))
src = open(os.path.join(here, '..', 'design', 'gen', 'v3', 'look.py'), encoding='utf-8').read()

def table(name):
    m = re.search(name + r' = dict\((.*?)\)\n', src, re.S)
    return dict(re.findall(r"(\w+)='([^']*)'", m.group(1)))

out = {
    'source': 'design/gen/v3/look.py',
    'light': table('LIGHT'),
    'dark': table('DARK'),
    'type': {'body': 15, 'line_height': 1.6, 'small': 13, 'title': 20, 'heading': 24, 'mono': 13.5},
    'layout': {'top_bar': 56, 'outline': 264, 'body_max': 760, 'detail': 440, 'row_min': 44, 'gutter': 24},
    'fonts': {'sans': ['Inter', 'Source Han Sans SC', 'Noto Sans CJK SC', 'Noto Sans SC'],
              'mono': ['JetBrains Mono', 'Source Han Mono SC', 'Source Han Sans SC', 'Noto Sans Mono CJK SC', 'DejaVu Sans Mono']},
}
assert set(out['light']) == set(out['dark']), 'light and dark must have the same keys'
path = os.path.join(here, '..', 'shared', 'theme.tokens.json')
with open(path, 'w', encoding='utf-8') as f:
    json.dump(out, f, ensure_ascii=False, indent=2)
    f.write('\n')
print(path, len(out['light']), 'colours')
