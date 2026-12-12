"""Pi-gpui.dc.html: a pi session — a fork point with two routes, model switch, rows titled from commands, diff in detail."""
from parts import *

KIND = {'读': ('#1D2A33', '#8CC8E8'), '改': ('#2E2516', '#F2C27A'), '命令': (RAISED, MUTED), '测试': ('#1E2A22', '#9AD9B0')}


def kind(k):
    bg, fg = KIND[k]
    return (f'<span style="flex: none; width: 38px; text-align: center; border-radius: 4px; background: {bg}; color: {fg}; '
            f'font-size: 12px; line-height: 18px">{k}</span>')


def row(k, title, status='', ok=True, dur='', sel=False, mono=False):
    sc = OK if ok else BAD
    bg = ACCENT_BG if sel else 'transparent'
    ff = f'font-family: {MONO}; font-size: 12.5px' if mono else 'font-size: 13.5px'
    return (f'<button style="display: flex; align-items: center; gap: 10px; background: {bg}; border: none; border-radius: 6px; padding: 6px 10px; '
            f'color: {INK}; text-align: left; width: 100%">{kind(k)}'
            f'<span style="{ff}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{title}</span>'
            f'<span style="margin-left: auto; color: {sc}; font-size: 12.5px; white-space: nowrap">{status}</span>'
            f'<span style="color: {FAINT}; font-size: 12px; width: 40px; text-align: right">{dur}</span></button>')


def seg(title, summary, right, rows='', open_=False, flag=None):
    fl = ' ' + tag(*flag) if flag else ''
    head = (f'<div style="display: flex; align-items: center; gap: 10px; padding: 7px 10px">'
            f'<span style="color: {FAINT}; width: 10px">{"▾" if open_ else "▸"}</span>'
            f'<span style="font-size: 14px; font-weight: 600; white-space: nowrap">{title}</span>'
            f'<span style="color: {MUTED}; font-size: 13.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{summary}</span>{fl}'
            f'<span style="margin-left: auto; color: {FAINT}; font-size: 12.5px; white-space: nowrap">{right}</span></div>')
    body = f'<div style="display: flex; flex-direction: column; padding: 0 0 4px 30px">{rows}</div>' if rows else ''
    return f'<section style="border: 1px solid {LINE}; border-radius: 8px; background: {PANEL}">{head}{body}</section>'


def event(t, text):
    return (f'<div style="display: flex; align-items: center; gap: 10px; color: {MUTED}; font-size: 13px; padding: 0 10px">'
            f'<span style="font-family: {MONO}; color: {FAINT}; font-size: 12px">{t}</span>{text}</div>')


def c(t):
    return f'<code style="font-family: {MONO}; font-size: 13px; color: #CFD6E0; background: {RAISED}; padding: 0 4px; border-radius: 3px">{t}</code>'


# outline with the tree
def oitem(num, text, meta, sel=False, indent=0, flag=None):
    bg = ACCENT_BG if sel else 'transparent'
    fl = f'<span style="margin-top: 3px">{tag(*flag)}</span>' if flag else ''
    return (f'<a href="#" style="display: flex; gap: 10px; padding: 7px 10px 7px {10 + indent}px; border-radius: 7px; background: {bg}; color: {INK}; text-decoration: none">'
            f'<span style="flex: none; width: 22px; height: 22px; border-radius: 50%; background: {ACCENT if sel else RAISED}; color: {"#0F1115" if sel else MUTED}; '
            f'font-size: 12px; font-weight: 600; display: flex; align-items: center; justify-content: center">{num}</span>'
            f'<span style="display: flex; flex-direction: column; min-width: 0"><span style="font-size: 13.5px; line-height: 19px; font-weight: {600 if sel else 400}">{text}</span>'
            f'<span style="color: {FAINT}; font-size: 12px">{meta}</span>{fl}</span></a>')


def route(label, text, meta, current):
    col = ACCENT if current else MUTED
    return (f'<a href="#" style="display: flex; flex-direction: column; gap: 1px; margin-left: 20px; padding: 6px 10px; border-left: 1px dashed {LINE}; '
            f'color: {INK}; text-decoration: none"><span style="font-size: 13px"><span style="color: {col}">{label}</span> · {text}</span>'
            f'<span style="color: {FAINT}; font-size: 12px">{meta}</span></a>')


