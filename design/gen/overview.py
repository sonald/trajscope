"""Overview-gpui.dc.html: the session overview (tab 1), built only from what the records contain."""
from parts import *


def h2(t, sub=''):
    s = f'<span style="color: {FAINT}; font-size: 12.5px; font-weight: 400; margin-left: 8px">{sub}</span>' if sub else ''
    return f'<h2 style="margin: 0; font-size: 15px; font-weight: 600; color: {INK}">{t}{s}</h2>'


def card(inner, gap=10):
    return (f'<section style="background: {PANEL}; border: 1px solid {LINE}; border-radius: 10px; padding: 14px 18px; '
            f'display: flex; flex-direction: column; gap: {gap}px">{inner}</section>')


def c(t):
    return f'<code style="font-family: {MONO}; font-size: 13px; color: #CFD6E0">{t}</code>'


what = card(f'''{h2('这条会话做了什么', '根据记录整理，没有用 LLM')}
<div style="display: grid; grid-template-columns: 64px minmax(0, 1fr); gap: 10px 14px; font-size: 14.5px; line-height: 23px">
<span style="color: {MUTED}">任务</span>
<span style="color: {INK}">导入 CSV 以后，交易时间都比实际早了 8 小时，帮我查一下原因。<span style="color: {FAINT}; font-size: 12.5px">（第 1 回合你的提问）</span></span>
<span style="color: {MUTED}">结果</span>
<span style="color: {INK}">已修复并提交 {c('a1c9e04')}。最后一次本地测试 129 项全部通过。CI 上 {c('test_dst_transition')} 失败过一次，第 8 回合已修好。</span>
<span style="color: {MUTED}">离开时</span>
<span style="color: {MUTED}">“你离开期间：CI 跑完，1 项失败（test_dst_transition），其余通过。我看了日志，还没有改代码，等你回来决定。” <span style="color: {FAINT}; font-size: 12.5px">— Claude Code 生成的离开摘要，14:15</span></span>
</div>''')

MOMENTS = [
    ('09:31', '第 2 回合', '测试失败 2 项，修了一次还剩 1 项，09:43 全部通过', BAD),
    ('09:47', '第 3 回合', f'你中断了智能体，它当时正在改 {c("migrations/0042_created_at.sql")}', HUMAN),
    ('09:47', '第 4 回合', '你纠正：“migrations 别动”，它用 git checkout 撤销了改动', HUMAN),
    ('10:08', '子代理', f'检查 importers/ 时 {c("rg")} 没有匹配，退出码 1，不影响结果', FAINT),
    ('10:21', '第 6 回合前', '上下文自动压缩 168k → 31k，前 5 个回合在模型眼里只剩摘要', MUTED),
    ('14:12', '第 7 回合', f'CI 失败 1 项 {c("test_dst_transition")}，15:11 在第 8 回合修好', BAD),
]
moments = ''.join(
    f'<a href="#" style="display: grid; grid-template-columns: 48px 82px minmax(0, 1fr) auto; gap: 10px; align-items: baseline; padding: 5px 10px; '
    f'border-radius: 7px; color: {INK}; text-decoration: none; font-size: 14px; line-height: 21px">'
    f'<span style="font-family: {MONO}; font-size: 12.5px; color: {FAINT}">{t}</span>'
    f'<span style="color: {col}; font-size: 13px">{w}</span><span>{d}</span>'
    f'<span style="color: {ACCENT}; font-size: 12.5px">跳到 →</span></a>'
    for t, w, d, col in MOMENTS)
moments = card(f'{h2("值得看的地方", "6 处，按时间排列；灰色的一条不影响结果")}<div style="display: flex; flex-direction: column">{moments}</div>', gap=6)

FILES = [('src/config.rs', '+12', '', '2'), ('src/import/csv.rs', '+31', '−9', '2、8'), ('src/import/xlsx.rs', '+8', '−3', '6'),
         ('src/jobs/nightly.rs', '+6', '−2', '6'), ('tests/tz_import.rs', '+44 新建', '', '2、6、8')]
th = f'text-align: left; font-weight: 500; color: {MUTED}; font-size: 12.5px; padding: 6px 10px; border-bottom: 1px solid {LINE}'
td = f'padding: 5px 10px; border-bottom: 1px solid {LINE}; font-size: 13.5px'
rows = ''.join(
    f'<tr><th scope="row" style="{td}; text-align: left; font-weight: 400; font-family: {MONO}; font-size: 12.5px; color: {INK}">{f}</th>'
    f'<td style="{td}; font-family: {MONO}; font-size: 12.5px"><span style="color: {OK}">{a}</span> <span style="color: {BAD}">{d}</span></td>'
    f'<td style="{td}; color: {MUTED}">{r}</td></tr>' for f, a, d, r in FILES)
table = f'''<div style="overflow-x: auto"><table class="files" style="width: 100%; border-collapse: separate; border-spacing: 0; overflow: clip">
<thead><tr><th scope="col" style="{th}; width: 52%">文件</th><th scope="col" style="{th}; width: 26%">最终改动</th><th scope="col" style="{th}; width: 22%">在哪几回合改的</th></tr></thead>
<tbody>{rows}</tbody></table></div>'''
files = card(f'''{h2('改了哪些文件', '5 个文件 +101 −14 · 点文件看改动视图')}
{table}
<p style="margin: 0; color: {MUTED}; font-size: 13px">改了又撤销：{c('migrations/0042_created_at.sql')}，第 3 回合改，第 4 回合撤销。</p>''')

