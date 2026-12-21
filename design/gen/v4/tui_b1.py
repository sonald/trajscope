"""Batch B1 terminal boards (213 x 49, dark set with its own background): 改动 and 原文.
python3 tui_b1.py OUTDIR -> tui-changes.html, tui-raw.html
"""
import os
import random
import sys

sys.path.insert(0, os.path.dirname(__file__))
import tui as T
from data import FILE_EDITS, MOD_NET, RAW_LINES, at, hm
from tui import COLS, ROWS, Grid, cw, fit

T.P.update(add_bg='#2A2A24', del_bg='#202226', hatch='#2B2D33')
FILES = [('src/config/', 'layers.rs', 118, 0, 3), ('src/config/', 'mod.rs', 7, 10, 4), ('src/', 'main.rs', 6, 9, 2),
         ('src/', 'env.rs', 12, 7, 2), ('tests/', 'config.rs', 36, 4, 3), ('', 'README.md', 14, 3, 1)]


def hints(g, items, legend=False):
    c = 1
    for k_, v in items:
        c = g.put(ROWS - 1, c, k_, 'ink')
        c = g.put(ROWS - 1, c + 1, v, 'faint') + 3
    if legend:  # the strip's legend moves down here when the strip's own row is taken by marks
        c = COLS - 58
        for ch, col, name in [('▆', 'model', '模型在想'), ('▆', 'tool', '跑工具'), ('▞', 'tool', '子代理'), ('▆', 'bad', '没通过'), ('▲', 'ink', '改了这个文件')]:
            c = g.put(ROWS - 1, c, ch, col)
            c = g.put(ROWS - 1, c + 1, name, 'faint') + 2


def vline(g, x):
    for r in range(6, ROWS - 1):
        g.put(r, x, '│', 'line')


