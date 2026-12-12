"""Data-group: one task's 4 samples side by side, and where they start to differ."""
from data_common import *

# (result_ok, reward, tests, steps, end, step9)
SAMPLES = [
    (True, '1', '12 项全过', '28', '提交', '在 _to_datetime 里保留 tzinfo'),
    (True, '1', '13 项全过', '31', '提交', '保留 tzinfo，并补了一项测试'),
    (False, '0', '3 项失败', '61', '上下文用尽后自动提交', '先写 reproduce.py 复现'),
    (False, '0', '5 项失败', '37', '提交', '把输入统一转成本地时间'),
]
SEL = 2  # index of the sample opened in Data-rollout


def build():
    def cell(i, inner):
        return td(inner, i == SEL)

    rows = []
    rows.append([f'<th scope="row">结果</th>'] + [
        cell(i, f'<span style="font-size: 17px; font-weight: 600; color: {C.ink if ok else C.bad}">{"通过" if ok else "未通过"}</span>')
        for i, (ok, *_r) in enumerate(SAMPLES)])
    rows.append([f'<th scope="row">奖励</th>'] + [cell(i, s[1]) for i, s in enumerate(SAMPLES)])
    rows.append([f'<th scope="row">测试</th>'] + [cell(i, s[2] if s[0] else fail(s[2])) for i, s in enumerate(SAMPLES)])
    rows.append([f'<th scope="row">步数</th>'] + [cell(i, s[3]) for i, s in enumerate(SAMPLES)])
    rows.append([f'<th scope="row">结束方式</th>'] + [cell(i, s[4]) for i, s in enumerate(SAMPLES)])
    rows.append([f'<th scope="row">第 9 步</th>'] + [cell(i, s[5]) for i, s in enumerate(SAMPLES)])
    rows.append([f'<th scope="row"><br></th>'] + [
        cell(i, f'<a href="Data-rollout.dc.html" style="display: inline-flex; align-items: center; gap: 4px; font-weight: 500">打开{icon("chev", 14, C.accent)}</a>')
        for i in range(len(SAMPLES))])

    head = ['<br>'] + [f'采样 {i + 1}' for i in range(len(SAMPLES))]
    th = ''.join(f'<th scope="col" style="width: {16 if i == 0 else 21}%; text-align: left{"; background: " + C.sel if i - 1 == SEL else ""}">{h}</th>'
                 for i, h in enumerate(head))
    body = ''.join('<tr>' + ''.join(r) + '</tr>' for r in rows)
    tbl = f'<table class="gt" style="width: 100%"><thead><tr>{th}</tr></thead><tbody>{body}</tbody></table>'

    inner = f'''{page_title('日期解析丢时区', '4 条采样，通过 2 条 · 前 8 步四条都一样，从第 9 步开始走岔')}
<p style="margin: 0; color: {C.muted}; max-width: 720px">题目：解析带偏移的时间（例如 +08:00）时丢了时区，结果变成本地时间。修好它，不要改现有测试。</p>
{tbl}'''
    return app_shell('数据集', content(inner, gap=24), title_bar=back_row('Data-tasks.dc.html', DS))


CSS = (table_css('gt')
       + f'.gt tbody th{{font-weight:400;font-size:14px;color:{C.muted};text-align:left;padding:13px 14px;border-bottom:1px solid {C.line}}}'
       + '.gt tbody tr:last-child th{border-bottom:none}')

if __name__ == '__main__':
    write('Data-group.dc.html', page('一道题的几条采样', build(), extra_css=CSS))
