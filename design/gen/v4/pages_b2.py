"""Batch B2: 第一次打开, 主页, 会话 (list and search), 统计. python3 pages_b2.py OUTDIR

Same language as the reader: every session is drawn as a small strip (blue model, teal tools,
red end where a check failed), its length is how long it ran. Text only for what must be read.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
import look4 as L
import strip as S
from data_b2 import WEEK, active, away, day_label
from data import hm, dur
from look4 import C, e

W, H = 1920, 1003
NAV = [('主页', 'h'), ('会话', 's'), ('数据集', 'd'), ('统计', 't'), ('判定列', 'p'), ('审查', 'r'), ('设置', ',')]


def wide():
    return W >= 1600


def shell_top(active_tab, right='', keys=True):
    tabs = ''.join(
        f'<span style="height:56px;display:flex;align-items:center;gap:6px;'
        f'{"color:"+C["ink"]+";font-weight:600;box-shadow:inset 0 -2px 0 "+C["ink"] if n == active_tab else "color:"+C["muted"]}">{n}'
        f'<span class="faint" style="font-size:12px;font-weight:400">{k if keys else ""}</span></span>' for n, k in NAV)
    return f'''<div style="height:56px;display:flex;align-items:center;padding:0 32px;gap:30px;border-bottom:1px solid {C["line"]}">
<span style="font-size:17px;font-weight:600;margin-right:18px">TrajScope <span class="faint" style="font-weight:400;font-size:14px">轨迹镜</span></span>{tabs}<span style="flex:1"></span>{right}</div>'''


def search_box(text='', w=460, placeholder='搜索全部会话：提问、回复、命令、文件名、输出', focused=False):
    body = (f'<span class="mono" style="font-size:15px">{e(text)}</span><span style="width:2px;height:20px;background:{C["ink"]}"></span>'
            if text else (f'<span style="width:2px;height:20px;background:{C["ink"]}"></span>' if focused else '') + f'<span class="faint">{placeholder}</span>')
    return (f'<div style="width:{w}px;height:40px;display:flex;align-items:center;gap:10px;padding:0 14px;border-radius:10px;'
            f'background:{C["card"]};box-shadow:inset 0 0 0 1px {C["line2"]}">{body}<span style="flex:1"></span>{"" if focused else '<span class="key">/</span>'}</div>')


def mini(s, width, h=8, marks=(), live=False, dim=False):
    """A session as one small strip, calmer than the reader's: one capsule per turn (the model's
    share blue, the tools' teal), a red sliver where a check failed; gaps over 5 minutes are cut
    to 6px. Width is given; callers scale it by active time."""
    turns = s['turns']
    if len(turns) * 7 > width:  # too many turns for the width: one continuous bar, red lines kept
        k = width / max(active(s), 1)
        x, parts = 0.0, []
        mt = sum(t['end'] - t['start'] for t in turns)
        parts.append(f'<span style="position:absolute;left:0;width:{width}px;top:0;height:{h}px;display:flex;border-radius:3px;overflow:hidden">'
                     f'<span style="flex:none;width:56%;background:{C["model"]}"></span><span style="flex:1;background:{C["tool"]}"></span></span>')
        for t in turns:
            for (rs, re_, summ, v, n) in t['rounds']:
                if v and v.startswith('✗'):
                    parts.append(f'<span style="position:absolute;left:{x + (re_ - t["start"]) * k - 2:.1f}px;width:2px;top:-2px;height:{h + 4}px;'
                                 f'background:{C["fail"]};box-shadow:0 0 0 1px {C["bg"]}"></span>')
            x += (t['end'] - t['start']) * k
        return (f'<span style="position:relative;display:inline-block;flex:none;width:{width}px;height:{h}px">{"".join(parts)}</span>')
    gap_n = sum(1 for a, b in zip(turns, turns[1:]) if b['start'] - a['end'] > 300)
    k = (width - gap_n * 6 - (len(turns) - 1 - gap_n) * 3) / max(active(s), 1)
    parts, x = [], 0.0
    for i, t in enumerate(turns):
        tw = max((t['end'] - t['start']) * k, 3)
        sub = any('子代理' in r[2] for r in t['rounds'])
        tool = L.hatch() if sub else C['tool']
        parts.append(f'<span style="position:absolute;left:{x:.1f}px;width:{tw:.1f}px;top:0;height:{h}px;display:flex;border-radius:3px;overflow:hidden">'
                     f'<span style="flex:none;width:56%;background:{C["model"]}"></span><span style="flex:1;background:{tool}"></span></span>')
        for (rs, re_, summ, v, n) in t['rounds']:
            if v and v.startswith('✗'):
                fx = x + (re_ - t['start']) * k
                parts.append(f'<span style="position:absolute;left:{fx - 3:.1f}px;width:3px;top:-2px;height:{h + 4}px;border-radius:1px;'
                             f'background:{C["fail"]};box-shadow:0 0 0 1px {C["bg"]}"></span>')
        x += tw
        if i + 1 < len(turns):
            if turns[i + 1]['start'] - t['end'] > 300:
                parts.append(f'<span style="position:absolute;left:{x + 1:.1f}px;width:4px;top:{h / 2 - .5:.1f}px;height:1px;background:{C["line2"]}"></span>')
                x += 6
            else:
                x += 3
    for frac in marks:
        parts.append(f'<span style="position:absolute;left:{frac * width - 1:.0f}px;top:{h + 3}px;width:2px;height:6px;background:{C["ink"]};border-radius:1px"></span>')
    if live:
        parts.append(f'<span style="position:absolute;left:{x + 5:.0f}px;top:{h / 2 - 4:.0f}px;width:8px;height:8px;border-radius:50%;background:{C["model"]};box-shadow:0 0 0 4px {C["model"]}33"></span>')
    return (f'<span style="position:relative;display:inline-block;flex:none;width:{width}px;height:{h + (9 if marks else 0)}px;'
            f'{"opacity:.35;" if dim else ""}">{"".join(parts)}</span>')


MAX_ACT = 90 * 60  # a strip is as long as its active time up to 90 minutes; longer ones fill the column and end in ›


def money(s):
    return f'${s["cost"]:.2f}' if s['cost'] is not None else f'<span class="faint">{s["tokens"]} M token</span>'


def session_row(s, sw=300, sel=False, show_day=False, marks=(), extra='', tw=None):
    tw = tw or (380 if wide() else 230)
    w = max(int(min(active(s) / MAX_ACT, 1) * sw), 18)
    over = active(s) > MAX_ACT
    when = (day_label(s['day']) + ' ' if show_day and s['day'] < 12 else '') + hm(s['start'])
    live = s.get('live')
    fails = f'<span class="bad small">✗ {s["fails"]}</span>' if s['fails'] else ''
    tag = f' <span class="bad small" style="margin-left:6px">你纠正</span>' if s.get('corrected') else ''
    return f'''<div style="display:flex;align-items:center;gap:18px;min-height:60px;padding:0 14px;margin:0 -14px;border-radius:10px;
{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}">
<span class="faint small" style="width:{86 if show_day else 46}px;flex:none">{when}</span>
<div style="width:{tw}px;flex:none;min-width:0"><div class="ell" style="{"font-weight:600" if sel else ""}">{e(s["title"])}{tag}</div>
<div class="faint small ell">{s["project"]} · {s["harness"]} · {len(s["turns"])} 个回合{(" · <span style='color:"+C["model"]+"'>正在写入</span>") if live else ""}</div></div>
<span style="flex:1;min-width:{sw + 14}px;display:flex;align-items:center;gap:4px">{mini(s, w, marks=marks, live=live)}{'<span class="faint" style="font-size:13px;line-height:8px">›</span>' if over else ''}</span>
<span style="width:40px;flex:none;text-align:right">{fails}</span>
<span class="faint small" style="width:74px;flex:none;text-align:right">{dur(active(s))}</span>
<span class="small" style="width:{86 if wide() else 70}px;flex:none;text-align:right">{money(s)}</span>{extra}</div>'''


def big(n, label, sub=''):
    return (f'<div><div style="font-size:30px;font-weight:600;line-height:1.2">{n}</div>'
            f'<div class="muted small">{label}</div>{f"<div class=faint style=font-size:12px>{sub}</div>" if sub else ""}</div>')


def day_bars(width, height, by='active', sel_day=12, maxbw=30):
    vals = {d: 0 for d in range(6, 13)}
    for s in WEEK:
        vals[s['day']] += active(s) if by == 'active' else (s['cost'] or 0)
    mx = max(vals.values())
    bw = min((width - 6 * 14) / 7, maxbw)
    gap = (width - 7 * bw) / 6
    out = []
    for i, d in enumerate(range(6, 13)):
        v = vals[d]
        hh = v / mx * (height - 40)
        lab = f'{v / 3600:.1f} 时' if by == 'active' else f'${v:.0f}'
        out.append(f'<div style="position:absolute;left:{i * (bw + gap):.0f}px;bottom:22px;width:{bw:.0f}px;height:{hh:.0f}px;border-radius:4px 4px 0 0;'
                   f'background:{C["ink"] if d == sel_day else C["line2"]}"></div>'
                   f'<div class="faint" style="position:absolute;left:{i * (bw + gap):.0f}px;bottom:{hh + 26:.0f}px;width:{bw:.0f}px;text-align:center;font-size:12px;white-space:nowrap;overflow:visible">{lab if (by != "active" or width > 600) else ""}</div>'
                   f'<div class="faint" style="position:absolute;left:{i * (bw + gap):.0f}px;bottom:0;width:{bw:.0f}px;text-align:center;font-size:13px;white-space:nowrap;{"color:"+C["ink"]+";font-weight:600" if d == sel_day else ""}">{"今天" if d == 12 else f"{d}日"}</div>')
    return f'<div style="position:relative;width:{width}px;height:{height}px">{"".join(out)}</div>'


def split_bar(width, h=12):
    m = sum(active(s) for s in WEEK) * .56
    t = sum(active(s) for s in WEEK) * .44
    a = sum(away(s) for s in WEEK)
    tot = m + t + a
    segs = [(m, C['model'], '模型在想'), (t, C['tool'], '跑工具'), (a, C['line2'], '你离开')]
    bar = ''.join(f'<span style="flex:none;width:{v / tot * 100:.1f}%;background:{c};height:{h}px"></span>' for v, c, _ in segs)
    leg = ''.join(f'<div style="display:flex;align-items:center;gap:8px;min-height:30px"><span style="width:10px;height:10px;border-radius:3px;background:{c}"></span>'
                  f'<span class="small" style="flex:1">{n}</span><span class="small muted">{dur(int(v))}</span></div>' for v, c, n in segs)
    return (f'<div style="display:flex;gap:2px;width:{width}px;border-radius:4px;overflow:hidden">{bar}</div>'
            f'<div style="margin-top:10px">{leg}</div>')


# ---------------- 主页 ----------------

def home():
    me = next(s for s in WEEK if s['title'] == '把配置加载改成分层的')
    live = next(s for s in WEEK if s.get('live'))
    side_w = 520 if wide() else 420
    main_w = W - side_w
    hs, _ = S.strip(main_w - 2 * 48, C, 'dark' if L.is_dark() else 'light', turns=me['turns'], focus_turn=2,
                    marks=[(18 * 3600 + 9 * 60 + 4, '你停在这里')],
                    left_pad=0)
    resume = f'''<div style="padding:22px 28px 6px;border-radius:14px;background:{C["card"]};box-shadow:0 0 0 1px {C["line"]}">
<div style="display:flex;align-items:baseline;gap:14px"><span class="faint small">接着看</span>
<span class="faint small">停在第 2 回合第 12 步 · cargo test 失败的那一步 · 今天 20:40 看过</span><span style="flex:1"></span>
<span class="small">继续 <span class="key">Enter</span></span><span class="faint small">到列表 <span class="key">j</span></span></div>
<div style="display:flex;align-items:baseline;gap:14px;margin-top:6px"><span style="font-size:22px;font-weight:600">{e(me["title"])}</span>
<span class="muted">{me["project"]} · {me["harness"]} · 今天 {hm(me["start"])}–{hm(me["end"])}</span></div>
<div style="margin:4px -4px 0">{hs}</div></div>'''
    recent = [s for s in WEEK if s is not me][:max(int((H - 57 - 56 - 200 - 70) / 60), 4)]
    rows = ''.join(session_row(s, sw=360 if wide() else 150, show_day=True) for s in recent)
    main = f'''<div style="width:{main_w}px;flex:none;padding:28px 48px;overflow:hidden">{resume}
<div style="display:flex;align-items:center;margin:30px 0 4px"><span style="font-weight:600">最近的会话</span>
<span class="faint small" style="margin-left:14px;display:flex;gap:12px;align-items:center">条的长度是用时
<span style="display:flex;gap:5px;align-items:center"><span style="width:10px;height:10px;border-radius:3px;background:{C["model"]}"></span>模型在想</span>
<span style="display:flex;gap:5px;align-items:center"><span style="width:10px;height:10px;border-radius:3px;background:{C["tool"]}"></span>跑工具</span>
<span style="display:flex;gap:5px;align-items:center"><span style="width:3px;height:12px;border-radius:1px;background:{C["fail"]}"></span>没通过</span></span><span style="flex:1"></span><span class="small muted">全部 <span class="key">s</span></span></div>
{rows}</div>'''
    n_cost = sum(1 for s in WEEK if s['cost'] is None)
    cost = sum(s['cost'] or 0 for s in WEEK)
    act = sum(active(s) for s in WEEK)
    side = f'''<div style="width:{side_w}px;flex:none;padding:28px 36px;background:{C["side"]};overflow:hidden">
<div style="display:flex;align-items:baseline"><span style="font-weight:600">这一周</span><span class="faint small" style="margin-left:10px">最近 7 天 · 12月6日–12日</span>
<span style="flex:1"></span><span class="small muted">统计 <span class="key">t</span></span></div>
<div style="display:flex;gap:{40 if wide() else 26}px;margin-top:16px">{big(len(WEEK), "个会话")}{big(dur(act).replace(" 分", "分").replace(" 小时 ", "时"), "在干活")}{big(f"${cost:.0f}", "花费", f"{n_cost} 个没记花费")}</div>
<div class="faint small" style="margin:26px 0 8px">每天干了多久</div>{day_bars(side_w - 72, 150)}
<div class="faint small" style="margin:26px 0 8px">时间花在哪</div>{split_bar(side_w - 72)}
<div style="display:flex;align-items:baseline;margin:26px 0 6px"><span class="faint small">数据集</span><span style="flex:1"></span><span class="small muted">打开 HuggingFace 数据集 <span class="key">o</span></span></div>
{''.join(f"""<div style="display:flex;align-items:center;gap:12px;min-height:44px"><span class="ell" style="flex:1">{n}</span>
<span style="display:flex;width:120px;height:7px;border-radius:2px;overflow:hidden"><span style="width:{p}%;background:{C["ink"]}"></span><span style="flex:1;background:{C["line2"]}"></span></span>
<span class="faint small" style="width:86px;text-align:right">{t} 题 · {p}%</span></div>""" for n, t, p in [("swe-mini", 117, 41), ("code-contests-rl", 300, 63)])}
</div>'''
    return L.page(W, H, shell_top('主页', search_box(w=460 if wide() else 300, placeholder='搜索全部会话：提问、回复、命令、文件名、输出' if wide() else '搜索全部会话')) + f'<div style="display:flex;height:{H - 57}px">{main}{side}</div>')


# ---------------- 会话 ----------------

def preview(s, w, hit=None):
    hs, _ = S.strip(w - 2 * 36, C, 'dark' if L.is_dark() else 'light', turns=s['turns'], focus_turn=None, left_pad=0,
                    legend=False, marks=hit or ())
    hl = [('测试失败', 'cargo test -p config · 1 项失败', '第 2 回合 · 第 12 步'),
          ('测试失败', 'cargo test · 2 项失败', '第 2 回合 · 第 22 步'),
          ('你纠正', '不对，环境变量前缀是 SHOP_', '第 3 回合')]
    files = [('src/config/layers.rs', 118, 0), ('tests/config.rs', 36, 4), ('src/config/mod.rs', 7, 10)]
    return f'''<div style="width:{w}px;flex:none;padding:24px 36px;background:{C["card"]};border-left:1px solid {C["line"]};overflow:hidden">
<div class="faint small">{s["project"]} · {s["harness"]} · {day_label(s["day"])} {hm(s["start"])}–{hm(s["end"])}</div>
<div style="font-size:20px;font-weight:600;margin:4px 0 2px">{e(s["title"])}</div>
<div class="muted">改了 6 个文件，测试失败 3 次后全部通过。你纠正了一次。</div>
<div style="margin:6px -4px 0">{hs}</div>
<div style="display:flex;gap:44px;margin:18px 0 8px">{big("59 分钟", "其中离开 35 分")}{big("56", "步")}{big(f"${s['cost']:.2f}", "1.2 M token")}{big("+193 −33", "6 个文件")}</div>
<div class="faint small" style="margin:18px 0 2px">值得看的地方</div>
{''.join(f'<div style="display:flex;gap:12px;align-items:center;min-height:44px"><span class="bad small" style="width:60px">{k}</span><span class="ell" style="flex:1">{e(t)}</span><span class="faint small">{wh}</span></div>' for k, t, wh in hl)}
<div class="faint small" style="margin:16px 0 2px">改了哪些文件</div>
{''.join(f"""<div style="display:flex;gap:12px;align-items:center;min-height:44px"><span class="mono ell" style="flex:1;font-size:14px">{f}</span>
<span style="display:flex;width:120px"><span style="height:7px;width:{a / 128 * 120:.0f}px;background:{C["add_bar"]}"></span><span style="height:7px;width:{d / 128 * 120:.0f}px;background:{C["del_bar"]}"></span></span>
<span class="small" style="width:70px;text-align:right">+{a} <span class="faint">−{d}</span></span></div>""" for f, a, d in files)}
<div class="faint small" style="margin:16px 0 2px">每个回合</div>
{''.join(f'''<div style="display:flex;gap:12px;align-items:center;min-height:44px"><span class="faint" style="width:16px">{t["n"]}</span>
<span class="ell" style="flex:1">{e(t["prompt"])}</span>{L.mix(t["rounds"], max(int((t["end"] - t["start"]) / 900 * 180), 10), height=7, radius=2)}
<span class="faint small" style="width:70px;text-align:right">{dur(t["end"] - t["start"])}</span></div>''' for t in s['turns'][:4])}
<div class="small" style="margin-top:18px;display:flex;gap:22px"><span>打开 <span class="key">Enter</span></span><span class="muted">上下换一条 <span class="key">↑</span> <span class="key">↓</span></span></div></div>'''


def filters(count_text):
    chips = [('项目', '全部'), ('时间', '这一周'), ('来源', '全部'), ('结果', '全部')]
    c = ''.join(f'<span style="display:flex;align-items:center;gap:6px;height:32px;padding:0 12px;border-radius:8px;background:{C["side"]}">'
                f'<span class="faint small">{a}</span><span class="small">{b}</span><span class="faint" style="font-size:11px">▾</span></span>' for a, b in chips)
    return (f'<div style="display:flex;align-items:center;gap:10px;margin-top:14px">{c}'
            f'<span class="faint small" style="margin-left:8px"><span class="key">Tab</span> 到筛选</span><span style="flex:1"></span>'
            f'<span class="faint small">{count_text}</span></div>')


def sessions():
    me = next(s for s in WEEK if s['title'] == '把配置加载改成分层的')
    pw = 760 if wide() else 560
    lw = W - pw
    groups, cur = [], None
    for s in WEEK:
        if s['day'] != cur:
            cur = s['day']
            ss = [x for x in WEEK if x['day'] == cur]
            cost = sum(x['cost'] or 0 for x in ss)
            groups.append(f'<div style="display:flex;align-items:baseline;gap:12px;margin:20px 0 2px"><span style="font-weight:600">{day_label(cur)}</span>'
                          f'<span class="faint small">{len(ss)} 个会话 · {dur(sum(active(x) for x in ss))} · ${cost:.2f}</span></div>')
        groups.append(session_row(s, sw=260 if wide() else 110, sel=s is me))
    left = f'''<div style="width:{lw}px;flex:none;padding:22px 44px;overflow:hidden">
{search_box(w=lw - 88, focused=True)}{filters(f"{len(WEEK)} 个会话")}{"".join(groups)}</div>'''
    return L.page(W, H, shell_top('会话', '<span class="faint small">打字就是搜索 · <span class="key">Esc</span> 清空，再按回主页</span>', keys=False) + f'<div style="display:flex;height:{H - 57}px">{left}{preview(me, pw)}</div>')


def sessions_search():
    pw = 760 if wide() else 560
    lw = W - pw
    q = 'cargo test'
    picks = [s for s in WEEK if s['project'] in ('shop-api', 'ml-eval')][:5]
    out = []
    for i, s in enumerate(picks):
        n_hits = 3 if i == 0 else (2 if i < 3 else 1)
        marks = [0.18, 0.42, 0.61][:n_hits] if i else [0.21, 0.36, 0.5]
        out.append(f'<div style="margin-top:{18 if i else 8}px">' + session_row(s, sw=260 if wide() else 110, marks=marks, show_day=True) + '</div>')
        pool = [[('第 2 回合 · 第 7 步', '测试', 'cargo test -p orders', '✗ 1 项失败', True), ('第 2 回合 · 第 15 步', '测试', 'cargo test -p orders', '通过 31 项', False)],
                [('第 2 回合 · 第 12 步', '测试', 'cargo test -p config', '✗ 1 项失败', False), ('第 2 回合 · 第 22 步', '测试', 'cargo test', '✗ 2 项失败', False)],
                [('第 1 回合 · 第 9 步', '测试', 'cargo test payment::callback', '✗ 编译不过', False), ('第 3 回合 · 第 4 步', '测试', 'cargo test payment', '通过 18 项', False)],
                [('第 1 回合 · 第 3 步', '跑', 'for i in $(seq 20); do cargo test it_orders || break; done', '第 7 次失败', False)],
                [('第 2 回合 · 第 6 步', '读', 'docs/eval.md 第 40 行“先跑 cargo test 再跑评测”', '', False)]][i]
        ex = pool[:min(n_hits, 2)]
        for (wh, k, cmd, res, sel) in ex:
            hl = cmd.replace(q, f'<span style="background:{C["ink"]};color:{C["bg"]};border-radius:3px;padding:0 2px">{q}</span>')
            out.append(f'''<div style="display:flex;align-items:center;gap:14px;min-height:44px;margin-left:64px;padding:0 14px;border-radius:8px;
{"background:"+C["sel"]+";box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}"><span class="muted" style="width:36px;font-size:14px">{k}</span>
<span class="mono ell" style="font-size:14px;min-width:0;flex:0 1 auto">{hl}</span><span class="small {"bad" if "✗" in res else "muted"}">{res}</span><span style="flex:1"></span><span class="faint small">{wh}</span></div>''')
        if n_hits > 2:
            out.append(f'<div class="faint small" style="margin-left:78px;min-height:30px">还有 {n_hits - 2} 处</div>')
    left = f'''<div style="width:{lw}px;flex:none;padding:22px 44px;overflow:hidden">
{search_box(q, w=lw - 88, focused=True)}{filters("37 处，在 9 个会话里 · 最相关的在前")}{"".join(out)}</div>'''
    # right: the hit in place
    from data import TEST_OUT
    lines = TEST_OUT.replace('shop-config', 'shop-orders').replace('crates/config', 'crates/orders').replace('layers::tests::', 'list::tests::') \
        .replace('defaults_only', 'first_page').replace('env_overrides_file', 'cursor_roundtrip').replace('empty_env_is_ignored', 'empty_table') \
        .replace('file_overrides_default', 'cursor_after_delete').replace('unknown_key_is_error', 'page_size_cap').split('\n')[:14]
    outp = ''.join(f'<div style="padding:0 14px;white-space:pre;{"background:"+C["bad_soft"]+";color:"+C["bad"] if ("FAILED" in ln or "panicked" in ln) else ""}">{e(ln) or "&nbsp;"}</div>' for ln in lines)
    me = picks[0]
    tt = me['turns']
    hits_t = [tt[1]['start'] + (tt[1]['end'] - tt[1]['start']) // 4, tt[1]['start'] + (tt[1]['end'] - tt[1]['start']) * 3 // 4, tt[-1]['end'] - 30]
    hs, _ = S.strip(pw - 72, C, 'dark' if L.is_dark() else 'light', turns=tt, focus_turn=2, left_pad=0, legend=False,
                    marks=[(x, '') for x in hits_t])
    right = f'''<div style="width:{pw}px;flex:none;padding:24px 36px;background:{C["card"]};border-left:1px solid {C["line"]};overflow:hidden">
<div class="faint small">{e(me["title"])} · 第 2 回合 · 第 7 步 · 这条会话里第 1 / 3 处</div>
<div style="margin:2px -4px 0">{hs}</div>
<div style="display:flex;align-items:baseline;gap:12px;margin-top:14px"><span class="muted">测试</span><span class="mono" style="font-size:17px">
<span style="background:{C["ink"]};color:{C["bg"]};border-radius:3px;padding:0 3px">cargo test</span> -p orders</span></div>
<div class="bad">✗ 1 项失败 · 退出码 101 <span class="faint">· 14 秒</span></div>
<div class="mono" style="margin-top:14px;background:{C["code"]};border-radius:8px;padding:10px 0;font-size:13px;line-height:1.65">{outp}</div>
<div class="small" style="margin-top:18px;display:flex;gap:22px"><span>在对话里打开这一处 <span class="key">Enter</span></span><span class="muted">下一处 <span class="key">↓</span></span></div></div>'''
    return L.page(W, H, shell_top('会话', '<span class="faint small">打字就是搜索 · <span class="key">Esc</span> 清空，再按回主页</span>', keys=False) + f'<div style="display:flex;height:{H - 57}px">{left}{right}</div>')


# ---------------- 统计 ----------------

def stats():
    n_cost = sum(1 for s in WEEK if s['cost'] is None)
    cost = sum(s['cost'] or 0 for s in WEEK)
    act = sum(active(s) for s in WEEK)
    fails = sum(s['fails'] for s in WEEK)
    head = f'''<div style="display:flex;align-items:center;gap:18px">
<span style="font-size:22px;font-weight:600">这一周</span><span class="muted">最近 7 天 · 12月6日–12日</span>
<span style="display:flex;border-radius:8px;overflow:hidden;box-shadow:inset 0 0 0 1px {C["line2"]}" class="small">
<span style="padding:4px 14px;background:{C["ink"]};color:{C["bg"]}">周 w</span><span style="padding:4px 14px">月 m</span></span>
<span style="flex:1"></span>
<div style="width:{640 if wide() else 460}px;height:40px;display:flex;align-items:center;gap:12px;padding:0 14px;border-radius:10px;background:{C["card"]};box-shadow:inset 0 0 0 1px {C["line2"]}">
<span class="faint small">查询</span><span class="mono" style="font-size:14px">| where started_at &gt; -7d</span><span style="flex:1"></span><span class="key">/</span></div>
<span class="small muted">用一句话问 <span class="key">a</span></span></div>'''
    nums = f'''<div style="display:flex;gap:72px;margin-top:26px">
{big(f"${cost:.2f}", "花费", f"另有 {n_cost} 个会话没记花费，用了 {sum(s['tokens'] for s in WEEK if s['cost'] is None):.1f} M token")}{big(dur(act), "在干活", f"另有 {dur(sum(away(s) for s in WEEK))}你离开")}
{big(len(WEEK), "个会话", "5 个项目")}{big(fails, "次检查没通过", f"在 {sum(1 for s in WEEK if s['fails'])} 个会话里")}</div>'''
    # by project
    projs = {}
    for s in WEEK:
        p = projs.setdefault(s['project'], dict(cost=0, act=0, n=0, nc=0, fails=0))
        p['cost'] += s['cost'] or 0
        p['act'] += active(s)
        p['n'] += 1
        p['nc'] += s['cost'] is None
        p['fails'] += s['fails']
    mx = max(p['cost'] for p in projs.values())
    bw = 300 if wide() else 200
    prow = ''.join(f'''<div style="display:flex;align-items:center;gap:16px;min-height:48px">
<span style="width:120px" class="ell">{n}</span>
<span style="width:{bw}px;flex:none"><span style="display:block;height:10px;width:{p["cost"] / mx * bw:.0f}px;border-radius:0 3px 3px 0;background:{C["ink"]}"></span></span>
<span style="width:70px;text-align:right">${p["cost"]:.2f}</span><span class="faint" style="width:14px;font-size:12px">{"+" if p["nc"] else ""}</span><span class="faint small" style="width:80px;text-align:right">{dur(p["act"])}</span>
<span class="faint small" style="width:60px;text-align:right">{p["n"]} 个</span><span class="bad small" style="width:40px;text-align:right">{"✗ "+str(p["fails"]) if p["fails"] else ""}</span></div>'''
                   for n, p in sorted(projs.items(), key=lambda kv: -kv[1]['cost']))
    top = sorted([s for s in WEEK if s['cost']], key=lambda s: -s['cost'])[:6]
    trow = ''.join(session_row(s, sw=160 if wide() else 100, show_day=True, tw=300 if wide() else 200) for s in top)
    colw = (W - 96 - 64) // 2
    body = f'''<div style="display:flex;gap:64px;margin-top:30px">
<div style="width:{colw}px;flex:none">
<div style="display:flex;align-items:baseline"><span style="font-weight:600">每天</span><span class="faint small" style="margin-left:10px">干活的时间 · 黑色是今天</span></div>
<div style="margin-top:12px">{day_bars(colw, 170, maxbw=64)}</div>
<div style="display:flex;align-items:baseline;margin-top:22px"><span style="font-weight:600">每天的花费</span></div>
<div style="margin-top:12px">{day_bars(colw, 130, by="cost", maxbw=64)}</div>
<div style="display:flex;align-items:baseline;margin-top:26px"><span style="font-weight:600">时间花在哪</span></div>
<div style="margin-top:12px">{split_bar(colw)}</div></div>
<div style="width:{colw}px;flex:none">
<div style="display:flex;align-items:baseline"><span style="font-weight:600">按项目</span><span class="faint small" style="margin-left:10px">花费（+ 有会话没记花费）· 用时 · 会话 · 没通过</span></div>
<div style="margin-top:6px">{prow}</div>
<div style="display:flex;align-items:baseline;margin-top:22px"><span style="font-weight:600">花得最多的会话</span></div>
<div style="margin-top:2px">{trow}</div></div></div>'''
    return L.page(W, H, shell_top('统计') + f'<div style="padding:26px 48px;height:{H - 57}px;overflow:hidden">{head}{nums}{body}</div>')


# ---------------- 第一次打开 ----------------

def first():
    import random
    rnd = random.Random(5)

    def hist(n, start_month, w=420, h=46):
        months = 21
        vals = [0] * start_month + [max(0, int(n / (months - start_month) * (0.4 + rnd.random() * 1.4))) for _ in range(months - start_month)]
        mx = max(vals) or 1
        bw = w / months
        bars = ''.join(f'<span style="position:absolute;left:{i * bw:.1f}px;bottom:0;width:{bw - 2:.1f}px;height:{v / mx * h:.0f}px;background:{C["line2"]};border-radius:2px 2px 0 0"></span>' for i, v in enumerate(vals))
        return f'<span style="position:relative;display:inline-block;width:{w}px;height:{h}px">{bars}</span>'

    rows = [('Claude Code', '~/.claude/projects', 412, '2025-04 起', 0, 180), ('Codex', '~/.codex/sessions', 96, '2025-09 起', 5, 96),
            ('pi', '~/.pi/agent/sessions', 31, '2026-06 起', 14, 0)]
    out = []
    for name, path, n, since, sm, done in rows:
        prog = (f'<span style="display:flex;width:220px;height:6px;border-radius:3px;background:{C["track"]};overflow:hidden"><span style="width:{done / n * 100:.0f}%;background:{C["ink"]}"></span></span>'
                f'<span class="faint small" style="width:130px">{"已建好" if done == n else f"建索引 {done} / {n}"}</span>')
        out.append(f'''<div style="display:flex;align-items:center;gap:28px;min-height:92px;border-top:1px solid {C["line"]}">
<div style="width:260px"><div style="font-size:18px;font-weight:600">{name}</div><div class="mono faint small">{path}</div></div>
<div style="width:150px"><div style="font-size:22px;font-weight:600">{n}</div><div class="faint small">个会话 · {since}</div></div>
{hist(n, sm)}<span style="flex:1"></span>{prog}</div>''')
    wide = W >= 1600
    body = f'''<div style="padding:{"44px 120px" if wide else "36px 56px"}">
<div style="font-size:28px;font-weight:600">找到了这些会话</div>
<div class="muted" style="margin-top:6px">只读取，不改动原文件。索引在后台继续，现在就可以进去看。</div>
<div class="faint small" style="display:flex;gap:28px;margin-top:30px;padding-bottom:8px"><span style="width:260px;flex:none">来源</span><span style="width:150px;flex:none">会话</span>
<span style="width:420px;flex:none;display:flex"><span>每个月 · 2025 年 4 月</span><span style="flex:1"></span><span>2026 年 12 月</span></span><span style="flex:1"></span><span style="width:378px;flex:none">索引</span></div>
<div>{"".join(out)}</div>
<div style="display:flex;align-items:baseline;margin-top:34px"><span style="font-weight:600">已经可以看了</span><span class="faint small" style="margin-left:12px">最新的在前，建好一条多一条</span></div>
{"".join(session_row(x, sw=360 if wide else 260, show_day=True, tw=520 if wide else 380) for x in WEEK[:4])}
<div style="display:flex;gap:26px;align-items:center;margin-top:22px;border-top:1px solid {C["line"]};padding-top:24px">
<span style="padding:8px 20px;border-radius:8px;background:{C["ink"]};color:{C["bg"]}">进入主页 Enter</span>
<span class="muted">+ 添加目录 <span class="key">a</span></span><span class="muted">打开 HuggingFace 数据集 <span class="key">o</span></span></div></div>'''
    return L.page(W, H, f'''<div style="height:56px;display:flex;align-items:center;padding:0 32px;border-bottom:1px solid {C["line"]}">
<span style="font-size:17px;font-weight:600">TrajScope <span class="faint" style="font-weight:400;font-size:14px">轨迹镜</span></span></div>''' + body)


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    for (w, h, suf) in [(1920, 1003, ''), (1440, 900, '-1440')]:
        W, H = w, h
        for name, fn in [('b2-home', home), ('b2-sessions', sessions), ('b2-search', sessions_search), ('b2-stats', stats), ('b2-first', first)]:
            for dark in (False, True):
                L.set_theme(dark)
                with open(os.path.join(out, f'{name}{suf}{"-dark" if dark else ""}.html'), 'w', encoding='utf-8') as f:
                    f.write(fn())
    print('ok')
