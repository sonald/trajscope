"""Batch B2 terminal boards (213 x 49, dark set with its own background): 主页, 会话, 统计.
python3 tui_b2.py OUTDIR -> tui-home.html, tui-sessions.html, tui-stats.html
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
import tui as T
from data import hm, dur
from data_b2 import WEEK, active, away, day_label
from tui import COLS, ROWS, Grid, cw, fit

T.P.update(track='#2B2D33')
NAV = [('主页', 'h'), ('会话', 's'), ('数据集', 'd'), ('统计', 't'), ('判定列', 'p'), ('审查', 'r'), ('设置', ',')]
MAX_ACT = 90 * 60  # as on the desktop: length is active time up to 90 minutes, longer ones end in ›


def top(g, act, right='', keys=True):
    c = g.put(0, 1, 'TrajScope', 'ink', bold=True)
    c = g.put(0, c + 1, '轨迹镜', 'faint') + 3
    for n, k in NAV:
        if n == act:
            c = g.put(0, c, f' {n} ', 'ink', 'sel', bold=True)
        else:
            c = g.put(0, c, f' {n} ', 'muted')
        c = g.put(0, c, k if keys else ' ', 'faint') + 3
    if right:
        g.put(0, COLS - cw(right) - 2, right, 'faint')
    g.put(1, 0, '─' * COLS, 'line')


def hints(g, items):
    c = 1
    for k_, v in items:
        c = g.put(ROWS - 1, c, k_, 'ink')
        c = g.put(ROWS - 1, c + 1, v, 'faint') + 3


def cells(g, r, x, s, width, dim=False, live=False):
    """A session in cells: per turn ▆ model share then tool share; a failed check is a red ▆ at its
    place; gaps over 5 minutes are one '·'. Returns the end column."""
    turns = s['turns']
    if len(turns) * 2 > width:  # too many turns: one continuous run, red cells kept
        m = int(width * .56)
        g.put(r, x, '▆' * m, 'model')
        g.put(r, x + m, '▆' * (width - m), 'tool')
        k = width / max(active(s), 1)
        acc = 0
        for t in turns:
            for (rs, re_, summ, v, nn) in t['rounds']:
                if v and v.startswith('✗'):
                    g.put(r, x + min(int((acc + re_ - t['start']) * k), width - 1), '▆', 'bad')
            acc += t['end'] - t['start']
        return x + width
    gaps = sum(1 for a, b in zip(turns, turns[1:]) if b['start'] - a['end'] > 300)
    k = max(width - gaps - (len(turns) - 1 - gaps), len(turns)) / max(active(s), 1)
    c = x
    for i, t in enumerate(turns):
        n = max(int(round((t['end'] - t['start']) * k)), 1)
        m = max(int(n * .56), 1) if n > 1 else 1
        sub = any('子代理' in rr[2] for rr in t['rounds'])
        g.put(r, c, '▆' * m, 'model_d' if dim else 'model')
        g.put(r, c + m, ('▞' if sub else '▆') * (n - m), 'tool_d' if dim else 'tool')
        for (rs, re_, summ, v, nn) in t['rounds']:
            if v and v.startswith('✗'):
                g.put(r, c + min(int((re_ - t['start']) * k), n - 1), '▆', 'bad')
        c += n
        if i + 1 < len(turns):
            if turns[i + 1]['start'] - t['end'] > 300:
                g.put(r, c, '·', 'faint')
            c += 1
    if live:
        g.put(r, c + 1, '●', 'model')
    return c


def srow(g, r, x0, x1, s, sel=False, show_day=True, sw=34, proj=False):
    bg = 'sel' if sel else None
    if sel:
        g.fill_bg(r, x0 - 1, x1, 'sel')
        g.put(r, x0 - 1, '▌', 'ink', 'sel')
    when = (day_label(s['day']).replace('12月', '') + ' ' if show_day and s['day'] < 12 else '') + hm(s['start'])
    g.put(r, x0, fit(when, 15), 'faint', bg)
    tw = x1 - x0 - 16 - sw - 30
    title = s['title'] + ('  你纠正' if s.get('corrected') else '')
    pw = 24 if proj else 0
    tw -= pw
    g.put(r, x0 + 16, fit(s['title'], tw - 1), 'ink', bg, bold=sel)
    if proj:
        g.put(r, x0 + 16 + tw, fit(f'{s["project"]} · {s["harness"]}', pw - 1), 'faint', bg)
    tw += pw
    if s.get('corrected'):
        g.put(r, x0 + 16 + min(cw(s['title']) + 2, tw - 8 - pw), '你纠正', 'bad', bg)
    cx = x0 + 16 + tw
    end = cells(g, r, cx, s, max(int(min(active(s) / MAX_ACT, 1) * sw), 3), live=s.get('live'))
    if active(s) > MAX_ACT:
        g.put(r, end + 1, '›', 'faint')
    if s['fails']:
        g.put(r, x1 - 28, f'✗{s["fails"]}', 'bad', bg)
    d = dur(active(s))
    g.put(r, x1 - 11 - cw(d), d, 'faint', bg)
    m = f'${s["cost"]:.2f}' if s['cost'] is not None else f'{s["tokens"]}M tok'
    g.put(r, x1 - cw(m), m, 'ink' if s['cost'] is not None else 'faint', bg)


def bars(g, r_bot, x, vals, labels, h=8, bw=4, gap=3, hl=None, fmt=None):
    ch = ' ▁▂▃▄▅▆▇█'
    mx = max(vals) or 1
    for i, v in enumerate(vals):
        units = round(v / mx * h) * 8  # whole cells only (partial blocks render unevenly in the mock)
        cx = x + i * (bw + gap)
        for row in range(h):
            u = units - row * 8
            if u <= 0:
                break
            col = 'ink' if i == hl else 'bar'
            if u >= 8:  # a full cell: paint the background so the bar is solid
                g.put(r_bot - row, cx, ' ' * bw, col, col)
            else:
                g.put(r_bot - row, cx, ch[int(u)] * bw, col)
        if fmt:
            g.put(r_bot - int(units / 8) - 1, cx, fit(fmt(v), bw + gap - 1), 'faint')
        g.put(r_bot + 1, cx, fit(labels[i], bw + gap - 1), 'ink' if i == hl else 'faint', bold=i == hl)


def home():
    g = Grid()
    top(g, '主页', '/ 搜索全部会话')
    me = next(s for s in WEEK if s['title'] == '把配置加载改成分层的')
    L1 = 140
    r = 3
    c = g.put(r, 2, '接着看', 'faint')
    g.put(r, c + 2, '停在第 2 回合第 12 步 · cargo test 失败的那一步 · 今天 20:40 看过', 'faint')
    g.put(r, L1 - 22, 'Enter 继续  j 到列表', 'ink')
    r += 1
    c = g.put(r, 2, me['title'], 'ink', bold=True)
    g.put(r, c + 2, f'{me["project"]} · {me["harness"]} · 今天 {hm(me["start"])}–{hm(me["end"])}', 'muted')
    r += 2
    # the strip as in the reader: labels row, ▆ row, ✗/▲ row
    x0, x1 = 2, L1 - 2
    turns = me['turns']
    act = sum(t['end'] - t['start'] for t in turns)
    k = (x1 - x0 - 12 - 3) / act
    x = x0
    for i, t in enumerate(turns):
        w = max(int(round((t['end'] - t['start']) * k)), 6)
        focus = t['n'] == 2
        g.put(r, x, fit(f'{t["n"]} {t["prompt"]}', min(w, 60) - 1), 'ink' if focus else 'faint', bold=focus)
        tk = lambda ta: x + int((ta - t['start']) * k)
        for (rs, re_, summ, v, n) in t['rounds']:
            a, b2 = tk(rs), max(tk(re_) - 1, tk(rs) + 1)
            m = a + max(int((b2 - a) * 0.56), 1)
            g.put(r + 1, a, '▆' * (m - a), 'model' if focus else 'model_d')
            g.put(r + 1, m, ('▞' if '子代理' in summ else '▆') * (b2 - m), 'tool' if focus else 'tool_d')
            if v and v.startswith('✗'):
                g.put(r + 1, b2 - 1, '▆', 'bad')
                g.put(r + 2, b2 - 2, '✗', 'bad')
        if t['n'] == 2:
            g.put(r + 2, tk(18 * 3600 + 9 * 60 + 4), '▲', 'ink')
            g.put(r + 2, tk(18 * 3600 + 9 * 60 + 4) + 2, '停在这里', 'faint')
        x += w + (12 if i == 1 else 1)
        if i == 1:
            g.put(r + 1, x - 11, '离开 35 分', 'faint')
    r += 4
    g.put(r, 1, '─' * (L1 - 1), 'line')
    r += 1
    c = g.put(r, 2, '最近的会话', 'ink', bold=True)
    c = g.put(r, c + 2, '长度是用时 ', 'faint')
    for ch_, col, nm in [('▆', 'model', '模型'), ('▆', 'tool', '工具'), ('▆', 'bad', '没通过')]:
        c = g.put(r, c + 1, ch_, col)
        c = g.put(r, c + 1, nm, 'faint')
    g.put(r, L1 - 8, 's 全部', 'faint')
    r += 2
    for i, s in enumerate([x for x in WEEK if x is not me][:13]):
        srow(g, r, 2, L1 - 2, s)
        g.put(r + 1, 18, f'{s["project"]} · {s["harness"]} · {len(s["turns"])} 个回合', 'faint')
        r += 3
        if r >= ROWS - 3:
            break
    # right: this week
    for rr in range(2, ROWS - 1):
        g.put(rr, L1, '│', 'line')
    X = L1 + 3
    r = 3
    c = g.put(r, X, '这一周', 'ink', bold=True)
    g.put(r, c + 2, '最近 7 天 · 12月6日–12日', 'faint')
    g.put(r, COLS - 8, 't 统计', 'faint')
    r += 2
    cost = sum(s['cost'] or 0 for s in WEEK)
    for i, (v, lab) in enumerate([(str(len(WEEK)), '个会话'), (dur(sum(active(s) for s in WEEK)), '在干活'), (f'${cost:.0f}', '花费')]):
        g.put(r, X + i * 22, v, 'ink', bold=True)
        g.put(r + 1, X + i * 22, lab, 'faint')
    g.put(r + 2, X + 44, f'{sum(1 for s in WEEK if s["cost"] is None)} 个没记花费', 'faint')
    r += 5
    g.put(r, X, '每天干了多久', 'faint')
    vals = [sum(active(s) for s in WEEK if s['day'] == d) for d in range(6, 13)]
    bars(g, r + 9, X, vals, ['6日', '7日', '8日', '9日', '10日', '11日', '今天'], h=8, bw=5, gap=4, hl=6)
    r += 13
    g.put(r, X, '时间花在哪', 'faint')
    tot_a = sum(active(s) for s in WEEK)
    aw = sum(away(s) for s in WEEK)
    segs = [(tot_a * .56, 'model', '模型在想'), (tot_a * .44, 'tool', '跑工具'), (aw, 'bar', '你离开')]
    tot = sum(v for v, *_ in segs)
    c = X
    W_ = COLS - X - 3
    for v, col, _ in segs:
        n = int(round(v / tot * W_))
        c = g.put(r + 1, c, ' ' * n, col, col)
    for i, (v, col, nm) in enumerate(segs):
        g.put(r + 3 + i, X, '■', col)
        g.put(r + 3 + i, X + 2, nm, 'muted')
        d = dur(int(v))
        g.put(r + 3 + i, COLS - 3 - cw(d), d, 'faint')
    r += 8
    g.put(r, X, '数据集', 'faint')
    g.put(r, COLS - 22, 'o 打开 HuggingFace', 'faint')
    for i, (n, t, p) in enumerate([('swe-mini', 117, 41), ('code-contests-rl', 300, 63)]):
        g.put(r + 2 + i * 2, X, n, 'ink')
        g.put(r + 2 + i * 2, X + 22, '▆' * (p // 5), 'ink')
        g.put(r + 2 + i * 2, X + 22 + p // 5, '▆' * (20 - p // 5), 'track')
        g.put(r + 2 + i * 2, COLS - 14, f'{t} 题 · {p}%', 'faint')
    hints(g, [('Enter', '继续接着看'), ('j/k', '到列表里选'), ('/', '搜索'), ('s', '全部会话'), ('t', '统计'), ('o', '打开数据集'), ('?', '全部快捷键')])
    return g


def sessions():
    g = Grid()
    top(g, '会话', '打字就是搜索 · Esc 清空，再按回主页', keys=False)
    L1 = 128
    r = 3
    g.put(r, 2, '▏', 'ink')
    g.put(r, 4, '搜索全部会话：提问、回复、命令、文件名、输出', 'faint')
    g.put(r + 1, 2, '─' * (L1 - 6), 'line')
    c = 2
    for a, b in [('项目', '全部'), ('时间', '这一周'), ('来源', '全部'), ('结果', '全部')]:
        c = g.put(r + 2, c, f' {a} ', 'faint', 'sel')
        c = g.put(r + 2, c, f'{b} ▾ ', 'ink', 'sel') + 2
    g.put(r + 2, c + 1, 'Tab 到筛选', 'faint')
    g.put(r + 2, L1 - 12, f'{len(WEEK)} 个会话', 'faint')
    r += 4
    me = next(s for s in WEEK if s['title'] == '把配置加载改成分层的')
    cur = None
    for s in WEEK:
        if r >= ROWS - 2:
            break
        if s['day'] != cur:
            cur = s['day']
            ss = [x for x in WEEK if x['day'] == cur]
            r += 1
            c = g.put(r, 2, day_label(cur), 'ink', bold=True)
            g.put(r, c + 2, f'{len(ss)} 个会话 · {dur(sum(active(x) for x in ss))} · ${sum(x["cost"] or 0 for x in ss):.2f}', 'faint')
            r += 1
            if r >= ROWS - 2:
                break
        srow(g, r, 2, L1 - 3, s, sel=s is me, show_day=False, sw=22, proj=True)
        r += 1
    for rr in range(2, ROWS - 1):
        g.put(rr, L1, '│', 'line')
    X = L1 + 3
    r = 3
    g.put(r, X, f'{me["project"]} · {me["harness"]} · 今天 {hm(me["start"])}–{hm(me["end"])}', 'faint')
    g.put(r + 1, X, me['title'], 'ink', bold=True)
    g.put(r + 2, X, fit('改了 6 个文件，测试失败 3 次后全部通过。你纠正了一次。', COLS - X - 2), 'muted')
    r += 4
    cells(g, r, X, me, COLS - X - 4)
    g.put(r + 1, X, '18:02', 'faint')
    g.put(r + 1, COLS - 7, '19:01', 'faint')
    r += 3
    for i, (v, lab) in enumerate([('59 分钟', '其中离开 35 分'), ('56', '步'), ('$1.84', '1.2M token'), ('+193 −33', '6 个文件')]):
        g.put(r, X + i * 20, v, 'ink', bold=True)
        g.put(r + 1, X + i * 20, lab, 'faint')
    r += 3
    g.put(r, X, '值得看的地方', 'faint')
    for i, (k_, t, wh) in enumerate([('测试失败', 'cargo test -p config · 1 项失败', '第 2 回合 · 第 12 步'),
                                     ('测试失败', 'cargo test · 2 项失败', '第 2 回合 · 第 22 步'),
                                     ('你纠正', '不对，环境变量前缀是 SHOP_', '第 3 回合')]):
        g.put(r + 1 + i, X, k_, 'bad')
        g.put(r + 1 + i, X + 10, fit(t, 40), 'ink')
        g.put(r + 1 + i, COLS - 2 - cw(wh), wh, 'faint')
    r += 5
    g.put(r, X, '改了哪些文件', 'faint')
    for i, (f, a, d) in enumerate([('src/config/layers.rs', 118, 0), ('tests/config.rs', 36, 4), ('src/config/mod.rs', 7, 10)]):
        g.put(r + 1 + i, X, f, 'ink')
        cc = g.put(r + 1 + i, X + 34, '━' * max(round(a / 128 * 16), 1), 'muted')
        g.put(r + 1 + i, cc, '━' * round(d / 128 * 16), 'line')
        g.put(r + 1 + i, COLS - 12, f'+{a} −{d}', 'ink')
    r += 5
    g.put(r, X, '每个回合', 'faint')
    for i, t in enumerate(me['turns']):
        g.put(r + 1 + i, X, str(t['n']), 'faint')
        g.put(r + 1 + i, X + 3, fit(t['prompt'], 46), 'ink')
        n = max(int((t['end'] - t['start']) / 900 * 16), 1)
        g.put(r + 1 + i, X + 51, '▆' * max(int(n * .56), 1), 'model')
        g.put(r + 1 + i, X + 51 + max(int(n * .56), 1), '▆' * (n - max(int(n * .56), 1)), 'tool')
        if t['fails']:
            g.put(r + 1 + i, X + 51 + n - 1, '▆', 'bad')
        d = dur(t['end'] - t['start'])
        g.put(r + 1 + i, COLS - 2 - cw(d), d, 'faint')
    g.put(ROWS - 3, X, 'Enter 打开   ↑/↓ 换一条', 'ink')
    hints(g, [('↑/↓', '选'), ('Enter', '打开'), ('Tab', '到筛选'), ('Esc', '清空/回主页'), ('Ctrl+E', '导出'), ('F1', '全部快捷键')])
    return g


def stats():
    g = Grid()
    top(g, '统计')
    r = 3
    c = g.put(r, 2, '这一周', 'ink', bold=True)
    c = g.put(r, c + 2, '最近 7 天 · 12月6日–12日', 'faint')
    c = g.put(r, c + 3, ' 周 w ', 'ink', 'sel', bold=True)
    c = g.put(r, c + 1, ' 月 m ', 'muted')
    g.put(r, COLS - 70, '查询 / ', 'faint')
    g.put(r, COLS - 63, '| where started_at > -7d', 'ink')
    g.put(r, COLS - 20, 'a 用一句话问', 'faint')
    r += 2
    cost = sum(s['cost'] or 0 for s in WEEK)
    n_cost = sum(1 for s in WEEK if s['cost'] is None)
    nums = [(f'${cost:.2f}', '花费', f'另有 {n_cost} 个没记花费'), (dur(sum(active(s) for s in WEEK)), '在干活', f'另有 {dur(sum(away(s) for s in WEEK))}离开'),
            (str(len(WEEK)), '个会话', '5 个项目'), (str(sum(s['fails'] for s in WEEK)), '次检查没通过', f'在 {sum(1 for s in WEEK if s["fails"])} 个会话里')]
    for i, (v, a, b) in enumerate(nums):
        g.put(r, 2 + i * 30, v, 'ink', bold=True)
        g.put(r + 1, 2 + i * 30, a, 'muted')
        g.put(r + 2, 2 + i * 30, b, 'faint')
    r += 4
    g.put(r, 1, '─' * (COLS - 2), 'line')
    r += 1
    L1 = 100
    g.put(r, 2, '每天干活的时间', 'ink', bold=True)
    vals = [sum(active(s) for s in WEEK if s['day'] == d) for d in range(6, 13)]
    bars(g, r + 10, 2, vals, ['6日', '7日', '8日', '9日', '10日', '11日', '今天'], h=8, bw=8, gap=5, hl=6, fmt=lambda v: f'{v / 3600:.1f}时')
    r2 = r + 13
    g.put(r2, 2, '每天的花费', 'ink', bold=True)
    cv = [sum(s['cost'] or 0 for s in WEEK if s['day'] == d) for d in range(6, 13)]
    bars(g, r2 + 8, 2, cv, ['6日', '7日', '8日', '9日', '10日', '11日', '今天'], h=6, bw=8, gap=5, hl=6, fmt=lambda v: f'${v:.0f}')
    r3 = r2 + 11
    g.put(r3, 2, '时间花在哪', 'ink', bold=True)
    tot_a = sum(active(s) for s in WEEK)
    aw = sum(away(s) for s in WEEK)
    segs = [(tot_a * .56, 'model', '模型在想'), (tot_a * .44, 'tool', '跑工具'), (aw, 'bar', '你离开')]
    tot = sum(v for v, *_ in segs)
    c = 2
    for v, col, _ in segs:
        c = g.put(r3 + 1, c, ' ' * int(round(v / tot * (L1 - 6))), col, col)
    c = 2
    for v, col, nm in segs:
        c = g.put(r3 + 2, c, '■', col)
        c = g.put(r3 + 2, c + 1, f'{nm} {dur(int(v))}', 'muted') + 3
    for rr in range(r, ROWS - 1):
        g.put(rr, L1, '│', 'line')
    X = L1 + 3
    g.put(r, X, '按项目', 'ink', bold=True)
    g.put(r, X + 8, '花费 · 用时 · 会话 · 没通过', 'faint')
    projs = {}
    for s in WEEK:
        p = projs.setdefault(s['project'], [0, 0, 0, 0])
        p[0] += s['cost'] or 0
        p[1] += active(s)
        p[2] += 1
        p[3] += s['fails']
    mx = max(v[0] for v in projs.values())
    rr = r + 2
    for n, (cst, a, k_, f) in sorted(projs.items(), key=lambda kv: -kv[1][0]):
        g.put(rr, X, n, 'ink')
        g.put(rr, X + 15, '▆' * max(int(cst / mx * 36), 1), 'ink')
        g.put(rr, X + 53, f'${cst:.2f}', 'ink')
        g.put(rr, X + 62, dur(a), 'faint')
        g.put(rr, X + 76, f'{k_}个', 'faint')
        if f:
            g.put(rr, X + 82, f'✗{f}', 'bad')
        rr += 2
    rr += 1
    g.put(rr, X, '花得最多的会话', 'ink', bold=True)
    rr += 2
    for s in sorted([x for x in WEEK if x['cost']], key=lambda x: -x['cost'])[:8]:
        if rr >= ROWS - 2:
            break
        srow(g, rr, X, COLS - 2, s, sw=18)
        rr += 2
    hints(g, [('w/m', '周/月'), ('/', '改查询'), ('a', '用一句话问'), ('Enter', '打开最上面的会话'), ('Esc', '回主页'), ('?', '全部快捷键')])
    return g


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    for name, fn in [('tui-home', home), ('tui-sessions', sessions), ('tui-stats', stats)]:
        with open(os.path.join(out, name + '.html'), 'w', encoding='utf-8') as f:
            f.write(T.doc(fn()))
    print('ok')
