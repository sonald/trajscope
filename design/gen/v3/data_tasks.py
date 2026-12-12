"""Data-tasks: one dataset's task table, filtered to tasks where some samples pass and some fail."""
from data_common import *


def rows():
    out = []
    for t, n, p, steps, end in TASKS:
        sel = t == SELECTED
        title = (f'<a href="Data-group.dc.html" style="color: {C.ink}; font-weight: {500 if sel else 400}; text-decoration: none">{t}</a>'
                 if sel else f'<a href="Data-group.dc.html" style="color: {C.ink}; text-decoration: none">{t}</a>')
        out.append([td(title, sel), td(f'{p} / {n}', sel, True),
                    td(f'{steps}', sel, True), td(f'<span style="color: {C.muted}">{end}</span>', sel)])
    return out


def build():
    head = page_title(DS, '1,200 道题，每题 4 条采样 · 12 月 12 日下载',
                      button('加一列判定', href='Data-judge.dc.html', small=True))
    tbl = table('tt', ['题目', '通过→', '平均步数→', '结束方式'], rows(), [52, 14, 14, 20])
    inner = f'''{head}
<div style="display: flex; flex-direction: column; gap: 16px">
{filter_tabs('有对有错')}
{tbl}
</div>'''
    return app_shell('数据集', content(inner, gap=28))


if __name__ == '__main__':
    write('Data-tasks.dc.html', page('数据集 · 题目表', build(), extra_css=table_css('tt')))
