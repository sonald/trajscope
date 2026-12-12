"""Read-overview: the overview tab in the v0.3 look. Same synthetic session as Read-convo.
Everything here is assembled from the records (no LLM): asks are turn prompts, outcomes are tool results / git."""
import sys
from look import *
from convo import TITLE, CRUMB, TURNS


def wide_shell(tab, outline, center, max_w=1040):
    return f'''{reader_bar(TITLE, CRUMB, tab)}
<div style="flex: 1; display: flex; min-height: 0">
<nav aria-label="目录" style="flex: none; width: 264px; background: {C.side}; display: flex; flex-direction: column; overflow: hidden">{outline}</nav>
<main style="flex: 1; min-width: 0; overflow: hidden; display: flex; justify-content: center">
<div style="width: 100%; max-width: {max_w}px; padding: 36px 48px; box-sizing: border-box; display: flex; flex-direction: column; gap: 32px">{center}</div>
</main>
</div>'''


def fact(lab, val):
    return (f'<div style="display: flex; flex-direction: column; gap: 2px; min-width: 0">'
            f'<span style="font-size: 13px; color: {C.faint}">{lab}</span><span style="white-space: nowrap">{val}</span></div>')


def row(title, right='', href='#', lead=''):
    return (f'<a href="{href}" style="display: flex; align-items: center; gap: 14px; min-height: 48px; border-bottom: 1px solid {C.line}; '
            f'color: {C.ink}; text-decoration: none">{lead}'
            f'<span style="flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{title}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13.5px">{right}</span></a>')


def num(n):
    return f'<span style="flex: none; width: 16px; text-align: right; color: {C.faint}; font-size: 13px">{n}</span>'


def bar(lab, mins, pct, total_w=100):
    return (f'<div style="display: flex; align-items: center; gap: 14px; height: 36px">'
            f'<span style="flex: none; width: 92px; color: {C.muted}; font-size: 14px">{lab}</span>'
            f'<span style="flex: 1; min-width: 0; height: 8px; border-radius: 4px; background: {C.side}; overflow: hidden">'
            f'<span style="display: block; width: {pct}%; height: 100%; border-radius: 4px; background: {C.muted}"></span></span>'
            f'<span style="flex: none; width: 56px; text-align: right; color: {C.faint}; font-size: 13.5px">{mins} 分钟</span></div>')


def build():
    asks = ''.join(row(t, r, 'Read-convo.dc.html', num(n)) for n, t, r in [
        ('1', '看下导入为什么会卡住请求', '回答了原因'),
        ('2', '那就改成后台任务，先说方案', '给了两个方案'),
        ('3', '可以，按方案 B 做', '改了 5 个文件'),
        ('4', '加个查询导入进度的接口', '改了 2 个文件'),
        ('5', '提交吧', '提交 7d21b0e'),
    ])
    moments = ''.join(row(f'{fail(k)} {t}', r, h) for k, t, r, h in [
        ('构建失败', '3 个编译错误', '第 3 回合 · 第 23 步', 'Read-convo.dc.html'),
        ('测试失败', '5 项', '第 3 回合 · 第 29 步', 'Read-convo.dc.html'),
        ('测试失败', 'test_cancel、test_retry_after_crash', '第 3 回合 · 第 38 步', 'Read-step.dc.html'),
        ('测试失败', '还是那 2 项', '第 3 回合 · 第 41 步', 'Read-convo.dc.html'),
        ('检查有警告', 'clippy 2 条', '第 3 回合 · 第 58 步', 'Read-convo.dc.html'),
    ])
    files = ''.join(row(mono(p, 14), d, 'Read-changes.dc.html') for p, d in [
        ('jobs/queue.rs', '+96 −21'),
        ('import/mod.rs', '+41 −28'),
        ('api/imports.rs', '+38 −9'),
        ('tests/import_jobs.rs', '新文件 +22'),
        ('jobs/mod.rs', '+12 −1'),
        ('lib.rs', '+3 −3'),
        ('Cargo.toml', '+2 −1'),
    ])
    time = (bar('跑命令', 31, 35) + bar('等你', 27, 30) + bar('模型', 19, 21) + bar('读写文件', 12, 14))

    facts = (f'<div style="display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 24px">'
             + fact('时间', '12月12日 10:02–11:31') + fact('模型', 'opus-5.5') + fact('工具调用', '96 次') + fact('花费', '$4.08')
             + '</div>')
    result = (f'<p style="margin: 0; font-size: 18px; line-height: 1.55; font-weight: 500">已提交 7d21b0e。'
              f'141 项测试全部通过，clippy 无警告。</p>')

    left = (f'<section style="display: flex; flex-direction: column; gap: 6px">{label("你问了什么")}<div>{asks}</div></section>'
            f'<section style="display: flex; flex-direction: column; gap: 6px">'
            f'<div style="display: flex; align-items: center; justify-content: space-between">{label("值得看的地方")}'
            f'<span style="display: flex; gap: 4px">{kbd("n")}{kbd("p")}</span></div><div>{moments}</div></section>')
    right = (f'<section style="display: flex; flex-direction: column; gap: 6px">{label("改了哪些文件 · +214 −63")}<div>{files}</div></section>'
             f'<section style="display: flex; flex-direction: column; gap: 6px">{label("时间花在哪 · 1 小时 29 分")}<div>{time}</div></section>')

    center = (f'<div style="display: flex; flex-direction: column; gap: 20px">{result}{facts}</div>'
              f'<div style="display: grid; grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr); gap: 56px; align-items: start">'
              f'<div style="display: flex; flex-direction: column; gap: 32px">{left}</div>'
              f'<div style="display: flex; flex-direction: column; gap: 32px">{right}</div></div>')
    return wide_shell('概览', outline_turns(TURNS, ''), center)


if __name__ == '__main__':
    set_theme('--dark' in sys.argv)
    write('Read-overview.dc.html', page('会话阅读器 · 概览', build()))
