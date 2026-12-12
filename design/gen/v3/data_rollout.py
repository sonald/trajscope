"""Data-rollout: reading one failing sample (single-turn trajectory, outline lists rounds), a rejected edit selected."""
import look
from data_common import *

TITLE = '日期解析丢时区 · 采样 3'

# tab links stay inside the dataset line; this kind of data has no per-step time
look.TABS = [('概览', '#'), ('对话', 'Data-rollout.dc.html'), ('改动', '#'),
             (f'时间线<span style="margin-left: 6px; font-size: 12px; color: {C.faint}">无数据</span>', '#'), ('原文', '#')]

# (num, title, sub, failed)
OUT = [
    ('1', '写 reproduce.py，复现', '问题复现了', False),
    ('2', '改 dateparse.py', '还是丢时区', True),
    ('3', '改 dateparse.py', '编辑被拒 2 次', True),
    ('4', '改 2 个文件，跑测试', '3 项失败', True),
    ('5', '改 dateparse.py', '上下文用尽', True),
]
SELECTED = '3'

# (num, before, (result, bad), steps)
ROUNDS = [
    ('1', '查看 6 个文件，写 reproduce.py → 复现', ('问题复现了', False), 12),
    ('2', '改 dateparse.py → 复现', ('✗ 还是丢时区', True), 9),
    ('3', '改 dateparse.py → 复现', ('时区保留了', False), 7),
    ('4', '改 dateparse.py、tz.py → 测试', ('✗ 3 项失败', True), 16),
    ('5', '改 dateparse.py', ('✗ 上下文用尽，自动提交', True), 17),
]


def outline():
    out = [f'<a href="#" style="display: flex; align-items: center; justify-content: space-between; margin: 16px 12px 8px; padding: 10px 12px; '
           f'border-radius: 8px; color: {C.ink}; text-decoration: none; background: {C.card}; border: 1px solid {C.line}">'
           f'<span style="display: flex; align-items: center; gap: 10px">{dot()}值得看的地方 6 处</span>'
           f'<span style="display: flex; gap: 4px">{kbd("n")}{kbd("p")}</span></a>',
           f'<div style="padding: 8px 24px 4px">{label("轮")}</div>']
    for num, title, sub, failed in OUT:
        on = num == SELECTED
        mark = (f'<span style="flex: none; margin-left: auto; padding-left: 8px; display: inline-flex; align-items: center; height: 24px">{dot()}</span>'
                if failed else '')
        out.append(
            f'<a href="#" style="display: flex; gap: 12px; margin: 0 12px; padding: 10px 12px; border-radius: 8px; text-decoration: none; '
            f'background: {C.sel if on else "transparent"}; color: {C.ink}">'
            f'<span style="flex: none; width: 16px; color: {C.faint}; font-size: 13px; line-height: 24px; text-align: right">{num}</span>'
            f'<span style="flex: 1; display: flex; flex-direction: column; min-width: 0">'
            f'<span style="font-weight: {500 if on else 400}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{title}</span>'
            f'<span style="font-size: 13px; color: {C.faint}">{sub}</span></span>{mark}</a>')
    out.append(f'<div style="margin: 4px 12px 0 52px; padding: 6px 12px; font-size: 13.5px; color: {C.faint}">第 61 步 · 自动提交</div>')
    out.append('<div style="flex: 1"></div>')
    out.append(f'<div style="padding: 14px 24px; font-size: 12.5px; color: {C.faint}; display: flex; align-items: center; gap: 6px">{kbd("?")} 全部快捷键</div>')
    return ''.join(out)


def step(num, text, res='', sel=False, bad=False):
    r = (fail(res) if bad else f'<span style="color: {C.muted}">{res}</span>') if res else ''
    return (f'<a href="#" style="display: flex; align-items: baseline; gap: 14px; padding: 9px 12px; margin: 0 -12px; border-radius: 8px; '
            f'background: {C.sel if sel else "transparent"}; color: {C.ink}; text-decoration: none">'
            f'<span style="flex: none; width: 76px; color: {C.faint}; font-size: 13.5px">第 {num} 步</span>'
            f'<span style="flex: 1; min-width: 0; font-size: 14.5px; font-weight: {500 if sel else 400}">{text}</span>'
            f'<span style="flex: none; font-size: 13.5px">{r}</span></a>')


