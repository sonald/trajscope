"""Step 6: 设置 › 快捷键 (the key table, IMPLEMENT.md 快捷键中心), drawn in step 6 and shown with
the built page (the user said not to wait). Rows come from shared/keys.toml, grouped by page.
python3 keys_b6.py OUTDIR -> b3-keys.html, b3-keys-dark.html, b3-keys-1440.html, tui-keys.html

1920 (and the terminal): 阅读器's 下一回合 was given c, which 复制 has: the conflict line, Enter swaps.
1440: Enter on 复制, waiting for the new key (按新键…).
"""
import os
import sys
import tomllib

sys.path.insert(0, os.path.dirname(__file__))
import look4 as L
import pages_b2 as P
import tui as T
from look4 import C, e
from tui import COLS, ROWS, Grid, cw, fit
from tui_b2 import top, hints

KEYS = tomllib.load(open(os.path.join(os.path.dirname(__file__), '../../../shared/keys.toml'), 'rb'))
SCOPES = KEYS['scope']

# The groups, as the core makes them: by the scope id's first part; a few roots join a page.
JOIN = {'global': 'nav', 'list': 'nav', 'hub': 'datasets', 'mapping': 'datasets', 'tasks': 'datasets',
        'group': 'datasets', 'compare': 'datasets'}
ORDER = [('nav', '换页和列表'), ('first', '第一次打开'), ('home', '主页'), ('sessions', '会话'), ('datasets', '数据集'),
         ('stats', '统计'), ('tql', '用一句话问'), ('judges', '判定列'), ('review', '审查'), ('settings', '设置'),
         ('reader', '阅读器'), ('export', '导出')]
LABELS = [('通过', 'g'), ('失败', 'b'), ('首个失败', 'u'), ('环境问题', 'i')]


def groups():
    out = {g: [] for g, _ in ORDER}
    for sid in SCOPES:
        root = sid.split('.')[0]
        out.setdefault(JOIN.get(root, root), []).append(sid)
    return out


def label(k):
    named = {'enter': 'Enter', 'escape': 'Esc', 'tab': 'Tab', 'shift+tab': 'Shift+Tab', 'backspace': 'Backspace',
             'delete': 'Delete', 'up': '↑', 'down': '↓', 'left': '←', 'right': '→', 'home': 'Home', 'end': 'End',
             'pageup': 'PgUp', 'pagedown': 'PgDn', 'space': 'Space'}
    if k in named:
        return named[k]
    if k.startswith('ctrl+'):
        return 'Ctrl+' + named.get(k[5:], k[5:].upper())
    return k


def count(g):
    if g == 'labels':
        return len(LABELS)
    return sum(len(SCOPES[s].get('actions', {})) for s in groups()[g])


# What this mock shows: one key you changed before (跟到最新 End → f), and the row being edited.
CHANGED = {'reader.follow': ['f']}
W, H = 1920, 1003


def keys_of(sid, aid):
    return CHANGED.get(f'{sid}.{aid}', SCOPES[sid]['actions'][aid]['keys'])


def chip(k, strong=False, bad=False):
    ring = C['bad'] if bad else C['line2']
    return (f'<span class="mono" style="display:inline-flex;align-items:center;justify-content:center;min-width:30px;height:30px;padding:0 9px;'
            f'border-radius:7px;font-size:14px;background:{C["card"]};box-shadow:inset 0 0 0 {2 if bad else 1}px {ring};'
            f'{"color:"+C["bad"] if bad else ("" if strong else "color:"+C["muted"])}">{e(k)}</span>')


