"""Session-tui.dc.html: terminal version of the session reader (same state as Session-gpui)."""
from common import *

TBG, TFG, DIM, BLUE, RED, GRN, ORG, PUR, HL, BOX = '#0C0E12', '#D8DEE6', '#8B949E', '#79A8FF', '#FF7B72', '#7EE787', '#F0A35C', '#C9A6FF', '#1F2B44', '#2E3440'
F = f"'JetBrains Mono', 'Noto Sans SC', ui-monospace, monospace"


def s(t, c=TFG, b=False, bg=None):
    st = f'color: {c}'
    if b:
        st += '; font-weight: 600'
    if bg:
        st += f'; background: {bg}'
    return f'<span style="{st}">{t}</span>'


def line(left, right='', bg=None, pad=0):
    b = f'background: {bg}; ' if bg else ''
    r = f'<span style="margin-left: auto; padding-left: 12px; white-space: nowrap">{right}</span>' if right else ''
    return (f'<div style="{b}display: flex; gap: 0; padding-left: {pad}ch; padding-right: 1ch; white-space: pre; overflow: hidden; height: 19px">'
            f'<span style="overflow: hidden; text-overflow: ellipsis">{left}</span>{r}</div>')


def pane(title, inner, flex, focus=False):
    bc = BLUE if focus else BOX
    return (f'<section style="flex: {flex}; min-width: 0; position: relative; border: 1px solid {bc}; margin-top: 9px; padding: 10px 1ch 6px">'
            f'<span style="position: absolute; top: -10px; left: 1ch; background: {TBG}; padding: 0 1ch; color: {bc if focus else DIM}">{title}</span>'
            f'<div style="height: 100%; overflow: hidden">{inner}</div></section>')


outline = ''.join([
    line(s('值得看', DIM), s('n/p 逐个跳', DIM)),
    line(s('测试失败 2', RED) + '  ' + s('中断 1', ORG) + '  ' + s('纠正 1', ORG)),
    line(s('CI 失败 1', RED) + '  ' + s('压缩 1', DIM)),
    line(''),
    line(s('≡ 概览', TFG)),
    line('1 导入后时间早 8 小时，查原因', s('14 步', DIM)),
    line(s('2 加 default_timezone 配置', TFG, True), s('31 步 ', DIM) + s('✗2', RED), bg=HL),
    line('3 顺便改 migrations 字段类型', s('2 步 ', DIM) + s('中断', ORG)),
    line('4 停，migrations 别动，撤掉', s('2 步 ', DIM) + s('纠正', ORG)),
    line('5 用子代理查其他导入入口', s('5 步', DIM)),
    line(s('└ ', DIM) + s('子代理', PUR) + ' 检查 importers/', s('23 步 ', DIM) + s('✗1', RED), pad=2),
    line(s('└ ', DIM) + s('子代理', PUR) + ' 检查 cli/ 和 jobs/', s('12 步', DIM), pad=2),
    line(s('── 10:21 压缩 168k → 31k', DIM), pad=2),
    line('6 这两处也修了，推分支跑 CI', s('9 步', DIM)),
    line(s('── 离开 3 小时 41 分', DIM), pad=2),
    line('7 ' + s('系统', PUR) + ' CI 有 1 项失败', s('3 步', DIM)),
    line(s('── 离开 50 分', DIM), pad=2),
    line('8 看下 test_dst 怎么挂的', s('6 步', DIM)),
    line('9 写 commit message 提交', s('2 步', DIM)),
])


def segl(caret, title, summary, right, flag=''):
    return line(s(caret + ' ', DIM) + s(title, TFG, True) + '  ' + s(summary, DIM) + (('  ' + flag) if flag else ''), s(right, DIM))


def stepl(kind, kc, title, cmd, st, sc, dur, sel=False):
    return line(s(('› ' if sel else '  '), BLUE) + s(kind, kc) + '  ' + s(title, TFG, sel) + '  ' + s(cmd, DIM),
                s(st, sc) + s(f'{dur:>5}', DIM), bg=HL if sel else None, pad=2)