outline = f'''<aside aria-label="目录" style="flex: 0 1 290px; min-width: 0; background: {PANEL}; border-right: 1px solid {LINE}; display: flex; flex-direction: column; gap: 12px; padding: 14px 12px; overflow: hidden">
<input aria-label="在这条会话里搜索" placeholder="在这条会话里搜索      /" style="background: {BG}; border: 1px solid {LINE}; border-radius: 7px; color: {INK}; padding: 8px 10px; font-size: 13.5px">
<div style="display: flex; flex-direction: column; gap: 7px">
<span style="color: {MUTED}; font-size: 12.5px">值得看的地方 · 按 n / p 逐个跳</span>
<div style="display: flex; flex-wrap: wrap; gap: 6px">{''.join(f'<button style="display: inline-flex; gap: 6px; background: {bg}; color: {fg}; border: 1px solid {LINE}; border-radius: 999px; padding: 3px 10px; font-size: 12.5px">{t}<strong style="font-weight: 600">{n}</strong></button>' for t, n, fg, bg in [('分叉', '1', ACCENT, ACCENT_BG), ('测试失败', '1', BAD, BAD_BG), ('换模型', '1', MUTED, RAISED)])}</div>
</div>
<nav aria-label="回合" style="display: flex; flex-direction: column; gap: 2px">
<a href="#" style="display: flex; align-items: center; gap: 10px; padding: 8px 10px; border-radius: 7px; color: {INK}; text-decoration: none; font-size: 14px; font-weight: 500"><span style="width: 22px; text-align: center; color: {MUTED}">≡</span>会话概览</a>
{oitem('1', '加上 ^ 运算，右结合', '你 · 10:05 · 12 步')}
{oitem('2', '2^3^2 应该是 512，不是 64', '你 · 10:21 · 8 步', flag=('测试失败 1 次', BAD, BAD_BG))}
<div style="display: flex; align-items: center; gap: 8px; padding: 6px 10px 2px 42px; color: {ACCENT}; font-size: 12.5px">⑂ 在这里分成两条路线</div>
{route('路线 A · 已离开', '改用 Pratt 解析重写', '9 步 · 有 pi 写的分支摘要', False)}
{route('路线 B · 正在看', '别重写，只改递归', '3 个回合 · 21 步', True)}
{oitem('3', '别重写，只改 parse_power', '你 · 10:42 · 6 步', sel=True, indent=20)}
<div style="display: flex; align-items: center; gap: 8px; padding: 4px 10px 4px 62px; color: {FAINT}; font-size: 12px">10:51 换模型 sonnet-5.5 → gpt-6.2</div>
{oitem('4', '把错误信息也改清楚', '你 · 10:52 · 9 步', indent=20)}
{oitem('5', '跑一遍全部测试', '你 · 11:14 · 6 步', indent=20)}
</nav>
</aside>'''

