# sjv-core-extract：不依赖 Tauri，单独编出 semantic-json-viewer 的核心（2026-12-11）

**要回答的问题**：semantic-json-viewer（下称 SJV）的 Rust 核心能不能脱离 Tauri 单独编译？能不能在 Linux 上跑本机的轨迹数据？这决定 TrajScope 能否把它当 crate 直接用。分析见 [../../docs/04-吸收semantic-json-viewer.md](../../docs/04-吸收semantic-json-viewer.md)。

**来源**：[sonald/llm-tools](https://github.com/sonald/llm-tools) 的 `tools/semantic-json-viewer/src-tauri/src/`。该目录最后一次提交是 `15389d831f49e4d137b2ec09ac4c27b9a9b08d7c`（2026-09-28）。

本目录不收 SJV 的源码，只放以下几样：

- 拼装用的 `Cargo.toml`；
- `src/lib.rs`：声明 14 个模块，另加一个只在测试时编译的 `ipc::HtmlPreviewDto` 替身；
- `examples/` 下的两个探针；
- `setup.sh`：取回源码，并建立 fixtures 链接。

## 复现

```sh
sh setup.sh                # 浅克隆 llm-tools；也可以给本地路径：sh setup.sh ~/src/llm-tools
cd core && cargo test --release
cargo build --release --examples
find ~/.claude/projects -name '*.jsonl' -print0 | xargs -0 ./target/release/examples/probe
find ~/.claude/projects -name '*.jsonl' -print0 | xargs -0 ./target/release/examples/detect
```

`setup.sh` 用 `git archive` 从固定提交导出到 `./upstream`，再原样复制 14 个模块，复制后已用 `diff` 确认和上游一致，没有任何改动。它不改动你给的本地克隆，包括工作区和分支。`ipc.rs` 和 `lib.rs` 不复制，因为它们依赖 Tauri。三个测试会调用 `node` 运行 fixture 生成器。

两个探针都只读数据，只打印计数和耗时，不输出任何会话内容。

## 结果

| 项 | 结果 |
|---|---|
| 编译 | ✅ 只依赖 `serde` 和 `dom_query 0.27`；rustc 1.99.1，Linux x86_64 |
| 测试 | ✅ `211 passed; 0 failed`。SJV 共有 328 个 `#[test]`，其中 117 个在 `ipc.rs`，这次没有跑 |
| `probe`：索引 + 条目状态 | 141 个文件，475 MB，46,707 条，全部 Valid，最大一条 2.6 MB；建索引每文件 p50 4.3 ms、p95 16.7 ms，合计 0.86 s；`select_entry`（seek + 解析）p50 22 µs、p95 约 165 µs |
| `detect`：字符串语义检测 | 48,007 个 ≥256 B 的字符串；每次检测 p50 0.8 µs、p95 14 µs、最大 0.71 ms；按位置的分布见 04 §2.4 |

测试条件：

- 页缓存是热的，连跑 3 次，结果波动在 2% 以内；
- 单线程顺序处理文件；
- 文件中位数 0.93 MB，最大 42 MB。没有测冷缓存，也没有测 GB 级的单个文件；这类数据请参考 SJV 自己在 macOS 上的基线。

## 结论

**可以抽出来**。在 Tauri 之外，唯一的耦合是 `html_sanitizer.rs` 里有一个测试引用了 `crate::ipc::HtmlPreviewDto`；把这个测试改掉，SJV 的 14 个核心模块就是一个独立 crate。

2026-12-12 已定：这些模块**复制**进 TrajScope 的 `crates/tscope-payload/src/sjv/`，不做 git 依赖，也不和 llm-tools 共用 crate（见 [04 §7](../../docs/04-吸收semantic-json-viewer.md)）。这个 spike 就是复制流程的演练。