def changes():
    g = Grid()
    T.head(g, '改动', focus_turn=None, legend=False, marks=[t for (_, _, t, *_r) in FILE_EDITS])
    # left: files with +/- bars (light = added, dim = removed)
    L = 40
    r = 7
    c = g.put(r, 2, '改了 6 个文件', 'ink', bold=True)
    g.put(r, c + 2, '+193 −33', 'faint')
    r += 2
    maxf = max(a + d for *_, a, d, n in FILES)
    cur = None
    for d, f, a, dl, n in FILES:
        if d != cur:
            cur = d
            g.put(r, 2, d or './', 'faint')
            r += 1
        sel = f == 'mod.rs'
        bg = 'sel' if sel else None
        if sel:
            g.fill_bg(r, 1, L, 'sel')
            g.put(r, 1, '▌', 'ink', 'sel')
        g.put(r, 3, fit(f, 14), 'ink', bg, bold=sel)
        wa, wd = round(a / maxf * 8), round(dl / maxf * 8)
        cc = g.put(r, 17, '━' * wa, 'muted', bg)
        g.put(r, cc, '━' * wd, 'line', bg)
        num = f'+{a} −{dl}'
        g.put(r, 27, num, 'ink', bg)
        g.put(r, L - 3, f'{n}次', 'faint', bg)
        r += 2
    c = g.put(r, 2, '━', 'muted')
    c = g.put(r, c + 1, '加', 'faint')
    c = g.put(r, c + 2, '━', 'line')
    g.put(r, c + 1, '删', 'faint')
    vline(g, L + 1)

    # middle: this file's edits, each with what came after and where in the file it landed
    M0, MW = L + 3, 48
    r = 7
    c = g.put(r, M0, 'mod.rs 改了 4 次', 'ink', bold=True)
    g.put(r, c + 2, '', 'faint')
    r += 2
    g.fill_bg(r, M0 - 1, M0 + MW, 'sel')
    g.fill_bg(r + 1, M0 - 1, M0 + MW, 'sel')
    g.put(r, M0 - 1, '▌', 'ink', 'sel')
    g.put(r + 1, M0 - 1, '▌', 'ink', 'sel')
    g.put(r, M0 + 1, '合起来看', 'ink', 'sel', bold=True)
    g.put(r, M0 + MW - 9, '+7 −10', 'ink', 'sel')
    g.put(r + 1, M0 + 1, '这条会话对它的净改动', 'faint', 'sel')
    r += 3
    HITS = {9: [(0, .06), (.55, .95)], 17: [(.16, .2), (.62, .7)], 24: [(.6, .74)], 3: [(.68, .72)]}
    for (turn, step, t, kind, a, d, (res, txt)) in FILE_EDITS:
        c = g.put(r, M0 + 1, f'第 {turn} 回合 · 第 {step} 步', 'ink')
        g.put(r, c + 1, hm(t), 'faint')
        g.put(r, M0 + MW - 9, f'+{a} −{d}', 'ink')
        mark = {'✗': '✗ ', '✓': '✓ ', None: '· '}[res]
        g.put(r + 1, M0 + 1, mark + '之后：' + txt, 'bad' if res == '✗' else 'muted')
        mw = MW - 4
        g.put(r + 2, M0 + 1, '─' * mw, 'line')
        for (fa, fb) in HITS[step]:
            g.put(r + 2, M0 + 1 + int(fa * mw), '━' * max(int((fb - fa) * mw), 1), 'ink')
        r += 4
    vline(g, M0 + MW + 1)

    # right: side by side net diff
    R0 = M0 + MW + 3
    RW = COLS - R0 - 1
    half = (RW - 3) // 2
    r = 7
    c = g.put(r, R0, 'src/config/mod.rs', 'ink', bold=True)
    c = g.put(r, c + 2, '+7 −10', 'ink')
    g.put(r, c + 2, '合起来看：会话开始前 → 结束后', 'faint')
    g.put(r, COLS - 8, 'c 复制', 'faint')
    r += 2
    g.put(r, R0 + 5, '之前', 'faint')
    g.put(r, R0 + half + 3 + 5, '之后', 'faint')
    r += 1

    def side(x, no, text, kind, which):
        missing = (kind == 'add' and which == 'old') or (kind == 'del' and which == 'new')
        if missing:
            g.put(r, x, '╱' * half, 'hatch')
            return
        changed = kind == 'chg' or (kind == 'del' and which == 'old') or (kind == 'add' and which == 'new')
        bg = ('del_bg' if which == 'old' else 'add_bg') if changed else 'code'
        g.put(r, x, ' ' * half, 'ink', bg)
        if changed:
            g.put(r, x, '▌', 'line' if which == 'old' else 'muted', bg)
        g.put(r, x + 1, f'{no or "":>3} ', 'faint', bg)
        g.put(r, x + 5, fit(text, half - 6), 'faint' if (changed and which == 'old') else 'ink', bg)

    for o, ot, n, nt, k in MOD_NET:
        side(R0, o, ot, k, 'old')
        side(R0 + half + 3, n, nt, k, 'new')
        r += 1
    g.put(r, R0, fit('  ⋯ 没变的 34 行   Enter 展开', half), 'faint')
    g.put(r, R0 + half + 3, fit('  ⋯ 没变的 34 行', half), 'faint')
    r += 1
    tail = ['impl Config {', '    pub fn validate(&self) -> Result<()> {', '        if self.port == 0 {',
            '            return Err(Error::Port("端口不能是 0".into()));', '        }', '        Ok(())', '    }', '}']
    for i, ln in enumerate(tail):
        if r >= ROWS - 2:
            break
        side(R0, 58 + i, ln, 'same', 'old')
        side(R0 + half + 3, 55 + i, ln, 'same', 'new')
        r += 1
    hints(g, [('Tab', '换栏'), ('j/k', '上下'), ('Enter', '在对话里看这一步'), ('c', '复制'),
              ('1-4', '换页'), ('?', '全部快捷键')], legend=True)
    return g


