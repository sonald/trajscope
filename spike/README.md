# Spikes（2026-12-11）

三个决定架构走向的验证，都在本机真实环境跑过。

## 1. scriptc-bridge：TUI 原生二进制能否连到 Rust 核心

问题：TUI 用 vercel-labs/tui（TypeScript）写，发布时用 scriptc 编译成原生可执行文件。Rust 核心要么做成 sidecar 守护进程，要么走 FFI。tui 自带示例只用到 `node:fs/os/path`，子进程管道和 socket 在 scriptc 下能不能用，需要实测。

| 文件 | 验证内容 | 结果 |
|---|---|---|
| `spawn.ts` | `child_process.spawn` + stdio 管道，NDJSON 往返 1000 次 | ✅ 15 ms 完成 1000 次往返；二进制 651 KB |
| `sock.ts` | `net.createConnection` 连接 Unix domain socket | ✅ `socket ok: pong ping`；二进制 820 KB |
| `tuispawn.ts` | `tui` 的 `createTestApp` 和子进程放在同一个程序里 | ✅ 屏幕第一行输出 `daemon said rows:42`；二进制 1.08 MB |

环境：scriptc 0.5.2、tui 0.4.1、clang 17、Linux x86_64。

复现：

```sh
cd spike/scriptc-bridge && npm install && npm run build && ./spawn && ./tuispawn
```

（`sock` 需要先起一个 Unix socket 服务端，见 `sock.ts`。socket 路径不能超过 108 字节。）

结论：**sidecar（`tscope serve --stdio`）+ NDJSON JSON-RPC 在 scriptc 原生构建下可行**，作为 TUI 与核心之间的主桥。scriptc 还支持 `--ffi` 调用 C 符号，可以把 Rust 核心编成 C ABI 静态库后直接链接。调研子代理在临时目录里实测过（`--ffi` 链接 Rust staticlib，string 传入、bytes 回调传出，产物 4.7 MB），但实验代码没有放进本目录；这条路留作"单文件发布"的备选。

## 2. duckdb-ingest：本机 Claude Code 会话的骨架提取耗时

`bench_claude_jsonl.py` 用 DuckDB 2.0.1 的 `read_ndjson_objects`，直接读 `~/.claude/projects/**/*.jsonl`（只读）：

| 步骤 | 数据 | 耗时 |
|---|---|---|
| 全量扫描 count(*) | 139 个文件、454 MB、43.7k 行 | 0.09–0.14 s |
| 提取骨架列（type / uuid / parent / session / ts / model / tokens / 块类型 / 工具名 / 200 字预览 / 原始字节数）写成 zstd Parquet | → **1.61 MB**（约为原始的 1/280） | **0.89 s** |
| 在骨架上做 按模型汇总 token / 工具 Top-N / 按会话统计 / ILIKE 预览 | — | 各 ≤ 10 ms |

条件：8 线程、页缓存是热的（冷启动会慢些）。原始数据的构成如下（Python 统计）：

- `user` 记录占 322 MB，其中 tool_result 约 194 MB。tool_result 的大小 p50 为 973 B、p90 为 15 KB、p99 为 533 KB、最大 2.6 MB。
- 139 个文件里 101 个是 subagent 文件（`<session>/subagents/agent-*.jsonl`）。
- 89 个文件里有"一个父节点挂多个子节点"的情况，大多是并行工具调用造成的，不是真正的分叉。
- `system` 子类型里有 17 次 `compact_boundary`；用户中断标记 9 次。

结论：

1. **骨架和正文必须分开存**。列式表只存骨架和预览，正文按"源文件 + 字节偏移"取，懒加载。
2. 对本地会话来说，DuckDB 的 JSON 读取已经够快，可以直接当 MVP 的 ingest 原型。正式版用 Rust 流式解析，以便做增量 tail 和跨格式归一化。

复现：

```sh
uv run --no-project --with duckdb python -I spike/duckdb-ingest/bench_claude_jsonl.py /tmp/out.parquet
```

## 3. sjv-core-extract：semantic-json-viewer 的核心能否单独复用

详见 [sjv-core-extract/README.md](sjv-core-extract/README.md)。14 个核心模块原样复制，脱离 Tauri 编译，Linux 上 `cargo test --release` 211/211 通过。在本机 141 个会话文件（46,707 条）上：建索引每文件 p50 4.3 ms，按条 seek 加解析 p50 22 µs，字符串语义检测 p50 0.8 µs。分析见 [../docs/04-吸收semantic-json-viewer.md](../docs/04-吸收semantic-json-viewer.md)。
