"""Stress the session strip: 50 turns, 8 long gaps (python3 strip_long.py OUTDIR)."""
import os, random, sys
sys.path.insert(0, os.path.dirname(__file__))
import reader
from data import at

rnd = random.Random(7)
turns, t = [], at(9, 0)
prompts = ['修一下登录超时', '补测试', '把日志换成 tracing', '看看为什么 CI 挂了', '重命名 Config 字段', '更新文档', '再跑一遍', '不对，换个做法']
for n in range(1, 51):
    if n in (6, 11, 17, 22, 30, 36, 41, 47):
        t += rnd.choice([1800, 3600, 5400, 9000])
    length = rnd.choice([40, 90, 120, 300, 600, 1200])
    rounds, s = [], t
    for _ in range(max(1, length // 150)):
        e_ = min(s + rnd.randint(40, 200), t + length)
        bad = '✗ 1 项失败' if rnd.random() < 0.15 else None
        rounds.append((s, e_, 'x', bad, 3))
        s = e_
    turns.append(dict(n=n, start=t, end=t + length, steps=5, prompt=rnd.choice(prompts), rounds=rounds, fails=0))
    t += length + rnd.randint(20, 90)
out = sys.argv[1]
for W in (1920, 1440):
    html_ = reader.page(W, 140, reader.strip(W, focus_turn=23, turns=turns, highlights=[]))
    open(os.path.join(out, f'strip-long-{W}.html'), 'w').write(html_)
