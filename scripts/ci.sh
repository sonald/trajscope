#!/usr/bin/env bash
# The same checks locally and on GitHub Actions (05 P0-1, §11). Exit code 0 means all passed.
# Uses synthetic fixtures only; never reads ~/.claude or ~/.codex.
set -euo pipefail
cd "$(dirname "$0")/.."
# No test talks to the real Hub: anything that forgets its stub fails here, on a closed local port.
export HF_ENDPOINT=http://127.0.0.1:9
unset HF_TOKEN
# Nor your own sessions: anything started without --home (serve, the desktop app) sees an empty home.
TSCOPE_HOME=$(mktemp -d)
export TSCOPE_HOME
trap 'rm -rf "$TSCOPE_HOME"' EXIT
step() { printf '\n== %s\n' "$*"; }

step fmt
cargo fmt --all -- --check

step clippy
cargo clippy --workspace --exclude tscope-gpui --all-targets --locked -- -D warnings

step test
# On GitHub the job log needs a login to read: failing tests are also written as annotations,
# which anyone can see (synthetic data only).
if [ -n "${GITHUB_ACTIONS:-}" ]; then
    log="$(mktemp)"
    set +e
    cargo test --workspace --exclude tscope-gpui --locked 2>&1 | tee "$log"
    status="${PIPESTATUS[0]}"
    set -e
    if [ "$status" -ne 0 ]; then
        grep -E "^---- |panicked at|^test result: FAILED|^error" "$log" | head -40 | sed 's/^/::error::/'
        exit 1
    fi
else
    cargo test --workspace --exclude tscope-gpui --locked
fi

step "fixtures: same seed, same bytes"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp" "$TSCOPE_HOME"' EXIT
cargo run -q --locked -p fixtures-gen -- --seed 1 --out "$tmp/a" > "$tmp/a.sum"
cargo run -q --locked -p fixtures-gen -- --seed 1 --out "$tmp/b" > "$tmp/b.sum"
cmp "$tmp/a.sum" "$tmp/b.sum"
diff "$tmp/a.sum" fixtures/claude_code/SHA256SUMS

step "segment counts: Rust reader = reference probe (synthetic)"
scripts/seg-compare.sh "$tmp/a"

step "desktop app: clippy, key scripts on GPUI's test window (no screen needed)"
cargo clippy -p tscope-gpui --all-targets --locked -- -D warnings
cargo test -p tscope-gpui --locked

step "terminal app: key scripts on createTestApp against tscope serve (synthetic index)"
if [ -d tui/node_modules ]; then
    (cd tui && npm test --silent)
    # The terminal app as shipped: scriptc compiles a narrower TypeScript than node runs.
    (cd tui && npm run build --silent >/dev/null)
    step "both front ends: the same key scripts end in the same state"
    scripts/parity.sh
else
    echo "tui/node_modules 不在：先 cd tui && npm install && npm install-scripts approve scriptc；这次跳过"
fi

step "MCP: tscope mcp driven by the official SDK client (synthetic index)"
if [ -d tests/mcp-client/node_modules ]; then
    (cd tests/mcp-client && npm test --silent)
else
    echo "tests/mcp-client/node_modules 不在：先 cd tests/mcp-client && npm ci；这次跳过"
fi

step "bench smoke"
cargo bench -q --locked -p tscope-payload --bench step_payload
cargo bench -q --locked -p tscope-service --bench reader_open

printf '\nci: all passed\n'
