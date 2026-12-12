"""Rollout-gpui.dc.html: one graded SWE-style RL rollout (synthetic) in the same reader.
Patterns are taken from public HF samples (edit rejected by a lint check, the same action sent twice,
context used up then auto-submitted, a helper script left in the patch, eval failures); every name and number here is invented."""
from parts import *

TABS = ['概览', '对话', '改动', '时间线', '原文']
NO_DATA = {'时间线'}


def topbar():
    tabs = ''
    for i, t in enumerate(TABS):
        active = t == '对话'
        off = t in NO_DATA
        col = INK if active else (FAINT if off else MUTED)
        note = f'<span style="color: {FAINT}; font-size: 11px; margin-left: 5px">无数据</span>' if off else \
            f'<span style="color: {FAINT}; font-family: {MONO}; font-size: 11px; margin-left: 5px">{i + 1}</span>'
        tabs += (f'<button {"disabled " if off else ""}style="background: none; border: none; border-bottom: 2px solid {ACCENT if active else "transparent"}; '
                 f'color: {col}; padding: 8px 2px 9px; font-size: 14px; font-weight: {600 if active else 400}; opacity: {0.6 if off else 1}">{t}{note}</button>')
    meta = ('policy-32b · 训练第 140 步 · 同一题的第 3 条采样 · 41 步 · '
            '结束方式 <code style="font-family: ' + MONO + '; font-size: 12px; color: #CFD6E0">submitted (exit_context)</code>，即上下文用尽后自动提交 · 记录里没有逐步时间和花费')
    return f'''<header style="display: flex; flex-direction: column; gap: 6px; padding: 12px 20px 0; background: {PANEL}; border-bottom: 1px solid {LINE}">
<div style="display: flex; flex-wrap: wrap; align-items: center; gap: 12px; min-width: 0">
<button aria-label="返回数据集" style="background: {RAISED}; border: 1px solid {LINE}; color: {MUTED}; border-radius: 6px; padding: 4px 10px; font-size: 13px">← 数据集</button>
<span style="color: {FAINT}; font-size: 13px">swe-rl-demo / routekit-118</span>
<h1 style="margin: 0; font-size: 18px; font-weight: 600; color: {INK}">路由参数里的百分号编码没有解码</h1>
{tag('奖励 0 · 评测 3 项失败', fg=BAD, bg=BAD_BG)}
</div>
<div style="display: flex; flex-wrap: wrap; align-items: flex-end; justify-content: space-between; gap: 8px 24px">
<p style="margin: 0 0 9px; color: {MUTED}; font-size: 13px; line-height: 20px; max-width: 900px">{meta}</p>
<nav aria-label="视图" style="display: flex; gap: 22px">{tabs}</nav>
</div>
</header>'''


CHIPS = [('评测失败', '3', BAD, BAD_BG), ('编辑被拒', '9', BAD, BAD_BG), ('同一动作连发', '1', HUMAN, HUMAN_BG),
         ('上下文用尽', '1', HUMAN, HUMAN_BG), ('补丁含额外文件', '1', MUTED, RAISED)]

# rounds: (num, title, meta, flag)
ROUNDS = [
    ('1', '新建 reproduce.py → 复现了问题', '第 1–7 步', None),
    ('2', '改 router.py → 复现通过，测试 ✗ 2 项', '第 8–13 步', ('编辑被拒 2 次', BAD, BAD_BG)),
    ('3', '改 router.py → 测试 ✗ 1 项', '第 14–21 步', ('编辑被拒 3 次', BAD, BAD_BG)),
    ('4', '改 params.py、router.py → 测试 ✗ 3 项', '第 22–28 步', ('编辑被拒 3 次 · 同一动作连发', BAD, BAD_BG)),
    ('5', '改 router.py → 复现通过，测试 ✗ 3 项', '第 29–35 步', ('编辑被拒 1 次', BAD, BAD_BG)),
    ('6', '改 middleware.py → 没来得及验证', '第 36–41 步', ('上下文用尽', HUMAN, HUMAN_BG)),
]


