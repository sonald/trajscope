> 调研子代理原始报告（GPUI / tui+scriptc / 数据引擎；含子代理在 scratchpad/scexp 的实测），2026-12-11 生成。厂商功能为其文档/changelog 自述；论文与链接未逐条人工核实，引用前请点开确认。

# 轨迹查看器技术调研（截至 2026-12-11）

**依据和标记**
- 版本号来自 crates.io、npm、PyPI 的 API，以及克隆下来的仓库：zed-industries/gpui、longbridge/gpui-kit、vercel-labs/tui、vercel-labs/scriptc。
- 实测环境：linux-x64、scriptc 0.5.2、Node 26.13、rustc 1.99.1。实验文件在 `/tmp/claude-1000/-home-deepin-work-experiments/ad5d1ad0-7ec0-5e26-98d2-cb7506860065/scratchpad/scexp/`。
- 标【回忆】的内容本次没有核实。

**和题设不一样的地方**
1. GPUI 已经独立成仓库并发布到 crates.io；Linux 改用 wgpu，blade 已移除。
2. gpui-component 改名 GPUI Kit，已发布版本依赖的是快照 crate `gpui-pre`，不是 `gpui`。
3. DuckDB 2.0 LTS 打破了存储格式兼容。
4. scriptc 编出的原生程序不能用 N-API，也不能用 apache-arrow。这两者都只能放进 Node island 运行，需要额外带约 131 MB 的 libnode。

## 1. GPUI

**发布方式**
- crates.io 上的 `gpui` 是 **0.3.0**（2026-12-09），上一版 0.2.2 发布于 2025-10-22。
- 仓库在 https://github.com/zed-industries/gpui ，Zed 本身也通过 git rev 依赖它。
- `gpui` 和 `gpui_platform` 必须用同一个版本，否则会出现两个 `App` 类型（docs/src/reference/versioning.md）。
- 不承诺 MSRV，跟随最新 stable；edition 2024。
- 文档在 https://gpui.rs 和仓库的 docs/src，覆盖 entities、contexts、views、actions、async、focus、testing、a11y。

**Linux**
- 支持 Wayland 和 X11，要显式开启 `gpui_platform` 的 `wayland`、`x11` feature，两个默认都是关的。
- 渲染用 **wgpu 31**，底层是 Vulkan 或 GLES；文字用 cosmic-text 0.19 加 swash。
- 选中的后端连不上时不会回退到另一个。
- README 建议应用自己 `[patch]` 用 Zed fork 的 calloop 和 khronos-egl。

**macOS**
- 原生 Metal 渲染（`gpui_platform_apple/metal_renderer.rs`），文字用 CoreText。
- 构建时需要 Xcode 的 Metal toolchain，或者开 `runtime_shaders`。

**处理大数据可用的原语**（源码里都确认过）
- 虚拟列表：`uniform_list`（定高）配 `UniformListScrollHandle`；`list` 配 `ListState`（变高），可用 `splice` 增量更新。
- 自绘：`canvas` 和自定义 `Element`。
- 文字排版：`TextSystem::shape_line`。
- 浮层：`deferred`、`anchored`。
- 键盘：`actions!`、`KeyBinding`、`cx.bind_keys`，按 key context 分发。
- 状态：`Entity<T>`、`Context<T>`、`cx.notify()`、observe、subscribe。
- 异步：`cx.spawn`、`spawn_in`、`background_spawn` 都返回 `Task`，drop 掉就取消。
- 测试：`TestAppContext` 用确定性时钟。
- 示例：`examples/data_table.rs`，1 万行 `uniform_list`，滚动条用 canvas 画。

**痛点**
- API 变化快：
  - 0.3.0 把平台相关 crate 全部改了名，例如 `gpui_linux` 改成 `gpui_platform_linux`。
  - v0.3.0 tag 之后 main 上又有 42 个提交，其中 4 个 breaking 还没发布：accesskit 升到 0.25、`WindowParams::bounds` 改为 `window_bounds`、移除 `guess_compositor`、`#[gpui::test]` 自动装 logger。
  - 新增的 `executor.dedicated()` 也还没发布。
