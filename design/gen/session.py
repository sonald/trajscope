"""Session-gpui.dc.html: the v0.2 session reader, conversation view, turn 2 with a failed test selected."""
from parts import *

KIND = {'读': ('#1D2A33', '#8CC8E8'), '改': ('#2E2516', '#F2C27A'), '命令': (RAISED, MUTED), '测试': ('#1E2A22', '#9AD9B0')}


def kind(k):
    bg, fg = KIND[k]
    return (f'<span style="flex: none; width: 38px; text-align: center; padding: 1px 0; border-radius: 4px; background: {bg}; color: {fg}; '
            f'font-size: 12px; line-height: 18px">{k}</span>')


def seg(title, summary, right='', open_=False, flag=None, rows='', extra=''):
    caret = '▾' if open_ else '▸'
    fl = ' ' + tag(*flag) if flag else ''
    head = (f'<button style="display: flex; align-items: center; gap: 10px; width: 100%; background: none; border: none; color: {INK}; '
            f'padding: 7px 10px; text-align: left">'
            f'<span style="color: {FAINT}; width: 10px">{caret}</span>'
            f'<span style="font-size: 14px; font-weight: 600; white-space: nowrap">{title}</span>'
            f'<span style="color: {MUTED}; font-size: 13.5px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap">{summary}</span>{fl}'
            f'<span style="margin-left: auto; color: {FAINT}; font-size: 12.5px; white-space: nowrap">{right}</span></button>')
    body = ''
    if rows:
        body = f'<div style="display: flex; flex-direction: column; padding: 0 0 4px 30px">{rows}</div>'
    if extra:
        body += f'<div style="padding: 0 10px 7px 40px; color: {MUTED}; font-size: 13px">{extra}</div>'
    return f'<section style="border: 1px solid {LINE}; border-radius: 8px; background: {PANEL}">{head}{body}</section>'


def row(k, title, cmd, status, ok=True, selected=False, dur=''):
    bg = ACCENT_BG if selected else 'transparent'
    sc = OK if ok else BAD
    return (f'<button style="display: flex; align-items: center; gap: 10px; background: {bg}; border: none; border-radius: 6px; padding: 6px 10px; '
            f'color: {INK}; text-align: left; width: 100%">{kind(k)}'
            f'<span style="font-size: 13.5px; white-space: nowrap">{title}</span>'
            f'<code style="color: {FAINT}; font-family: {MONO}; font-size: 12px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap">{e(cmd)}</code>'
            f'<span style="margin-left: auto; color: {sc}; font-size: 12.5px; white-space: nowrap">{status}</span>'
            f'<span style="color: {FAINT}; font-size: 12px; width: 44px; text-align: right; white-space: nowrap">{dur}</span></button>')


def say(text):
    return f'<p style="margin: 2px 10px; color: {INK}; font-size: 14.5px; line-height: 23px">{text}</p>'


def c(t):
    return f'<code style="font-family: {MONO}; font-size: 13px; color: #CFD6E0; background: {RAISED}; padding: 0 4px; border-radius: 3px">{t}</code>'


center = f'''<main aria-label="对话" style="flex: 999 1 560px; min-width: 0; display: flex; flex-direction: column; gap: 10px; padding: 16px 24px; overflow: hidden">
<div style="display: flex; align-items: baseline; gap: 12px">
<h2 style="margin: 0; font-size: 16px; font-weight: 600; color: {INK}">第 2 回合</h2>
<span style="color: {MUTED}; font-size: 13px">你 · <span style="font-family: {MONO}">09:20</span> · 31 步 · 24 分钟</span>
</div>
<div style="display: flex; gap: 12px; background: {RAISED}; border: 1px solid {LINE}; border-radius: 10px; padding: 12px 14px">
<span style="flex: none; color: {MUTED}; font-size: 13px; padding-top: 2px">你</span>
<p style="margin: 0; color: {INK}; font-size: 15px; line-height: 24px">改吧。加一个 {c('default_timezone')} 配置，默认用 Asia/Shanghai，没有时区的时间按这个配置解析。</p>
</div>
{seg('查看代码', '读了 4 个文件：config.rs、import/csv.rs、import/mod.rs、import_test.rs', '6 秒')}
{say(f'先在 {c("Config")} 里加 {c("default_timezone")}，再让 {c("parse_ts")} 遇到没有时区的值时用它。')}
{seg('修改 3 个文件', '+41 −7', '1 分钟', extra='config.rs +12 · import/csv.rs +17 −7 · 新建 tests/tz_import.rs +12')}
{seg('运行测试', '', '53 秒', open_=True, flag=('2 项失败', BAD, BAD_BG), rows=
     row('命令', 'Build the crate', 'cargo build -p ledger-import', '✓ 成功', dur='41 秒') +
     row('测试', 'Run import tests', 'cargo test -p ledger-import import::', '✗ 2 项失败', ok=False, selected=True, dur='12 秒'))}
<p style="margin: 0 10px; color: {FAINT}; font-size: 12.5px">思考 · 这段没有记录正文，Claude Code 只保存了签名</p>
{say('两个测试没过：没有时区的时间先按 UTC 解析，又按 +08:00 转了一次，结果早了 8 小时。')}
{seg('排查', '运行 9 条命令，读了 2 个文件', '7 分钟')}
{seg('修改 import/csv.rs', '+9 −3 · 编辑 3 次', '2 分钟')}
{seg('运行测试', '', '11 秒', open_=True, flag=('1 项失败', BAD, BAD_BG), rows=
     row('测试', 'Re-run import tests', 'cargo test -p ledger-import import::', '✗ 1 项失败', ok=False, dur='11 秒'))}
{seg('修改 import/csv.rs', '+2 −2', '40 秒')}
{seg('运行检查', '', '3 分钟', flag=('128 项测试通过 · clippy 无警告', OK, '#16261D'))}
<div style="display: flex; flex-direction: column; gap: 4px; border-top: 1px solid {LINE}; padding: 10px 10px 0">
<span style="color: {MUTED}; font-size: 12.5px">回复 · 09:44</span>
<p style="margin: 0; color: {INK}; font-size: 14.5px; line-height: 23px">已经加好 {c('default_timezone')}，默认 Asia/Shanghai。没有时区的时间现在按这个配置解析，带时区的保持不变。新增 tests/tz_import.rs，导入相关的 128 项测试全部通过。</p>
</div>
</main>'''

