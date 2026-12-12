"""Read-convo: the conversation tab in the v0.3 look. Same synthetic long turn as LongTurn-gpui (turn 3, 7 rounds)."""
import sys
from look import *


TITLE = '导入改成后台任务队列'
CRUMB = 'ledger-api'

TURNS = [
    ('1', '看下导入为什么会卡住请求', '10:02 · 5 分钟', False, []),
    ('2', '那就改成后台任务，先说方案', '10:09 · 2 分钟', False, []),
    ('3', '可以，按方案 B 做', '10:14 · 41 分钟', True, []),
    ('4', '加个查询导入进度的接口', '10:58 · 12 分钟', False, []),
    ('5', '提交吧', '11:29 · 2 分钟', False, []),
]

# (num, before, failure-or-ok, minutes)
ROUNDS = [
    ('1', '改 4 个文件 → 构建', ('✗ 3 个编译错误', True), 9),
    ('2', '改 2 个文件 → 测试', ('✗ 5 项失败', True), 4),
    ('3', '改 jobs/queue.rs → 测试', ('✗ 2 项失败', True), 6),
    ('4', '改 jobs/queue.rs → 测试', ('✗ 还是那 2 项', True), 2),
    ('5', '改 jobs/queue.rs、import/mod.rs → 测试', ('全部通过', False), 10),
    ('6', '改 lib.rs → 检查', ('✗ clippy 2 条警告', True), 3),
    ('7', '改 2 个文件 → 检查', ('通过', False), 7),
]
OPEN = {'5', '7'}


def seg(kind, text, right='', href=None):
    return (f'<a href="{href or "#"}" style="display: flex; align-items: baseline; gap: 14px; padding: 9px 0; color: {C.ink}; text-decoration: none">'
            f'<span style="flex: none; width: 64px; color: {C.muted}; font-size: 14px">{kind}</span>'
            f'<span style="flex: 1; min-width: 0; font-size: 14.5px">{text}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13px">{right}</span></a>')


def round_row(n, before, res, mins, BODY):
    open_ = n in OPEN
    text, bad = res
    r = fail(text) if bad else f'<span style="color: {C.muted}">{text}</span>'
    head = (f'<a href="{"Read-step.dc.html" if n == "3" else "#"}" style="display: flex; align-items: center; gap: 14px; height: 52px; color: {C.ink}; text-decoration: none">'
            f'{icon("down" if open_ else "chev", 16, C.faint)}'
            f'<span style="flex: none; width: 48px; color: {C.faint}; font-size: 14px">第 {n} 轮</span>'
            f'<span style="flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; font-weight: {500 if open_ else 400}">{before} {r}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13px">{mins} 分钟</span></a>')
    body = f'<div style="padding: 0 0 12px 30px; display: flex; flex-direction: column">{BODY[n]}</div>' if open_ else ''
    return f'<section style="border-top: 1px solid {C.line}">{head}{body}</section>'


def build():
    BODY = {
        '5': (seg('排查', '运行 5 条命令，读了 3 个文件', '5 分钟')
              + f'<p style="margin: 4px 0 8px 78px; color: {C.muted}; font-size: 14.5px">两次都是 {mono("test_cancel")} 和 {mono("test_retry_after_crash")} 挂：取消信号在任务出队前就丢了。改成把取消标记存进队列表，出队时先检查。</p>'
              + seg('修改', 'jobs/queue.rs、import/mod.rs', '2 分钟')
              + seg('测试', '138 项全部通过', '3 分钟')),
        '7': (seg('修改', 'lib.rs、jobs/mod.rs', '2 分钟')
              + seg('检查', 'fmt、clippy、test 都通过', '5 分钟')),
    }


    toggle = (f'<div role="group" aria-label="显示方式" style="display: flex; gap: 2px; padding: 3px; border-radius: 9px; background: {C.side}">'
              f'<button style="border: none; border-radius: 7px; padding: 4px 12px; font-size: 13px; background: {C.card}; color: {C.ink}; box-shadow: 0 1px 2px rgba(0,0,0,0.06)">按轮</button>'
              f'<button style="border: none; border-radius: 7px; padding: 4px 12px; font-size: 13px; background: transparent; color: {C.muted}">逐条</button></div>')

    center = f'''<div style="display: flex; align-items: center; gap: 12px">
    <span style="color: {C.faint}; font-size: 13px">第 3 回合 · 你 · 10:14</span>
    <div style="flex: 1"></div>{toggle}
    </div>
    <p style="margin: 0; font-size: 20px; line-height: 1.5; font-weight: 500">可以，按方案 B 做：导入放进 jobs 队列，POST /imports 立即返回任务 id，导入过程中可以取消。</p>
    <p style="margin: 0 0 4px; color: {C.muted}">做了 41 分钟，分 7 轮。前 4 轮和第 6 轮失败，最后全部通过。</p>
    <div style="display: flex; flex-direction: column">{''.join(round_row(*r, BODY) for r in ROUNDS)}</div>
    <div style="border-top: 1px solid {C.line}; padding-top: 20px; display: flex; flex-direction: column; gap: 6px">
    <span style="color: {C.faint}; font-size: 13px">回复 · 10:55</span>
    <p style="margin: 0">已改成后台任务：POST /imports 立即返回任务 id，导入在 jobs 队列里执行，可以取消。新增 9 项测试，141 项全部通过，clippy 无警告。</p>
    </div>'''

    return reader_shell(TITLE, CRUMB, '对话', outline_turns(TURNS, '3'), center)


if __name__ == '__main__':
    DARK = '--dark' in sys.argv
    set_theme(DARK)
    write('Read-convo-dark.dc.html' if DARK else 'Read-convo.dc.html', page('会话阅读器 · 对话', build()))
