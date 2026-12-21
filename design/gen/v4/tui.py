"""v4 terminal reader mock on the real cell grid (deepin-terminal maximized at 1920x1080: 213 x 49, measured with tput).

CJK takes two cells. Proposal: at true colour / 256 the app paints its own colours. deepin-terminal
reports truecolor but does not answer the background query, so today the app falls back to the
terminal's own colours (all green there). Mocked here: the dark set with its own background.
python3 design/gen/v4/tui.py OUTDIR -> OUTDIR/tui-convo.html
"""
import html
import os
import sys
import unicodedata

sys.path.insert(0, os.path.dirname(__file__))
from data import HIGHLIGHTS, MODEL_TEXT, ROUND2_STEPS, TEST_OUT, TURNS, dur, hm

COLS, ROWS = 213, 49
TERM_BG = '#17181B'  # the dark theme's own background: deepin-terminal does not report its colour
P = dict(model='#4a90ee', tool='#1aa88c', model_d='#2B3E5C', tool_d='#1E453D', ink='#E9E7E2', muted='#B0ACA4', faint='#8A857D', bad='#F0705E', sel='#2E2F33',
         band='#2C313C', line='#3A3D45', code='#2E2E2E', bar='#6A655E')


def cw(s):
    return sum(2 if unicodedata.east_asian_width(c) in 'WF' else 1 for c in s)


def fit(s, n):
    out, w = '', 0
    for c in s:
        d = cw(c)
        if w + d > n:
            if out and n > 0:
                while cw(out) > n - 1:
                    out = out[:-1]
                out += '…'
                w = cw(out)
            break
        out += c
        w += d
    return out + ' ' * (n - cw(out))


class Grid:
    def __init__(self):
        self.cells = [[(' ', P['ink'], None, False) for _ in range(COLS)] for _ in range(ROWS)]

    def put(self, r, c, s, fg='ink', bg=None, bold=False):
        fg = P.get(fg, fg)
        bg = P.get(bg, bg) if bg else None
        for ch in s:
            if c >= COLS:
                break
            d = cw(ch)
            self.cells[r][c] = (ch, fg, bg, bold)
            if d == 2 and c + 1 < COLS:
                self.cells[r][c + 1] = ('', fg, bg, bold)
            c += d
        return c

    def fill_bg(self, r, c0, c1, bg):
        bg = P.get(bg, bg)
        for c in range(c0, min(c1, COLS)):
            ch, fg, _, b = self.cells[r][c]
            self.cells[r][c] = (ch, fg, bg, b)

    def html(self):
        rows = []
        for row in self.cells:
            spans = []
            for ch, fg, bg, b in row:
                if ch == '':
                    continue
                w = 2 if cw(ch) == 2 else 1
                st = f'color:{fg};width:{w * 9}px;' + (f'background:{bg};' if bg else '') + ('font-weight:700;' if b else '')
                spans.append(f'<span style="{st}">{html.escape(ch)}</span>')
            rows.append('<div class="r">' + ''.join(spans) + '</div>')
        return ''.join(rows)


def head(g, page='对话', focus_turn=2, marks=(), legend=True):
    """Rows 0-5: where you are, the pages, the one-row strip."""
    # row 0: where am I + pages
    c = g.put(0, 1, '‹ 主页', 'faint')
    c = g.put(0, c + 3, 'shop-api', 'faint')
    c = g.put(0, c + 2, '把配置加载改成分层的', 'ink', bold=True)
    g.put(0, c + 2, 'Claude Code · 12月12日 18:02–19:01', 'faint')
    x = COLS - 30
    for t in ['概览', '对话', '改动', '原文']:
        if t == page:
            g.put(0, x, f' {t} ', 'ink', 'sel', bold=True)
        else:
            g.put(0, x, f' {t} ', 'muted')
        x += 7
    # strip: one row of cells. ▆ in the model / tool colour per round (model share first), red end for a
    # check that did not pass with ✗ above it; rounds of other turns dim; a gap is cut and written.
    x0, x1 = 1, COLS - 2
    gap = 12
    active = sum(t['end'] - t['start'] for t in TURNS)
    k = (x1 - x0 - gap - 2) / active
    pos, x = [], x0
    for i, t in enumerate(TURNS):
        w = max(int(round((t['end'] - t['start']) * k)), 6)
        pos.append((x, w))
        x += w + (gap if i == 1 else 1)
    for (px, w), t in zip(pos, TURNS):
        focus = t['n'] == focus_turn or focus_turn is None
        lab = f'{t["n"]} {t["prompt"]}'
        g.put(2, px, fit(lab, min(w, 60) - 1), 'ink' if focus else 'faint', bold=focus)
        tk = lambda ta: px + int((ta - t['start']) * k)
        for (rs, re_, summ, v, n) in t['rounds']:
            a, b2 = tk(rs), max(tk(re_) - 1, tk(rs) + 1)
            m = a + max(int((b2 - a) * 0.56), 1)
            dim = not focus
            g.put(3, a, '▆' * (m - a), 'model_d' if dim else 'model')
            sub = '子代理' in summ
            g.put(3, m, ('▞' if sub else '▆') * (b2 - m), 'tool_d' if dim else 'tool')
            if v and v.startswith('✗'):
                g.put(3, b2 - 1, '▆', 'bad')
    # ✗ marks sit under the track (the label row is taken by titles)
    for (px, w), t in zip(pos, TURNS):
        for (rs, re_, summ, v, n) in t['rounds']:
            if v and v.startswith('✗'):
                g.put(4, px + int((re_ - t['start']) * k) - 2, '✗', 'bad')
    gx = pos[1][0] + pos[1][1] + 2
    g.put(3, gx, '离开 35 分', 'faint')
    g.put(4, pos[0][0], hm(TURNS[0]['start']), 'faint')
    g.put(4, pos[2][0], hm(TURNS[2]['start']), 'faint')
    legend_items = [('▆', 'model', '模型在想'), ('▆', 'tool', '跑工具'), ('▞', 'tool', '子代理'), ('▆', 'bad', '没通过')]
    c = COLS - 46
    for ch, col, name in (legend_items if legend else []):
        c = g.put(4, c, ch, col)
        c = g.put(4, c + 1, name, 'faint') + 2
    # marks: what this page points at (edits to one file, the record you are on), ink ▲ under the track
    for ta in marks:
        for (px, w), t in zip(pos, TURNS):
            if t['start'] <= ta <= t['end']:
                g.put(4, px + int((ta - t['start']) * k), '▲', 'ink')
    g.put(5, 0, '─' * COLS, 'line')



