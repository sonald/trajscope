"""Home: the everyday start page (developer and researcher lines start here). Synthetic data."""
from look import *

live = (f'<span aria-hidden="true" style="flex: none; width: 8px; height: 8px; border-radius: 50%; background: {C.accent}; '
        f'box-shadow: 0 0 0 4px {C.sel}"></span>')

resume = f'''<a href="Read-convo.dc.html" style="display: flex; align-items: center; gap: 20px; padding: 20px 24px; border-radius: 12px; background: {C.card}; border: 1px solid {C.line}; color: {C.ink}; text-decoration: none">
<div style="flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px">
<span style="font-size: 13px; color: {C.faint}">接着看</span>
<span style="font-size: 18px; font-weight: 500">导入改成后台任务队列</span>
<span style="color: {C.muted}">读到第 3 回合的第 5 轮</span>
</div>
<span style="display: inline-flex; align-items: center; gap: 6px; color: {C.accent}; font-weight: 500">继续{icon("chev", 16, C.accent)}</span>
</a>'''

recent = ''.join([
    list_row('给导出接口加分页', '正在运行 · 运行测试，第 41 步', '刚刚', href='Read-convo.dc.html', lead=live),
    list_row('导入改成后台任务队列', 'ledger-api', '今天 11:31', href='Read-convo.dc.html'),
    list_row('修复 CSV 导入的时区错位', 'ledger-api', '昨天', href='Read-convo.dc.html'),
    list_row('升级到 tokio 1.48', 'infra-scripts', '昨天', href='Read-convo.dc.html', mark=dot()),
    list_row('登录页加记住我', 'web-console', '12月9日', href='Read-convo.dc.html'),
    list_row('整理 CI 缓存', 'infra-scripts', '12月8日', href='Read-convo.dc.html'),
])

datasets = ''.join([
    list_row('example-lab/swe-fix-rollouts', '1,200 道题 · 每题 4 条采样', '', href='Data-tasks.dc.html'),
    list_row('example-lab/terminal-evals', '下载中 · 还剩 1.2 GB', '38%', href='#'),
])

week = f'''<a href="Stats.dc.html" style="display: flex; flex-direction: column; gap: 10px; color: {C.ink}; text-decoration: none">
<div style="display: flex; gap: 28px">
<div><div style="font-size: 26px; font-weight: 600">41</div><div style="font-size: 13px; color: {C.faint}">个会话</div></div>
<div><div style="font-size: 26px; font-weight: 600">18 小时</div><div style="font-size: 13px; color: {C.faint}">运行</div></div>
<div><div style="font-size: 26px; font-weight: 600">$63</div><div style="font-size: 13px; color: {C.faint}">花费</div></div>
</div>
<span style="display: inline-flex; align-items: center; gap: 4px; color: {C.accent}; font-size: 14px">看统计{icon("chev", 14, C.accent)}</span>
</a>'''

inner = f'''{search_box('搜索会话、命令、文件名，或数据集', big=True)}
{resume}
<div style="display: flex; gap: 56px; align-items: flex-start">
<section style="flex: 2; min-width: 0; display: flex; flex-direction: column; gap: 6px">
<div style="display: flex; align-items: baseline; justify-content: space-between">{label("最近的会话")}<a href="Sessions.dc.html" style="font-size: 13px">全部</a></div>
<div style="display: flex; flex-direction: column">{recent}</div>
</section>
<div style="flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 40px">
<section style="display: flex; flex-direction: column; gap: 6px">
<div style="display: flex; align-items: baseline; justify-content: space-between">{label("数据集")}<a href="Data-open.dc.html" style="font-size: 13px; display: inline-flex; align-items: center; gap: 4px">{icon("plus", 14, C.accent)}打开</a></div>
<div style="display: flex; flex-direction: column">{datasets}</div>
</section>
<section style="display: flex; flex-direction: column; gap: 12px">{label("这一周")}{week}</section>
</div>
</div>'''

write('Home.dc.html', page('主页', app_shell('主页', content(inner, max_w=1120, gap=32))))
