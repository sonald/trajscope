"""Fold-options.dc.html: the one open question — how to fold a turn of 31 tool calls. Same turn, three ways."""
from common import *

KIND = {'读': ('#1D2A33', '#8CC8E8'), '改': ('#2E2516', '#F2C27A'), '命令': (RAISED, MUTED), '测试': ('#1E2A22', '#9AD9B0')}


def kind(k):
    bg, fg = KIND[k]
    return (f'<span style="flex: none; width: 34px; text-align: center; border-radius: 4px; background: {bg}; color: {fg}; '
            f'font-size: 11.5px; line-height: 18px">{k}</span>')


def seg(title, summary, right='', open_=False, flag=None, rows=''):
    fl = ' ' + tag(*flag) if flag else ''
    head = (f'<div style="display: flex; align-items: center; gap: 8px; padding: 6px 9px">'
            f'<span style="color: {FAINT}; width: 9px">{"▾" if open_ else "▸"}</span>'
            f'<span style="font-size: 13.5px; font-weight: 600; white-space: nowrap">{title}</span>'
            f'<span style="color: {MUTED}; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{summary}</span>{fl}'
            f'<span style="margin-left: auto; color: {FAINT}; font-size: 12px; white-space: nowrap">{right}</span></div>')
    body = f'<div style="display: flex; flex-direction: column; padding: 0 0 4px 22px">{rows}</div>' if rows else ''
    return f'<div style="border: 1px solid {LINE}; border-radius: 7px; background: {PANEL}">{head}{body}</div>'


def row(k, title, status='', ok=True, dur='', sel=False):
    sc = OK if ok else BAD
    bg = ACCENT_BG if sel else 'transparent'
    return (f'<div style="display: flex; align-items: center; gap: 8px; padding: 3px 9px; border-radius: 5px; background: {bg}; font-size: 13px">{kind(k)}'
            f'<span style="white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{title}</span>'
            f'<span style="margin-left: auto; color: {sc}; font-size: 12px; white-space: nowrap">{status}</span>'
            f'<span style="color: {FAINT}; font-size: 11.5px; width: 34px; text-align: right">{dur}</span></div>')


ask = (f'<div style="background: {RAISED}; border: 1px solid {LINE}; border-radius: 8px; padding: 9px 11px; font-size: 13.5px; line-height: 21px">'
       f'<span style="color: {MUTED}">你 · 09:20 </span>改吧。加一个 default_timezone 配置，默认用 Asia/Shanghai……</div>')


def note(t):
    return f'<p style="margin: 2px 6px; font-size: 13px; line-height: 20px; color: {INK}">{t}</p>'


# 甲 by phase
a = ''.join([
    ask,
    seg('查看代码', '读 4 个文件', '6 秒'),
    note('先在 Config 里加 default_timezone，再让 parse_ts 用它。'),
    seg('修改 3 个文件', '+41 −7', '1 分钟'),
    seg('运行测试', '', '53 秒', True, ('2 项失败', BAD, BAD_BG),
        row('命令', 'Build the crate', '✓', dur='41s') + row('测试', 'Run import tests', '✗ 2 项', False, '12s', True)),
    note('两个测试没过：时间被多转了一次。'),
    seg('排查', '9 条命令，读 2 个文件', '7 分钟'),
    seg('修改 import/csv.rs', '+9 −3', '2 分钟'),
    seg('运行测试', '', '11 秒', True, ('1 项失败', BAD, BAD_BG), row('测试', 'Re-run import tests', '✗ 1 项', False, '11s')),
    seg('修改 import/csv.rs', '+2 −2', '40 秒'),
    seg('运行检查', '', '3 分钟', flag=('128 项通过', OK, '#16261D')),
])

# 乙 one row per call, consecutive reads merged
B = [('读', '读 4 个文件', '', True, '6s'), ('改', '改 config.rs', '+10', True, ''), ('改', '改 import/csv.rs', '+14 −5', True, ''),
     ('改', '改 import/csv.rs', '+3 −2', True, ''), ('改', '新建 tests/tz_import.rs', '+12', True, ''), ('改', '改 config.rs', '+2', True, ''),
     ('命令', 'Build the crate', '✓', True, '41s'), ('测试', 'Run import tests', '✗ 2 项', False, '12s'),
     ('命令', 'Show the failing test output', '✓', True, '9s'), ('命令', 'Print parsed timestamps', '✓', True, '3s'),
     ('读', '读 2 个文件', '', True, '2s'), ('命令', 'Check chrono-tz version', '✓', True, '1s'),
     ('命令', 'Run repro with TZ=UTC', '✓', True, '4s'), ('命令', 'Run repro with TZ=Asia/Shanghai', '✓', True, '4s'),
     ('命令', 'Dump offsets for 2026-03-01', '✓', True, '2s'), ('命令', 'Grep for to_utc calls', '✓', True, '1s'),
     ('命令', 'Print config defaults', '✓', True, '1s'), ('命令', 'Diff against main', '✓', True, '1s'),
     ('改', '改 import/csv.rs', '+5 −2', True, ''), ('改', '改 import/csv.rs', '+3 −1', True, ''),
     ('改', '改 import/csv.rs', '+1', True, ''), ('测试', 'Re-run import tests', '✗ 1 项', False, '11s'), ('改', '改 import/csv.rs', '+2 −2', True, '')]
