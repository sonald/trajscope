"""Sessions: search across all local sessions (query 时区), results grouped by session, each hit says where it is."""
from look import *

set_theme(False)

Q = '时区'


def hl(text):
    return text.replace(Q, f'<mark style="background: {C.sel}; color: {C.ink}; border-radius: 3px; padding: 0 2px">{Q}</mark>')


def filt(name, value):
    return (f'<button style="display: inline-flex; align-items: center; gap: 6px; height: 34px; padding: 0 10px; border: none; '
            f'border-radius: 8px; background: transparent; color: {C.muted}; font-size: 14px">'
            f'{name}<span style="color: {C.ink}">{value}</span>{icon("down", 14, C.faint)}</button>')


def hit(snippet, where, href):
    return (f'<a href="{href}" style="display: flex; align-items: baseline; gap: 20px; min-height: 44px; padding: 10px 0 10px 28px; '
            f'box-sizing: border-box; color: {C.ink}; text-decoration: none">'
            f'<span style="flex: 1; min-width: 0; color: {C.muted}; font-size: 14.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{hl(snippet)}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13.5px">{where}</span></a>')


def group(title, project, date, hits, more=0):
    head = (f'<div style="display: flex; align-items: baseline; gap: 14px; padding: 16px 0 4px">'
            f'<a href="Read-convo.dc.html" style="flex: 1; min-width: 0; color: {C.ink}; font-weight: 500; text-decoration: none; '
            f'white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{title}</a>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13.5px">{project}</span>'
            f'<span style="flex: none; width: 64px; text-align: right; color: {C.faint}; font-size: 13.5px">{date}</span></div>')
    m = (f'<a href="Read-convo.dc.html" style="display: block; padding: 4px 0 8px 28px; font-size: 14px">还有 {more} 处</a>' if more else '')
    return f'<section style="border-bottom: 1px solid {C.line}; padding-bottom: 6px">{head}{"".join(hits)}{m}</section>'


groups = (
    group('修复 CSV 导入的时区错位', 'ledger-api', '12月11日', [
        hit('你：导入后时间早 8 小时，查下是不是时区的问题', '第 1 回合 · 你的提问', 'Read-convo.dc.html'),
        hit('没有时区的时间按 UTC 解析，default_timezone 没有生效', '第 2 回合 · 第 14 步', 'Read-step.dc.html'),
        hit('新增 default_timezone 配置，导入时按它解析不带时区的时间', '第 2 回合 · 回复', 'Read-convo.dc.html'),
    ], more=3)
    + group('报表按用户时区显示', 'web-console', '12月9日', [
        hit('你：日报的日期按用户所在时区切，不要按服务器', '第 1 回合 · 你的提问', 'Read-convo.dc.html'),
        hit('formatDate 增加 tz 参数，默认取用户设置里的时区', '第 1 回合 · 第 9 步', 'Read-step.dc.html'),
    ])
    + group('定时任务统一改用 UTC', 'infra-scripts', '12月3日', [
        hit('cron 表达式原来按机器本地时区执行，迁移后会差 8 小时', '第 2 回合 · 第 6 步', 'Read-step.dc.html'),
    ])
)

filters = (f'<div style="display: flex; align-items: center; gap: 4px; margin: -12px 0 -8px -10px">'
           f'{filt("项目", "全部")}{filt("时间", "最近 30 天")}{filt("来源", "全部")}{filt("结果", "全部")}'
           f'<span style="flex: 1"></span><span style="color: {C.faint}; font-size: 13.5px">3 个会话 · 9 处</span></div>')

inner = (page_title('会话')
         + search_box('搜索会话、命令、文件名', value=Q, big=True)
         + filters
         + f'<div style="display: flex; flex-direction: column">{groups}</div>')

body = app_shell('会话', content(inner, gap=28))
write('Sessions.dc.html', page('会话 · 搜索', body))