def desktop(state):
    """state: 'conflict' (下一回合 got c) or 'capture' (Enter on 复制)."""
    gs = groups()
    left = ''
    for g, name in ORDER + [('labels', '标注键')]:
        on = g == 'reader'
        changed = '<span class="small faint">改过 1</span>' if g == 'reader' else ''
        left += (f'<div style="display:flex;align-items:center;gap:10px;min-height:46px;padding:0 16px;margin:0 -16px;border-radius:9px;'
                 f'{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"]+";font-weight:600" if on else ""}">'
                 f'<span style="flex:1">{name}</span>{changed}<span class="small faint" style="width:26px;text-align:right">{count(g)}</span></div>')
    rows = ''
    shown = ['reader']
    want = ['enter', 'close', 'back', 'prev_turn', 'next_turn', 'next_highlight', 'prev_highlight', 'open_raw', 'copy_menu',
            'search', 'follow', 'note', 'note_all', 'ask'] if W >= 1600 else \
        ['back', 'prev_turn', 'next_turn', 'next_highlight', 'open_raw', 'copy_menu', 'search', 'follow', 'note', 'note_all']
    for aid in want:
        a = SCOPES['reader']['actions'][aid]
        ks = keys_of('reader', aid)
        name = a['name']
        sel = (state == 'conflict' and aid == 'next_turn') or (state == 'capture' and aid == 'copy_menu')
        if sel and state == 'conflict':
            keys = (chip(']', False) + '<span class="faint" style="margin:0 8px">→</span>' + chip('c', True, bad=True))
            right = '<span class="small muted">Enter 对换　Esc 放弃</span>'
        elif sel:
            keys = (f'<span style="display:inline-flex;align-items:center;gap:10px;height:34px;padding:0 14px;border-radius:8px;'
                    f'box-shadow:inset 0 0 0 1.5px {C["ink"]};background:{C["card"]}"><span style="width:2px;height:18px;background:{C["ink"]}"></span>'
                    f'<span>按新键…</span></span>')
            right = '<span class="small muted">Esc 放弃</span>'
        else:
            keys = ''.join(chip(label(k), True) for k in ks)
            if f'reader.{aid}' in CHANGED:
                right = f'<span class="small faint">改过 · 默认 {label(a["keys"][0])}</span>'
            else:
                right = ''
        band = f'background:{C["sel"]};box-shadow:inset 3px 0 0 {C["ink"]};' if sel else ''
        rows += (f'<div style="display:flex;align-items:center;gap:20px;min-height:52px;padding:0 18px;margin:0 -18px;border-radius:9px;{band}">'
                 f'<span style="width:{300 if W >= 1600 else 220}px;flex:none{";font-weight:600" if sel else ""}">{name}</span>'
                 f'<span style="display:flex;gap:8px;align-items:center;flex:1">{keys}</span>{right}</div>')
        if sel and state == 'conflict':
            rows += (f'<div style="margin:6px 0 10px {320 if W >= 1600 else 240}px;line-height:1.7">'
                     f'<div><span class="bad">c 已经是「复制」的键</span>（阅读器里按 c 打开复制菜单）</div>'
                     f'<div class="muted small">Enter 两个对换：下一回合用 c，复制改用 ]　·　Esc 放弃，还是 ]</div></div>')
    head = (f'<div style="display:flex;align-items:center;gap:16px;margin-bottom:26px">'
            f'<div><div class="small faint">设置 ›</div><div style="display:flex;align-items:baseline;gap:14px">'
            f'<span style="font-size:26px;font-weight:600">快捷键</span><span class="muted">所有按键在一张表里，两端一起生效 · 改过 1 个</span></div></div>'
            f'<span style="flex:1"></span>{P.search_box("", 380 if W >= 1600 else 300, "搜动作或按键")}</div>')
    lw = 300 if W >= 1600 else 250
    body = f'''<div style="padding:26px 56px 0 48px;height:{H - 57 - 52}px;overflow:hidden">{head}
<div style="display:flex;gap:64px">
<div style="width:{lw}px;flex:none">{left}</div>
<div style="flex:1;min-width:0;max-width:1080px">
<div style="display:flex;align-items:baseline;gap:14px;margin-bottom:8px"><span style="font-size:20px;font-weight:600">阅读器</span>
<span class="small faint">{count("reader")} 个动作；往下还有回放中、改动页、原文页、几个输入框和菜单</span></div>
{rows}</div></div></div>
<div style="display:flex;gap:22px;align-items:center;height:52px;margin:0 48px;border-top:1px solid {C["line"]}" class="small muted">
<span><span class="key">j</span> <span class="key">k</span> 选</span><span><span class="key">Tab</span> 换一组</span><span><span class="key">Enter</span> 改这个键</span>
<span><span class="key">Delete</span> 恢复默认</span><span><span class="key">R</span> 全部恢复默认</span><span><span class="key">/</span> 搜</span><span><span class="key">Esc</span> 回设置</span>
<span style="flex:1"></span><span class="faint">终端收不到的组合键（Ctrl+I、Shift+Enter…）按了会当场说</span></div>'''
    return L.page(W, H, P.shell_top('设置') + body)


