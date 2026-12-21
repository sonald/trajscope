"""Batch B1, reader states. python3 states_b1.py OUTDIR -> b1-states-strip.html, b1-states-panels.html

Each panel is drawn at real size (the 1920 window), cropped, with one line above it saying when it
shows and how you get in and out. Every session here is synthetic.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
import look4 as L
import strip as S
from data import BG_TASKS, ROUND2_STEPS, SESSION, TURNS, at, dur, hm
from look4 import C, e

W = 1920
PW = W - 48  # panel width


def strip_(turns=TURNS, w=PW, **kw):
    h, _ = S.strip(w, C, 'dark' if L.is_dark() else 'light', turns=turns, **kw)
    return h


def panel(title, when, body, w=PW):
    return f'''<div style="width:{w}px;margin:0 0 40px">
<div style="display:flex;align-items:baseline;gap:16px;margin-bottom:10px"><span style="font-size:18px;font-weight:600">{title}</span>
<span class="muted">{when}</span></div>
<div style="border:1px solid {C["line2"]};border-radius:12px;overflow:hidden;background:{C["bg"]};position:relative">{body}</div></div>'''


def note_style():
    # mock annotations, not product text: a sticky-note tint so nobody reads them as UI copy
    return 'background:%s;color:%s' % ('#3A3526' if L.is_dark() else '#FBF3D5', C['muted'])


def bar(left, right=''):
    return f'''<div style="height:56px;display:flex;align-items:center;padding:0 24px;gap:18px;border-bottom:1px solid {C["line"]}">
{left}<span style="flex:1"></span>{right}<div style="display:flex;gap:28px" class="muted"><span>概览</span>
<span style="color:{C["ink"]};font-weight:600">对话</span><span>改动</span><span>原文</span></div></div>'''


def title_left(title=SESSION['title'], extra=''):
    return (f'<span class="faint">‹ 主页</span><span class="faint">shop-api</span>'
            f'<span style="font-size:17px;font-weight:600">{e(title)}</span>{extra}')


def turn(n, start, mins, prompt, n_rounds=3, fails=(), **kw):
    """A synthetic turn: n_rounds rounds over `mins` minutes; fails: round indexes that end ✗."""
    end = start + int(mins * 60)
    step = (end - start) / n_rounds
    rs = []
    for i in range(n_rounds):
        a, b = int(start + i * step), int(start + (i + 1) * step)
        rs.append((a, b, '改 → cargo test', '✗ 1 项失败' if i in fails else None, 4))
    return dict(n=n, start=start, end=end, steps=n_rounds * 4, prompt=prompt, rounds=rs, fails=len(fails), **kw)


def row(n, kind, title, detail='', st='ok', sel=False, marks='', hit=None, indent=40):
    dcol = C['bad'] if st == 'fail' else C['muted']
    t = e(title)
    if hit:
        t = t.replace(e(hit), f'<span style="background:{C["ink"]};color:{C["bg"]};border-radius:3px;padding:0 2px">{e(hit)}</span>')
    mk = f'<span class="small" style="color:{C["ink"]};margin-left:12px">{marks}</span>' if marks else ''
    return f'''<div style="display:flex;align-items:center;min-height:44px;margin-left:{indent}px;padding-left:24px;padding-right:16px;
{"background:"+C["sel"]+";border-radius:8px;box-shadow:inset 3px 0 0 "+C["ink"] if sel else ""}">
<span class="faint small" style="width:30px;flex:none">{n}</span>
<span class="muted" style="width:40px;flex:none;font-size:14px">{kind}</span>
<span class="mono ell" style="flex:1;font-size:13.5px">{t} <span style="color:{dcol};font-family:inherit;font-size:13px">{e(detail)}</span>{mk}</span></div>'''


def chip(text, strong=False):
    return (f'<span class="small" style="display:inline-block;padding:0 8px;line-height:22px;border-radius:11px;'
            f'{"background:"+C["ink"]+";color:"+C["bg"] if strong else "background:"+C["line"]+";color:"+C["ink"]}">{text}</span>')


# ---------------- board 1: the strip in its other situations ----------------

def board_strip():
    out = []
    # 1. live
    T = [dict(t) for t in TURNS]
    T[-1] = dict(T[-1])
    out.append(panel('正在写入', '会话文件 2 分钟内还在变：打开就跟到最新；按 End 回来跟，往上翻就停下',
                     bar(title_left(extra=f'<span class="small" style="display:flex;align-items:center;gap:8px;color:{C["model"]}">'
                                           f'<span style="width:9px;height:9px;border-radius:50%;background:{C["model"]};box-shadow:0 0 0 4px {C["model"]}33"></span>'
                                           f'<span style="color:{C["ink"]}">正在写入 · 跟着最新</span></span>'),
                         f'<span class="faint small" style="margin-right:18px">停下跟随后这里变成 <span class="key">End</span> 跟到最新</span>')
                     + strip_(T, focus_turn=4, bg_tasks=BG_TASKS, live=True)
                     + f'<div style="padding:16px 36px 20px;{note_style()}">注：会话条右端的蓝点在呼吸：模型正在想。新的一轮出现时从左往右长出来，不跳动画面。</div>'))

    # 2. rewind: two routes in one file
    t0 = at(14, 0)
    R = [turn(1, t0, 4, '给订单列表加分页', 2),
         turn(2, t0 + 300, 9, '用 offset 分页就行', 4, fails=(2,), tag='没接着走'),
         turn(3, t0 + 900, 5, '还是不行，测试一直挂', 2, fails=(1,), tag='没接着走'),
         turn(4, t0 + 1260, 8, '换成游标分页，按 created_at 排', 3, tag='回头重来'),
         turn(5, t0 + 1800, 3, '把 README 的接口说明也改了', 2)]
    card = f'''<div style="display:flex;height:230px">
<div style="flex:1;padding:18px 36px">
<div class="faint small">第 4 回合 · 你 · 14:21</div>
<div style="font-size:20px;font-weight:600;margin:4px 0 12px">换成游标分页，按 created_at 排</div>
<div style="display:flex;gap:16px;padding:14px 18px;border-radius:10px;background:{C["side"]}">
<span style="font-size:20px;line-height:26px">↶</span>
<div><div style="font-weight:600">回头重来：这一句是退回到第 2 回合之前重新发的</div>
<div class="muted" style="margin-top:4px">第 2–3 回合那条路线没有接着走（41 行记录，24 步，测试失败 2 次）。会话条上它们是灰色斜纹。</div>
<div class="small" style="margin-top:8px;display:flex;gap:22px"><span>看那条路线 <span class="key">Enter</span></span><span class="faint">它的第一句：“用 offset 分页就行”</span></div></div></div>
</div>
<div style="width:620px;flex:none;border-left:1px solid {C["line"]};padding:18px 28px;{note_style()}">
<div style="font-weight:600;color:{C["ink"]}">注：pi 的分支（同一位置的另一种写法）</div>
<div style="margin-top:8px">pi 只保存当前路线。分支点显示成一行：</div>
<div style="display:flex;gap:12px;align-items:center;min-height:44px;margin-top:6px;padding:0 14px;border-radius:8px;background:{C["side"]}">
<span>↶</span><span style="color:{C["ink"]}">从这里回到了前面重来</span><span class="faint small">另一条路线上的 23 条记录没有显示</span></div>
<div style="margin-top:10px">pi 写了分支摘要时，摘要接在这一行下面。</div></div></div>'''
    out.append(panel('回头重来', 'Claude Code 里两句话接在同一个父记录上：两条路线都在文件里，按文件顺序画',
                     bar(title_left('给订单列表加分页')) + strip_(R, focus_turn=4, abandoned={2, 3}) + card))

    # 3. inside a subagent
    sub = f'''<div style="display:flex;height:230px"><div style="flex:1;padding:18px 36px">
<div class="faint small">子代理 · 主代理在第 2 回合第 3 轮交给它 · 18:09</div>
<div style="font-size:20px;font-weight:600;margin:4px 0 10px">找出所有读环境变量的地方，列出文件和行号</div>
{row(1, '搜', 'rg "env::var" src/', '6 处')}{row(2, '读', 'src/env.rs')}{row(3, '读', 'src/main.rs')}
</div><div style="width:620px;flex:none;border-left:1px solid {C["line"]};padding:18px 28px;{note_style()}">
注：会话条不换：主会话照常画，子代理那一段用黑框框出来，框外变淡。<br>标题前的“‹ 主会话”就是回去的路。<br>步数多的子代理，框里还是一轮一段。<br>
<span class="key">Backspace</span> 回到主会话第 2 回合第 3 轮。</div></div>'''
    out.append(panel('在子代理里面', '对话里在“子代理”那一步按 Enter 进入；按 Backspace 回到主会话',
                     bar(f'<span class="faint">‹ 主会话</span><span style="font-size:17px;font-weight:600">子代理：找出读环境变量的地方</span>'
                         f'<span class="faint small">7 步 · 2 分 20 秒 · 没有出错</span>')
                     + strip_(TURNS, focus_turn=2, bg_tasks=BG_TASKS, bracket=(at(18, 9, 10), at(18, 11, 30), '你在这里'))
                     + sub))

    # 4. search
    hits = [(at(18, 2, 50), ''), (at(18, 9, 30), ''), (at(18, 9, 52), ''), (at(18, 10, 20), ''), (at(18, 56, 0), ''), (at(18, 56, 40), '')]
    srch = f'''<div style="display:flex;align-items:center;gap:18px;height:56px;padding:0 36px;border-bottom:1px solid {C["line"]}">
<span class="key">/</span><span class="mono" style="font-size:15px">env::var</span><span style="width:2px;height:20px;background:{C["ink"]}"></span>
<span class="muted">第 2 / 6 处</span><span class="faint small"><span class="key">n</span> 下一处　<span class="key">p</span> 上一处　<span class="key">Esc</span> 清掉</span></div>
<div style="padding:8px 36px 16px">
<div class="faint small" style="margin:8px 0 2px 64px">第 2 回合 · 第 3 轮</div>
{row(14, '搜', 'rg "env::var" src/', '6 处', hit='env::var', sel=True)}
{row(15, '读', 'src/env.rs  第 12 行  let port = env::var("APP_PORT")', hit='env::var')}
{row(16, '改', 'src/main.rs', '+3 −5')}</div>'''
    out.append(panel('搜索这条会话', '按 / 输入；命中的位置在会话条下方画成黑色短线，n / p 在它们之间跳',
                     bar(title_left()) + strip_(TURNS, focus_turn=2, bg_tasks=BG_TASKS, marks=hits, focus_all=True) + srch))

    # 5. dataset sample without clock times: step axis
    rnd = __import__('random').Random(7)
    cells = []
    for i in range(45):
        cells.append('model' if i % 2 == 0 else ('bad' if i in (13, 25, 41) else 'tool'))
    ST = [dict(n=1, start=0, end=45, steps=45, prompt='修复 parse_date 对时区的处理', rounds=[], cells=cells, fails=3)]
    tick = {1: '第 1 步'}
    sample = f'''<div style="display:flex;align-items:center;gap:20px;height:64px;padding:0 36px;background:{C["side"]};border-bottom:1px solid {C["line"]}">
<span style="font-weight:600">第 3 / 8 条采样</span><span class="bad">✗ 没通过 · 奖励 0.0</span><span class="muted">达到步数上限 · 45 步</span>
<span class="faint small">判定：环境问题？否</span><span style="flex:1"></span>
<span class="small"><span class="key">[</span> <span class="key">]</span> 换这道题的另一条采样</span></div>'''
    out.append(panel('数据集里的一条采样（没有时间戳）', '没有时钟时间的轨迹按步数画：一步一格，蓝是模型的一步，青是工具的一步，红是工具报错；不画用时比例和后台任务',
                     bar('<span class="faint">‹ 题目表</span><span class="faint">swe-mini</span><span style="font-size:17px;font-weight:600">第 117 题</span>'
                         '<span class="faint small">8 条采样</span>')
                     + sample + strip_(ST, focus_all=True, tick_fmt=lambda t: tick[t['n']], legend=True)
                     + '<div style="height:14px"></div>'))

    # 6. one turn
    one = [turn(1, at(9, 30), 26, '把 CI 里的 clippy 警告全修掉', 9, fails=(2, 5))]
    out.append(panel('只有一回合的会话', '一回合时会话条就是这一回合，按轮铺满整行',
                     bar(title_left('把 CI 里的 clippy 警告全修掉')) + strip_(one, focus_turn=1)
                     + '<div style="height:12px"></div>'))
    return L.page(W, 0, '<div style="padding:32px 24px">' + ''.join(out) + '</div>').replace(
        f'width:{W}px;height:0px;overflow:hidden', f'width:{W}px')


# ---------------- board 2: panels on the 对话 page ----------------

def board_panels():
    out = []
    t = TURNS[1]
    # 1. labels and notes
    lab = f'''<div style="display:flex;height:430px"><div style="flex:1;padding:14px 36px 0;position:relative">
<div class="faint small" style="margin:6px 0 2px 64px">第 2 回合 · 第 2 轮</div>
{''.join(row(n, k, ti, d, st, sel=(n == 12), marks=(chip('首个失败') + ' ' + chip('笔记') if n == 12 else (chip('通过') if n == 8 else '')))
          for (n, k, ti, d, a, b, st) in ROUND2_STEPS)}
<div style="position:absolute;left:0;right:0;bottom:0;padding:14px 36px;background:{C["card"]};border-top:1px solid {C["line"]};display:flex;gap:16px;align-items:center">
<span class="small" style="font-weight:600">笔记 · 第 12 步</span>
<span style="flex:1;border-bottom:2px solid {C["ink"]};padding-bottom:2px">断言写反了，期望值应该是文件里的 8080<span style="display:inline-block;width:2px;height:18px;background:{C["ink"]};vertical-align:middle"></span></span>
<span class="faint small"><span class="key">Enter</span> 记下　清空就删掉　<span class="key">Esc</span> 不改了</span></div></div>
<div style="width:620px;flex:none;border-left:1px solid {C["line"]};padding:18px 28px;{note_style()}">
<div style="font-weight:600;color:{C["ink"]}">注：标注键是你的标注表</div>
<div style="margin-top:8px;line-height:2">
<span class="key">g</span> 通过　<span class="key">b</span> 失败　<span class="key">u</span> 首个失败　<span class="key">i</span> 环境问题</div>
<div style="margin-top:6px">小写标这一步；大写标整条（显示在标题右边）。再按一次去掉。</div>
<div style="margin-top:14px"><span class="key">m</span> 给这一步写笔记，<span class="key">M</span> 给整条写。</div>
<div style="margin-top:14px">标过的步骤右边是小圆角标签，不加颜色；概览页的“值得看的地方”会列出来。</div></div></div>'''
    out.append(panel('标注和笔记', '在对话页选中一步后按标注键或 m；底部输入条打开时别的键都进输入框', bar(title_left(), chip('整条：失败', True) + '&nbsp;') + lab))

    # 2. ask
    ask = f'''<div style="display:flex;height:520px"><div style="flex:1;padding:18px 36px;opacity:.55">
<div class="faint small">第 2 回合 · 你 · 18:05</div>
<div style="font-size:20px;font-weight:600;margin:4px 0 10px">{e(t["prompt"])}</div>
{''.join(row(n, k, ti, d, st) for (n, k, ti, d, a, b, st) in ROUND2_STEPS[:6])}</div>
<div style="width:700px;flex:none;border-left:1px solid {C["line"]};background:{C["card"]};padding:20px 28px;position:relative">
<div style="display:flex;align-items:center"><span style="font-weight:600">问这条会话</span><span style="flex:1"></span><span class="faint small"><span class="key">a</span> 再问　<span class="key">Esc</span> 关掉</span></div>
<div style="margin-top:14px;padding:10px 14px;border-radius:8px;background:{C["side"]}">为什么测试挂了三次？每次是什么原因？</div>
<div style="margin-top:16px;line-height:1.8">
1. 第一次：断言里的期望端口写成了默认值，没有考虑配置文件覆盖 <span class="key">1</span><br>
2. 第二次：环境变量前缀还按 <span class="mono">APP_</span> 读，新测试用的是 <span class="mono">SHOP_</span> <span class="key">2</span><br>
3. 第三次：改测试时少了一个 <span class="mono">use</span>，编译不过 <span class="key">3</span></div>
<div class="faint small" style="margin-top:12px">按数字跳到引用的那一步 · 回答是模型写的，引用的步骤是原文</div>
<div style="position:absolute;left:28px;right:28px;bottom:20px;padding:16px 18px;border-radius:10px;border:1px solid {C["line2"]};background:{C["bg"]}">
<div style="font-weight:600">发送给模型之前</div>
<div class="muted" style="margin-top:6px">这条会话的摘录 · 约 3.8 万 token · 约 $0.12 · 发给 Anthropic（设置里的默认模型）</div>
<div style="display:flex;gap:20px;align-items:center;margin-top:10px" class="small"><span>☐ 这个项目以后不用再问 <span class="key">x</span></span><span style="flex:1"></span>
<span class="faint">返回 <span class="key">Esc</span></span><span style="padding:4px 14px;border-radius:6px;background:{C["ink"]};color:{C["bg"]}">发送 Enter</span></div>
<div class="small" style="margin-top:8px;padding:4px 8px;border-radius:4px;{note_style()}">注：第一次在一个项目里问时先出这个框；确认后才有上面的回答</div></div></div></div>'''
    out.append(panel('问这条会话', '设置里打开 LLM 功能后，按 a；右侧面板换成问答，对话变淡但还能上下移动', bar(title_left()) + ask))

    # 3. copy menu + 4. help + 5. export, side by side
    half = (PW - 40) // 2
    copy = f'''<div style="height:360px;display:flex">
<div style="flex:1;padding:20px 28px;background:{C["card"]};position:relative">
<div class="faint small">第 2 回合 · 第 2 轮 · 第 12 步</div>
<div class="mono" style="font-size:17px;margin-top:8px">cargo test -p config</div>
<div class="bad">✗ 1 项失败 · 退出码 101</div>
<div class="mono" style="margin-top:14px;background:{C["code"]};border-radius:8px;padding:10px 14px;font-size:13px;line-height:1.65;height:150px;overflow:hidden;color:{C["muted"]}">running 7 tests<br>test layers::defaults ... ok<br>test layers::file_overrides_default ... FAILED<br>…</div>
<div style="position:absolute;right:28px;top:44px;width:330px;padding:8px;border-radius:10px;background:{C["bg"]};border:1px solid {C["line2"]};box-shadow:0 8px 24px #0002">
{''.join(f'<div style="display:flex;gap:12px;align-items:center;min-height:44px;padding:0 10px;border-radius:6px;{"background:"+C["sel"] if i == 1 else ""}"><span class="key">{i}</span><span>{x}</span></div>' for i, x in enumerate(['命令', '输出（23 行）', '命令和输出', '这一步的 JSON', '原文位置 session.jsonl:214'], 1))}
<div class="faint small" style="padding:6px 10px 2px">按数字复制 · <span class="key">Esc</span> 关掉</div></div></div></div>'''
    keys = [('移动', [('j k', '上下一行'), ('[ ]', '上一回合 / 下一回合'), ('n p', '下一个 / 上一个值得看的地方'), ('Enter', '打开这一步，或进入子代理'), ('Backspace', '退回上一个位置')]),
            ('看', [('1–4', '概览 对话 改动 原文'), ('v', '这一回合按轮 / 逐条'), ('/', '搜索这条会话'), ('o', '这一步的原文'), ('End', '跟到最新')]),
            ('记', [('g b u i', '你的标注表里的键（大写标整条）'), ('m M', '笔记'), ('c', '复制'), ('a s', '问这条会话 / 回合摘要'), ('Ctrl+E', '导出这条')]),
            ('回放', [('空格', '开始 / 暂停'), ('+ -', '快一点 / 慢一点'), ('Esc', '停下'), ('Enter', '停下并打开这一步')])]
    hp = ''.join(f'<div style="flex:1 1 40%"><div class="faint small" style="margin-bottom:6px">{g}</div>' +
                 ''.join(f'<div style="display:flex;gap:12px;min-height:40px;align-items:center"><span class="mono" style="width:80px;flex:none;font-size:14px;color:{C["ink"]}">{k}</span><span class="muted" style="font-size:14px">{v}</span></div>' for k, v in ks)
                 + '</div>' for g, ks in keys)
    helpb = f'''<div style="height:560px;overflow:hidden;padding:22px 28px;background:{C["card"]}">
<div style="display:flex"><span style="font-weight:600">快捷键</span><span style="flex:1"></span><span class="faint small"><span class="key">?</span> 或 <span class="key">Esc</span> 关掉</span></div>
<div style="display:flex;flex-wrap:wrap;gap:6px 28px;margin-top:10px">{hp}</div></div>'''
    exp = f'''<div style="height:360px;display:flex;align-items:center;justify-content:center;background:{C["side"]}">
<div style="width:560px;padding:22px 26px;border-radius:12px;background:{C["bg"]};border:1px solid {C["line2"]};box-shadow:0 12px 32px #0002">
<div style="font-weight:600;font-size:17px">导出这一条轨迹</div>
<div style="display:flex;gap:16px;margin-top:16px;align-items:center"><span class="faint" style="width:56px">格式</span>
{chip('HTML', True)} {chip('TSM')} {chip('STS')}<span class="faint small">Tab 换</span></div>
<div style="display:flex;gap:16px;margin-top:12px"><span class="faint" style="width:56px">大小</span><span>412 条记录 · 约 1.8 MB</span></div>
<div style="display:flex;gap:16px;margin-top:12px"><span class="faint" style="width:56px">写到</span><span class="mono small">~/exports/shop-api-把配置加载改成分层的.html</span></div>
<div style="display:flex;gap:16px;margin-top:12px"><span class="faint" style="width:56px">脱敏</span><span>☑ 去掉密钥和本机路径</span></div>
<div style="display:flex;gap:18px;margin-top:20px;justify-content:flex-end" class="small"><span class="faint">取消 <span class="key">Esc</span></span>
<span style="padding:4px 14px;border-radius:6px;background:{C["ink"]};color:{C["bg"]}">导出 Enter</span></div></div></div>'''
    flat = f'''<div style="height:560px;padding:16px 36px;overflow:hidden">
<div class="faint small" style="margin-bottom:6px">第 2 回合 · 逐条（<span class="key">v</span> 切回按轮）</div>
<div class="muted" style="padding:6px 0 6px 64px">先看一下现在的 config 模块结构。</div>
{row(1, '读', 'src/config/mod.rs', indent=0)}{row(2, '搜', 'rg "fn load" src/', '3 处', indent=0)}
<div class="muted" style="padding:6px 0 6px 64px">现在是一次性读文件再覆盖两个环境变量。我新建 layers.rs……</div>
{row(3, '新建', 'src/config/layers.rs', '+118', indent=0)}{row(4, '改', 'src/config/mod.rs', '+22 −41', indent=0)}{row(5, '改', 'src/main.rs', '+3 −5', indent=0)}
<div class="muted" style="padding:6px 0 6px 64px">编译一下再跑这个包的测试。</div>
{row(6, '跑', 'cargo build', indent=0)}{row(7, '测试', 'cargo test -p config', '✗ 1 项失败', 'fail', indent=0)}
<div class="muted" style="padding:6px 0 6px 64px">有一项失败：file_overrides_default，期望端口写反了。</div>{row(8, '读', 'tests/config.rs', indent=0)}</div>'''
    out.append('<div style="display:flex;gap:40px">' +
               panel('复制', '选中一步按 c；菜单贴着详情右上角', copy, half) +
               panel('导出', 'Ctrl+E；读会话时导出这一条，列表里导出选中的', exp, half) + '</div>')
    out.append('<div style="display:flex;gap:40px">' +
               panel('快捷键', '按 ?；和设置 › 快捷键是同一份，标注键从你的标注表读', helpb, PW - half - 40) +
               panel('逐条', '按 v：这一回合不分轮，模型的话和步骤按发生顺序排', flat, half) + '</div>')
    return L.page(W, 0, '<div style="padding:32px 24px">' + ''.join(out) + '</div>').replace(
        f'width:{W}px;height:0px;overflow:hidden', f'width:{W}px')


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else '/tmp/tsr/mock'
    for dark in (False,):
        L.set_theme(dark)
        for name, fn in [('b1-states-strip', board_strip), ('b1-states-panels', board_panels)]:
            with open(os.path.join(out, name + '.html'), 'w', encoding='utf-8') as f:
                f.write(fn())
    print('ok')