def outline():
    chips = ''.join(
        f'<button style="display: inline-flex; gap: 6px; align-items: center; background: {bg}; color: {fg}; border: 1px solid {LINE}; '
        f'border-radius: 999px; padding: 3px 10px; font-size: 12.5px">{t}<strong style="font-weight: 600">{n}</strong></button>'
        for t, n, fg, bg in CHIPS)
    items = [f'<a href="#" style="display: flex; align-items: center; gap: 10px; padding: 8px 10px; border-radius: 7px; color: {INK}; '
             f'text-decoration: none; font-size: 14px; font-weight: 500"><span style="width: 22px; text-align: center; color: {MUTED}">≡</span>任务和结果</a>',
             f'<span style="color: {MUTED}; font-size: 12.5px; padding: 2px 10px 0">只有一个回合，按“轮”列出</span>']
    for num, title, meta, flag in ROUNDS:
        sel = num == '4'
        bg = ACCENT_BG if sel else 'transparent'
        fl = f'<span style="margin-top: 3px">{tag(*flag)}</span>' if flag else ''
        items.append(
            f'<a href="#" style="display: flex; gap: 10px; padding: 5px 10px; border-radius: 7px; background: {bg}; color: {INK}; text-decoration: none">'
            f'<span style="flex: none; width: 22px; height: 22px; border-radius: 50%; background: {ACCENT if sel else RAISED}; color: {"#0F1115" if sel else MUTED}; '
            f'font-size: 12px; font-weight: 600; display: flex; align-items: center; justify-content: center">{num}</span>'
            f'<span style="display: flex; flex-direction: column; min-width: 0"><span style="font-size: 13.5px; line-height: 19px; font-weight: {600 if sel else 400}">{title}</span>'
            f'<span style="color: {FAINT}; font-size: 12px">{meta}</span>{fl}</span></a>')
    items.append(f'<div style="display: flex; align-items: center; gap: 8px; padding: 4px 10px 4px 42px; color: {FAINT}; font-size: 12px">'
                 f'<span style="flex: 1; height: 1px; background: {LINE}; max-width: 14px"></span>上下文用尽，环境自动提交</div>')
    items.append(f'<a href="#" style="display: flex; gap: 10px; padding: 6px 10px; border-radius: 7px; color: {INK}; text-decoration: none">'
                 f'<span style="flex: none; width: 22px; text-align: center; color: {BAD}">✗</span>'
                 f'<span style="font-size: 13.5px">评测：3 项失败 <span style="color: {FAINT}; font-size: 12px">· 看结果</span></span></a>')
    group = (f'<div style="display: flex; flex-direction: column; gap: 4px; background: {RAISED}; border: 1px solid {LINE}; border-radius: 8px; padding: 9px 11px">'
             f'<span style="color: {MUTED}; font-size: 12.5px">同组：同一题、同一训练步的 8 条采样</span>'
             f'<span style="font-size: 13.5px"><span style="color: {OK}">3 条通过</span> · 5 条未通过 · 这条未通过</span>'
             f'<span style="color: {FAINT}; font-size: 12px">并排对比同组 · 多轨迹层，待做</span></div>')
    return f'''<aside aria-label="目录" style="flex: 0 1 300px; min-width: 0; background: {PANEL}; border-right: 1px solid {LINE}; display: flex; flex-direction: column; gap: 9px; padding: 12px 12px; overflow: hidden">
<input aria-label="在这条轨迹里搜索" placeholder="在这条轨迹里搜索      /" style="background: {BG}; border: 1px solid {LINE}; border-radius: 7px; color: {INK}; padding: 8px 10px; font-size: 13.5px">
{group}
<div style="display: flex; flex-direction: column; gap: 7px">
<span style="color: {MUTED}; font-size: 12.5px">值得看的地方 · 按 n / p 逐个跳</span>
<div style="display: flex; flex-wrap: wrap; gap: 6px">{chips}</div>
</div>
<nav aria-label="轮" style="display: flex; flex-direction: column; gap: 1px">{''.join(items)}</nav>
</aside>'''