OPEN_BODY = (step('22–24', '查看 dateparse.py、tz.py')
             + step('25', '编辑 dateparse.py', '✗ 被拒', sel=True, bad=True)
             + step('26', '同样的编辑又发了一次', '✗ 被拒', bad=True)
             + step('27', '编辑 dateparse.py', '已应用')
             + step('28', '运行 reproduce.py', '时区保留了'))


def round_row(n, before, res, steps):
    open_ = n == SELECTED
    text, bad = res
    r = fail(text) if bad else f'<span style="color: {C.muted}">{text}</span>'
    head = (f'<a href="#" style="display: flex; align-items: center; gap: 14px; height: 52px; color: {C.ink}; text-decoration: none">'
            f'{icon("down" if open_ else "chev", 16, C.faint)}'
            f'<span style="flex: none; width: 48px; color: {C.faint}; font-size: 14px">第 {n} 轮</span>'
            f'<span style="flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; font-weight: {500 if open_ else 400}">{before} {r}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13px">{steps} 步</span></a>')
    body = f'<div style="padding: 0 0 12px 30px; display: flex; flex-direction: column">{OPEN_BODY}</div>' if open_ else ''
    return f'<section style="border-top: 1px solid {C.line}">{head}{body}</section>'


def codeblock(text):
    return (f'<pre style="margin: 0; padding: 12px 14px; background: {C.code}; border-radius: 8px; font-family: {MONO}; font-size: 12.5px; '
            f'line-height: 1.6; color: {C.ink}; white-space: pre-wrap; overflow: hidden">{text}</pre>')


def detail():
    diff = (f'<span style="color: {C.muted}">  41 │     dt = _parse(raw)</span>\n'
            f'<span style="color: {C.bad}">- 42 │     return dt.replace(tzinfo=None)</span>\n'
            f'+ 42 │       return dt.astimezone(dt.tzinfo)')
    reply = ('E999 IndentationError: unexpected indent\n\n'
             'Your proposed edit has introduced new syntax error(s).\n'
             'Your changes have NOT been applied.\n'
             'DO NOT re-run the same failed edit command.')
    return f'''<div style="padding: 24px 28px; display: flex; flex-direction: column; gap: 18px; overflow: hidden">
<div style="display: flex; align-items: center; gap: 8px">
<span style="flex: 1; color: {C.faint}; font-size: 13px">第 3 轮 · 第 25 步</span>{icon_button("close", "关闭详情")}
</div>
<div style="display: flex; flex-direction: column; gap: 4px">
<h2 style="margin: 0; font-size: 19px; font-weight: 600">编辑 dateparse.py</h2>
<span style="color: {C.bad}">被环境拒绝：缩进错误，改动没有写进去</span>
</div>
<div style="display: flex; flex-direction: column; gap: 8px">{label("这次编辑")}{codeblock(diff)}</div>
<div style="display: flex; flex-direction: column; gap: 8px">{label("环境的回复")}{codeblock(reply)}</div>
<a href="#" style="display: flex; flex-direction: column; gap: 2px; padding: 12px 0; border-top: 1px solid {C.line}; text-decoration: none">
<span style="font-size: 13px; color: {C.faint}">下一步 · 第 26 步</span>
<span style="color: {C.ink}">同样的编辑又发了一次，也被拒</span></a>
<div style="display: flex; align-items: center; gap: 8px; font-size: 13px; color: {C.faint}">
<span style="flex: 1; min-width: 0">rows-00003.parquet · 第 1,842 行</span>
<span style="display: inline-flex; align-items: center; gap: 6px">{kbd("o")} 看原文</span>
</div>
</div>'''


def build():
    center = f'''<span style="color: {C.faint}; font-size: 13px">题目 · 采样 3 / 4</span>
<p style="margin: 0; font-size: 19px; line-height: 1.5; font-weight: 500">解析带偏移的时间（例如 +08:00）时丢了时区，结果变成本地时间。修好它，不要改现有测试。</p>
<p style="margin: 0 0 4px; color: {C.muted}">评测{fail("未通过")}：3 项测试失败。补丁里多了 reproduce.py；第 61 步上下文用尽，自动提交。</p>
<div style="display: flex; flex-direction: column">{''.join(round_row(*r) for r in ROUNDS)}</div>'''
    return reader_shell(TITLE, DS, '对话', outline(), center, detail(), back='Data-group.dc.html')


if __name__ == '__main__':
    write('Data-rollout.dc.html', page('读一条采样', build()))
