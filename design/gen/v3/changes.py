"""Read-changes: the changes tab. Left column lists the 7 changed files; centre shows jobs/queue.rs as hunks,
each hunk saying which turn / round / step made it. Added lines take the accent tint; removed lines are muted on grey
(red stays reserved for failures)."""
import sys
from look import *
from convo import TITLE, CRUMB

FILES = [
    ('jobs/queue.rs', '+96 −21'),
    ('import/mod.rs', '+41 −28'),
    ('api/imports.rs', '+38 −9'),
    ('tests/import_jobs.rs', '+22'),
    ('jobs/mod.rs', '+12 −1'),
    ('lib.rs', '+3 −3'),
    ('Cargo.toml', '+2 −1'),
]

# hunks: (where, href, start line, [(kind, text)])  kind: ' ' context, '+' added, '-' removed
HUNKS = [
    ('第 3 回合 · 第 1 轮 · 第 16 步', 'Read-convo.dc.html', 14, [
        (' ', 'pub struct JobQueue {'),
        (' ', '    pool: PgPool,'),
        ('+', '    cancels: CancelTable,'),
        (' ', '}'),
    ]),
    ('第 3 回合 · 第 5 轮 · 第 47 步', 'Read-convo.dc.html', 58, [
        (' ', 'pub async fn next(&amp;self) -&gt; Result&lt;Option&lt;Job&gt;&gt; {'),
        ('-', '    let job = self.pop().await?;'),
        ('-', '    Ok(job)'),
        ('+', '    let Some(job) = self.pop().await? else { return Ok(None) };'),
        ('+', '    if self.cancels.take(job.id).await? {'),
        ('+', '        self.mark_cancelled(job.id).await?;'),
        ('+', '        return Ok(None);'),
        ('+', '    }'),
        ('+', '    Ok(Some(job))'),
        (' ', '}'),
    ]),
    ('第 3 回合 · 第 3 轮 · 第 37 步', 'Read-convo.dc.html', 131, [
        ('-', '    if flags.len() &gt; 0 {'),
        ('+', '    if !flags.is_empty() {'),
    ]),
]


def file_nav():
    rows = [f'<div style="padding: 20px 24px 8px">{label("改了 7 个文件 · +214 −63")}</div>']
    for i, (p, d) in enumerate(FILES):
        on = i == 0
        rows.append(
            f'<a href="#" style="display: flex; align-items: center; gap: 10px; margin: 0 12px; height: 44px; padding: 0 12px; border-radius: 8px; '
            f'background: {C.sel if on else "transparent"}; color: {C.ink}; text-decoration: none">'
            f'<span style="flex: 1; min-width: 0; font-family: {MONO}; font-size: 13.5px; font-weight: {500 if on else 400}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{p}</span>'
            f'<span style="flex: none; color: {C.faint}; font-size: 13px">{d}</span></a>')
    rows.append('<div style="flex: 1"></div>')
    rows.append(f'<div style="padding: 14px 24px; font-size: 12.5px; color: {C.faint}; display: flex; align-items: center; gap: 6px">{kbd("?")} 全部快捷键</div>')
    return ''.join(rows)


def hunk(where, href, start, lines):
    out = []
    ln = start
    for k, t in lines:
        if k == '+':
            bg, fg, mark = C.sel, C.ink, '+'
        elif k == '-':
            bg, fg, mark = C.side, C.muted, '−'
        else:
            bg, fg, mark = 'transparent', C.ink, ''
        num = '' if k == '-' else str(ln)
        if k != '-':
            ln += 1
        out.append(f'<div style="display: flex; background: {bg}; white-space: pre; color: {fg}">'
                   f'<span style="flex: none; width: 44px; padding-right: 12px; text-align: right; color: {C.faint}; box-sizing: border-box">{num}</span>'
                   f'<span style="flex: none; width: 18px; color: {C.faint}">{mark}</span><span>{t}</span></div>')
    code = (f'<div style="font-family: {MONO}; font-size: 13.5px; line-height: 1.75; padding: 6px 0; border-radius: 8px; '
            f'border: 1px solid {C.line}; overflow: hidden">{"".join(out)}</div>')
    return (f'<section style="display: flex; flex-direction: column; gap: 10px">'
            f'<a href="{href}" style="font-size: 13.5px; align-self: flex-start">{where}</a>{code}</section>')


def build():
    center = (f'<div style="display: flex; align-items: baseline; gap: 14px">'
              f'<h2 style="margin: 0; font-family: {MONO}; font-size: 18px; font-weight: 500">jobs/queue.rs</h2>'
              f'<span style="color: {C.faint}; font-size: 13.5px">+96 −21 · 第 3 回合里改了 9 次</span></div>'
              + ''.join(hunk(*h) for h in HUNKS))
    return f'''{reader_bar(TITLE, CRUMB, '改动')}
<div style="flex: 1; display: flex; min-height: 0">
<nav aria-label="改动的文件" style="flex: none; width: 264px; background: {C.side}; display: flex; flex-direction: column; overflow: hidden">{file_nav()}</nav>
<main style="flex: 1; min-width: 0; overflow: hidden; display: flex; justify-content: center">
<div style="width: 100%; max-width: 900px; padding: 36px 48px; box-sizing: border-box; display: flex; flex-direction: column; gap: 28px">{center}</div>
</main>
</div>'''


if __name__ == '__main__':
    set_theme('--dark' in sys.argv)
    write('Read-changes.dc.html', page('会话阅读器 · 改动', build()))
