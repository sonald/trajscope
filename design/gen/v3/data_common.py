"""Shared data for the researcher-line boards (fork C). Fictional dataset: example-lab/swe-fix-rollouts."""
from look import *

DS = 'example-lab/swe-fix-rollouts'

# (title, samples, passed, avg_steps, end)  -- the "有对有错" filter: 1-3 of 4 passed
TASKS = [
    ('修复分页参数越界', 4, 3, 27, '提交'),
    ('日期解析丢时区', 4, 2, 39, '提交'),
    ('配置热加载后旧值残留', 4, 1, 41, '步数用尽'),
    ('CSV 导出漏掉最后一行', 4, 3, 19, '提交'),
    ('重试时重复记账', 4, 1, 46, '上下文用尽'),
    ('大文件上传进度停在 99%', 4, 2, 38, '提交'),
    ('缓存键没区分大小写', 4, 3, 22, '提交'),
    ('并发写日志时行被截断', 4, 1, 52, '步数用尽'),
    ('空列表排序报错', 4, 2, 17, '提交'),
    ('URL 参数被重复转义', 4, 2, 29, '提交'),
    ('时间范围查询包含了结束日', 4, 1, 33, '提交'),
    ('删除用户后会话没失效', 4, 3, 26, '提交'),
    ('导入时忽略了 BOM', 4, 2, 21, '提交'),
]
SELECTED = '日期解析丢时区'

FILTERS = [('全部', '1,200'), ('有对有错', '318'), ('全对', '241'), ('全错', '583'), ('未评测', '58')]


def filter_tabs(active, items=FILTERS):
    out = []
    for name, n in items:
        on = name == active
        out.append(
            f'<button style="display: inline-flex; align-items: center; gap: 6px; height: 36px; padding: 0 14px; border: none; border-radius: 8px; '
            f'background: {C.sel if on else "transparent"}; color: {C.ink if on else C.muted}; font-size: 14.5px; font-weight: {500 if on else 400}">'
            f'{name}<span style="font-size: 13px; color: {C.faint}">{n}</span></button>')
    return f'<div role="tablist" aria-label="按结果筛选" style="display: flex; gap: 4px; flex-wrap: wrap">{"".join(out)}</div>'


def back_row(href, text):
    return (f'<div style="flex: none; height: 56px; display: flex; align-items: center; gap: 8px; padding: 0 20px 0 12px; border-bottom: 1px solid {C.line}">'
            f'{icon_button("back", "返回", href)}<span style="color: {C.muted}; font-size: 14px">{text}</span></div>')


def td(inner, sel=False, right=False, extra=''):
    bg = f'background: {C.sel}; ' if sel else ''
    al = 'text-align: right; ' if right else ''
    return f'<td style="{bg}{al}{extra}">{inner}</td>'