center = f'''<main aria-label="对话" style="flex: 999 1 560px; min-width: 0; display: flex; flex-direction: column; gap: 10px; padding: 16px 24px; overflow: hidden">
<div style="display: flex; flex-direction: column; gap: 4px; color: {MUTED}; font-size: 13px; padding: 0 10px">
<span>第 2 回合结束 · 10:29 · 回复：“2^3^2 现在得 64，因为 parse_power 是左结合的……”</span>
</div>
<section aria-label="分叉" style="border: 1px solid {ACCENT}; border-radius: 10px; background: #121A29; padding: 14px 16px; display: flex; flex-direction: column; gap: 12px">
<div style="display: flex; align-items: baseline; gap: 10px; flex-wrap: wrap">
<h2 style="margin: 0; font-size: 15px; font-weight: 600">⑂ 这里分叉了</h2>
<span style="color: {MUTED}; font-size: 13px">10:42 你回到第 2 回合之后重新提问（pi 的 /tree），会话里留下了两条路线</span>
</div>
<div style="display: flex; flex-wrap: wrap; gap: 12px">
<div style="flex: 1 1 260px; min-width: 0; background: {PANEL}; border: 1px solid {LINE}; border-radius: 8px; padding: 11px 13px; display: flex; flex-direction: column; gap: 6px">
<span style="color: {MUTED}; font-size: 12.5px">路线 A · 先走的，已离开</span>
<span style="font-size: 14px; font-weight: 600">改用 Pratt 解析重写 parse_expr</span>
<span style="color: {MUTED}; font-size: 13px">9 步 · 改了 2 个文件 · 测试 41/44</span>
<span style="color: {INK}; font-size: 13px; line-height: 20px">“尝试用 Pratt 解析重写，幂运算对了，但三个旧测试挂了，改动面太大，放弃。” <span style="color: {FAINT}">— pi 写的分支摘要</span></span>
<a href="#" style="font-size: 13px">切到这条路线看</a>
</div>
<div style="flex: 1 1 260px; min-width: 0; background: {ACCENT_BG}; border: 1px solid {ACCENT}; border-radius: 8px; padding: 11px 13px; display: flex; flex-direction: column; gap: 6px">
<span style="color: {ACCENT}; font-size: 12.5px">路线 B · 正在看，也是最新的</span>
<span style="font-size: 14px; font-weight: 600">别重写，只改 parse_power 的递归</span>
<span style="color: {MUTED}; font-size: 13px">3 个回合 · 21 步 · 测试 44/44</span>
<span style="color: {MUTED}; font-size: 13px">下面接着显示这条路线</span>
</div>
</div>
</section>
<div style="display: flex; align-items: baseline; gap: 12px; margin-top: 4px">
<h2 style="margin: 0; font-size: 16px; font-weight: 600">第 3 回合</h2>
<span style="color: {MUTED}; font-size: 13px">路线 B · 你 · <span style="font-family: {MONO}">10:42</span> · 6 步 · 7 分钟</span>
</div>
<div style="display: flex; gap: 12px; background: {RAISED}; border: 1px solid {LINE}; border-radius: 10px; padding: 12px 14px">
<span style="flex: none; color: {MUTED}; font-size: 13px; padding-top: 2px">你</span>
<p style="margin: 0; font-size: 15px; line-height: 24px">别重写。只改 {c('parse_power')}：右边递归调用自己，而不是调用 {c('parse_unary')}。</p>
</div>
{seg('查看代码', '读 src/parser.rs，搜索 1 次', '3 秒')}
{seg('修改 src/parser.rs', '+3 −2', '20 秒', open_=True, rows=row('改', 'src/parser.rs · parse_power', '+3 −2', sel=True))}
{seg('运行测试', '', '1 分钟', open_=True, rows=
    row('测试', 'cargo test power', '✓ 6 项', dur='38s', mono=True) +
    row('测试', 'cargo test', '✓ 44 项', dur='51s', mono=True) +
    row('命令', 'git diff --stat', '✓', dur='0.1s', mono=True))}
{seg('回复', '“改好了：2^3^2 = 512，44 项测试全部通过。”', '10:49')}
{event('10:51', '换模型 sonnet-5.5 → gpt-6.2 · 思考强度 medium → high')}
<div style="display: flex; align-items: baseline; gap: 12px; margin-top: 4px">
<h2 style="margin: 0; font-size: 16px; font-weight: 600">第 4 回合</h2>
<span style="color: {MUTED}; font-size: 13px">路线 B · 你 · <span style="font-family: {MONO}">10:52</span> · 9 步 · gpt-6.2</span>
</div>
</main>'''

DIFF = [(' ', '    fn parse_power(&mut self) -> Result<Expr> {'), (' ', '        let base = self.parse_unary()?;'),
        (' ', '        if self.eat(Token::Caret) {'), ('-', '            let exp = self.parse_unary()?;'),
        ('-', '            return Ok(Expr::pow(base, exp));'), ('+', '            // 右结合：右边递归调用自己'),
        ('+', '            let exp = self.parse_power()?;'), ('+', '            return Ok(Expr::pow(base, exp));'),
        (' ', '        }'), (' ', '        Ok(base)'), (' ', '    }')]
