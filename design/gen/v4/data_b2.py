"""Synthetic week of sessions for the B2 mocks (home, sessions, stats). Nothing here is from a real
session. The mock's "now" is Saturday 2026-12-12 21:30, so the reader mocks' session (12-12 18:02)
is "今天".
"""
import random

from data import SESSION, TURNS, at

NOW_DAY = 12
DAYS = {6: '周日', 7: '周一', 8: '周二', 9: '周三', 10: '周四', 11: '周五', 12: '周六'}

TITLES = [
    ('shop-api', 'Claude Code', '把配置加载改成分层的'),
    ('shop-api', 'Claude Code', '订单列表接口加游标分页'),
    ('shop-api', 'Codex', '给支付回调补幂等检查'),
    ('shop-api', 'Claude Code', '修一下 CI 里偶发失败的集成测试'),
    ('web-console', 'Claude Code', '设置页的表单校验改成实时的'),
    ('web-console', 'Claude Code', '把图表库从 v4 升到 v5'),
    ('web-console', 'pi', '暗色主题下表格边框看不见'),
    ('web-console', 'Claude Code', '登录页加上 SSO 按钮'),
    ('infra-scripts', 'Codex', '备份脚本加上保留 30 天的清理'),
    ('infra-scripts', 'Claude Code', '把 nginx 配置拆成按站点的文件'),
    ('infra-scripts', 'pi', 'terraform plan 报 provider 版本冲突'),
    ('ml-eval', 'Claude Code', '评测脚本支持断点续跑'),
    ('ml-eval', 'Claude Code', '把 pass@k 的计算挪到单独的模块'),
    ('ml-eval', 'Codex', '结果表加一列置信区间'),
    ('notes-site', 'Claude Code', '首页文章列表按标签筛选'),
    ('notes-site', 'pi', 'RSS 里的日期格式不对'),
    ('shop-api', 'Claude Code', '库存扣减改成乐观锁'),
    ('web-console', 'Claude Code', '把用户表的导出改成后台任务'),
    ('ml-eval', 'Claude Code', '清理 notebooks 里没用的实验'),
    ('shop-api', 'Claude Code', '日志里去掉请求体里的手机号'),
    ('infra-scripts', 'Claude Code', '给部署脚本加 dry-run'),
    ('notes-site', 'Claude Code', '图片懒加载'),
    ('web-console', 'Codex', '侧边栏折叠状态记住'),
]
PROJECTS = ['shop-api', 'web-console', 'ml-eval', 'infra-scripts', 'notes-site']


def _turns(rnd, start, n_turns, fail_rate):
    """Turns with rounds, short gaps between turns and sometimes a long one (you went away)."""
    turns, t = [], start
    for n in range(1, n_turns + 1):
        rounds, rt = [], t
        for _ in range(rnd.randint(1, 6)):
            d = rnd.randint(40, 260)
            bad = rnd.random() < fail_rate
            sub = rnd.random() < 0.04
            rounds.append((rt, rt + d, '子代理' if sub else '改 → 测试', '✗ 失败' if bad else None, rnd.randint(2, 8)))
            rt += d
        turns.append(dict(n=n, start=t, end=rt, rounds=rounds, steps=sum(r[4] for r in rounds), prompt='',
                          fails=sum(1 for r in rounds if r[3])))
        t = rt + (rnd.choice([30, 60, 90, 2400]) if rnd.random() < 0.25 else rnd.randint(20, 90))
    return turns


def week():
    rnd = random.Random(12)
    out = []
    order = list(range(len(TITLES)))
    days = [12, 12, 12, 11, 11, 11, 11, 10, 10, 10, 9, 9, 9, 9, 8, 8, 8, 8, 7, 7, 7, 7, 7]
    hours = [16, 21, 10, 21, 17, 15, 9, 20, 15, 11, 22, 16, 13, 10, 19, 15, 14, 9, 18, 16, 14, 11, 10]
    for i, k in enumerate(order):
        proj, harness, title = TITLES[k]
        if k == 0:  # the reader's session, as drawn in B1
            s = dict(project=proj, harness=harness, title=title, day=12, start=SESSION['start'], end=SESSION['end'],
                     turns=TURNS, cost=SESSION['cost'], tokens=1.2, fails=3, files=6, steps=56, corrected=True,
                     outcome='测试失败 3 次后全部通过 · 你纠正了一次')
        else:
            st = at(hours[i], rnd.randint(0, 50))
            fail = 0.3 if 'CI' in title or '升到' in title else 0.06
            tt = _turns(rnd, st, rnd.randint(1, 6), fail)
            fails = sum(t['fails'] for t in tt)
            cost = None if harness == 'Codex' or rnd.random() < 0.15 else round(0.2 + rnd.random() * 2.6, 2)
            s = dict(project=proj, harness=harness, title=title, day=days[i], start=st, end=tt[-1]['end'], turns=tt,
                     cost=cost, tokens=round(0.2 + rnd.random() * 2.2, 1), fails=fails, files=rnd.randint(0, 9),
                     steps=sum(t['steps'] for t in tt), corrected=rnd.random() < 0.2,
                     outcome=('测试失败 %d 次，最后通过' % fails) if fails else rnd.choice(['改完，测试通过', '只看没改', '改完，没有跑测试']))
        out.append(s)
    # a long one: 60 turns over about five hours (tests the collapse and scale rules)
    lt = _turns(rnd, at(9, 5), 60, 0.05)
    out.append(dict(project='ml-eval', harness='Claude Code', title='把评测流水线整体迁到新集群', day=6, start=at(9, 5), end=lt[-1]['end'],
                    turns=lt, cost=9.84, tokens=6.3, fails=sum(t['fails'] for t in lt), files=31,
                    steps=sum(t['steps'] for t in lt), corrected=True, outcome='60 个回合'))
    out.sort(key=lambda s: (-s['day'], -s['start']))
    out[0]['live'] = True  # the newest one is still being written
    return out


WEEK = week()


def active(s):
    return sum(t['end'] - t['start'] for t in s['turns'])


def away(s):
    return (s['end'] - s['start']) - active(s)


def day_label(d):
    if d == NOW_DAY:
        return '今天'
    if d == NOW_DAY - 1:
        return '昨天'
    return f'12月{d}日 {DAYS[d]}'
