#!/usr/bin/env bash
# Local benchmarks (05 §11, M1-5, M1-8). Synthetic sessions only. Results are also appended to
# bench/history.csv (local, not committed). No regression gate yet.
#
#   scripts/bench.sh step_payload     read one record back and flatten it (p95 ≤ 1 ms)
#   scripts/bench.sh reader_open      open the 6000-step session: core, then the desktop app's
#                                     first frame (needs a desktop: DISPLAY or WAYLAND_DISPLAY)
#   scripts/bench.sh tail_append      1 MB appended to a session: time until the index has it (< 50 ms)
#   scripts/bench.sh filter_1m       TQL filters over a million synthetic trajectories (p95 ≤ 150 ms, 01 Q-6)
#   scripts/bench.sh reader_scroll    desktop app scrolls one 6000-step turn for 20 s; run it at
#                                     a lit monitor (≥ 60 fps, aim 120); the window draws at full
#                                     rate even unfocused, and the report counts inactive_frames
set -euo pipefail
cd "$(dirname "$0")/.."
what="${1:-reader_open}"
mkdir -p bench
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
log() { printf '%s,%s,%s\n' "$(date -Iseconds)" "$what" "$*" >> bench/history.csv; }

gen() {
    cargo run -q --release -p fixtures-gen -- --seed 1 --out "$tmp" > /dev/null
    cargo run -q --release -p fixtures-gen -- --seed 1 --out "$tmp" --long-turn 6000 > /dev/null
}

app() {  # app FILE EXTRA_ENV...  → prints the report line
    local file=$1; shift
    cargo build -q --release -p tscope-gpui
    local report="$tmp/report.txt"; rm -f "$report"
    env "$@" TSCOPE_THEME=light TSCOPE_REPORT="$report" target/release/tscope-gpui "$file" > "$tmp/app.log" 2>&1 &
    local pid=$!
    for _ in $(seq 1 300); do [ -s "$report" ] && break; sleep 0.1; done
    kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true
    cat "$report" 2>/dev/null || { echo "没有拿到结果，见下面的日志"; tail -5 "$tmp/app.log"; return 1; }
}

case "$what" in
    step_payload)
        out=$(cargo bench -q -p tscope-payload --bench step_payload | tee /dev/stderr | tail -3 | tr '\n' ' ')
        log "$out" ;;
    reader_open)
        out=$(cargo bench -q -p tscope-service --bench reader_open | tee /dev/stderr | tail -1)
        log "$out"
        if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
            gen
            for i in 1 2 3 4 5; do app "$tmp/big.jsonl"; done | tee "$tmp/open.txt"
            med=$(sed -n 's/.*first_frame_ms=\([0-9.]*\).*/\1/p' "$tmp/open.txt" | sort -n | sed -n 3p)
            open=$(sed -n 's/.*open_ms=\([0-9.]*\).*/\1/p' "$tmp/open.txt" | sort -n | sed -n 3p)
            echo "桌面版冷启动到首帧中位 ${med} ms（门槛 400 ms，02 §9）；其中读文件和建阅读器 ${open} ms，其余是开窗口、显卡和字体"
            log "first_frame_median_ms=$med open_median_ms=$open"
        else
            echo "没有图形会话，跳过桌面版首帧"
        fi ;;
    tail_append)
        out=$(cargo bench -q -p tscope-store --bench tail_append | tee /dev/stderr | tail -2 | tr '\n' ' ')
        log "$out" ;;
    filter_1m)
        out=$(cargo bench -q -p tscope-query --bench filter_1m | tee /dev/stderr | tail -1)
        log "$out" ;;
    reader_scroll)
        gen
        out=$(app "$tmp/long-turn.jsonl" TSCOPE_KEYS=v TSCOPE_SCROLL_SECS="${SECONDS_TO_RUN:-20}")
        echo "$out"
        log "$out" ;;
    *) echo "unknown benchmark: $what" >&2; exit 2 ;;
esac
