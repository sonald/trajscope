#!/usr/bin/env bash
# The same checks locally and on GitHub Actions (05 P0-1, §11). Exit code 0 means all passed.
# Uses synthetic fixtures only; never reads ~/.claude or ~/.codex.
set -euo pipefail
cd "$(dirname "$0")/.."
step() { printf '\n== %s\n' "$*"; }

step fmt
cargo fmt --all -- --check

step clippy
cargo clippy --workspace --all-targets --locked -- -D warnings

step test
cargo test --workspace --locked

step "fixtures: same seed, same bytes"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cargo run -q --locked -p fixtures-gen -- --seed 1 --out "$tmp/a" > "$tmp/a.sum"
cargo run -q --locked -p fixtures-gen -- --seed 1 --out "$tmp/b" > "$tmp/b.sum"
cmp "$tmp/a.sum" "$tmp/b.sum"
diff "$tmp/a.sum" fixtures/claude_code/SHA256SUMS

step "segment counts: Rust reader = reference probe (synthetic)"
scripts/seg-compare.sh "$tmp/a"

step "bench smoke"
cargo bench -q --locked -p tscope-payload --bench step_payload

printf '\nci: all passed\n'