- 编译时间和二进制体积：官方没给数字，我也没实测。旁证是 gpui-kit 在 dev profile 里给 gpui、taffy、resvg、wgpu 开了 `opt-level=3`，注释说 debug 构建渲染太慢。

**gpui-component（现名 GPUI Kit）**
- 仓库 https://github.com/longbridge/gpui-kit ，文档 https://gpui-kit.com 。
- `gpui-kit`、`gpui-component`、`gpui-base` 都是 **0.13.0**（2026-12-07），大约每周发一个 minor。
- 版本依赖要小心：
  - 已发布的 0.13.0 依赖 **`gpui-pre =0.3.16`**，这是 zed@344bcda 的快照。也可以选 Longbridge 的 fork `gpui-fast` 0.1.22。
  - git HEAD 已经切到上游 `gpui =0.3.0`，但还没发版。
  - 所以不要自己另加 `gpui` 依赖，只用 `gpui_kit::*` 的 re-export。
- 提供 75+ 组件，和本项目相关的有：
  - `DataTable`：`TableDelegate` 有 `rows_count`、`render_td`、`load_more`、`visible_rows_changed`；虚拟滚动、固定列和可调列宽、排序、单元格选择。
  - `VirtualList`（变高）、`List`、`Tree`。
  - 编辑器：tree-sitter 或 syntect 高亮，带 LSP，官方说能处理 20 万行。
  - 图表：line、bar、area、pie、candlestick、radar、sankey。
  - 可序列化的 `Dock` 和 tab。
  - Markdown/HTML 的 TextView 和主题。
  - `MessageScroller`，适合展示对话轨迹。
  - 另有 WebView、无头 UI 测试、JS 扩展运行时 `gpui-shell`。
- Longbridge Pro 一直用它做生产产品。

**其他库和应用**（来自 https://github.com/zed-industries/awesome-gpui ，均为作者自述）
- 组件库：gpui-kit-grid（实时网格，后台排序、过滤、分组）、hyuskui、Ely GPUI Component、Bezel、GPUIX（React 绑定）。
- 处理大数据的非 Zed 应用：
  - tablex：用 Arrow 流式把结果送进虚拟网格。
  - Locus：百万行结果的虚拟网格。
  - DuckLocal：DuckDB 加 GPUI。
  - 还有 DBDelve、Arke、GitComet。

## 2. vercel-labs/tui 与 scriptc

**版本和文档**
- `tui` **0.4.1**（2026-12-08）。0.1.0 在 12-04 才发布，需要 Node 24 以上。
- `scriptc` **0.5.2**（2026-12-08），experimental，只支持一个子集。
- 文档：https://tui-sdk.dev/docs 、https://scriptc.dev/docs/limitations 、https://scriptc.dev/compatibility 、https://scriptc.dev/docs/ffi 。

**Node API 兼容情况**（仓库里的 `node-v24-compatibility.json`，单位是 API 条目数）

| 模块 | supported | partial | 未实现 |
|---|---|---|---|
| zlib | 77（全部，含 **zstd**、brotli） | 0 | 0 |
| buffer | 90 | 4 | 3 |
| net | 103 | 16 | — |
| child_process | 25 | 13 | — |
| fs | 216 | 45 | 13 |
| stream | 66 | 73 | — |
| worker_threads | 5 | 49 | 12 |
| http2 | 107 | 24 | 33 |
| `node:sqlite` | 52（全部） | 0 | 0 |

- fs 流式读取：`fs.createReadStream` 是 partial，`filehandle.createReadStream` 是 supported，我没实测。
- N-API、vm、inspector 按设计不支持。

**实测结果**

