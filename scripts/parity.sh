#!/usr/bin/env bash
# 05 M4-4: the same key scripts (tests/parity/scripts.json) on the desktop app and the terminal
# app, on one synthetic index; the states they end in must be the same (view models, not
# pixels). The GPUI side also checks the core the terminal app talks to.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q -p tscope-cli
cargo test -q -p tscope-gpui --test parity
(cd tui && node test/parity.ts)
echo "parity: the desktop and terminal apps agree"