center = ''.join([
    line(s('第 2 回合', TFG, True) + s('  你 · 09:20 · 31 步 · 24 分钟', DIM)),
    line(s('你 ', ORG) + '改吧。加一个 default_timezone 配置，默认用 Asia/Shanghai，'),
    line('没有时区的时间按这个配置解析。', pad=3),
    line(''),
    segl('▸', '查看代码', '读 4 个文件', '6 秒'),
    line('先在 Config 里加 default_timezone，再让 parse_ts 遇到没有时区的值时用它。', pad=2),
    segl('▸', '修改 3 个文件', '+41 −7', '1 分钟'),
    segl('▾', '运行测试', '', '53 秒', s('✗ 2 项失败', RED)),
    stepl('命令', DIM, 'Build the crate', 'cargo build -p ledger-import', '✓', GRN, '41s'),
    stepl('测试', GRN, 'Run import tests', 'cargo test -p ledger-import import::', '✗2', RED, '12s', sel=True),
    line(s('思考 · 没有记录正文（只有签名）', DIM), pad=2),
    line('两个测试没过：没有时区的时间先按 UTC 解析，又按 +08:00 转了一次，', pad=2),
    line('结果早了 8 小时。', pad=2),
    segl('▸', '排查', '9 条命令，读 2 个文件', '7 分钟'),
    segl('▸', '修改 import/csv.rs', '+9 −3 · 编辑 3 次', '2 分钟'),
    segl('▾', '运行测试', '', '11 秒', s('✗ 1 项失败', RED)),
    stepl('测试', GRN, 'Re-run import tests', 'cargo test -p ledger-import import::', '✗1', RED, '11s'),
    segl('▸', '修改 import/csv.rs', '+2 −2', '40 秒'),
    segl('▸', '运行检查', '', '3 分钟', s('✓ 128 项测试通过 · clippy 无警告', GRN)),
    line(''),
    line(s('回复 09:44', DIM)),
    line('已经加好 default_timezone，默认 Asia/Shanghai。没有时区的时间现在按', pad=2),
    line('这个配置解析，带时区的保持不变。新增 tests/tz_import.rs，导入相关的', pad=2),
    line('128 项测试全部通过。', pad=2),
])

OUT = [('running 14 tests', DIM), ('test …keeps_explicit_offset ... ' + s('ok', GRN), TFG),
       ('test …parses_naive_as_default_tz ... ' + s('FAILED', RED), TFG), ('test …parses_date_only ... ' + s('ok', GRN), TFG),
       ('test …naive_dst_gap ... ' + s('FAILED', RED), TFG), ('… 中间 23 行已折叠，Enter 展开', BLUE),
       ('---- …parses_naive_as_default_tz stdout ----', DIM), ('assertion `left == right` failed', RED),
       ('  left: 2026-02-28T17:30:00Z', TFG), (' right: 2026-03-01T01:30:00Z', TFG),
       ('test result: ' + s('FAILED', RED) + '. 12 passed; 2 failed', TFG)]

detail = ''.join([
    line(s('Run import tests', TFG, True)),
    line(s('Bash', DIM) + ' · ' + s('✗ 退出码 101 · 2 项失败', RED) + s(' · 12.4s · 09:31:08', DIM)),
    line(''),
    line(s('[渲染]', BLUE, True) + s(' 源文本  原始写法', DIM), s('c 复制…', DIM)),
    line(''),
    line(s('命令', DIM)),
    line('cargo test -p ledger-import import::', pad=2),
    line(''),
    line(s('输出 · 33 行，显示首尾', DIM)),
    ''.join(line(s(t, c) if '<span' not in t else t, pad=2) for t, c in OUT),
    line(''),
    line(s('原文 ', DIM) + '7f3c9a…e1.jsonl:212', s('o 打开', DIM)),
    line(''),
    line(s('↑ 上一步 Build the crate ', DIM) + s('✓', GRN)),
    line(s('↓ 下一步 Show the failing test output ', DIM) + s('✓', GRN)),
])

keys = '  '.join(f'{s(k, TFG)} {s(v, DIM)}' for k, v in [
    ('j/k', '移动'), ('Enter', '展开/详情'), ('Tab', '切换窗格'), ('n/p', '值得看'), ('1-5', '视图'), ('/', '搜索'),
    ('o', '原文'), ('c', '复制'), ('Esc', '收起详情'), ('q', '退出')])

tabs = '  '.join(s(f'[{i + 1} {t}]', BLUE, True) if t == '对话' else s(f'{i + 1} {t}', DIM)
                 for i, t in enumerate(['概览', '对话', '改动', '时间线', '原文']))

body = f'''<div style="width: 1280px; height: 800px; box-sizing: border-box; background: {TBG}; color: {TFG}; font-family: {F}; font-size: 13px; line-height: 19px; padding: 8px 12px; display: flex; flex-direction: column; overflow: hidden">
{line(s('轨迹镜', BLUE, True) + s('  Claude Code › ledger-api › ', DIM) + s('修复 CSV 导入的时区错位', TFG, True) + '  ' + s('已提交 a1c9e04', GRN), tabs)}
{line(s('opus-5.5 · 12-11 09:12–15:22 · 9 回合（你 8，系统 1）· 109 次调用（子代理 35）· 5 个文件 +101 −14 · $3.12', DIM))}
<div style="flex: 1; display: flex; gap: 1ch; min-height: 0; padding-bottom: 4px">
{pane('目录', outline, '0 0 36ch')}
{pane('对话 · 第 2 回合', center, '1 1 0', focus=True)}
{pane('详情 · 第 11 步', detail, '0 0 52ch')}
</div>
{line(keys)}
</div>'''

write('Session-tui.dc.html', page('会话阅读器 · 终端版', body, 1280, 800))