dl = ''.join(
    f'<div style="white-space: pre; background: {"#2B1A1C" if m == "-" else "#16261D" if m == "+" else "transparent"}; '
    f'color: {BAD if m == "-" else OK if m == "+" else MUTED}; padding: 0 8px">{e(m)} {e(t)}</div>' for m, t in DIFF)
seg_ctl = ''.join(
    f'<button style="background: {ACCENT_BG if i == 0 else "transparent"}; color: {INK if i == 0 else MUTED}; border: none; border-radius: 5px; padding: 4px 10px; font-size: 12.5px">{t}</button>'
    for i, t in enumerate(['差异', '改前 / 改后', '原始参数']))

detail = f'''<aside aria-label="步骤详情" style="flex: 0 1 450px; min-width: 0; background: {PANEL}; border-left: 1px solid {LINE}; display: flex; flex-direction: column; gap: 14px; padding: 16px 18px; overflow: hidden">
<div style="display: flex; justify-content: space-between"><span style="color: {FAINT}; font-size: 12.5px">第 3 回合 · 第 3 步 · 路线 B</span>
<button aria-label="关闭详情" style="background: none; border: none; color: {MUTED}; font-size: 16px">×</button></div>
<div style="display: flex; flex-direction: column; gap: 8px">
<h3 style="margin: 0; font-size: 17px; font-weight: 600">改 src/parser.rs</h3>
<div style="display: flex; flex-wrap: wrap; gap: 6px">{tag('edit', mono=True)}{tag('+3 −2', fg=OK, bg='#16261D')}{tag('✓ 已应用', fg=OK, bg='#16261D')}{tag('10:44:02', mono=True)}</div>
</div>
<div style="display: flex; gap: 8px; align-items: center">
<div role="group" aria-label="显示方式" style="display: flex; gap: 2px; background: {BG}; border: 1px solid {LINE}; border-radius: 7px; padding: 2px">{seg_ctl}</div>
<button style="margin-left: auto; background: {RAISED}; border: 1px solid {LINE}; color: {INK}; border-radius: 6px; padding: 4px 10px; font-size: 12.5px">复制 ▾</button>
</div>
<div style="background: {BG}; border: 1px solid {LINE}; border-radius: 7px; padding: 8px 0; font-family: {MONO}; font-size: 12px; line-height: 20px; overflow-x: auto">{dl}</div>
<p style="margin: 0; color: {MUTED}; font-size: 13px; line-height: 20px">pi 的 edit 只记了 oldText 和 newText，差异由阅读器在本地算出；行号来自同一回合前面那次 read。</p>
<div style="display: flex; flex-direction: column; gap: 4px; color: {MUTED}; font-size: 12.5px">
<span>原文位置</span>
<span style="font-family: {MONO}; color: {INK}; font-size: 12px">2026-12-10T10-05_9b1e….jsonl · 第 58 行 · id 4f2a91c0</span>
<a href="#" style="font-size: 13px">在原文里打开（按 o）</a>
</div>
</aside>'''

body = f'''<div style="height: 900px; background: {BG}; color: {INK}; font-family: {SANS}; font-size: 14px; display: flex; flex-direction: column; overflow: hidden">
{topbar('对话', title='给表达式解析器加上幂运算', crumb='pi / tinyparse',
        meta='sonnet-5.5，第 4 回合起换成 gpt-6.2 · 12月10日 10:05–11:20 · 5 回合，在第 2 回合后分成 2 条路线 · 50 次工具调用（两条路线合计）· 改了 3 个文件 +38 −11',
        status=('未提交', HUMAN, HUMAN_BG))}
<div style="flex: 1; display: flex; min-height: 0; overflow: hidden">
{outline}
{center}
{detail}
</div>
{statusbar(KEYS + f'<span><span style="font-family: {MONO}; color: {MUTED}">b</span> 切换路线</span>')}
</div>'''

write('Pi-gpui.dc.html', page('pi 会话 · 分叉与换模型', body, 1440, 900))
