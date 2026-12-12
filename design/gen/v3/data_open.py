"""Data-open: open a HuggingFace dataset — what was recognised, how much to download."""
from data_common import *


def under():
    empty = (f'<div style="display: flex; flex-direction: column; align-items: flex-start; gap: 16px; padding: 48px 0; border-top: 1px solid {C.line}">'
             f'<p style="margin: 0; color: {C.muted}">还没有打开过数据集。</p>'
             f'{button(icon("plus", 16, C.bg) + "打开 HuggingFace 数据集", primary=True)}</div>')
    return app_shell('数据集', content(page_title('数据集') + empty))


def kv(k, v):
    return (f'<div style="display: flex; gap: 16px; padding: 10px 0; border-bottom: 1px solid {C.line}">'
            f'<span style="flex: none; width: 96px; color: {C.muted}">{k}</span><span style="flex: 1; min-width: 0">{v}</span></div>')


def dialog():
    field = (f'<div style="display: flex; flex-direction: column; gap: 8px">'
             f'<label for="ds-id" style="font-size: 14px; color: {C.muted}">数据集</label>'
             f'<input id="ds-id" value="{DS}" style="height: 44px; padding: 0 14px; border: 1.5px solid {C.accent}; border-radius: 10px; '
             f'background: {C.card}; color: {C.ink}; font-size: 16px; font-family: {MONO}; outline: none"></div>')
    found = (f'<div style="display: flex; flex-direction: column">'
             f'<div style="padding-bottom: 6px">{label("认出来的格式")}</div>'
             + kv('形态', 'OpenAI messages')
             + kv('一行代表', '一条采样')
             + kv('奖励', '有：是否解决、测试通过几项')
             + kv('分组', '按题目，每题 4 条')
             + kv('训练步', f'<span style="color: {C.muted}">没有</span>')
             + '</div>')
    size = (f'<p style="margin: 0">要下载 <strong style="font-weight: 600">1.4 GB</strong>（6 个 Parquet 文件），存到本机缓存。</p>')
    btns = (f'<div style="display: flex; justify-content: flex-end; gap: 12px">'
            f'{button("取消")}{button(icon("download", 16, C.bg) + "下载并打开", primary=True, href="Data-tasks.dc.html")}</div>')
    return (f'<h2 style="margin: 0; font-size: 20px; font-weight: 600">打开 HuggingFace 数据集</h2>'
            f'{field}{found}{size}{btns}')


if __name__ == '__main__':
    write('Data-open.dc.html', page('打开数据集', overlay(under(), dialog(), 560)))
