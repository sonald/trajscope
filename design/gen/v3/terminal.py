"""Terminal boards (05 M4-0): the terminal app's screens as the app draws them, from
design/terminal/*.json (dumped by tui/test/screens.ts on synthetic data). A light terminal,
the v0.3 look: faint secondary text, red only for failures, the cursor in reverse."""
import json, os
from look import *

SRC = os.path.join(os.path.dirname(__file__), '..', '..', 'terminal')
CH, LH = 9.0, 20  # cell width and line height, px

STYLE = {
    '': f'color: {C.ink}',
    'm': f'color: {C.faint}',
    'b': f'color: {C.ink}; font-weight: 600',
    'r': f'color: {C.bad}',
    'a': f'color: {C.accent}',
    's': f'color: {C.ink}; background: {C.sel}',
}


def term(name, title):
    rows = json.load(open(os.path.join(SRC, f'{name}.json'), encoding='utf-8'))
    lines = []
    for runs in rows:
        cells = ''.join(f'<span style="{STYLE[s]}">{e(t)}</span>' for t, s in runs)
        lines.append(f'<div style="height: {LH}px; white-space: pre">{cells or " "}</div>')
    w = int(110 * CH) + 48
    body = (f'<div style="width: {w}px; margin: 40px auto; border: 1px solid {C.line2}; border-radius: 10px; overflow: hidden; background: {C.card}">'
            f'<div style="height: 32px; display: flex; align-items: center; gap: 8px; padding: 0 14px; border-bottom: 1px solid {C.line}; '
            f'color: {C.faint}; font-size: 12.5px">{e(title)}</div>'
            f'<div style="padding: 12px 24px; font-family: {MONO}; font-size: 14.5px; line-height: {LH}px">{"".join(lines)}</div></div>')
    return body


BOARDS = [
    ('Term-sessions', 'sessions', '终端 · 会话（搜索 cargo test）', 'tscope-tui — 会话'),
    ('Term-reader', 'reader', '终端 · 阅读器（对话，打开了一步）', 'tscope-tui — 把配置加载改成分层'),
    ('Term-tasks', 'tasks', '终端 · 题目表', 'tscope-tui — example-lab/swe-fix-rollouts'),
]

if __name__ == '__main__':
    for file, src, title, bar in BOARDS:
        write(f'{file}.dc.html', page(title, term(src, bar), w=1100, h=780))
