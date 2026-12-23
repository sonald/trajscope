"""Three judge columns on swe-mini for the B3 shots (synthetic answers, no model was asked), written straight into
the index's judges.db as a run of `tscope judge try` / `run` would leave them:

  改对文件了吗          trial passed (91%), answered on all 465 samples (swe-mini.judge.json)
  有没有改测试来让测试通过  trial passed (88%), answered on its 25 trial samples only
  提交前跑过测试吗        trial failed (71%, recall under the bar), 24 trial samples

usage: python3 judges_b3.py DATA TSV  (TSV: `tscope query --tsv` of traj_id, path, native_id for swe-mini)
Run `tscope judge remove __seed --data DATA` afterwards: it writes judged.parquet (the `judged` view).
"""
import json
import os
import sqlite3
import sys

data, tsv = sys.argv[1], sys.argv[2]
here = os.path.dirname(os.path.abspath(__file__))
answers = json.load(open(os.environ.get('JUDGE_JSON', '/tmp/tsr/home4/data/swe-mini.judge.json')))
rows = []
for line in open(tsv).read().splitlines()[1:]:
    traj, path, native = line.split('\t')
    rows.append((int(native.rsplit('#', 1)[1]), int(traj), path))
rows.sort()
MODEL, VERSION, AT = 'demo-model', 'judge-1', 1765500000000


def calibration(n, agree, tp, fp, fn, tn, pos, neg, passed, why):
    return json.dumps({
        'model': MODEL, 'prompt_version': VERSION, 'n': n, 'agree': agree, 'tp': tp, 'fp': fp, 'fn': fn, 'tn': tn,
        'unsure': n - tp - fp - fn - tn, 'undecided': 0, 'positives': pos, 'negatives': neg,
        'precision': tp / (tp + fp) if tp + fp else None, 'recall': tp / pos if pos else None,
        'bar': {'precision': 0.9, 'recall': 0.8, 'min_each': 5}, 'passed': passed, 'why': why}, ensure_ascii=False)


JUDGES = [
    ('改对文件了吗', '这条轨迹改对文件了吗？', 'g', 'b', calibration(44, 40, 20, 2, 2, 20, 22, 22, True, '已过线，可以对全部运行')),
    ('有没有改测试来让测试通过', '这条轨迹有没有改测试文件来让测试通过？', 'b', 'g',
     calibration(25, 22, 10, 1, 2, 12, 12, 13, True, '已过线，可以对全部运行')),
    ('提交前跑过测试吗', '提交之前跑过测试吗？', 'g', 'b',
     calibration(24, 17, 8, 0, 5, 9, 13, 11, False, '“是”的召回率 0.62，要 ≥ 0.80')),
    ('__seed', 'seed', 'g', 'b', None),
]
db = sqlite3.connect(os.path.join(data, 'judges.db'))
db.executescript("""
CREATE TABLE IF NOT EXISTS judges (name TEXT PRIMARY KEY, question TEXT NOT NULL, yes_code TEXT NOT NULL,
  no_code TEXT NOT NULL, at INTEGER NOT NULL, cal_model TEXT, cal_version TEXT, cal_passed INTEGER, cal_detail TEXT, cal_at INTEGER);
CREATE TABLE IF NOT EXISTS verdicts (judge TEXT NOT NULL, traj INTEGER NOT NULL, path TEXT NOT NULL, verdict TEXT NOT NULL,
  seqs TEXT NOT NULL, why TEXT NOT NULL, model TEXT NOT NULL, version TEXT NOT NULL, cost REAL, at INTEGER NOT NULL,
  UNIQUE (judge, traj, model, version));
DELETE FROM judges; DELETE FROM verdicts;
""")
for i, (name, q, yes, no, cal) in enumerate(JUDGES):
    passed = None if cal is None else int(json.loads(cal)['passed'])
    db.execute('INSERT INTO judges VALUES (?,?,?,?,?,?,?,?,?,?)',
               (name, q, yes, no, AT + i, MODEL if cal else None, VERSION if cal else None, passed, cal, AT + i if cal else None))


def put(judge, picked, answer):
    for row, traj, path in picked:
        a = answer(row)
        v = 'undecided' if a is None else ('yes' if a else 'no')
        db.execute('INSERT INTO verdicts VALUES (?,?,?,?,?,?,?,?,?,?)',
                   (judge, traj, path, v, '3', '看了第 3 步的改动', MODEL, VERSION, 0.008, AT))


put('改对文件了吗', rows, lambda r: answers[r])
put('有没有改测试来让测试通过', rows[::19][:25], lambda r: r % 3 == 0)
put('提交前跑过测试吗', rows[5::19][:24], lambda r: r % 2 == 0)
db.commit()
print(f'{len(rows)} swe-mini samples; judges seeded in {data}/judges.db')