KIND = {'读': ('#1D2A33', '#8CC8E8'), '改': ('#2E2516', '#F2C27A'), '测试': ('#1E2A22', '#9AD9B0')}


def kind(k):
    bg, fg = KIND[k]
    return (f'<span style="flex: none; width: 38px; text-align: center; border-radius: 4px; background: {bg}; color: {fg}; '
            f'font-size: 12px; line-height: 18px">{k}</span>')


def row(k, num, title, action, status, ok=True, sel=False):
    bg = ACCENT_BG if sel else 'transparent'
    sc = OK if ok else BAD
    return (f'<button style="display: flex; align-items: center; gap: 10px; background: {bg}; border: none; border-radius: 6px; padding: 6px 10px; '
            f'color: {INK}; text-align: left; width: 100%">'
            f'<span style="flex: none; width: 22px; color: {FAINT}; font-family: {MONO}; font-size: 11.5px; text-align: right">{num}</span>{kind(k)}'
            f'<span style="font-size: 13.5px; white-space: nowrap">{title}</span>'
            f'<code style="color: {FAINT}; font-family: {MONO}; font-size: 12px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap">{e(action)}</code>'
            f'<span style="margin-left: auto; color: {sc}; font-size: 12.5px; white-space: nowrap">{status}</span></button>')


def seg(title, summary, rows='', open_=False, flag=None):
    fl = ' ' + tag(*flag) if flag else ''
    head = (f'<div style="display: flex; align-items: center; gap: 10px; padding: 7px 10px">'
            f'<span style="color: {FAINT}; width: 10px">{"▾" if open_ else "▸"}</span>'
            f'<span style="font-size: 14px; font-weight: 600; white-space: nowrap">{title}</span>'
            f'<span style="color: {MUTED}; font-size: 13.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{summary}</span>{fl}</div>')
    body = f'<div style="display: flex; flex-direction: column; padding: 0 0 4px 22px">{rows}</div>' if rows else ''
    return f'<section style="border: 1px solid {LINE}; border-radius: 8px; background: {PANEL}">{head}{body}</section>'


def say(text):
    return f'<p style="margin: 2px 10px; color: {INK}; font-size: 14.5px; line-height: 23px">{text}</p>'


def c(t):
    return f'<code style="font-family: {MONO}; font-size: 13px; color: #CFD6E0; background: {RAISED}; padding: 0 4px; border-radius: 3px">{t}</code>'


def collapsed_round(num, title, meta):
    return (f'<button style="display: flex; align-items: center; gap: 10px; background: none; border: 1px dashed {LINE}; border-radius: 8px; '
            f'padding: 7px 10px; color: {MUTED}; text-align: left; font-size: 13.5px">'
            f'<span style="color: {FAINT}">▸</span>第 {num} 轮 · {title}<span style="margin-left: auto; color: {FAINT}; font-size: 12.5px">{meta}</span></button>')


