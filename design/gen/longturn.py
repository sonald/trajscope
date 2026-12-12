"""LongTurn-gpui.dc.html: fold style 甲 on a long Claude Code turn (64 calls, 19 segments, 7 rounds).
Rounds are collapsed except the one the reader clicked (5) and the last one (7). Synthetic data; the size follows the
local median for turns with 30+ calls (64 calls, 16 segments, 7 rounds; see design/probes/)."""
from parts import *

TITLE2 = '导入改成后台任务队列'
META2 = 'opus-5.5 · 12月12日 10:02–11:31 · 5 回合（都是你）· 96 次工具调用 · 改了 7 个文件 +214 −63 · $4.08'

KIND = {'读': ('#1D2A33', '#8CC8E8'), '改': ('#2E2516', '#F2C27A'), '测试': ('#1E2A22', '#9AD9B0')}

# rounds: (num, title, steps, minutes, fail_tag)
ROUNDS = [
    ('1', '查看 16 个文件，改 4 个文件 → 构建 ✗ 3 个编译错误', 23, 9, ('构建失败', BAD, BAD_BG)),
    ('2', '改 2 个文件 → 构建通过，测试 ✗ 5 项', 6, 4, ('测试失败', BAD, BAD_BG)),
    ('3', '改 jobs/queue.rs → 测试 ✗ 2 项', 9, 6, ('测试失败', BAD, BAD_BG)),
    ('4', '改 jobs/queue.rs → 测试 ✗ 同样的 2 项', 3, 2, ('和上一轮失败的一样', HUMAN, HUMAN_BG)),
    ('5', '改 jobs/queue.rs、import/mod.rs → 测试 ✓ 全部通过', 12, 10, None),
    ('6', '查看 2 个文件，改 lib.rs → 运行检查 ✗ clippy 2 条警告', 5, 3, ('检查有警告', BAD, BAD_BG)),
    ('7', '改 2 个文件 → 运行检查 ✓', 6, 7, None),
]
OPEN = {'5', '7'}


def short(t):
    return t.replace('查看 16 个文件，', '').replace('查看 2 个文件，', '')


def outline():
    chips = ''.join(
        f'<button style="display: inline-flex; gap: 6px; align-items: center; background: {bg}; color: {fg}; border: 1px solid {LINE}; '
        f'border-radius: 999px; padding: 3px 10px; font-size: 12.5px">{t}<strong style="font-weight: 600">{n}</strong></button>'
        for t, n, fg, bg in [('测试失败', '3', BAD, BAD_BG), ('构建失败', '1', BAD, BAD_BG), ('检查有警告', '1', BAD, BAD_BG)])

    def turn(num, text, meta, sel=False, flag=None):
        bg = ACCENT_BG if sel else 'transparent'
        fl = f'<span style="margin-top: 3px">{tag(*flag)}</span>' if flag else ''
        return (f'<a href="#" style="display: flex; gap: 10px; padding: 6px 10px; border-radius: 7px; background: {bg}; color: {INK}; text-decoration: none">'
                f'<span style="flex: none; width: 22px; height: 22px; border-radius: 50%; background: {ACCENT if sel else RAISED}; color: {"#0F1115" if sel else MUTED}; '
                f'font-size: 12px; font-weight: 600; display: flex; align-items: center; justify-content: center">{num}</span>'
                f'<span style="display: flex; flex-direction: column; min-width: 0"><span style="font-size: 13.5px; line-height: 19px; font-weight: {600 if sel else 400}">{text}</span>'
                f'<span style="color: {FAINT}; font-size: 12px">{meta}</span>{fl}</span></a>')

    rounds = ''.join(
        f'<a href="#" style="display: flex; gap: 8px; align-items: baseline; padding: 3px 10px 3px 0; margin-left: 42px; border-radius: 6px; '
        f'background: {RAISED if n == "5" else "transparent"}; color: {INK if n == "5" else MUTED}; text-decoration: none; font-size: 12.5px; line-height: 18px">'
        f'<span style="flex: none; width: 46px; color: {FAINT}; text-align: right; white-space: nowrap">第 {n} 轮</span>'
        f'<span style="min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap">{short(t)}</span></a>'
        for n, t, *_ in ROUNDS)
    items = (f'<a href="#" style="display: flex; align-items: center; gap: 10px; padding: 8px 10px; border-radius: 7px; color: {INK}; '
             f'text-decoration: none; font-size: 14px; font-weight: 500"><span style="width: 22px; text-align: center; color: {MUTED}">≡</span>会话概览</a>'
             + turn('1', '看下导入为什么会卡住请求', '你 · 10:02 · 12 步 · 5 分钟')
             + turn('2', '那就改成后台任务，先说方案', '你 · 10:09 · 3 步 · 2 分钟')
             + turn('3', '可以，按方案 B 做', '你 · 10:14 · 64 步 · 41 分钟 · 7 轮', sel=True, flag=('失败 5 次，最后全部通过', BAD, BAD_BG))
             + f'<div style="display: flex; flex-direction: column; gap: 1px; padding: 2px 0 4px">{rounds}</div>'
             + turn('4', '加个查询导入进度的接口', '你 · 10:58 · 14 步 · 12 分钟')
             + turn('5', '提交吧', '你 · 11:29 · 3 步 · 2 分钟'))
    return f'''<aside aria-label="目录" style="flex: 0 1 310px; min-width: 0; background: {PANEL}; border-right: 1px solid {LINE}; display: flex; flex-direction: column; gap: 12px; padding: 14px 12px; overflow: hidden">
<input aria-label="在这条会话里搜索" placeholder="在这条会话里搜索      /" style="background: {BG}; border: 1px solid {LINE}; border-radius: 7px; color: {INK}; padding: 8px 10px; font-size: 13.5px">
<div style="display: flex; flex-direction: column; gap: 7px">
<span style="color: {MUTED}; font-size: 12.5px">值得看的地方 · 按 n / p 逐个跳</span>
<div style="display: flex; flex-wrap: wrap; gap: 6px">{chips}</div>
</div>
<nav aria-label="回合" style="display: flex; flex-direction: column; gap: 2px">{items}</nav>
</aside>'''


