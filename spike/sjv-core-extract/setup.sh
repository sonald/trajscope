#!/usr/bin/env sh
# 取回 semantic-json-viewer 的 14 个核心模块（不含 ipc.rs / lib.rs），拼成不依赖 Tauri 的 crate。
# 用法：sh setup.sh [llm-tools 的本地克隆]。不给路径就浅克隆到 ./llm-tools。
# 只用 git archive 从固定提交导出到 ./upstream，不改动给定克隆的工作区和分支。
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
SHA=15389d831f49e4d137b2ec09ac4c27b9a9b08d7c
if [ $# -ge 1 ]; then
  SRC=$1
  git -C "$SRC" cat-file -e "$SHA^{commit}" 2>/dev/null || {
    echo "本地克隆里没有提交 $SHA，请先在那里 git fetch，或不带参数运行" >&2; exit 1; }
else
  SRC=$HERE/llm-tools
  [ -d "$SRC/.git" ] || git clone --depth 50 https://github.com/sonald/llm-tools "$SRC"
  git -C "$SRC" cat-file -e "$SHA^{commit}" 2>/dev/null || git -C "$SRC" fetch --depth 1 origin "$SHA"
fi
rm -rf "$HERE/upstream" && mkdir -p "$HERE/upstream"
git -C "$SRC" archive "$SHA" tools/semantic-json-viewer | tar -x -C "$HERE/upstream"
SJV=$HERE/upstream/tools/semantic-json-viewer
for m in conversation document_session event_hint file_route file_source html_sanitizer json \
         jsonl_entry jsonl_index jsonl_session navigation_search search semantic_detection tree; do
  cp "$SJV/src-tauri/src/$m.rs" "$HERE/core/src/$m.rs"
done
# 三个测试用 env!("CARGO_MANIFEST_DIR")/../fixtures/*.mjs 生成样本（需要 node），所以 core 旁边要有 fixtures/
ln -sfn "$SJV/fixtures" "$HERE/fixtures"
echo "ok: 14 modules exported from $SHA; next: cd core && cargo test --release"