| 测试 | 结果 |
|---|---|
| `spawn("cat",[],{stdio:["pipe","pipe","inherit"]})`，发 200 个长度前缀帧（zstd 压缩的 Float64Array，用 DataView 读 BigInt64） | ✅ 原生运行，产物 1.68 MB，只依赖 libc |
| unix socket：`listen(path)` 加 `createConnection(path)` | ✅ |
| `--ffi` 链接 Rust `staticlib`：`string` 传入，`bytes` 回调传出，Rust 内部起线程 | ✅ 产物 4.7 MB |
| `apache-arrow` 21.2.0 的 `tableFromIPC` | ❌ 原生编译失败。用 `--native apache-arrow` 或 `--node-islands=off` 都报 **53 个 SC1016**（循环 import）。默认 auto 模式会把它放进 island；装上 `@scriptc/libnode-linux-x64-gnu`（解压 131 MB）后产物 10.4 MB，输出和 node 一致 |
| `@uwdata/flechette` 2.8.1 | ❌ 报 SC9001 编译器内部错误，只能进 island |
| N-API 包 `@duckdb/node-api` 2.0.1 | ⚠️ 只能在 island 里跑：产物 99 MB，启动约 0.27 s，可以查询 v2.0.1 |

`coverage` 报告虽然列出了 "would-be island"，却写着 build 不受影响，和实际 `build` 结果对不上。**以 build 结果为准。**

**限制**
- island 没有 musl 版本的包。
- `worker_threads`：
  - 是原生线程，但所有线程共用一个堆，不能设堆上限。
  - worker 入口必须在构建期就能确定。
  - 用了跨线程 FFI 回调之后就不能再用 worker。
- `fork()` 只能 fork 构建期已知的模块。
- WebAssembly：
  - 构建期 AOT 翻译，wasm 字节在构建时必须可见。
  - 支持 Wasm 2.0 和 SIMD。
  - 不支持 threads、memory64（所以上限 4 GiB）、EH、GC。
  - 实例永远不释放。
- FFI：
  - 不支持按值传 struct、变参、string 或 bytes 返回值、运行期 dlopen。
  - 在 node 下运行时 `declare function` 没有实现，需要自己提供回退【推断】。

**tui 组件**
- `Table` 的 props 是 `rows: {value, cells: string[]}[]`，**所有行都要先物化**。它目前是 `@experimental`。
- 百万级数据的做法：用 `ScrollArea.Root({ total })`，在 `Viewport` 里用 `viewport.api.offset()` 算出当前窗口，只向 core 拉这一页。
- 其他可用能力：
  - `createFilter` 增量过滤百万行（见 `examples/million.ts`）。
  - `anchor: "end"` 和 `stickToEnd`，适合持续追加的列表。
  - `selectionMode: "multiple"` 多选。
- `tui/agent`：
  - `runApp({ agent: agentServer({ name, allow }) })` 之后，`<app> mcp` 就是一个 MCP server，提供 `snapshot` 和 `act` 两个工具。
  - 通过用户私有目录里的 socket 通信。
  - 组件可以标 `agent: "secret" | "hidden"`；`allow(step)` 在每一步前审批。
  - 也可以在代码里用 `createAgent(app)` 和 `agentTools`。
- `createTestApp`：无终端运行，提供 `press`、`type`、`click`、`wheel`、`screen()`、`find`、`cell`、`advance`、`resize`，可直接配合 `node --test`。
- 官方基准（Apple Silicon）：scriptc 首帧 1.7 ms、内存 3.6 MB、产物 1.7 MB；Node 是 94 ms、101 MB。

## 3. 数据引擎

**DuckDB**
- Rust crate `duckdb` 是 **1.20001.0**（2026-11-20）。
  - 我推断它对应 DuckDB 2.0.1（类比 1.10506 对应 1.5.6），没有找到明文说明。
  - 另有新的 beta 版 `duckdb-neo`，基于 C API v2。
  - 默认下载预编译库；`bundled` 从 C++ 源码编译。
  - 可选 feature：`json`、`parquet`、`httpfs`、`appender-arrow`、`vtab-arrow`。
  - 依赖 arrow ^60。它的 `polars` feature 锁在 polars ^0.49，已经落后。
- **DuckDB 2.0.0 LTS**（2026-10-21，支持到至少 2027-10，https://duckdb.org/2026/10/21/announcing-duckdb-200 ）：
  - 新增 Quack 客户端-服务端协议。
  - 新增 VARIANT 类型，会把嵌套 JSON 拆成列来存。
  - Parquet 和 CSV 读取走异步 I/O。
  - **2.0 之前的版本读不了 2.0 写的库文件。**