def raw():
    g = Grid()
    T.head(g, '原文', focus_turn=2, marks=[at(18, 9, 4)])
    # left: the file on its side, one cell row ≈ 10 records, coloured like the strip
    rnd = random.Random(3)
    r0, r1 = 8, ROWS - 3
    n_lines = 402
    per = n_lines / (r1 - r0)
    g.put(7, 2, '402 行', 'faint')
    turns_ln = [(1, 0), (2, 41), (3, 323), (4, 369)]
    fails = [214, 251, 279]
    for i in range(r1 - r0):
        a, b = int(i * per), int((i + 1) * per)
        kind = 'model' if rnd.random() < .55 else 'tool'
        tn = max(n for n, s in turns_ln if s <= a)
        dim = tn != 2
        col = {'model': 'model_d' if dim else 'model', 'tool': 'tool_d' if dim else 'tool'}[kind]
        if any(a <= f < b for f in fails):
            col = 'bad'
        g.put(r0 + i, 5, '██', col)
        for n, s in turns_ln:
            if a <= s < b:
                g.put(r0 + i, 2, str(n), 'ink' if n == 2 else 'faint', bold=n == 2)
        if any(a <= f < b for f in fails):
            g.put(r0 + i, 8, '✗', 'bad')
        if a <= 214 < b:
            g.put(r0 + i, 8, '◀', 'ink')
    vline(g, 11)

    # middle: records around the one you are on
    M0, MW = 14, 96
    r = 7
    c = g.put(r, M0, 'session.jsonl', 'ink', bold=True)
    g.put(r, c + 2, '第 203–221 行 · 都在第 2 回合第 2 轮', 'faint')
    r += 2
    kn = {'model': '模型', 'tool': '工具结果', 'fail': '工具结果', 'meta': '其他'}
    kc = {'model': 'model', 'tool': 'tool', 'fail': 'bad', 'meta': 'line'}
    extra_before = [(203, 'model', '18:08:31', '文字 · 先确认能编译，再跑这个包的测试', 702),
                    (204, 'model', '18:08:32', '调用 Bash · cargo check -p config', 420),
                    (205, 'tool', '18:08:40', '结果 · Finished dev profile in 7.9s', 611),
                    (206, 'meta', '18:08:40', '附件 · 文件快照', 5120),
                    (207, 'model', '18:08:44', '思考 · 64 字', 640)]
    extra_after = [(220, 'model', '18:09:14', '调用 Bash · cargo test -p config', 431),
                   (221, 'meta', '18:09:20', '进度 · bash_progress', 220)]
    for (ln, k, t, summ, b) in extra_before + RAW_LINES + extra_after:
        sel = ln == 214
        bg = 'sel' if sel else None
        if sel:
            g.fill_bg(r, M0 - 1, M0 + MW, 'sel')
            g.put(r, M0 - 1, '▌', 'ink', 'sel')
        g.put(r, M0 + 1, f'{ln:>3}', 'faint', bg)
        g.put(r, M0 + 6, '■', kc[k], bg)
        g.put(r, M0 + 8, fit(kn[k], 9), 'bad' if k == 'fail' else 'muted', bg)
        g.put(r, M0 + 18, fit(summ, MW - 18 - 20), 'ink', bg, bold=sel)
        g.put(r, M0 + MW - 18, t, 'faint', bg)
        g.put(r, M0 + MW - 7, f'{b / 1024:.1f} KB', 'faint', bg)
        r += 2
        if r >= ROWS - 2:
            break
    vline(g, M0 + MW + 1)

    # right: the record as a tree, then as written
    R0 = M0 + MW + 3
    RW = COLS - R0 - 1
    r = 7
    c = g.put(r, R0, '第 214 行', 'ink', bold=True)
    g.put(r, c + 2, '有效 JSON · 第 2 回合第 12 步的结果', 'faint')
    g.put(r, COLS - 19, 'Tab 源文本  c 复制', 'faint')
    r += 2
    tree = [(0, 'type', '"user"'), (0, 'timestamp', '"2026-12-12T10:09:04.120Z"'), (0, 'message', '{2}'),
            (1, 'role', '"user"'), (1, 'content', '[1]'), (2, '[0]', '{4}'), (3, 'type', '"tool_result"'),
            (3, 'tool_use_id', '"toolu_000041"'), (3, 'is_error', 'true'), (3, 'content', '23 行，2.1 KB  Enter 展开'),
            (0, 'toolUseResult', '{4}'), (1, 'stdout', '23 行'), (1, 'stderr', '""'), (1, 'interrupted', 'false'),
            (0, 'uuid', '"u000214"'), (0, 'parentUuid', '"u000213"')]
    for d, k, v in tree:
        c = g.put(r, R0 + d * 2, k, 'bad' if k == 'is_error' else 'ink', bold=k == 'is_error')
        g.put(r, R0 + 20, fit(v, RW - 20), 'muted')
        r += 1
    r += 1
    g.put(r, R0, '这一行原样', 'faint')
    r += 1
    rawtxt = ('{"parentUuid":"u000213","isSidechain":false,"type":"user","message":{"role":"user","content":[{"tool_use_id":'
              '"toolu_000041","type":"tool_result","content":"   Compiling shop-config v0.4.0 (/work/shop-api/crates/config)\\n'
              '    Finished `test` profile [unoptimized + debuginfo] target(s) in 9.81s\\n…","is_error":true}]},"uuid":"u000214",'
              '"timestamp":"2026-12-12T10:09:04.120Z","toolUseResult":{"stdout":"…')
    w = RW - 2
    i = 0
    while i < len(rawtxt) and r < ROWS - 3:
        chunk = ''
        while i < len(rawtxt) and cw(chunk + rawtxt[i]) <= w:
            chunk += rawtxt[i]
            i += 1
        g.put(r, R0, ' ' + fit(chunk, w) + ' ', 'muted', 'code')
        r += 1
    hints(g, [('j/k', '上下一行'), ('Enter', '展开'), ('Tab', '结构/源文本'), ('Backspace', '回到对话'), ('c', '复制'),
              ('1-4', '换页'), ('?', '全部快捷键')])
    return g


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    for name, fn in [('tui-changes', changes), ('tui-raw', raw)]:
        with open(os.path.join(out, name + '.html'), 'w', encoding='utf-8') as f:
            f.write(T.doc(fn()))
    print('ok')
