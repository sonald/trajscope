"""Read-step: the conversation tab with one step selected (turn 3, round 3, step 38: tests fail) and the detail panel open.
Step numbers count tool calls from 1 within a turn (03 §8): round 3 = steps 30-38."""
import sys
from look import *
from convo import TITLE, CRUMB, TURNS, ROUNDS, seg

OPEN = {'3', '7'}


def sel_seg(kind, text, right):
    return (f'<a href="#" aria-current="true" style="display: flex; align-items: baseline; gap: 14px; padding: 9px 12px; margin: 0 -12px; '
            f'border-radius: 8px; background: {C.sel}; color: {C.ink}; text-decoration: none">'
            f'<span style="flex: none; width: 64px; color: {C.muted}; font-size: 14px">{kind}</span>'
            f'<span style="flex: 1; min-width: 0; font-size: 14.5px">{text}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13px">{right}</span></a>')


def round_row(n, before, res, mins, body):
    open_ = n in OPEN
    text, bad = res
    r = fail(text) if bad else f'<span style="color: {C.muted}">{text}</span>'
    head = (f'<a href="#" style="display: flex; align-items: center; gap: 14px; height: 52px; color: {C.ink}; text-decoration: none">'
            f'{icon("down" if open_ else "chev", 16, C.faint)}'
            f'<span style="flex: none; width: 48px; color: {C.faint}; font-size: 14px">第 {n} 轮</span>'
            f'<span style="flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; font-weight: {500 if open_ else 400}">{before} {r}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13px">{mins} 分钟</span></a>')
    b = f'<div style="padding: 0 0 12px 30px; display: flex; flex-direction: column">{body[n]}</div>' if open_ else ''
    return f'<section style="border-top: 1px solid {C.line}">{head}{b}</section>'


def out_line(t, color=None):
    return f'<div style="white-space: pre; color: {color or C.ink}">{t}</div>'


def build():
    body = {
        '3': (seg('查看', 'jobs/queue.rs、jobs/mod.rs', '1 分钟')
              + seg('修改', 'jobs/queue.rs', '3 分钟')
              + sel_seg('测试', fail('✗ 2 项失败'), '2 分钟')),
        '7': (seg('修改', 'lib.rs、jobs/mod.rs', '2 分钟')
              + seg('检查', 'fmt、clippy、test 都通过', '5 分钟')),
    }
    center = f'''<div style="display: flex; align-items: center; gap: 12px">
<span style="color: {C.faint}; font-size: 13px">第 3 回合 · 你 · 10:14</span>
</div>
<p style="margin: 0; font-size: 20px; line-height: 1.5; font-weight: 500">可以，按方案 B 做：导入放进 jobs 队列，POST /imports 立即返回任务 id，导入过程中可以取消。</p>
<div style="display: flex; flex-direction: column">{''.join(round_row(*r, body) for r in ROUNDS)}</div>'''

    output = (f'<div style="background: {C.code}; border-radius: 10px; padding: 14px 16px; font-family: {MONO}; font-size: 13px; line-height: 1.65; overflow: hidden">'
              + out_line('running 138 tests')
              + out_line('test import::tests::parse_header ... ok')
              + out_line('test import::tests::skip_bom ... ok')
              + f'<a href="#" style="display: block; margin: 6px 0; font-family: {SANS}; font-size: 13px">中间 129 行已折叠 · 展开</a>'
              + out_line('failures:')
              + out_line('  jobs::queue::tests::test_cancel', C.bad)
              + out_line('  jobs::queue::tests::test_retry_after_crash', C.bad)
              + out_line('')
              + out_line('test result: FAILED. 136 passed; 2 failed')
              + '</div>')

    def nav_step(dirn, n, t, href='#'):
        return (f'<a href="{href}" style="flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; padding: 10px 0; color: {C.ink}; text-decoration: none; '
                f'text-align: {"left" if dirn == "上一步" else "right"}">'
                f'<span style="font-size: 13px; color: {C.faint}">{dirn} · 第 {n} 步</span>'
                f'<span style="white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{t}</span></a>')

    detail = f'''<div style="flex: 1; min-height: 0; overflow: hidden; padding: 24px 28px; display: flex; flex-direction: column; gap: 22px">
<div style="display: flex; align-items: center; gap: 8px">
<span style="flex: 1; font-size: 13px; color: {C.faint}">第 3 回合 · 第 3 轮 · 第 38 步</span>
{icon_button("close", "关闭详情")}
</div>
<div style="display: flex; flex-direction: column; gap: 6px; margin-top: -12px">
<h2 style="margin: 0; font-size: 20px; font-weight: 600">运行测试</h2>
<p style="margin: 0">{fail('2 项失败')}<span style="color: {C.muted}">，136 项通过 · 1 分 48 秒</span></p>
</div>
<div style="display: flex; flex-direction: column; gap: 8px">{label("命令")}{mono("cargo test -p ledger-api", 14)}</div>
<div style="display: flex; flex-direction: column; gap: 8px">
<div style="display: flex; align-items: center; justify-content: space-between">{label("输出")}<button style="border: none; background: transparent; color: {C.accent}; font-size: 13px; padding: 0">复制</button></div>
{output}
</div>
<div style="display: flex; align-items: center; justify-content: space-between; gap: 12px">
<span style="color: {C.muted}; font-size: 14px">原文第 1,284 行</span>
<a href="Read-raw.dc.html" style="display: inline-flex; align-items: center; gap: 8px; font-size: 14px">在原文里打开 {kbd("o")}</a>
</div>
<div style="flex: 1"></div>
<div style="display: flex; gap: 20px; border-top: 1px solid {C.line}">
{nav_step("上一步", 37, "修改 jobs/queue.rs")}
{nav_step("下一步", 39, "修改 jobs/queue.rs")}
</div>
</div>'''
    return reader_shell(TITLE, CRUMB, '对话', outline_turns(TURNS, '3'), center, detail=detail)


if __name__ == '__main__':
    set_theme('--dark' in sys.argv)
    write('Read-step.dc.html', page('会话阅读器 · 选中一步', build()))