def build():
    g = Grid()
    head(g)
    # panes
    L, Cw = 40, 98
    cx = L + 3
    rx = cx + Cw + 3
    for r in range(6, ROWS - 1):
        g.put(r, rx - 2, '│', 'line')
    # left
    r = 7
    g.put(r, 2, f'值得看的地方 {len(HIGHLIGHTS)}', 'faint')
    r += 1
    for i, (kind, text, turn, step, ta) in enumerate(HIGHLIGHTS):
        where = f'第 {step} 步' if step else f'第 {turn} 回合'
        bg = 'sel' if i == 0 else None
        c = g.put(r, 2, kind + ' ', 'bad', bg)
        c = g.put(r, c, fit(text.split(' · ')[-1], L - 2 - c - cw(where) - 1), 'ink', bg)
        g.put(r, L - cw(where), where, 'faint', bg)
        if bg:
            g.fill_bg(r, 1, L + 1, 'sel')
        r += 1
    r += 1
    g.put(r, 2, '回合', 'faint')
    r += 1
    longest = max(t['end'] - t['start'] for t in TURNS)
    for t in TURNS:
        sel = t['n'] == 2
        g.put(r, 2, str(t['n']), 'faint', 'sel' if sel else None)
        g.put(r, 5, fit(t['prompt'], L - 5), 'ink', 'sel' if sel else None, bold=sel)
        bw = max(int((t['end'] - t['start']) / longest * 16), 1)
        c = g.put(r + 1, 5, '━' * bw, 'bar' if not sel else 'ink', 'sel' if sel else None)
        c = g.put(r + 1, c + 1, dur(t['end'] - t['start']), 'faint', 'sel' if sel else None)
        if t['fails']:
            g.put(r + 1, c + 1, '✗' * t['fails'], 'bad', 'sel' if sel else None)
        if sel:
            g.fill_bg(r, 1, L + 1, 'sel')
            g.fill_bg(r + 1, 1, L + 1, 'sel')
        r += 3

    # center
    t = TURNS[1]
    r = 7
    g.put(r, cx, f'第 2 回合 · 你 · {hm(t["start"])}', 'faint')
    r += 1
    g.put(r, cx, fit(t['prompt'], Cw), 'ink', bold=True)
    r += 1
    c = g.put(r, cx, f'做了 {dur(t["end"] - t["start"])} · 8 轮 · 41 步 · ', 'muted')
    c = g.put(r, c, '测试失败 3 次', 'bad')
    g.put(r, c, '，最后通过', 'muted')
    r += 2
    bar_w = 22
    bx = cx + Cw - bar_w - 9
    g.put(r, bx, '18:05', 'faint')
    g.put(r, bx + bar_w - 5, '18:19', 'faint')
    r += 1
    span = t['end'] - t['start']
    for i, (rs, re_, summary, v, n) in enumerate(t['rounds'], 1):
        opened = i == 2
        bad = v and v.startswith('✗')
        if i == 2:
            g.put(r, cx + 8, fit(MODEL_TEXT[(2, 1)], Cw - 8), 'muted')
            r += 1
        c = g.put(r, cx, f'第 {i} 轮', 'faint')
        c = g.put(r, cx + 8, ('▾ ' if opened else '▸ '), 'faint')
        txt_w = bx - c - 2
        vt = f' {v}' if v else ''
        c2 = g.put(r, c, fit(summary, txt_w - cw(vt)), 'ink', bold=opened)
        g.put(r, c + cw(fit(summary, txt_w - cw(vt)).rstrip()), vt, 'bad' if bad else 'muted')
        a = int((rs - t['start']) / span * bar_w)
        b = max(int((re_ - t['start']) / span * bar_w), a + 1)
        g.put(r, bx, '─' * bar_w, 'line')
        g.put(r, bx + a, '━' * (b - a), 'bad' if bad else ('ink' if opened else 'bar'))
        d = dur(re_ - rs)
        g.put(r, cx + Cw - cw(d), d, 'faint')
        r += 1 if opened or i == 1 else 2
        if opened:
            for (sn, kind, title, detail, a_, b_, st) in ROUND2_STEPS:
                sel = sn == 12
                bg = 'sel' if sel else None
                c = g.put(r, cx + 10, f'{sn:>2}', 'faint', bg)
                c = g.put(r, c + 2, fit(kind, 4), 'muted', bg)
                c = g.put(r, c + 1, title, 'ink', bg)
                if detail:
                    g.put(r, c + 1, detail, 'bad' if st == 'fail' else 'faint', bg)
                sa = int((a_ - rs) / (re_ - rs) * bar_w)
                g.put(r, bx + sa, '▪', 'bad' if st == 'fail' else 'tool', bg)
                d = dur(b_ - a_)
                g.put(r, cx + Cw - cw(d), d, 'faint', bg)
                if sel:
                    g.fill_bg(r, cx + 8, cx + Cw, 'sel')
                    g.put(r, cx + 8, '▌', 'ink', 'sel')
                r += 1
            g.put(r, cx + 8, fit(MODEL_TEXT[(2, 2)], Cw - 8), 'muted')
            r += 2
    r += 1
    g.put(r, cx, '回复', 'faint')
    g.put(r + 1, cx, '改好了：新增 layers.rs，三层按 默认值 → 文件 → 环境变量 合并；52 项测试全过。', 'ink')

    # right: the step
    R = COLS - rx - 1
    r = 7
    g.put(r, rx, '第 2 回合 · 第 2 轮 · 第 12 步', 'faint')
    g.put(r, COLS - 20, '‹ 上一步   下一步 ›', 'faint')
    r += 1
    c = g.put(r, rx, '测试 ', 'muted')
    g.put(r, c + 1, 'cargo test -p config', 'ink', bold=True)
    r += 1
    c = g.put(r, rx, '✗ 1 项失败 · 退出码 101', 'bad')
    g.put(r, c, ' · 14 秒 · 18:08:50', 'faint')
    r += 2
    g.put(r, rx, '输出 · 23 行', 'faint')
    g.put(r, COLS - 9, 'c 复制', 'faint')
    r += 1
    for ln in TEST_OUT.split('\n'):
        if r >= 36:
            break
        hot = any(k in ln for k in ('FAILED', 'panicked', 'left:', 'right:', 'assertion'))
        g.put(r, rx, ' ' + fit(ln, R - 2) + ' ', 'bad' if hot else 'muted', 'code')
        r += 1
    r += 1
    g.put(r, rx, '失败前最后一次改这里 · 第 9 步 · src/config/mod.rs +22 −41', 'faint')
    r += 1
    from data import DIFF_BEFORE
    for sign, n, text in DIFF_BEFORE:
        col = {'-': 'faint', '+': 'ink', ' ': 'muted'}[sign]
        g.put(r, rx, ' ' + fit(f'{n:>3} {sign} {text}', R - 2) + ' ', col, 'code')
        r += 1
    r += 1
    g.put(r, rx, '原文 · session.jsonl 第 214 行   o 打开', 'faint')

    # key hints
    hints = [('j/k', '移动'), ('Enter', '展开'), ('[ ]', '回合'), ('n/p', '值得看的地方'), ('1-4', '换页'),
             ('/', '搜索'), ('o', '原文'), ('?', '全部快捷键')]
    c = 1
    for k_, v in hints:
        c = g.put(ROWS - 1, c, k_, 'ink')
        c = g.put(ROWS - 1, c + 1, v, 'faint') + 3
    return g


def doc(g):
    return f'''<!doctype html><html><head><meta charset="utf-8"><style>
body{{margin:0;background:{TERM_BG};width:1920px;height:1003px;overflow:hidden}}
.wrap{{padding:3px 0 0 3px}}
.r{{display:flex;height:20px;line-height:20px;font-family:'Source Han Mono SC',monospace;font-size:16px;white-space:pre}}
.r span{{display:inline-block;text-align:left;overflow:visible}}
</style></head><body><div class="wrap">{g.html()}</div></body></html>'''


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    with open(os.path.join(out, 'tui-convo.html'), 'w', encoding='utf-8') as f:
        f.write(doc(build()))
    print('ok')
