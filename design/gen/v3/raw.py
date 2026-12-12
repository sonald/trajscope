"""Read-raw: the raw tab, on the record behind turn 3 step 38 (the failing test). Left: records around it, and the JSON
paths of the selected record (JSON Pointer, indices from 0). Centre: the source text of the record ("源文本": string
escapes decoded, nothing re-serialised). Right: where it is in the file. Line numbers count from 1."""
import sys
from look import *
from convo import TITLE, CRUMB

RECORDS = [
    ('1,279', '模型 · 文本', False),
    ('1,280', '模型 · 调用 Edit', False),
    ('1,281', '结果 · Edit', False),
    ('1,282', '模型 · 调用 Bash', False),
    ('1,283', '进度 · Bash', False),
    ('1,284', '结果 · Bash', True),
    ('1,285', '模型 · 思考', False),
    ('1,286', '模型 · 调用 Edit', False),
]
PATHS = ['/type', '/message/role', '/message/content/0/tool_use_id', '/message/content/0/is_error', '/message/content/0/content', '/timestamp']
SHORT = {p: ('…' + p[len('/message/content'):] if p.startswith('/message/content/') else p) for p in PATHS}
SEL_PATH = '/message/content/0/content'


def tree():
    out = [f'<div style="padding: 20px 24px 8px">{label("第 3 回合的记录 · 第 1,192–1,301 行")}</div>']
    for n, t, bad in RECORDS:
        on = n == '1,284'
        mark = f'<span style="flex: none; display: inline-flex">{dot()}</span>' if bad else ''
        out.append(
            f'<a href="#" style="display: flex; align-items: center; gap: 12px; margin: 0 12px; height: 40px; padding: 0 12px; border-radius: 8px; '
            f'background: {C.sel if on else "transparent"}; color: {C.ink}; text-decoration: none">'
            f'<span style="flex: none; width: 44px; font-size: 13px; color: {C.faint}; text-align: right">{n}</span>'
            f'<span style="flex: 1; min-width: 0; font-weight: {500 if on else 400}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{t}</span>{mark}</a>')
        if on:
            for p in PATHS:
                s = p == SEL_PATH
                out.append(
                    f'<a href="#" style="display: block; margin: 0 12px 0 68px; padding: 4px 10px; border-radius: 6px; font-family: {MONO}; font-size: 12.5px; '
                    f'color: {C.ink if s else C.muted}; background: {C.card if s else "transparent"}; text-decoration: none; white-space: nowrap; overflow: hidden; text-overflow: ellipsis" title="{p}">{SHORT[p]}</a>')
    out.append('<div style="flex: 1"></div>')
    out.append(f'<div style="padding: 14px 24px; font-size: 12.5px; color: {C.faint}; display: flex; align-items: center; gap: 6px">{kbd("?")} 全部快捷键</div>')
    return ''.join(out)


def switch(opts, on):
    b = ''.join(
        f'<button style="border: none; border-radius: 7px; padding: 4px 12px; font-size: 13px; '
        f'background: {C.card if o == on else "transparent"}; color: {C.ink if o == on else C.muted}; '
        f'{"box-shadow: 0 1px 2px rgba(0,0,0,0.06)" if o == on else ""}">{o}</button>' for o in opts)
    return f'<div role="group" aria-label="显示方式" style="display: flex; gap: 2px; padding: 3px; border-radius: 9px; background: {C.side}">{b}</div>'


def source():
    k = lambda t: f'<span style="color: {C.muted}">{t}</span>'
    sel = (f'<span style="background: {C.sel}; border-radius: 3px">running 138 tests\n'
           f'test import::tests::parse_header ... ok\n'
           f'test import::tests::skip_bom ... ok\n'
           f'test import::tests::utc_offset ... ok\n'
           f'<span style="color: {C.faint}">……（中间 126 行）</span>\n'
           f'failures:\n'
           f'  jobs::queue::tests::test_cancel\n'
           f'  jobs::queue::tests::test_retry_after_crash\n\n'
           f'test result: FAILED. 136 passed; 2 failed</span>')
    text = (k('{"parentUuid":"7c1e…","type":') + '"user"' + k(',"message":{"role":') + '"user"'
            + k(',"content":[{"type":') + '"tool_result"' + k(',"tool_use_id":') + '"toolu_01H8…"'
            + k(',"is_error":') + 'true' + k(',"content":"') + sel + k('"}]},"uuid":"b42f…","timestamp":')
            + '"2026-12-12T02:33:28.114Z"' + k('}'))
    return (f'<pre style="margin: 0; padding: 18px 20px; border-radius: 10px; background: {C.code}; font-family: {MONO}; font-size: 13.5px; '
            f'line-height: 1.7; white-space: pre-wrap; word-break: break-all; color: {C.ink}">{text}</pre>')


def where(lab, val):
    return (f'<div style="display: flex; flex-direction: column; gap: 2px; padding: 12px 0; border-bottom: 1px solid {C.line}">'
            f'<span style="font-size: 13px; color: {C.faint}">{lab}</span><span style="min-width: 0; overflow-wrap: anywhere">{val}</span></div>')


def build():
    center = (f'<div style="display: flex; align-items: center; gap: 12px">'
              f'<span style="flex: 1; min-width: 0; font-family: {MONO}; font-size: 13.5px; color: {C.muted}">第 1,284 行 {SEL_PATH}</span>'
              f'{switch(["渲染", "源文本", "原始写法"], "源文本")}</div>'
              + source())
    detail = (f'<div style="flex: 1; min-height: 0; overflow: hidden; padding: 24px 28px; display: flex; flex-direction: column; gap: 4px">'
              f'{label("位置")}'
              + where('文件', mono('~/.claude/projects/-work-ledger-api/9f2c41d0.jsonl', 13))
              + where('行号', '第 1,284 行')
              + where('字节区间', '2,381,904–2,386,117（4,213 字节）')
              + where('JSON 路径', mono(SEL_PATH, 13))
              + where('对应', '<a href="Read-step.dc.html">第 3 回合 · 第 3 轮 · 第 38 步</a>')
              + f'<div style="display: flex; flex-direction: column; gap: 4px; margin-top: 24px">{label("复制")}'
              + ''.join(f'<button style="text-align: left; border: none; background: transparent; padding: 8px 0; color: {C.accent}; font-size: 14.5px">{t}</button>'
                        for t in ['复制原文（这一行的源字节）', '复制 JSON 子树', '复制解码后的值'])
              + '</div></div>')
    return f'''{reader_bar(TITLE, CRUMB, '原文')}
<div style="flex: 1; display: flex; min-height: 0">
<nav aria-label="记录" style="flex: none; width: 264px; background: {C.side}; display: flex; flex-direction: column; overflow: hidden">{tree()}</nav>
<main style="flex: 1; min-width: 0; overflow: hidden; display: flex; justify-content: center">
<div style="width: 100%; max-width: 760px; padding: 36px 40px; box-sizing: border-box; display: flex; flex-direction: column; gap: 18px">{center}</div>
</main>
<aside aria-label="位置" style="flex: none; width: 380px; border-left: 1px solid {C.line}; background: {C.card}; display: flex; flex-direction: column; overflow: hidden">{detail}</aside>
</div>'''


if __name__ == '__main__':
    set_theme('--dark' in sys.argv)
    write('Read-raw.dc.html', page('会话阅读器 · 原文', build()))
