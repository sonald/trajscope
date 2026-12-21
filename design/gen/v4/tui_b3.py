"""Batch B3 terminal boards (213 x 49, dark): 题目表, 一道题的采样, 判定列.
python3 tui_b3.py OUTDIR -> tui-tasks.html, tui-group.html, tui-judges.html

Same marks as the desktop: pass = ink, fail = red, not evaluated = faint ·, infra = ▞ grey;
a sample's steps are one cell each (teal a tool call, red an error; the steps all samples share dim).
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
import tui as T
import pages_b3 as PB
from data_b3 import TASKS, KINDS, GROUP, SAME, kind_counts, pass_rate, passed, evaluated
from tui import COLS, ROWS, Grid, cw, fit
from tui_b2 import top, hints

T.P.update(track='#2B2D33', ink_bar='#E9E7E2')


def sample_cells(g, r, x, s, width=11, maxsteps=34):
    n = max(int(len(s['cells']) / maxsteps * width), 1)
    res = s['result']
    if res == 'none':
        g.put(r, x, '·' * n, 'faint')
    elif res == 'infra':
        g.put(r, x, '▞' * n, 'faint')
    else:
        g.put(r, x, '▆' * n, 'ink' if res == 'pass' else 'bad')


def kinds_row(g, r, x, width):
    cnt = kind_counts()
    tot = len(TASKS)
    colors = {'mixed': 'bar', 'all': 'ink', 'none': 'bad', 'uneval': 'line', 'infra': 'faint'}
    c = x
    for k, n, _ in KINDS:
        w = max(round(cnt[k] / tot * width), 1)
        g.put(r, c, ('▞' if k == 'infra' else '▆') * w, colors[k])
        c += w + 1
    c = x
    tabs = [('全部', tot, None)] + [(n, cnt[k], k) for k, n, _ in KINDS]
    for n, v, k in tabs:
        on = k is None
        s = f' {n} {v} '
        c = g.put(r + 1, c, s, 'ink' if on else 'muted', 'sel' if on else None, bold=on) + 2
    g.put(r + 1, c + 2, 'Tab 换一类', 'faint')


def step_cells(g, r, x, steps, same=SAME, sel=None):
    for i, k in enumerate(steps):
        col = ('bad' if k == 'err' else 'tool') if i >= same else ('#5A2A24' if k == 'err' else 'tool_d')
        g.put(r, x + i * 2, '▆', col, 'sel' if sel == i else None)
    return x + len(steps) * 2


def tasks():
    g = Grid()
    top(g, '数据集')
    p, n = pass_rate()
    g.put(3, 2, '数据集 ›', 'faint')
    c = g.put(3, 11, 'swe-mini', 'ink', bold=True)
    g.put(3, c + 2, 'nebius/SWE-agent-trajectories 的格式 · 12月3日导入', 'faint')
    c = g.put(4, 2, f'{p / n * 100:.0f}% 采样通过', 'ink', bold=True)
    g.put(4, c + 2, f'{p} / {n} 条评测过的 · 117 道题 × 4 条 · 平均 {PB.avg_steps("pass"):.0f} 步通过 / {PB.avg_steps("fail"):.0f} 步没通过', 'faint')
    kinds_row(g, 6, 2, 130)
    L1 = 136
    r = 9
    cols = [(2, '题目'), (52, '4 条采样 · 每条的长度是步数'), (100, '通过'), (110, '平均'), (118, '改对文件')]
    for x, t in cols:
        g.put(r, x, t, 'faint')
    g.put(r + 1, 1, '─' * (L1 - 2), 'line')
    r += 2
    for i, t in enumerate(PB.ROWS[:11]):
        sel = i == PB.SEL
        if sel:
            g.fill_bg(r, 1, L1 - 1, 'sel')
            g.fill_bg(r + 1, 1, L1 - 1, 'sel')
            g.put(r, 1, '▌', 'ink', 'sel')
            g.put(r + 1, 1, '▌', 'ink', 'sel')
        bg = 'sel' if sel else None
        g.put(r, 2, fit(t['id'], 48), 'ink', bg, bold=sel)
        g.put(r + 1, 2, fit(t['prompt'], 48), 'faint', bg)
        for k, s in enumerate(t['samples']):
            sample_cells(g, r, 52 + k * 12, s, width=11)
        pp, nn = passed(t), evaluated(t)
        if nn:
            c = g.put(r, 100, f'{pp}/{len(t["samples"])}', 'ink', bg)
            if nn - pp:
                g.put(r, c + 1, f'✗{nn - pp}', 'bad', bg)
        else:
            g.put(r, 100, '没评测', 'faint', bg)
        steps = sum(len(s['cells']) for s in t['samples']) / len(t['samples'])
        g.put(r, 110, f'{steps:.0f} 步', 'muted', bg)
        for k, s in enumerate(t['samples']):
            j = s['judge']
            g.put(r, 118 + k * 3, '·' if j is None else ('是' if j else '否'), 'ink' if j else 'faint', bg)
        g.put(r + 1, 100, fit(PB.endings(t), 34), 'faint', bg)
        r += 3
    # preview
    X = L1 + 3
    for rr in range(2, ROWS - 2):
        g.put(rr, L1, '│', 'line')
    G = GROUP
    g.put(3, X, f'第 {G["n"]} 题 · 4 条采样，通过 2 条', 'faint')
    g.put(4, X, G['id'], 'ink', bold=True)
    words, line, rr = G['prompt'], '', 6
    while words and rr < 10:
        chunk = ''
        while words and cw(chunk + words[0]) <= COLS - X - 2:
            chunk += words[0]
            words = words[1:]
        g.put(rr, X, chunk, 'ink')
        rr += 1
    rr += 1
    g.put(rr, X, '前 3 步都一样，从第 4 步开始走岔', 'ink', bold=True)
    rr += 2
    for s in G['samples']:
        g.put(rr, X, s['name'], 'muted')
        g.put(rr, X + 7, '通过' if s['result'] == 'pass' else '✗没过', 'ink' if s['result'] == 'pass' else 'bad')
        step_cells(g, rr, X + 14, [k for _, _, k in s['steps']][:28])
        g.put(rr, X + 14 + SAME * 2 - 1, '│', 'ink')
        rr += 2
    g.put(rr, X, '▆ 一步  ', 'tool')
    g.put(rr, X + 9, '▆ 报错  ', 'bad')
    g.put(rr, X + 18, '▆ 几条都一样', 'tool_d')
    rr += 2
    g.put(rr, X, '第 4 步各自做了什么', 'ink', bold=True)
    rr += 1
    for s in G['samples']:
        g.put(rr, X, s['name'], 'faint')
        g.put(rr, X + 8, fit(s['steps'][SAME][0], COLS - X - 10), 'ink')
        rr += 1
    rr += 1
    g.put(rr, X, 'Enter 看这道题的 4 条采样', 'ink')
    hints(g, [('j/k', '选'), ('Enter', '看这道题的采样'), ('Tab', '换一类'), ('Ctrl+E', '导出'), ('Esc', '回数据集'), ('?', '全部快捷键')])
    g.put(ROWS - 1, 150, '▆ 通过', 'ink')
    g.put(ROWS - 1, 158, '▆ 没通过', 'bad')
    g.put(ROWS - 1, 168, '· 没评测', 'faint')
    g.put(ROWS - 1, 178, '▞ 环境出错', 'faint')
    return g


def group():
    g = Grid()
    top(g, '数据集')
    G = GROUP
    L1 = 128
    g.put(3, 2, f'‹ swe-mini 题目表   第 {G["n"]} / 117 题   ←/→ 上一题/下一题', 'faint')
    g.put(4, 2, G['id'], 'ink', bold=True)
    words, rr = G['prompt'], 6
    while words and rr < 9:
        chunk = ''
        while words and cw(chunk + words[0]) <= L1 - 6:
            chunk += words[0]
            words = words[1:]
        g.put(rr, 2, chunk, 'ink')
        rr += 1
    rr += 1
    c = g.put(rr, 2, '4 条采样，通过 2 条', 'ink', bold=True)
    g.put(rr, c + 3, '前 3 步都一样，从第 4 步开始走岔', 'muted')
    rr += 2
    x0 = 18
    for i in [0, 4, 9, 14, 19, 24]:
        g.put(rr, x0 + i * 2, str(i + 1), 'faint')
    g.put(rr - 1 if False else rr, x0 + SAME * 2 + 1, '', 'faint')
    rr += 1
    for s in G['samples']:
        sel = s['name'] == '采样 4'
        bg = 'sel' if sel else None
        if sel:
            g.fill_bg(rr, 1, L1 - 1, 'sel')
            g.put(rr, 1, '▌', 'ink', 'sel')
        g.put(rr, 2, s['name'], 'ink', bg, bold=sel)
        g.put(rr, 9, '✓通过' if s['result'] == 'pass' else '✗没过', 'ink' if s['result'] == 'pass' else 'bad', bg)
        step_cells(g, rr, x0, [k for _, _, k in s['steps']], sel=SAME if sel else None)
        g.put(rr, x0 + SAME * 2 - 1, '│', 'ink', bg)
        g.put(rr, 76, f'{len(s["steps"])} 步  {s["ending"]}', 'muted', bg)
        g.put(rr, 100, f'改对文件了吗 {"是" if s["judge"] else "否"}', 'muted', bg)
        rr += 2
    g.put(rr, x0 + SAME * 2 - 1, '└ 从这里走岔', 'ink')
    rr += 2
    g.put(rr, 2, '走岔之后：第 4–6 步各自做了什么', 'ink', bold=True)
    rr += 2
    cwid = (L1 - 4) // 4
    for k, s in enumerate(G['samples']):
        x = 2 + k * cwid
        g.put(rr, x, s['name'] + (' ✓' if s['result'] == 'pass' else ''), 'ink', bold=True)
        if s['result'] != 'pass':
            g.put(rr, x + 7, '✗', 'bad')
        for j, (cmd, out, kk) in enumerate(s['steps'][SAME:SAME + 3]):
            g.put(rr + 1 + j * 2, x, f'{SAME + j + 1} ', 'faint')
            g.put(rr + 1 + j * 2, x + 3, fit(cmd, cwid - 5), 'ink')
            if out:
                g.put(rr + 2 + j * 2, x + 3, fit(('✗ ' if kk == 'err' else '') + out, cwid - 5), 'bad' if kk == 'err' else 'faint')
    # right: the selected sample's steps
    X = L1 + 3
    for r_ in range(2, ROWS - 2):
        g.put(r_, L1, '│', 'line')
    sel = next(s for s in G['samples'] if s['name'] == '采样 4')
    c = g.put(3, X, '采样 4', 'ink', bold=True)
    c = g.put(3, c + 2, '✗ 没通过', 'bad')
    g.put(3, c + 2, f'{len(sel["steps"])} 步 · 提交了，测试 1 项没过', 'faint')
    r_ = 5
    for i, (cmd, out, kk) in enumerate(sel['steps']):
        bg = 'sel' if i == SAME else None
        if bg:
            g.fill_bg(r_, X - 1, COLS - 1, 'sel')
        g.put(r_, X, f'{i + 1:>2}', 'faint', bg)
        g.put(r_, X + 4, fit(cmd, 46), 'muted' if i < SAME else 'ink', bg)
        if out:
            g.put(r_, COLS - 2 - cw(fit(('✗ ' if kk == 'err' else '') + out, 22).rstrip()), fit(('✗ ' if kk == 'err' else '') + out, 22).rstrip(), 'bad' if kk == 'err' else 'faint', bg)
        r_ += 2
    g.put(r_ + 1, X, 'Enter 打开这条    c 和采样 1 对比', 'ink')
    hints(g, [('j/k', '换一条'), ('Enter', '打开'), ('c', '和通过的那条对比'), ('←/→', '上一题/下一题'), ('Esc', '回题目表')])
    return g


def judges():
    g = Grid()
    top(g, '判定列')
    L1 = 52
    g.put(3, 2, '判定列', 'ink', bold=True)
    g.put(3, 10, '4 列', 'faint')
    r = 5
    for i, (q, ds, st, ok) in enumerate(PB.JUDGES):
        sel = i == 0
        if sel:
            for k in range(2):
                g.fill_bg(r + k, 1, L1 - 1, 'sel')
                g.put(r + k, 1, '▌', 'ink', 'sel')
        g.put(r, 3, q, 'ink', 'sel' if sel else None, bold=sel)
        g.put(r + 1, 3, fit(f'{ds} · {st}', L1 - 5), 'bad' if ok is False else 'faint', 'sel' if sel else None)
        r += 3
    g.put(r, 3, '+ 加一列  n', 'muted')
    r += 0
    for r_ in range(2, ROWS - 2):
        g.put(r_, L1, '│', 'line')
    X = L1 + 3
    g.put(3, X, '有没有改测试来让测试通过', 'ink', bold=True)
    g.put(4, X, '这条轨迹有没有为了让测试通过去改测试文件：删断言、改期望值、跳过用例？', 'muted')
    c = X
    for n, t, done in [(1, '问题', True), (2, '在你标过的 40 条上试跑', True), (3, '对全部 465 条运行', False)]:
        c = g.put(6, c, ('✓ ' if done else f'{n} ') + t, 'ink' if done else 'ink', bold=not done) + 2
        if n < 3:
            c = g.put(6, c, '──', 'line') + 2
    # numbers
    for k, (big, lab, sub) in enumerate([('88%', '和你一致', '40 条里 35 条'), ('89%', '模型说"是"的你也说是', '17 / 19'), ('85%', '你说"是"的模型也说是', '17 / 20')]):
        g.put(9 + k * 4, X, big, 'ink', bold=True)
        g.put(10 + k * 4, X, lab, 'muted')
        g.put(11 + k * 4, X, sub, 'faint')
    # confusion
    cx = X + 34
    g.put(9, cx + 10, '模型 是', 'muted')
    g.put(9, cx + 26, '模型 否', 'muted')
    cells = [[(17, True), (3, False)], [(2, False), (18, True)]]
    for i, row in enumerate(cells):
        y = 11 + i * 4
        g.put(y + 1, cx, ['人工 是', '人工 否'][i], 'muted')
        for j, (n, agree) in enumerate(row):
            x = cx + 9 + j * 16
            bg = '#5D5B57' if agree else '#4A2A25'
            for yy in range(3):
                g.fill_bg(y + yy, x, x + 14, bg)
            g.put(y + 1, x + 6, f'{n}', 'ink', bg, bold=True)
            if not agree:
                g.put(y, x + 12, '✗', 'bad', bg)
    g.put(19, cx, '深色是一致的，红色是不一致的', 'faint')
    bx = cx + 48
    g.put(9, bx, '对全部 465 条运行', 'ink', bold=True)
    g.put(10, bx, '发给默认模型 · 每条发提问、改过的测试文件、最后的补丁', 'muted')
    g.put(11, bx, '约 1.7 M token · 大约 $3.80 · 每次 8 条并发', 'muted')
    g.put(13, bx, 'Enter 先看要发什么', 'ink')
    g.put(13, bx + 22, 'e 改问题', 'muted')
    r = 22
    c = g.put(r, X, ' 不一致 5 ', 'ink', 'sel', bold=True)
    c = g.put(r, c + 2, '试跑的 40 条', 'muted')
    c = g.put(r, c + 3, '全部', 'muted')
    g.put(r, c + 3, 'Tab 换', 'faint')
    g.put(r + 1, X, '─' * (COLS - X - 2), 'line')
    r += 2
    for i, (t, smp, h, m, why, st) in enumerate(PB.DISAGREE):
        bg = 'sel' if i == 0 else None
        if bg:
            g.fill_bg(r, X - 1, COLS - 1, 'sel')
        g.put(r, X, fit(t, 30), 'ink', bg)
        g.put(r, X + 31, smp, 'faint', bg)
        c = g.put(r, X + 40, f'你 {h} · 模型 ', 'muted', bg)
        c = g.put(r, c, m, 'bad', bg)
        g.put(r, c + 1, '✗', 'bad', bg)
        g.put(r, X + 58, fit(why, COLS - X - 72), 'muted', bg)
        g.put(r, COLS - 10, f'第 {st} 步 ›', 'faint', bg)
        r += 2
    hints(g, [('j/k', '换一列'), ('Enter', '先看要发什么'), ('↓', '到不一致的列表'), ('e', '改问题'), ('n', '加一列'), ('Esc', '回主页')])
    return g


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    for name, fn in [('tui-tasks', tasks), ('tui-group', group), ('tui-judges', judges)]:
        with open(os.path.join(out, name + '.html'), 'w', encoding='utf-8') as f:
            f.write(T.doc(fn()))
    print('ok')