def terminal():
    g = Grid()
    top(g, '设置')
    g.put(3, 2, '设置 › ', 'faint')
    c = g.put(3, 9, '快捷键', 'ink', bold=True)
    g.put(3, c + 2, '所有按键在一张表里，两端一起生效 · 改过 1 个', 'muted')
    g.put(3, COLS - 34, '/ 搜动作或按键', 'faint')
    L1 = 30
    r = 5
    for gid, name in ORDER + [('labels', '标注键')]:
        on = gid == 'reader'
        if on:
            g.fill_bg(r, 1, L1 - 1, 'sel')
            g.put(r, 1, '▌', 'ink', 'sel')
        g.put(r, 3, name, 'ink' if on else 'muted', 'sel' if on else None, bold=on)
        n = str(count(gid))
        g.put(r, L1 - 3 - len(n), n, 'faint', 'sel' if on else None)
        if gid == 'reader':
            g.put(r, L1 - 12, '改过 1', 'faint', 'sel')
        r += 2
    for r_ in range(2, ROWS - 2):
        g.put(r_, L1, '│', 'line')
    X = L1 + 3
    g.put(5, X, '阅读器', 'ink', bold=True)
    g.put(5, X + 8, f'{count("reader")} 个动作', 'faint')
    r = 7
    sel_r = None
    for sid in ['reader', 'reader.replay', 'reader.changes']:
        if sid != 'reader':
            r += 1
            g.put(r, X, SCOPES[sid]['name'], 'faint')
            r += 1
        for aid, a in SCOPES[sid]['actions'].items():
            if r > ROWS - 4:
                break
            sel = sid == 'reader' and aid == 'next_turn'
            bg = 'sel' if sel else None
            if sel:
                g.fill_bg(r, X - 2, COLS - 2, 'sel')
                g.put(r, X - 2, '▌', 'ink', 'sel')
            g.put(r, X, a['name'], 'ink', bg, bold=sel)
            ks = keys_of(sid, aid)
            if sel:
                c = g.put(r, X + 36, ']', 'muted', bg)
                c = g.put(r, c + 1, '→', 'faint', bg)
                g.put(r, c + 1, 'c', 'bad', bg, bold=True)
                g.put(r, X + 56, 'c 已经是「复制」的键 · Enter 对换（复制改用 ]）  Esc 放弃', 'bad', bg)
            else:
                g.put(r, X + 36, '  '.join(label(k) for k in ks), 'ink', bg)
                if f'{sid}.{aid}' in CHANGED:
                    g.put(r, X + 56, f'改过 · 默认 {label(a["keys"][0])}', 'faint', bg)
            r += 1
    hints(g, [('j/k', '选'), ('Tab', '换一组'), ('Enter', '改这个键'), ('Delete', '恢复默认'), ('R', '全部恢复默认'), ('/', '搜'), ('Esc', '回设置')])
    return g


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    for (w, h, suf, state) in [(1920, 1003, '', 'conflict'), (1440, 900, '-1440', 'capture')]:
        W, H = w, h
        P.W, P.H = w, h
        for dark in (False, True) if not suf else (False,):
            L.set_theme(dark)
            with open(os.path.join(out, f'b3-keys{suf}{"-dark" if dark else ""}.html'), 'w', encoding='utf-8') as f:
                f.write(desktop(state))
    with open(os.path.join(out, 'tui-keys.html'), 'w', encoding='utf-8') as f:
        f.write(T.doc(terminal()))
    print('ok')
