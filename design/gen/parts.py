"""Shared pieces of the v0.2 session reader (desktop): top bar, outline, status bar."""
from common import *

TITLE = '修复 CSV 导入的时区错位'
META = 'opus-5.5 · 12月11日 09:12–15:22 · 9 回合（你 8，系统 1）· 109 次工具调用，其中子代理 35 · 改了 5 个文件 +101 −14 · $3.12'
TABS = ['概览', '对话', '改动', '时间线', '原文']


def topbar(active, title=TITLE, crumb='Claude Code / ledger-api', meta=META, status=('已提交 a1c9e04', OK)):
    tabs = ''.join(
        f'<button style="background: none; border: none; border-bottom: 2px solid {ACCENT if t == active else "transparent"}; '
        f'color: {INK if t == active else MUTED}; padding: 8px 2px 9px; font-size: 14px; font-weight: {600 if t == active else 400}">'
        f'{t}<span style="color: {FAINT}; font-family: {MONO}; font-size: 11px; margin-left: 5px">{i + 1}</span></button>'
        for i, t in enumerate(TABS))
    st = tag(status[0], fg=status[1], bg=status[2] if len(status) > 2 else '#16261D') if status else ''
    return f'''<header style="display: flex; flex-direction: column; gap: 6px; padding: 12px 20px 0; background: {PANEL}; border-bottom: 1px solid {LINE}">
<div style="display: flex; flex-wrap: wrap; align-items: center; gap: 12px; min-width: 0">
<button aria-label="返回会话列表" style="background: {RAISED}; border: 1px solid {LINE}; color: {MUTED}; border-radius: 6px; padding: 4px 10px; font-size: 13px">← 会话列表</button>
<span style="color: {FAINT}; font-size: 13px">{crumb}</span>
<h1 style="margin: 0; font-size: 18px; font-weight: 600; color: {INK}">{title}</h1>
{st}
</div>
<div style="display: flex; flex-wrap: wrap; align-items: flex-end; justify-content: space-between; gap: 8px 24px">
<p style="margin: 0 0 9px; color: {MUTED}; font-size: 13px">{meta}</p>
<nav aria-label="视图" style="display: flex; gap: 22px">{tabs}</nav>
</div>
</header>'''


# outline entries: (kind, num, who, time, text, meta, flag)
OUTLINE = [
    ('turn', '1', '你', '09:12', '导入后时间早 8 小时，查原因', '14 步 · 4 分钟', None),
    ('turn', '2', '你', '09:20', '加 default_timezone 配置', '31 步 · 24 分钟', ('测试失败 2 次，已修复', BAD, BAD_BG)),
    ('turn', '3', '你', '09:46', '顺便改 migrations 的字段类型', '2 步', ('被你中断', HUMAN, HUMAN_BG)),
    ('turn', '4', '你', '09:47', '停，migrations 别动，撤掉', '2 步', ('你的纠正', HUMAN, HUMAN_BG)),
    ('turn', '5', '你', '10:02', '用子代理查其他导入入口', '5 步 · 子代理 2 个', None),
    ('sub', '', '子代理', '', '检查 importers/', '23 步 · 1 次报错', None),
    ('sub', '', '子代理', '', '检查 cli/ 和 jobs/', '12 步', None),
    ('event', '', '', '10:21', '上下文自动压缩 168k → 31k', '', None),
    ('turn', '6', '你', '10:21', '这两处也修了，推分支跑 CI', '9 步 · 10 分钟', None),
    ('event', '', '', '', '你离开了 3 小时 41 分', '', None),
    ('turn', '7', '系统', '14:12', '后台任务完成：CI 有 1 项失败', '3 步', ('系统触发', SYS, '#231C33')),
    ('event', '', '', '', '你离开了 50 分', '', None),
    ('turn', '8', '你', '15:05', '看下 test_dst 怎么挂的，修一下', '6 步 · 9 分钟', None),
    ('turn', '9', '你', '15:20', '写个 commit message 提交', '2 步 · 2 分钟', None),
]

CHIPS = [('测试失败', '2', BAD, BAD_BG), ('你中断', '1', HUMAN, HUMAN_BG), ('你纠正', '1', HUMAN, HUMAN_BG),
         ('CI 失败', '1', BAD, BAD_BG), ('上下文压缩', '1', MUTED, RAISED)]


