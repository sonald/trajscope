"""Home-first: the first launch. Found session folders, indexing progress, add a folder, or open a HF dataset instead."""
from look import *

set_theme(False)


def source_row(name, path, right, progress=None, missing=False):
    bar = ''
    if progress is not None:
        done, total = progress
        pct = round(done * 100 / total)
        bar = (f'<div style="display: flex; align-items: center; gap: 14px; margin-top: 10px">'
               f'<div role="progressbar" aria-label="{name} 建索引进度" aria-valuenow="{pct}" aria-valuemin="0" aria-valuemax="100" '
               f'style="flex: 1; height: 6px; border-radius: 3px; background: {C.line}; overflow: hidden">'
               f'<div style="width: {pct}%; height: 100%; background: {C.accent}; border-radius: 3px"></div></div>'
               f'<span style="flex: none; color: {C.faint}; font-size: 13.5px">建索引 {done} / {total}</span></div>')
    name_color = C.muted if missing else C.ink
    return (f'<div style="padding: 18px 0; border-bottom: 1px solid {C.line}">'
            f'<div style="display: flex; align-items: baseline; gap: 16px">'
            f'<span style="flex: none; width: 120px; font-weight: 500; color: {name_color}">{name}</span>'
            f'<span style="flex: 1; min-width: 0">{mono(path, 13.5, C.faint)}</span>'
            f'<span style="flex: none; color: {C.faint if missing else C.muted}; font-size: 14px">{right}</span></div>'
            f'{bar}</div>')


rows = (source_row('Claude Code', '~/.claude/projects', '139 个会话 · 454 MB', progress=(86, 139))
        + source_row('Codex', '~/.codex/sessions', '没找到', missing=True)
        + source_row('pi', '~/.pi/agent/sessions', '没找到', missing=True))

body = f'''<div style="flex: 1; display: flex; flex-direction: column; min-height: 0">
<div style="flex: none; display: flex; align-items: baseline; gap: 8px; padding: 24px 32px">
<span style="font-size: 16px; font-weight: 600">TrajScope</span><span style="font-size: 13px; color: {C.faint}">轨迹镜</span>
</div>
<div style="flex: 1; display: flex; justify-content: center; align-items: flex-start; padding-top: 72px">
<div style="width: 100%; max-width: 640px; padding: 0 32px; box-sizing: border-box; display: flex; flex-direction: column; gap: 28px">
<div style="display: flex; flex-direction: column; gap: 8px">
<h1 style="margin: 0; font-size: 28px; font-weight: 600; line-height: 1.3">找到了这些会话</h1>
<p style="margin: 0; color: {C.muted}">只读取，不改动原文件。索引在后台继续，现在就可以进去看。</p>
</div>
<div style="display: flex; flex-direction: column; border-top: 1px solid {C.line}">{rows}</div>
<div>{button(icon("plus", 16, C.ink) + "添加目录")}</div>
<div style="display: flex; align-items: center; gap: 20px; margin-top: 12px">
{button("进入主页", primary=True, href="Home.dc.html")}
<a href="Data-open.dc.html" style="font-size: 14.5px">或者先打开 HuggingFace 数据集</a>
</div>
</div>
</div>
</div>'''

write('Home-first.dc.html', page('第一次打开', body))
