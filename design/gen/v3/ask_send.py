"""Ask-send: the send list shown before the first LLM call in a project, over the Read-convo state. Synthetic data.
Also provides reader_state() for ask_answer.py (same conversation, optional highlighted round, ask button in the bar)."""
from look import *
import convo

STEP0 = {'1': 16, '2': 39, '3': 45, '4': 54, '5': 57, '6': 69, '7': 74}   # first step of each round (turn 3 starts at step 16)


def round_row(n, before, res, mins, body, open_, hl=False):
    text, bad = res
    r = fail(text) if bad else f'<span style="color: {C.muted}">{text}</span>'
    head = (f'<a href="#" style="display: flex; align-items: center; gap: 14px; height: 52px; padding: 0 {12 if hl else 0}px; margin: 0 {-12 if hl else 0}px; '
            f'border-radius: 8px; background: {C.sel if hl else "transparent"}; color: {C.ink}; text-decoration: none"{" aria-current=\"true\"" if hl else ""}>'
            f'{icon("down" if open_ else "chev", 16, C.faint)}'
            f'<span style="flex: none; width: 48px; color: {C.faint}; font-size: 14px">第 {n} 轮</span>'
            f'<span style="flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; font-weight: {500 if open_ or hl else 400}">{before} {r}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13px">{mins} 分钟</span></a>')
    b = f'<div style="padding: 0 0 12px 30px; display: flex; flex-direction: column">{body}</div>' if open_ else ''
    return f'<section style="border-top: 1px solid {C.line}">{head}{b}</section>'


def reader_state(open_rounds=('5', '7'), highlight=None, detail=None, ask_on=False, bodies=None):
    seg = convo.seg
    BODY = {
        '5': (seg('排查', '运行 5 条命令，读了 3 个文件', '5 分钟')
              + f'<p style="margin: 4px 0 8px 78px; color: {C.muted}; font-size: 14.5px">两次都是 {mono("test_cancel")} 和 {mono("test_retry_after_crash")} 挂：取消信号在任务出队前就丢了。改成把取消标记存进队列表，出队时先检查。</p>'
              + seg('修改', 'jobs/queue.rs、import/mod.rs', '2 分钟')
              + seg('测试', '138 项全部通过', '3 分钟', href='Read-step.dc.html')),
        '7': (seg('修改', 'lib.rs、jobs/mod.rs', '2 分钟')
              + seg('检查', 'fmt、clippy、test 都通过', '5 分钟')),
    }
    BODY.update(bodies or {})
    rows = ''.join(round_row(n, b, r, m, BODY.get(n, ''), n in open_rounds, n == highlight) for n, b, r, m in convo.ROUNDS)
    center = f'''<div style="display: flex; align-items: center; gap: 12px">
<span style="color: {C.faint}; font-size: 13px">第 3 回合 · 你 · 10:14</span>
</div>
<p style="margin: 0; font-size: 20px; line-height: 1.5; font-weight: 500">可以，按方案 B 做：导入放进 jobs 队列，POST /imports 立即返回任务 id，导入过程中可以取消。</p>
<p style="margin: 0 0 4px; color: {C.muted}">做了 41 分钟，分 7 轮。前 4 轮和第 6 轮失败，最后全部通过。</p>
<div style="display: flex; flex-direction: column">{rows}</div>'''
    ask_btn = (f'<a href="Ask-answer.dc.html" aria-label="问这条会话" style="width: 36px; height: 36px; display: inline-flex; align-items: center; '
               f'justify-content: center; border-radius: 8px; background: {C.sel if ask_on else "transparent"}">{icon("ask", 18, C.ink if ask_on else C.muted)}</a>')
    return reader_shell(convo.TITLE, convo.CRUMB, '对话', outline_turns(convo.TURNS, '3'), center, detail=detail, right_extra=ask_btn)


QUESTION = '为什么第 4 轮又挂了同样的两项？'


def send_row(title, fact):
    return (f'<div style="display: flex; align-items: center; gap: 14px; min-height: 52px; border-bottom: 1px solid {C.line}">'
            f'<span style="flex: 1; min-width: 0">{title}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13.5px">{fact}</span>'
            f'<a href="#" aria-label="查看{title}" style="flex: none; display: inline-flex; width: 28px; justify-content: center">{icon("chev", 16, C.faint)}</a></div>')


def dialog():
    return f'''<div style="display: flex; flex-direction: column; gap: 6px">
<h2 style="margin: 0; font-size: 20px; font-weight: 600">发送给模型之前</h2>
<p style="margin: 0; color: {C.muted}">这个项目第一次用。下面是这次要发出去的内容。</p>
</div>
<div style="display: flex; flex-direction: column; gap: 4px">
<span style="font-size: 13px; color: {C.faint}">你的问题</span>
<p style="margin: 0; font-size: 16px">{QUESTION}</p>
</div>
<div style="display: flex; flex-direction: column; border-top: 1px solid {C.line}">
{send_row("这条会话的目录", "5 个回合的标题")}
{send_row("第 3 回合里相关的 9 步", "命令和完整输出")}
</div>
<dl style="margin: 0; display: grid; grid-template-columns: 72px minmax(0, 1fr); row-gap: 6px; column-gap: 12px">
<dt style="color: {C.faint}">大小</dt><dd style="margin: 0">约 26,700 token · 约 $0.09</dd>
<dt style="color: {C.faint}">发给</dt><dd style="margin: 0">api.anthropic.com · claude-sonnet-5.5</dd>
</dl>
<label for="no-ask" style="display: flex; align-items: center; gap: 10px; min-height: 44px; cursor: pointer">
<input type="checkbox" id="no-ask" style="width: 18px; height: 18px; margin: 0; accent-color: {C.ink}">这个项目以后不用再问</label>
<div style="display: flex; justify-content: flex-end; gap: 12px">
{button("取消", href="Read-convo.dc.html")}{button("发送", primary=True, href="Ask-answer.dc.html")}
</div>'''


if __name__ == '__main__':
    write('Ask-send.dc.html', page('问这条会话 · 发送前的清单', overlay(reader_state(), dialog(), width=600)))