def seg(title, summary, right, flag=None):
    fl = ' ' + tag(*flag) if flag else ''
    return (f'<div style="display: flex; align-items: center; gap: 10px; padding: 4px 10px; border: 1px solid {LINE}; border-radius: 7px; background: {BG}">'
            f'<span style="color: {FAINT}; width: 10px">▸</span>'
            f'<span style="font-size: 13.5px; font-weight: 600; white-space: nowrap">{title}</span>'
            f'<span style="color: {MUTED}; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{summary}</span>{fl}'
            f'<span style="margin-left: auto; color: {FAINT}; font-size: 12.5px; white-space: nowrap">{right}</span></div>')


def c(t):
    return f'<code style="font-family: {MONO}; font-size: 12.5px; color: #CFD6E0; background: {RAISED}; padding: 0 4px; border-radius: 3px">{t}</code>'


def say(text):
    return f'<p style="margin: 2px 4px; color: {INK}; font-size: 14px; line-height: 22px">{text}</p>'


BODY = {
    '5': (seg('排查', '运行 5 条命令，读了 3 个文件', '5 分钟')
          + say(f'两次都是 {c("test_cancel")} 和 {c("test_retry_after_crash")} 挂：取消信号在任务出队前就丢了。把取消标记存进队列表，出队时先检查。')
          + seg('修改 2 个文件', 'jobs/queue.rs +18 −7 · import/mod.rs +4 −2 · 编辑 3 次', '2 分钟')
          + seg('运行测试', '', '3 分钟', flag=('138 项通过', OK, '#16261D'))),
    '7': (seg('修改 2 个文件', 'lib.rs +3 −3 · jobs/mod.rs +1 · 编辑 3 次', '2 分钟')
          + seg('运行检查', 'cargo fmt --check · clippy · test', '5 分钟', flag=('141 项通过 · clippy 无警告', OK, '#16261D'))),
}