center = f'''<main aria-label="对话" style="flex: 999 1 560px; min-width: 0; display: flex; flex-direction: column; gap: 10px; padding: 16px 24px; overflow: hidden">
<div style="display: flex; gap: 12px; background: {RAISED}; border: 1px solid {LINE}; border-radius: 10px; padding: 10px 14px">
<span style="flex: none; color: {MUTED}; font-size: 13px; padding-top: 1px">任务</span>
<p style="margin: 0; color: {INK}; font-size: 14px; line-height: 22px">路径参数里的百分号编码没有被解码：{c('/files/a%20b')} 匹配到的参数是 {c('a%20b')}，应该是 {c('a b')}。编码过的斜杠 {c('%2F')} 要留在同一段里……<a href="#" style="font-size: 13px; margin-left: 6px">展开</a></p>
</div>
{collapsed_round('3', '改 router.py → 测试 ✗ 1 项', '8 步')}
<div style="display: flex; align-items: baseline; gap: 12px; padding-top: 4px">
<h2 style="margin: 0; font-size: 16px; font-weight: 600; color: {INK}">第 4 轮</h2>
<span style="color: {MUTED}; font-size: 13px">第 22–28 步 · 改 params.py、router.py → 测试 ✗ 3 项</span>
</div>
{seg('排查', '第 22 步 · 打开 src/routekit/params.py')}
{say(f'测试挂在 {c("%2F")}：路径先被整体解码，斜杠变成了分隔符。应该先拆段、再逐段解码。先改 {c("decode_segment")}。')}
{seg('修改 params.py', '编辑 3 次，被拒 2 次 · 最终 +6 −2', open_=True, flag=('编辑被拒 2', BAD, BAD_BG), rows=
     row('改', '23', '改 params.py 第 30–41 行', 'edit 30:41', '✗ 被拒 · F821 未定义 unquote', ok=False, sel=True) +
     row('改', '24', '改 params.py 第 30–41 行', 'edit 30:41', '✗ 被拒 · 和第 23 步完全相同', ok=False) +
     row('改', '25', '改 params.py 第 30–41 行', 'edit 30:41', '✓ 已应用'))}
{seg('修改 router.py', '编辑 2 次，被拒 1 次 · 最终 +3 −3', flag=('编辑被拒 1', BAD, BAD_BG))}
{seg('运行测试', '', open_=True, flag=('3 项失败', BAD, BAD_BG), rows=
     row('测试', '28', '运行 tests/test_router.py', 'python -m pytest tests/test_router.py', '✗ 3 项失败', ok=False))}
{say('又多了两个失败：静态路由缓存和中间件顺序。先回到 router.py 看缓存键。')}
{collapsed_round('5', '改 router.py → 复现通过，测试 ✗ 3 项', '7 步')}
{collapsed_round('6', '改 middleware.py → 没来得及验证', '6 步 · 上下文用尽')}
<div style="display: flex; flex-direction: column; gap: 6px; border-top: 1px solid {LINE}; padding: 10px 10px 0">
<span style="color: {MUTED}; font-size: 12.5px">结束 · 上下文用尽，环境自动提交 · 评测</span>
<p style="margin: 0; color: {INK}; font-size: 14px; line-height: 22px">要修的 2 项过了 1 项，原本通过的 22 项坏了 2 项 · 补丁里多了不属于仓库的 {c('reproduce.py')}</p>
</div>
</main>'''

ACTION = '''edit 30:41
def decode_segment(seg: str) -> str:
    """Decode one path segment; %2F stays inside it."""
    return unquote(seg, errors="strict")
end_of_edit'''

OBS = [
    ('Your proposed edit has introduced new syntax error(s).', BAD),
    ('Please read this error message carefully and then retry', INK),
    ('editing the file.', INK),
    ('', INK),
    ('ERRORS:', INK),
    ("- F821 undefined name 'unquote'", BAD),
    ('', INK),
    ('This is how your edit would have looked if applied', MUTED),
    ('… 中间 16 行已折叠 · 展开', ACCENT),
    ('Your changes have NOT been applied.', INK),
]
obs = ''.join(f'<div style="color: {col}; white-space: pre-wrap">{e(t) if t else "&nbsp;"}</div>' if not t.startswith('…') else
              f'<div style="color: {col}">{t}</div>' for t, col in OBS)
seg_ctl = ''.join(
    f'<button style="background: {ACCENT_BG if i == 0 else "transparent"}; color: {INK if i == 0 else MUTED}; border: none; border-radius: 5px; padding: 4px 10px; font-size: 12.5px">{t}</button>'
    for i, t in enumerate(['渲染', '源文本', '原始写法']))