OUT = [
    ('running 14 tests', MUTED),
    ('test import::csv::keeps_explicit_offset ... <span style="color:#62D394">ok</span>', INK),
    ('test import::csv::parses_naive_as_default_tz ... <span style="color:#FF8A80">FAILED</span>', INK),
    ('test import::csv::parses_date_only ... <span style="color:#62D394">ok</span>', INK),
    ('test import::csv::naive_dst_gap ... <span style="color:#FF8A80">FAILED</span>', INK),
    ('… 中间 22 行已折叠 · 展开', ACCENT),
    ('failures:', INK),
    ('---- import::csv::parses_naive_as_default_tz stdout ----', MUTED),
    ('assertion `left == right` failed', '#FF8A80'),
    ('  left: 2026-02-28T17:30:00Z', INK),
    (' right: 2026-03-01T01:30:00Z', INK),
    ('test result: <span style="color:#FF8A80">FAILED</span>. 12 passed; 2 failed; 0 ignored', INK),
]
out_lines = ''.join(f'<div style="color: {col}; white-space: pre">{t}</div>' for t, col in OUT)

seg_ctl = ''.join(
    f'<button style="background: {ACCENT_BG if i == 0 else "transparent"}; color: {INK if i == 0 else MUTED}; border: none; border-radius: 5px; padding: 4px 10px; font-size: 12.5px">{t}</button>'
    for i, t in enumerate(['渲染', '源文本', '原始写法']))

detail = f'''<aside aria-label="步骤详情" style="flex: 0 1 450px; min-width: 0; background: {PANEL}; border-left: 1px solid {LINE}; display: flex; flex-direction: column; gap: 14px; padding: 16px 18px; overflow: hidden">
<div style="display: flex; justify-content: space-between; align-items: center">
<span style="color: {FAINT}; font-size: 12.5px">第 2 回合 · 第 11 步 · 运行测试</span>
<button aria-label="关闭详情" style="background: none; border: none; color: {MUTED}; font-size: 16px">×</button>
</div>
<div style="display: flex; flex-direction: column; gap: 8px">
<h3 style="margin: 0; font-size: 17px; font-weight: 600; color: {INK}">Run import tests</h3>
<div style="display: flex; flex-wrap: wrap; gap: 6px">{tag('Bash', mono=True)}{tag('✗ 退出码 101 · 2 项失败', fg=BAD, bg=BAD_BG)}{tag('12.4 秒')}{tag('09:31:08', mono=True)}</div>
</div>
<div style="display: flex; flex-wrap: wrap; gap: 8px; align-items: center">
<div role="group" aria-label="显示方式" style="display: flex; gap: 2px; background: {BG}; border: 1px solid {LINE}; border-radius: 7px; padding: 2px">{seg_ctl}</div>
<button style="margin-left: auto; background: {RAISED}; border: 1px solid {LINE}; color: {INK}; border-radius: 6px; padding: 4px 10px; font-size: 12.5px">复制 ▾</button>
</div>
<div style="display: flex; flex-direction: column; gap: 6px">
<span style="color: {MUTED}; font-size: 12.5px">命令</span>
<pre style="margin: 0; background: {BG}; border: 1px solid {LINE}; border-radius: 7px; padding: 9px 11px; font-family: {MONO}; font-size: 12.5px; color: {INK}; overflow-x: auto">cargo test -p ledger-import import::</pre>
</div>
<div style="display: flex; flex-direction: column; gap: 6px; min-height: 0">
<span style="color: {MUTED}; font-size: 12.5px">输出 · 33 行，显示首尾</span>
<div style="background: {BG}; border: 1px solid {LINE}; border-radius: 7px; padding: 9px 11px; font-family: {MONO}; font-size: 12px; line-height: 19px; overflow-x: auto">{out_lines}</div>
</div>
<div style="display: flex; flex-direction: column; gap: 4px; color: {MUTED}; font-size: 12.5px">
<span>原文位置</span>
<span style="font-family: {MONO}; color: {INK}; font-size: 12px">7f3c9a…e1.jsonl · 第 212–213 行 · 字节 391,204–398,551</span>
<a href="#" style="font-size: 13px">在原文里打开（按 o）</a>
</div>
<div style="margin-top: auto; display: flex; flex-direction: column; gap: 4px; border-top: 1px solid {LINE}; padding-top: 10px; font-size: 13px">
<a href="#" style="color: {MUTED}; text-decoration: none">↑ 上一步 · Build the crate <span style="color: {OK}">✓</span></a>
<a href="#" style="color: {MUTED}; text-decoration: none">↓ 下一步 · Show the failing test output <span style="color: {OK}">✓</span></a>
</div>
</aside>'''

body = f'''<div style="height: 900px; background: {BG}; color: {INK}; font-family: {SANS}; font-size: 14px; display: flex; flex-direction: column; overflow: hidden">
{topbar('对话')}
<div style="flex: 1; display: flex; min-height: 0; overflow: hidden">
{outline('2')}
{center}
{detail}
</div>
{statusbar(KEYS)}
</div>'''

write('Session-gpui.dc.html', page('会话阅读器 · 对话', body, 1440, 900))
