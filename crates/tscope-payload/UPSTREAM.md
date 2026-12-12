# 复制来源和改动记录

- 来源：[sonald/llm-tools](https://github.com/sonald/llm-tools) `tools/semantic-json-viewer/src-tauri/src/`，提交 `15389d831f49e4d137b2ec09ac4c27b9a9b08d7c`（2026-09-28）。
- 复制了 14 个模块到 `src/sjv/`：conversation、document_session、event_hint、file_route、file_source、html_sanitizer、json、jsonl_entry、jsonl_index、jsonl_session、navigation_search、search、semantic_detection、tree。`ipc.rs`、`lib.rs`、`main.rs` 依赖 Tauri，没有复制。
- 测试用的 fixture 生成脚本（`fixtures/*.mjs` 和两个 json）复制到 `tests/sjv-fixtures/`。三个测试运行时会调用 `node`。
- 模块在 `src/lib.rs` 里用 `#[path]` 声明在 crate 根上，所以模块内部的 `crate::json` 之类的引用不用改。

## 改动

| 日期 | 文件 | 改动 | 原因 |
|---|---|---|---|
| 2026-12-12 | conversation.rs、html_sanitizer.rs、semantic_detection.rs | 测试里的 fixture 路径 `../fixtures` 改成 `tests/sjv-fixtures` | crate 换了位置 |