def round_row(n, title, steps, mins, flag):
    open_ = n in OPEN
    fl = ' ' + tag(*flag) if flag else ''
    head = (f'<div style="display: flex; align-items: center; gap: 10px; padding: 6px 12px">'
            f'<span style="color: {FAINT}; width: 10px">{"▾" if open_ else "▸"}</span>'
            f'<span style="font-size: 14px; font-weight: 600; white-space: nowrap">第 {n} 轮</span>'
            f'<span style="color: {INK if open_ else MUTED}; font-size: 14px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{title}</span>{fl}'
            f'<span style="margin-left: auto; color: {FAINT}; font-size: 12.5px; white-space: nowrap">{steps} 步 · {mins} 分钟</span></div>')
    if not open_:
        return f'<section style="border: 1px solid {LINE}; border-radius: 8px; background: {PANEL}">{head}</section>'
    why = '你在目录里点了这一轮' if n == '5' else '最后一轮，默认展开'
    return (f'<section style="border: 1px solid {ACCENT if n == "5" else LINE}; border-radius: 8px; background: {PANEL}">{head}'
            f'<div style="display: flex; flex-direction: column; gap: 5px; padding: 0 12px 8px 32px">{BODY[n]}'
            f'<span style="color: {FAINT}; font-size: 12px">{why}</span></div></section>')


toggle = ''.join(
    f'<button style="background: {ACCENT_BG if i == 0 else "transparent"}; color: {INK if i == 0 else MUTED}; border: none; border-radius: 5px; padding: 3px 10px; font-size: 12.5px">{t}</button>'
    for i, t in enumerate(['按轮', '逐条']))

center = f'''<main aria-label="对话" style="flex: 999 1 640px; min-width: 0; display: flex; flex-direction: column; gap: 7px; padding: 14px 28px; overflow: hidden">
<div style="display: flex; align-items: center; gap: 12px">
<h2 style="margin: 0; font-size: 16px; font-weight: 600; color: {INK}">第 3 回合</h2>
<span style="color: {MUTED}; font-size: 13px">你 · <span style="font-family: {MONO}">10:14</span> · 64 步 · 41 分钟</span>
<div role="group" aria-label="显示方式" style="margin-left: auto; display: flex; align-items: center; gap: 2px; background: {BG}; border: 1px solid {LINE}; border-radius: 7px; padding: 2px">{toggle}</div>
<span style="color: {FAINT}; font-size: 12px; font-family: {MONO}">v</span>
</div>
<div style="display: flex; gap: 12px; background: {RAISED}; border: 1px solid {LINE}; border-radius: 10px; padding: 11px 14px">
<span style="flex: none; color: {MUTED}; font-size: 13px; padding-top: 2px">你</span>
<p style="margin: 0; color: {INK}; font-size: 14.5px; line-height: 23px">可以，按方案 B 做：导入放进 {c('jobs')} 队列，{c('POST /imports')} 立即返回任务 id，导入过程中可以取消。</p>
</div>
<p style="margin: 2px 4px 2px; color: {MUTED}; font-size: 13px">7 轮 · 19 段 · 改了 5 个文件 +168 −41 · 构建失败 1 次、测试失败 3 次、检查有警告 1 次，最后全部通过 · 每次构建、测试或检查之后收一轮</p>
{''.join(round_row(*r) for r in ROUNDS)}
<div style="display: flex; flex-direction: column; gap: 4px; border-top: 1px solid {LINE}; padding: 10px 4px 0">
<span style="color: {MUTED}; font-size: 12.5px">回复 · 10:55</span>
<p style="margin: 0; color: {INK}; font-size: 14.5px; line-height: 23px">已改成后台任务：{c('POST /imports')} 立即返回任务 id，导入在 jobs 队列里执行，可以取消。新增 9 项测试，141 项全部通过，clippy 无警告。</p>
</div>
</main>'''

body = f'''<div style="height: 900px; background: {BG}; color: {INK}; font-family: {SANS}; font-size: 14px; display: flex; flex-direction: column; overflow: hidden">
{topbar('对话', title=TITLE2, meta=META2, status=('已提交 7d21b0e', OK))}
<div style="flex: 1; display: flex; min-height: 0; overflow: hidden">
{outline()}
{center}
</div>
{statusbar(KEYS + f'<span><span style="font-family: {MONO}; color: {MUTED}">v</span> 按轮 / 逐条</span>')}
</div>'''

write('LongTurn-gpui.dc.html', page('会话阅读器 · 长回合按轮分组', body, 1440, 900))