# right column
TIME = [('智能体：执行工具', 29, '#5E8BEB'), ('智能体：模型生成', 40, '#93B4F5'), ('等你回复', 30, HUMAN), ('你离开', 271, '#3A404B')]
tot = sum(m for _, m, _ in TIME)
bar = ''.join(f'<span style="width: {m / tot * 100:.1f}%; background: {col}"></span>' for _, m, col in TIME)
def hm(m):
    return f'{m // 60} 小时 {m % 60} 分' if m >= 60 else f'{m} 分'
legend = ''.join(
    f'<div style="display: flex; align-items: center; gap: 8px; font-size: 13.5px"><span style="width: 10px; height: 10px; border-radius: 2px; background: {col}"></span>'
    f'<span style="color: {INK}">{n}</span><span style="margin-left: auto; color: {MUTED}; font-family: {MONO}; font-size: 12.5px">{hm(m)}</span></div>'
    for n, m, col in TIME)
timecard = card(f'''{h2('时间花在哪', '共 6 小时 10 分')}
<div role="img" aria-label="时间构成：智能体工作 1 小时 9 分，等你 30 分，你离开 4 小时 31 分" style="display: flex; height: 14px; border-radius: 4px; overflow: hidden; gap: 2px">{bar}</div>
<div style="display: flex; flex-direction: column; gap: 6px">{legend}</div>''')

# context chart: turns 1..9, compaction before turn 6
pts = [(1, 22), (2, 71), (3, 74), (4, 76), (5, 168), (6, 31), (7, 44), (8, 63), (9, 66)]
W, H = 380, 120
def xy(t, k):
    return 18 + (t - 1) * (W - 36) / 8, H - 22 - k / 180 * (H - 40)
path = ' '.join(f'{x:.0f},{y:.0f}' for x, y in (xy(t, k) for t, k in pts[:5]))
path2 = ' '.join(f'{x:.0f},{y:.0f}' for x, y in (xy(t, k) for t, k in pts[5:]))
cx = (xy(5, 0)[0] + xy(6, 0)[0]) / 2
ticks = ''.join(f'<text x="{xy(t, 0)[0]:.0f}" y="{H - 4}" fill="{FAINT}" font-size="11" text-anchor="middle">{t}</text>' for t in range(1, 10))
px, py = xy(5, 168)
qx, qy = xy(6, 31)
ctx = card(f'''{h2('上下文用量', '每回合结束时，单位 k tokens')}
<svg width="100%" viewBox="0 0 {W} {H}" role="img" aria-label="上下文从 22k 涨到 168k，第 6 回合前压缩到 31k">
<line x1="{cx:.0f}" y1="8" x2="{cx:.0f}" y2="{H - 20}" stroke="{MUTED}" stroke-dasharray="3 3"></line>
<text x="{cx + 5:.0f}" y="18" fill="{MUTED}" font-size="11">10:21 自动压缩</text>
<polyline points="{path}" fill="none" stroke="{ACCENT}" stroke-width="2"></polyline>
<polyline points="{path2}" fill="none" stroke="{ACCENT}" stroke-width="2"></polyline>
<text x="{px - 6:.0f}" y="{py + 4:.0f}" fill="{INK}" font-size="11" text-anchor="end">168k</text>
<text x="{qx + 4:.0f}" y="{qy + 17:.0f}" fill="{INK}" font-size="11">31k</text>
{ticks}
</svg>
<span style="color: {FAINT}; font-size: 12px">横轴是回合序号</span>''')

TOOLS = [('Bash', 58, '测试 16 次、git 9 次'), ('Read', 27, ''), ('Edit', 13, ''), ('Grep', 7, ''), ('Write', 2, ''), ('Agent', 2, '启动 2 个子代理')]
trows = ''.join(
    f'<div style="display: grid; grid-template-columns: 52px minmax(0, 1fr) 28px; gap: 10px; align-items: center; font-size: 13px">'
    f'<span style="font-family: {MONO}; font-size: 12.5px; color: {INK}">{n}</span>'
    f'<span style="display: flex; align-items: center; gap: 8px; min-width: 0"><span style="flex: none; width: {v / 58 * 52:.0f}%; height: 8px; border-radius: 2px; background: #4B5563"></span>'
    f'<span style="color: {FAINT}; font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis">{note}</span></span>'
    f'<span style="color: {MUTED}; text-align: right; font-family: {MONO}; font-size: 12.5px">{v}</span></div>'
    for n, v, note in TOOLS)
tools = card(f'''{h2('工具调用 109 次', '主线 74 · 子代理 35')}
<div style="display: flex; flex-direction: column; gap: 7px">{trows}</div>
<p style="margin: 0; color: {MUTED}; font-size: 13px">报错 3 次：测试失败 2 次，rg 无匹配 1 次。花费 $3.12，输入 2.1M tokens（缓存命中 1.8M），输出 61k。</p>''')

main = f'''<main aria-label="会话概览" style="flex: 1; min-width: 0; display: flex; flex-wrap: wrap; gap: 16px; padding: 18px 24px; overflow: hidden; align-content: flex-start">
<div style="flex: 999 1 560px; min-width: 0; display: flex; flex-direction: column; gap: 16px">{what}{moments}{files}</div>
<div style="flex: 1 1 340px; min-width: 0; display: flex; flex-direction: column; gap: 16px">{timecard}{ctx}{tools}</div>
</main>'''

body = f'''<div style="height: 900px; background: {BG}; color: {INK}; font-family: {SANS}; font-size: 14px; display: flex; flex-direction: column; overflow: hidden">
{topbar('概览')}
<div style="flex: 1; display: flex; min-height: 0; overflow: hidden">
{outline(None, overview_selected=True)}
{main}
</div>
{statusbar(KEYS)}
</div>'''

write('Overview-gpui.dc.html', page('会话阅读器 · 概览', body, 1440, 900))
