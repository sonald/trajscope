"""Ask-answer: 问这条会话 in the reader's right panel. The answer is model-written, every claim cites steps.
Step numbers are session-wide tool calls: turn 3 starts at step 16; round 3 = 45-53, round 4 = 54-56, round 5 = 57-68."""
from look import *
import convo
import ask_send

CONVO = 'Read-convo.dc.html'


def claim(text, steps=None, none=False):
    tail = cite(*steps, href=CONVO) if steps else f'<span style="font-size: 13px; color: {C.faint}; white-space: nowrap">没有依据</span>'
    return f'<p style="margin: 0; line-height: 1.65">{text} {tail}</p>'


answer = model_block(
    claim(f'第 3 轮挂的是 {mono("test_cancel")} 和 {mono("test_retry_after_crash")} 两项。', [38])
    + claim('第 4 轮只改了出队重试的间隔，没有动取消的逻辑，所以这两项原样又挂了一次。', [39, 40, 41])
    + claim('原因到第 5 轮排查时才找到：取消信号在任务出队前就丢了。', [45, 48])
    + claim(f'<span style="color: {C.muted}">它为什么在第 4 轮没有先排查，记录里没有说明。</span>', none=True))

detail = f'''<div style="flex: none; height: 56px; display: flex; align-items: center; gap: 8px; padding: 0 12px 0 24px; border-bottom: 1px solid {C.line}">
<h2 style="flex: 1; margin: 0; font-size: 16px; font-weight: 600">问这条会话</h2>
{icon_button("close", "关闭")}
</div>
<div style="flex: 1; min-height: 0; overflow: hidden; padding: 24px; display: flex; flex-direction: column; gap: 20px">
<div style="display: flex; flex-direction: column; gap: 4px">
<span style="font-size: 13px; color: {C.faint}">你问</span>
<p style="margin: 0; font-size: 16px">{ask_send.QUESTION}</p>
</div>
<div style="display: flex; flex-direction: column; gap: 10px">{answer}</div>
</div>
<form style="flex: none; padding: 16px 24px 20px; border-top: 1px solid {C.line}; display: flex; gap: 10px; align-items: center">
<label for="ask-more" style="flex: 1; display: flex; align-items: center; gap: 10px; height: 44px; padding: 0 12px; border: 1px solid {C.line2}; border-radius: 10px; background: {C.card}">
<input id="ask-more" placeholder="接着问" style="flex: 1; min-width: 0; border: none; outline: none; background: transparent; color: {C.ink}; font-size: 15px">{kbd("a")}</label>
{button("发送")}
</form>'''

# round 4 is the one the answer is about: selected and opened; round 7 stays open as the last round
seg = convo.seg
r4 = (seg('修改', 'jobs/queue.rs', '1 分钟')
      + seg('测试', fail(f'✗ {mono("test_cancel", color=C.bad)}、{mono("test_retry_after_crash", color=C.bad)}'), '1 分钟'))


def build():
    return ask_send.reader_state(open_rounds=('4', '7'), highlight='4', detail=detail, ask_on=True, bodies={'4': r4})


write('Ask-answer.dc.html', page('问这条会话 · 回答', build()))
