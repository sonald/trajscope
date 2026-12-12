#!/usr/bin/env bash
# 05 M1-3 acceptance: per-turn segment and round counts from the Rust reader must equal the
# reference probe (design/probes/ccseg3.py) on the same sessions. Prints counts only.
#
#   scripts/seg-compare.sh [ROOT]        ROOT defaults to ~/.claude/projects
#   scripts/seg-compare.sh fixtures/claude_code
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="${1:-$HOME/.claude/projects}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
find "$ROOT" -name '*.jsonl' -type f | sort > "$TMP/files.txt"
cargo build -q --release -p tscope-cli
target/release/tscope seg-counts $(cat "$TMP/files.txt") > "$TMP/rs.tsv"
python3 -I scripts/seg_counts.py design/probes/ccseg.py "$TMP/files.txt" < /dev/null > "$TMP/py.tsv"
python3 -I - "$TMP/py.tsv" "$TMP/rs.tsv" <<'PY'
import sys
def load(p):
    rows = {}
    for l in list(open(p))[1:]:
        f, t, c, s, r = l.rstrip('\n').split('\t')
        rows[(f, int(t))] = (int(c), int(s), int(r))
    return rows
py, rs = load(sys.argv[1]), load(sys.argv[2])
files = sorted({f for f, _ in py} | {f for f, _ in rs})
idx = {f: i for i, f in enumerate(files)}
keys = sorted(set(py) | set(rs), key=lambda k: (idx[k[0]], k[1]))
bad = [k for k in keys if py.get(k) != rs.get(k)]
def pct(v, q):
    v = sorted(v); return v[min(len(v) - 1, int(len(v) * q))] if v else 0
long = [v for (f, _), v in rs.items() if v[0] >= 30 and '/subagents/' not in f]
print(f'文件 {len(files)}，回合 参考 {len(py)} / Rust {len(rs)}，计数不同的回合 {len(bad)}')
print(f'主会话里 30 步以上的回合 {len(long)}：段数 p50 {pct([v[1] for v in long], .5)}，轮数 p50 {pct([v[2] for v in long], .5)}')
for k in bad[:20]:
    print(f'  文件#{idx[k[0]]} 第 {k[1]} 回合：参考 {py.get(k)}，Rust {rs.get(k)}  (调用, 段, 轮)')
sys.exit(1 if bad else 0)
PY