- 读 JSONL 用 `read_ndjson`（https://duckdb.org/docs/2.0/data/json/loading_json.html ）：
  - `maximum_object_size` 默认 **16 MiB**，大段 tool 输出必须调高。
  - `sample_size` 默认 20480。
  - 压缩格式自动识别，包括 zstd。
  - 支持 `ignore_errors`。
- 远程数据：httpfs 支持 `hf://datasets/u/d@rev/**/*.parquet` 和 `@~parquet`，配 `CREATE SECRET (TYPE huggingface)`。
- 全文检索：
  - `PRAGMA create_fts_index` 加 `match_bm25`，带 stemmer 和停用词。
  - 2.0 文档里有 `incremental = 1`，用触发器在 insert/delete 时维护索引；否则要重建。
  - 没有 ngram 和 CJK 分词【回忆】。

**Polars**
- Rust crate **0.55.2**（2026-08-06），而 Python 版已经到 2.2.0（2026-11-24）。Rust 版发布滞后，且一直停在 0.x。
- 流式执行用 `collect_with_engine(Engine::Streaming)`，需开 `streaming` feature；另有 `sink_batches`。
- 内部用 polars-arrow，和 arrow-rs 互通要走 C Data Interface 或 IPC。

**DataFusion**
- **56.0.0**（2026-11-24），依赖 arrow ^60.1。
- 提供 SQL 和 DataFrame API、NDJSON 和 Parquet 读取器、自定义 `TableProvider`。
- 没有全文检索，也没有向量检索。

**Lance / LanceDB**
- `lance` **15.0.0**、`lancedb` **0.42.1**（2026-11-30）。
- **它们依赖 arrow ^59.2 和 datafusion ^55**，和 DuckDB、DataFusion 56 用的 arrow 60 冲突。
- 带版本的列式格式，随机读快，适合"打开第 N 条轨迹"。
- 支持向量索引。
- 原生 BM25 全文检索（https://docs.lancedb.com/indexing/fts-index ）：
  - 分词器有 simple、ngram、icu、jieba、lindera。
  - 可以对 `payload.text` 这样的嵌套路径建索引。
- 新追加的行在 `optimize()` 之前靠暴力扫描也能搜到，但 `fast_search` 会跳过它们。
- 有一份单用户报告称 0.25.3 版本的全文索引不刷新。
- JS 包是 N-API，在 scriptc 下只能进 island。

**tantivy**
- **0.27.0**（2026-10-17）。
- 不依赖 arrow，按 segment 增量提交，使用 mmap。
- 支持 BM25、短语、正则、模糊查询和 ngram【回忆】。

**Arrow**
- arrow-rs 和 arrow-flight 都是 **60.2.0**。
- JS 端 `apache-arrow` **21.2.0**（仓库已迁到 apache/arrow-js），在 scriptc 下只能进 island。
- Flight 需要 gRPC/HTTP2，arrow-js 没有 Flight 客户端，scriptc 的 http2 也是部分支持（未实测）。**建议直接用 IPC stream，自己加长度前缀分帧。**

**推荐矩阵**

| 需求 | DuckDB | Polars | DataFusion | Lance | tantivy |
|---|---|---|---|---|---|
| 嵌套 JSONL 导入 | ★★★（VARIANT；单行默认上限 16 MiB） | ★★ | ★★ | ★（要先转成 Arrow） | ✗ |
| 即席 SQL / dataframe | ★★★ | ★★★ | ★★★（偏 DIY） | ★★ | ✗ |
| tool 输出全文检索 | ★★（英文 BM25；LIKE/regexp 会全表扫描） | ✗ | ✗ | ★★ | ★★★ |
| embeddings 语义检索 | ★（vss 扩展，未核实） | ✗ | ✗ | ★★★ | ✗ |
| 增量追加 | ★★（单写进程【回忆】） | ★（只能追加新文件） | ★（只能追加新文件） | ★★★ | ★★★ |
| 内存占用 | ★★★（可溢出到磁盘） | ★★（需要开 streaming） | ★★ | ★★★ | ★★★ |

