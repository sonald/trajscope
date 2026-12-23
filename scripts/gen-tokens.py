# Generate shared/theme.tokens.json from the v4 look (design/gen/v4/look4.py), so both apps and
# the mockups use the same colours (05 M1-6, design/v4). Layout numbers are from 03 §12 and the
# boards. usage: python3 -I scripts/gen-tokens.py
#
# v4 colour language: blue = the model working, teal = a tool running, red = a check that did
# not pass; selection is ink (accent = ink, kept as a key for older theme files).
import json, os, re, sys

here = os.path.dirname(os.path.abspath(__file__))
src = open(os.path.join(here, '..', 'design', 'gen', 'v4', 'look4.py'), encoding='utf-8').read()

def table(name):
    m = re.search(name + r' = dict\((.*?)\)\n', src, re.S)
    return dict(re.findall(r"(\w+)='([^']*)'", m.group(1)))

def block(name, scrim):
    t = table(name)
    # Older keys the apps and theme files still use: selection and links are ink in v4.
    t.setdefault('accent', t['ink'])
    t.setdefault('accent_hover', t['muted'])
    t.setdefault('scrim', scrim)
    return t

out = {
    'source': 'design/gen/v4/look4.py',
    'light': block('LIGHT', 'rgba(29,28,26,0.28)'),
    'dark': block('DARK', 'rgba(0,0,0,0.5)'),
    'type': {'body': 15, 'line_height': 1.6, 'small': 13, 'title': 20, 'heading': 24, 'mono': 13.5},
    'layout': {'top_bar': 56, 'outline': 306, 'body_max': 900, 'detail': 640, 'row_min': 44, 'gutter': 24},
    'fonts': {'sans': ['Inter', 'Source Han Sans SC', 'Noto Sans CJK SC', 'Noto Sans SC'],
              'mono': ['JetBrains Mono', 'Source Han Mono SC', 'Source Han Sans SC', 'Noto Sans Mono CJK SC', 'DejaVu Sans Mono']},
}
assert set(out['light']) == set(out['dark']), 'light and dark must have the same keys'
path = os.path.join(here, '..', 'shared', 'theme.tokens.json')
with open(path, 'w', encoding='utf-8') as f:
    json.dump(out, f, ensure_ascii=False, indent=2)
    f.write('\n')
print(path, len(out['light']), 'colours')