def outline(selected, overview_selected=False):
    chips = ''.join(
        f'<button style="display: inline-flex; gap: 6px; align-items: center; background: {bg}; color: {fg}; border: 1px solid {LINE}; '
        f'border-radius: 999px; padding: 3px 10px; font-size: 12.5px">{t}<strong style="font-weight: 600">{n}</strong></button>'
        for t, n, fg, bg in CHIPS)
    items = []
    ov_bg = ACCENT_BG if overview_selected else 'transparent'
    items.append(f'<a href="#" style="display: flex; align-items: center; gap: 10px; padding: 8px 10px; border-radius: 7px; background: {ov_bg}; '
                 f'color: {INK}; text-decoration: none; font-size: 14px; font-weight: 500">'
                 f'<span style="width: 22px; text-align: center; color: {MUTED}">≡</span>会话概览</a>')
    for kind, num, who, time, text, meta, flag in OUTLINE:
        if kind == 'event':
            t = f'<span style="font-family: {MONO}">{time}</span> ' if time else ''
            items.append(f'<div style="display: flex; align-items: center; gap: 8px; padding: 4px 10px 4px 42px; color: {FAINT}; font-size: 12px">'
                         f'<span style="flex: 1; height: 1px; background: {LINE}; max-width: 14px"></span>{t}{text}</div>')
            continue
        sel = num == selected and kind == 'turn'
        bg = ACCENT_BG if sel else 'transparent'
        if kind == 'sub':
            items.append(f'<a href="#" style="display: flex; flex-direction: column; gap: 1px; padding: 5px 10px 5px 42px; border-radius: 7px; '
                         f'color: {INK}; text-decoration: none; font-size: 13px">'
                         f'<span><span style="color: {SYS}">子代理</span> · {text}</span>'
                         f'<span style="color: {FAINT}; font-size: 12px">{meta}</span></a>')
            continue
        who_c = SYS if who == '系统' else MUTED
        fl = ''
        if flag:
            fl = f'<span style="margin-top: 3px">{tag(flag[0], fg=flag[1], bg=flag[2])}</span>'
        items.append(f'<a href="#" style="display: flex; gap: 10px; padding: 7px 10px; border-radius: 7px; background: {bg}; color: {INK}; text-decoration: none">'
                     f'<span style="flex: none; width: 22px; height: 22px; border-radius: 50%; background: {RAISED if not sel else ACCENT}; color: {MUTED if not sel else "#0F1115"}; '
                     f'font-size: 12px; font-weight: 600; display: flex; align-items: center; justify-content: center">{num}</span>'
                     f'<span style="display: flex; flex-direction: column; min-width: 0">'
                     f'<span style="font-size: 13.5px; line-height: 19px; font-weight: {600 if sel else 400}">{text}</span>'
                     f'<span style="color: {FAINT}; font-size: 12px"><span style="color: {who_c}">{who}</span> · <span style="font-family: {MONO}">{time}</span> · {meta}</span>'
                     f'{fl}</span></a>')
    return f'''<aside aria-label="目录" style="flex: 0 1 290px; min-width: 0; background: {PANEL}; border-right: 1px solid {LINE}; display: flex; flex-direction: column; gap: 12px; padding: 14px 12px; overflow: hidden">
<input aria-label="在这条会话里搜索" placeholder="在这条会话里搜索      /" style="background: {BG}; border: 1px solid {LINE}; border-radius: 7px; color: {INK}; padding: 8px 10px; font-size: 13.5px">
<div style="display: flex; flex-direction: column; gap: 7px">
<span style="color: {MUTED}; font-size: 12.5px">值得看的地方 · 按 n / p 逐个跳</span>
<div style="display: flex; flex-wrap: wrap; gap: 6px">{chips}</div>
</div>
<nav aria-label="回合" style="display: flex; flex-direction: column; gap: 2px">{''.join(items)}</nav>
</aside>'''


def statusbar(text):
    return (f'<footer style="display: flex; flex-wrap: wrap; gap: 18px; padding: 6px 20px; background: {PANEL}; border-top: 1px solid {LINE}; '
            f'color: {FAINT}; font-size: 12px">{text}</footer>')


KEYS = ''.join(f'<span><span style="font-family: {MONO}; color: {MUTED}">{k}</span> {v}</span>' for k, v in [
    ('j k', '上下移动'), ('Enter', '展开 / 看详情'), ('n p', '下一个 / 上一个值得看的地方'), ('1–5', '切换视图'),
    ('/', '搜索'), ('o', '看原文'), ('Esc', '关闭详情')])
