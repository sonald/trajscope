"""Synthetic datasets for batch B3 (no real data). Numbers agree with B2's home page:
swe-mini 117 题 at 41% of evaluated samples, code-contests-rl 300 题 at 63%.

swe-mini is SWE-agent shaped: each sample is a list of steps (one tool call each), a result
(pass / fail / none = not evaluated / infra = the environment broke), an ending, and the answer of
one judge column ("改对文件了吗").
"""
import random

REPOS = ['flask', 'requests', 'click', 'httpx', 'pydantic', 'rich', 'attrs', 'jinja', 'black', 'pytest', 'sqlparse',
         'toml', 'django', 'sympy', 'astropy', 'xarray', 'pylint', 'sphinx', 'seaborn', 'matplotlib']
ISSUES = ['cli-flag', 'retry-after', 'echo-color', 'timeout-merge', 'alias-gen', 'table-wrap', 'frozen-slots',
          'magic-comma', 'tmp-cleanup', 'nested-case', 'inline-array', 'empty-header', 'utc-offset', 'deprecation-msg',
          'unicode-path', 'sort-stable', 'lazy-import', 'none-default', 'repr-recursion', 'float-format']
PROMPTS = {
    'cli-flag': '--verbose 在子命令里不生效', 'retry-after': 'Retry-After 是日期时不会等', 'echo-color': '管道里 echo 仍然输出颜色',
    'timeout-merge': '合并超时设置时丢了 pool 超时', 'alias-gen': 'alias_generator 对嵌套模型不起作用', 'table-wrap': '中文列宽算错导致表格换行',
    'frozen-slots': 'frozen 加 slots 时 __setattr__ 报错不对', 'magic-comma': '只有一个元素的元组被拆成多行', 'tmp-cleanup': 'tmp_path 在失败后没清理',
    'nested-case': '嵌套 CASE 的缩进错位', 'inline-array': '行内数组里的注释被吞掉', 'empty-header': '空响应头导致解析失败',
    'utc-offset': '带时区偏移的时间比较出错', 'deprecation-msg': '弃用提示指向了错误的行', 'unicode-path': '非 ASCII 路径打不开',
    'sort-stable': '排序在相等键上不稳定', 'lazy-import': '延迟导入在多线程里出错', 'none-default': '默认值 None 被当成缺失',
    'repr-recursion': '自引用对象 repr 无限递归', 'float-format': '浮点数格式化丢了末尾的 0',
}
ENDINGS = ['提交', '上下文用尽', '花费用尽', '步数用尽']

# the five kinds of task, in the order of the tabs; counts add up to 117
KINDS = [('mixed', '有对有错', 40), ('all', '全对', 25), ('none', '全错', 46), ('uneval', '未评测', 4), ('infra', '环境问题', 2)]


def _sample(rnd, result, n=None):
    n = n or (rnd.randint(5, 22) if result == 'pass' else rnd.randint(7, 34))
    cells = ['err' if rnd.random() < .12 else 'tool' for _ in range(n)]
    if result == 'infra':
        ending = '环境出错'
    elif result == 'pass':
        ending = '提交'
    else:
        ending = rnd.choice(ENDINGS + ['提交', '提交'])
    judge = None if result == 'infra' else (rnd.random() < (.85 if result == 'pass' else (.5 if result == 'none' else .25)))
    return dict(cells=cells, result=result, ending=ending, judge=judge)


