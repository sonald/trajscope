#!/usr/bin/env sh
# P0-2：在你的桌面会话里跑一次 GPUI 验证。窗口会自己滚动 20 秒、半程切深色，然后关掉，
# 结果写到 spike/gpui-check/result.txt。显示器要亮着（省电关屏时只有约 1 fps）。GPUI 默认把没焦点的窗口限到 30 fps，spike 里关了这个限速；FULL_RATE=0 保留它。
set -eu
cd "$(dirname "$0")/../spike/gpui-check"
mkdir -p target/linklibs
# 本机只有 libxkbcommon-x11.so.0，没有开发包里的 .so 软链接；不改系统，在编译目录里补一个。
[ -e /usr/lib/x86_64-linux-gnu/libxkbcommon-x11.so ] || ln -sf /usr/lib/x86_64-linux-gnu/libxkbcommon-x11.so.0 target/linklibs/libxkbcommon-x11.so
RUSTFLAGS="-L $PWD/target/linklibs" cargo build --release
SECONDS_TO_RUN=${SECONDS_TO_RUN:-20} RUST_LOG=${RUST_LOG:-warn,gpui_wgpu=info} ./target/release/gpui-check
cat result.txt
