"""Stats: this week's spend and time for local sessions, by project and by day, plus the costliest sessions."""
from look import *

set_theme(False)

# by project (cost $): sums to 63.40
PROJ = [('ledger-api', 31.20), ('web-console', 18.70), ('infra-scripts', 9.10), ('其他 3 个项目', 4.40)]
# by day (cost $): sums to 63.40
DAYS = [('6日', 4.10), ('7日', 2.30), ('8日', 11.80), ('9日', 9.60), ('10日', 13.20), ('11日', 12.90), ('12日', 9.50)]
TOP = [
    ('导入改成后台任务队列', 'ledger-api', '$4.08', '1 小时 29 分'),
    ('修复 CSV 导入的时区错位', 'ledger-api', '$3.12', '6 小时 10 分'),
    ('报表按用户时区显示', 'web-console', '$2.86', '52 分'),
    ('迁移到新的鉴权中间件', 'web-console', '$2.41', '1 小时 14 分'),
]

assert round(sum(v for _, v in PROJ), 2) == 63.40 and round(sum(v for _, v in DAYS), 2) == 63.40

BAR = C.muted

pmax = max(v for _, v in PROJ)
proj_rows = ''.join(
    f'<div style="display: flex; align-items: center; gap: 14px; height: 36px">'
    f'<span style="flex: none; width: 116px; font-size: 14.5px; white-space: nowrap">{n}</span>'
    f'<span style="flex: 1; min-width: 0; height: 8px"><span style="display: block; width: {v * 100 / pmax:.1f}%; height: 8px; border-radius: 4px; background: {BAR}"></span></span>'
    f'<span style="flex: none; width: 64px; text-align: right; color: {C.muted}; font-size: 14px">${v:.2f}</span></div>'
    for n, v in PROJ)

dmax = max(v for _, v in DAYS)
day_cols = ''.join(
    f'<div style="flex: 1; display: flex; flex-direction: column; align-items: center; gap: 8px; height: 100%">'
    f'<span style="font-size: 12.5px; color: {C.faint}">{v:.0f}</span>'
    f'<div style="flex: 1; width: 100%; display: flex; align-items: flex-end; justify-content: center">'
    f'<div style="width: 28px; height: {v * 100 / dmax:.1f}%; border-radius: 4px 4px 0 0; background: {BAR}"></div></div>'
    f'<span style="font-size: 13px; color: {C.faint}">{d}</span></div>'
    for d, v in DAYS)


def figure(big, small):
    return (f'<div style="display: flex; flex-direction: column; gap: 2px">'
            f'<span style="font-size: 30px; font-weight: 600; line-height: 1.2">{big}</span>'
            f'<span style="color: {C.faint}; font-size: 13.5px">{small}</span></div>')


figures = (f'<div style="display: flex; gap: 64px">'
           f'{figure("$63.40", "花费")}{figure("18 小时 20 分", "用时")}{figure("41", "个会话")}</div>')

query = (f'<label style="display: flex; align-items: center; gap: 12px; height: 44px; padding: 0 6px 0 14px; border: 1px solid {C.line2}; border-radius: 10px; background: {C.card}">'
         f'<span style="flex: none; color: {C.faint}; font-size: 13.5px">查询</span>'
         f'<input aria-label="查询" value="source = claude_code and started &gt;= -7d group by project" '
         f'style="flex: 1; min-width: 0; border: none; outline: none; background: transparent; font-family: {MONO}; font-size: 13.5px; font-variant-ligatures: none; color: {C.ink}">'
         f'{button("运行", small=True)}</label>')

seg = (f'<div role="group" aria-label="时间范围" style="display: flex; gap: 2px; padding: 3px; border-radius: 9px; background: {C.side}">'
       f'<button style="border: none; border-radius: 7px; padding: 4px 14px; font-size: 13px; background: {C.card}; color: {C.ink}; box-shadow: 0 1px 2px rgba(0,0,0,0.06)">周</button>'
       f'<button style="border: none; border-radius: 7px; padding: 4px 14px; font-size: 13px; background: transparent; color: {C.muted}">月</button></div>')

charts = (f'<div style="display: flex; gap: 64px">'
          f'<section style="flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 8px">{label("按项目，花费")}{proj_rows}</section>'
          f'<section style="flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 8px">{label("按天，花费（美元）")}'
          f'<div style="height: 156px; display: flex; gap: 8px">{day_cols}</div></section></div>')

rows = [[f'<th scope="row" style="text-align: left; font-weight: 400; font-size: 14.5px; color: {C.ink}">'
         f'<a href="Read-overview.dc.html" style="color: {C.ink}">{t}</a></th>',
         f'<td style="color: {C.muted}">{p}</td>',
         f'<td style="text-align: right">{c}</td>',
         f'<td style="text-align: right; color: {C.muted}">{d}</td>'] for t, p, c, d in TOP]
tbl = table('top', ['会话', '项目', '花费→', '用时→'], rows, [50, 20, 14, 16])

inner = (page_title('这一周', sub='12月6日 – 12月12日', right=seg)
         + query
         + figures
         + charts
         + f'<section style="display: flex; flex-direction: column; gap: 4px">{label("花得最多的会话")}{tbl}</section>')

body = app_shell('统计', content(inner, gap=28))
write('Stats.dc.html', page('统计 · 这一周', body, extra_css=table_css('top') + f'.top thead th:first-child{{padding-left:0}}.top tbody th{{padding:13px 14px 13px 0;border-bottom:1px solid {C.line}}}.top tbody tr:last-child th{{border-bottom:none}}'))