b = ask + '<div style="display: flex; flex-direction: column; gap: 1px">' + ''.join(
    row(k, t, st, ok, d, sel=(t == 'Run import tests' and not ok)) for k, t, st, ok, d in B) + \
    f'<div style="padding: 4px 9px; color: {FAINT}; font-size: 12.5px">还有 4 步 · 往下滚</div></div>'

# 丙 outcome first
c = ''.join([
    ask,
    f'''<div style="border: 1px solid {LINE}; border-radius: 8px; background: {PANEL}; padding: 12px 13px; display: flex; flex-direction: column; gap: 10px; font-size: 13.5px">
<span style="color: {MUTED}; font-size: 12.5px">这一回合的结果</span>
<div style="display: flex; flex-direction: column; gap: 4px">
<span style="font-weight: 600">改了 3 个文件 · +52 −12</span>
<span style="color: {MUTED}; font-family: {MONO}; font-size: 12.5px">config.rs +12 · import/csv.rs +28 −12 · tests/tz_import.rs +12</span>
</div>
<div style="display: flex; flex-direction: column; gap: 4px">
<span style="font-weight: 600">测试跑了 3 次</span>
<span><span style="color: {BAD}">✗ 2 项失败</span> → <span style="color: {BAD}">✗ 1 项失败</span> → <span style="color: {OK}">✓ 128 项通过</span></span>
</div>
<div style="display: flex; flex-direction: column; gap: 4px">
<span style="font-weight: 600">回复</span>
<span style="line-height: 21px">已经加好 default_timezone，默认 Asia/Shanghai。没有时区的时间现在按这个配置解析……</span>
</div>
</div>''',
    f'<button style="background: {RAISED}; border: 1px solid {LINE}; color: {INK}; border-radius: 7px; padding: 8px 12px; font-size: 13px; text-align: left">▸ 显示过程 · 31 步，24 分钟</button>',
])


def col(name, how, inner, rec=False):
    badge = tag('已选定 · 12 月 12 日', fg='#0F1115', bg=ACCENT) if rec else ''
    return (f'<section style="flex: 1 1 400px; min-width: 0; display: flex; flex-direction: column; gap: 10px; background: {BG}; '
            f'border: 1px solid {ACCENT if rec else LINE}; border-radius: 12px; padding: 16px; overflow: hidden">'
            f'<div style="display: flex; align-items: center; gap: 10px"><h2 style="margin: 0; font-size: 17px; font-weight: 600">{name}</h2>{badge}</div>'
            f'<p style="margin: 0 0 4px; color: {MUTED}; font-size: 13.5px; line-height: 21px">{how}</p>'
            f'<div style="display: flex; flex-direction: column; gap: 7px">{inner}</div></section>')


body = f'''<div style="height: 900px; box-sizing: border-box; background: #0B0D10; color: {INK}; font-family: {SANS}; padding: 18px 28px; display: flex; flex-direction: column; gap: 12px; overflow: hidden">
<div style="display: flex; flex-direction: column; gap: 6px">
<h1 style="margin: 0; font-size: 24px; font-weight: 600">一个回合 31 步，怎么折叠</h1>
<p style="margin: 0; color: {MUTED}; font-size: 14px">同一个回合（第 2 回合）的三种显示方式。已选定甲；乙保留为按 v 切换的另一种看法；丙不单独做。</p>
</div>
<div style="flex: 1; min-height: 0; display: flex; gap: 16px">
{col('甲 · 按阶段分段', '按“查看、修改、运行、排查”自动切段，每段一行摘要。有报错或被选中的段自动展开。', a, rec=True)}
{col('乙 · 逐条列出', '每次调用一行，标题用 Bash 自带的说明。只把连续读文件合成一行，其余照原样排。', b)}
{col('丙 · 只看结果', '先给改动、检查结果和回复，过程默认收起，要看时再展开。', c)}
</div>
</div>'''

write('Fold-options.dc.html', page('一个回合怎么折叠', body, 1440, 900))