detail = f'''<aside aria-label="步骤详情" style="flex: 0 1 450px; min-width: 0; background: {PANEL}; border-left: 1px solid {LINE}; display: flex; flex-direction: column; gap: 12px; padding: 16px 18px; overflow: hidden">
<div style="display: flex; justify-content: space-between; align-items: center">
<span style="color: {FAINT}; font-size: 12.5px">第 4 轮 · 第 23 步 · 修改 params.py</span>
<button aria-label="关闭详情" style="background: none; border: none; color: {MUTED}; font-size: 16px">×</button>
</div>
<div style="display: flex; flex-direction: column; gap: 8px">
<h3 style="margin: 0; font-size: 17px; font-weight: 600; color: {INK}">改 params.py 第 30–41 行</h3>
<div style="display: flex; flex-wrap: wrap; gap: 6px">{tag('edit', mono=True)}{tag('✗ 环境拒绝，文件没有改动', fg=BAD, bg=BAD_BG)}{tag('下一步原样重发', fg=HUMAN, bg=HUMAN_BG)}</div>
</div>
<div style="display: flex; flex-wrap: wrap; gap: 8px; align-items: center">
<div role="group" aria-label="显示方式" style="display: flex; gap: 2px; background: {BG}; border: 1px solid {LINE}; border-radius: 7px; padding: 2px">{seg_ctl}</div>
<button style="margin-left: auto; background: {RAISED}; border: 1px solid {LINE}; color: {INK}; border-radius: 6px; padding: 4px 10px; font-size: 12.5px">复制 ▾</button>
</div>
<div style="display: flex; flex-direction: column; gap: 6px">
<span style="color: {MUTED}; font-size: 12.5px">模型的动作 · 文件名取自第 22 步打开的文件</span>
<pre style="margin: 0; background: {BG}; border: 1px solid {LINE}; border-radius: 7px; padding: 9px 11px; font-family: {MONO}; font-size: 12px; line-height: 19px; color: {INK}; white-space: pre-wrap">{e(ACTION)}</pre>
</div>
<div style="display: flex; flex-direction: column; gap: 6px">
<span style="color: {MUTED}; font-size: 12.5px">环境返回 · 26 行，显示首尾</span>
<div style="background: {BG}; border: 1px solid {LINE}; border-radius: 7px; padding: 9px 11px; font-family: {MONO}; font-size: 12px; line-height: 19px">{obs}</div>
</div>
<div style="display: flex; flex-direction: column; gap: 4px; color: {MUTED}; font-size: 12.5px">
<span>为什么标成“编辑被拒”：环境返回以 SWE-agent 的固定提示语开头，并写明未应用</span>
<span style="margin-top: 4px">原文位置</span>
<span style="font-family: {MONO}; color: {INK}; font-size: 12px">train-00003.parquet · 第 1,204 行 · /trajectory/46</span>
<a href="#" style="font-size: 13px">在原文里打开（按 o）</a>
</div>
<div style="margin-top: auto; display: flex; flex-direction: column; gap: 4px; border-top: 1px solid {LINE}; padding-top: 10px; font-size: 13px">
<a href="#" style="color: {MUTED}; text-decoration: none">↑ 上一步 · 打开 params.py <span style="color: {OK}">✓</span></a>
<a href="#" style="color: {MUTED}; text-decoration: none">↓ 下一步 · 改 params.py 第 30–41 行 <span style="color: {BAD}">✗ 被拒</span></a>
</div>
</aside>'''

body = f'''<div style="height: 900px; background: {BG}; color: {INK}; font-family: {SANS}; font-size: 14px; display: flex; flex-direction: column; overflow: hidden">
{topbar()}
<div style="flex: 1; display: flex; min-height: 0; overflow: hidden">
{outline()}
{center}
{detail}
</div>
{statusbar(KEYS + f'<span style="margin-left: auto">时间线不可用：这份数据没有逐步时间</span>')}
</div>'''

write('Rollout-gpui.dc.html', page('会话阅读器 · 带评分的 RL 轨迹', body, 1440, 900))