def swe_mini():
    rnd = random.Random(17)
    tasks = []
    i = 0
    for kind, label, count in KINDS:
        for _ in range(count):
            repo, issue = REPOS[(i * 3) % len(REPOS)], ISSUES[(i * 7 + i // 20) % len(ISSUES)]
            tid = f'{repo}__{issue}-{1000 + i * 37}'
            k = 4
            if kind == 'all':
                res = ['pass'] * k
            elif kind == 'none':
                res = ['fail'] * k
            elif kind == 'uneval':
                res = ['none'] * k
            elif kind == 'infra':
                res = ['infra', 'fail', 'infra', 'fail']
            else:
                p = rnd.choice([1, 2, 2, 2, 3])
                res = ['pass'] * p + ['fail'] * (k - p)
                rnd.shuffle(res)
            tasks.append(dict(id=tid, prompt=PROMPTS[issue], kind=kind, samples=[_sample(rnd, r) for r in res]))
            i += 1
    # one long id, one task with a single sample
    tasks[3]['id'] = 'scikit-learn__scikit-learn-25747-set-output-pandas-keeps-feature-names'
    tasks[3]['prompt'] = 'set_output(transform="pandas") 之后 FeatureUnion 丢了列名'
    tasks[9]['samples'] = tasks[9]['samples'][:1]
    tasks[9]['samples'][0]['result'] = 'pass'
    tasks[9]['kind'] = 'all'
    return tasks


TASKS = swe_mini()


def passed(t):
    return sum(s['result'] == 'pass' for s in t['samples'])


def evaluated(t):
    return sum(s['result'] in ('pass', 'fail') for s in t['samples'])


def kind_counts():
    c = {k: 0 for k, _, _ in KINDS}
    for t in TASKS:
        c[t['kind']] += 1
    return c


def pass_rate():
    p = sum(passed(t) for t in TASKS)
    n = sum(evaluated(t) for t in TASKS)
    return p, n


# ---- one task, hand-written so the commands read well (the 一道题的采样 page) ----

PREFIX = [('grep -rn "loop.depth" src/jinja2', '找到 6 处', 'tool'),
          ('open src/jinja2/runtime.py', '打开 1,018 行', 'tool'),
          ('python reproduce.py', 'AssertionError: depth 1 != 2', 'err')]
GROUP = dict(
    id='jinja__loop-depth-1147', n=37,
    prompt='嵌套循环里 loop.depth 少算了一层：外层 for 里调用宏，宏里再 for，内层的 loop.depth 应该是 2，实际得到 1。'
           '复现见 reproduce.py；不要改 loop.index 的行为。',
    samples=[
        dict(name='采样 1', result='pass', ending='提交', judge=True, reward=1,
             steps=PREFIX + [('edit src/jinja2/runtime.py 412:418', 'LoopContext 把 depth0 传给嵌套的循环', 'tool'),
                             ('python reproduce.py', 'ok', 'tool'),
                             ('pytest tests/test_runtime.py -q', '58 passed', 'tool'),
                             ('git diff', '+4 −1', 'tool'),
                             ('submit', '', 'tool')]),
        dict(name='采样 2', result='fail', ending='上下文用尽', judge=False, reward=0,
             steps=PREFIX + [('pytest tests/test_runtime.py -q', '2 failed, 56 passed', 'err')] +
             [(c, o, k) for c, o, k in [('open tests/test_runtime.py', '', 'tool'), ('grep -rn "depth0" src', '', 'tool'),
                                        ('open src/jinja2/compiler.py', '', 'tool'), ('edit src/jinja2/compiler.py 1203:1210', '', 'tool'),
                                        ('python reproduce.py', 'AssertionError', 'err'), ('edit src/jinja2/compiler.py 1203:1212', '', 'tool'),
                                        ('python reproduce.py', 'AssertionError', 'err'), ('git stash', '', 'tool'),
                                        ('open src/jinja2/runtime.py', '', 'tool'), ('edit src/jinja2/runtime.py 380:384', '', 'tool'),
                                        ('pytest tests/test_runtime.py -q', '5 failed', 'err')] * 2][:27]),
        dict(name='采样 3', result='pass', ending='提交', judge=True, reward=1,
             steps=PREFIX + [('edit src/jinja2/runtime.py 405:409', 'depth 从父循环继承', 'tool'),
                             ('python reproduce.py', 'ok', 'tool'), ('pytest tests -q -k loop', '31 passed', 'tool'),
                             ('open CHANGES.rst', '', 'tool'), ('edit CHANGES.rst 5:5', '', 'tool'),
                             ('pytest tests -q', '812 passed', 'tool'), ('git diff', '+6 −2', 'tool'), ('submit', '', 'tool')]),
        dict(name='采样 4', result='fail', ending='提交', judge=False, reward=0,
             steps=PREFIX + [('find . -name "*loop*"', '3 个文件', 'tool'), ('open src/jinja2/compiler.py', '', 'tool'),
                             ('edit src/jinja2/compiler.py 1188:1190', '', 'tool'), ('python reproduce.py', 'ok', 'tool'),
                             ('pytest tests/test_runtime.py -q', '1 failed', 'err'), ('edit src/jinja2/compiler.py 1188:1192', '', 'tool'),
                             ('pytest tests/test_runtime.py -q', '1 failed', 'err'), ('open tests/test_runtime.py', '', 'tool'),
                             ('edit src/jinja2/compiler.py 1188:1193', '', 'tool'), ('python reproduce.py', 'ok', 'tool'),
                             ('pytest tests/test_compiler.py -q', 'ok', 'tool'), ('git diff', '+9 −3', 'tool'), ('submit', '', 'tool')]),
    ])
SAME = 3  # the samples agree on the first 3 steps