## 4. TS 终端应用如何连接 Rust core

| 方案 | 在 node 下 | 在 scriptc 原生产物里 | 备注 |
|---|---|---|---|
| napi-rs（`napi` 3.17.0、`@napi-rs/cli` 3.12.0） | ✅ | ❌，只能进 island（多 131 MB） | 不推荐 |
| WASM | ✅ | ✅（文档说构建期 AOT，未实测） | 上限 4 GiB、无线程，只适合小计算内核 |
| scriptc FFI 链接 Rust staticlib | ❌（要准备回退实现） | ✅ **实测可用** | 调用是同步的；用 format 5 跨线程回调可以做成异步，但之后不能用 worker（未实测） |
| sidecar，走 stdio | ✅ | ✅ **实测可用** | 最简单 |
| 守护进程，走 unix socket | ✅ | ✅ **实测可用** | 可以同时服务多个客户端 |
| 数据格式：NDJSON JSON-RPC | ✅ | ✅ | 用作控制面 |
| 数据格式：Arrow IPC | ✅ | ⚠️ 解码库只能进 island | 改由 daemon 下发已格式化的分页行，或在 TS 里自写只支持少数类型的解码器 |

## 推荐栈

1. **存储只由一个写进程负责。**
   - 用 `traj ingest` 调 DuckDB 的 `read_ndjson`，把数据规范化成按批次分区、zstd 压缩的 Parquet，分 `trajectories` 和 `steps` 两张表。嵌套字段用 VARIANT 或 JSON 存，追加就是写新文件。
   - 同一个进程写 tantivy 索引，key 用 `(traj_id, step)`。
   - 其他进程各自开内存版 DuckDB 去只读扫描这些 Parquet，并以 reader 身份打开 tantivy，这样就绕开了 DuckDB 单写的限制。
   - 语义检索第二阶段再上 LanceDB，放在单独的进程或 crate 里，用来隔离 arrow 59 和 60 的冲突。
2. **GPUI 端**在进程内链接 `traj-core`，查询放在 `background_spawn` 里跑。界面用 GPUI Kit 的 `DataTable`（按窗口加载）、`MessageScroller` 和 `Dock`。`gpui-kit` 锁定精确版本。
3. **`trajd` 守护进程**监听 unix socket：控制面用 NDJSON JSON-RPC，数据面用长度前缀帧（可加 zstd）按页返回行和检索命中。
4. **TUI** 用 tui 加 scriptc，通过 `ScrollArea{total}` 分页拉数据，不要用 `Table`。如果想要单文件发布，可以选 FFI 方案，但需要设计异步回调，并给 node 下的开发环境准备回退实现。

## 风险

- tui 和 scriptc 都是刚发布几天到几周的 Labs 实验项目；`coverage` 的结论和实际 `build` 结果可能不一致。
- arrow 版本冲突：Lance 用 59，DuckDB 和 DataFusion 用 60，polars 用自己的 polars-arrow。
- GPUI 每个版本都有 breaking 改动；GPUI Kit 每周发版，而且正在从 `gpui-pre` 切换到上游 `gpui`。
- DuckDB 2.0 写的文件旧版本读不了。
- 走 island 要多带 131 MB 的 libnode，而且没有 musl 版本。
- 以下未实测：GPUI、DuckDB（bundled）、DataFusion、Lance 的编译时间和产物体积；macOS 上的表现；FFI format 5；WASM 路径；Flight。

Sources: https://crates.io/crates/gpui · https://github.com/zed-industries/gpui · https://github.com/longbridge/gpui-kit · https://github.com/zed-industries/awesome-gpui · https://www.npmjs.com/package/tui · https://github.com/vercel-labs/tui · https://github.com/vercel-labs/scriptc · https://duckdb.org/2026/10/21/announcing-duckdb-200 · https://duckdb.org/docs/2.0/core_extensions/full_text_search.html · https://duckdb.org/docs/2.0/core_extensions/httpfs/hugging_face.html · https://docs.lancedb.com/indexing/fts-index · https://lancedb.com/docs/indexing/reindexing