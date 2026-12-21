# v4 覆盖表：现有的页面、状态、按键放在哪

目的：重新设计时不丢东西。左边是现在代码里有的（逐条清单见附录，带代码位置），右边是 v4 里的位置。
"B1/B2/B3" 是分批画的稿子；"实现时" 指不需要单独画、照现有行为保留。只读整理，没改代码。

## 阅读器

| 现在 | v4 | 稿子 |
|---|---|---|
| 概览页 | 概览页（一句话结论、四个大数字、每回合一行、值得看的地方、时间花在哪、文件增删条） | `overview-1920.png` |
| 对话页（目录 + 行 + 详情） | 对话页三栏，详情常开 | `convo-1920.png`、`convo-1440.png` |
| 改动页 | 改动页三栏 | B1 `b1-changes*.png` |
| 时间线页（泳道、离开、回放） | 并进会话条；回放挂在会话条上（空格），播放头见 `motion.gif` | `strip-compare.png`、`motion.html` |
| 原文页 | 原文页三栏 | B1 `b1-raw*.png` |
| 跟随最新（End，"正在写入"） | 会话条末端呼吸点 + 标题旁标记 | B1 `b1-states-strip.png` |
| 搜索（/、n/p、命中点） | 搜索条 + 会话条上的命中短线 | B1 `b1-states-strip.png` |
| 值得看的地方（n/p） | 对话页左栏直接列出 | `convo-1920.png` |
| 子代理（Enter 进，Backspace 出，面包屑） | 会话条黑框 + "‹ 主会话" | B1 `b1-states-strip.png` |
| Claude Code 回头重来卡片 | 会话条灰色斜纹 + 卡片 | B1 `b1-states-strip.png` |
| pi 分支说明行 | 一行说明，摘要接在下面 | B1 `b1-states-strip.png` |
| 数据集采样卡片、`[` `]` 换采样 | 采样卡片 + 按步数画的会话条 | B1 `b1-states-strip.png` |
| 标注 g/b/u/i 及大写、笔记 m/M | 步骤右边的标签、底部输入条、标题栏的整条标注 | B1 `b1-states-panels.png` |
| 问这条会话 a、回合摘要 s、发送前确认 | 右侧问答面板 + 确认框；回合摘要放概览 | B1 `b1-states-panels.png` |
| 复制菜单 c | 贴在详情右上角的菜单 | B1 `b1-states-panels.png` |
| 帮助 ? | 三列快捷键 | B1 `b1-states-panels.png` |
| 导出 Ctrl+E | 导出框 | B1 `b1-states-panels.png` |
| 逐条 v | 不分轮的回合 | B1 `b1-states-panels.png` |
| 详情的 渲染/源文本/原始写法/解析后、展开折叠输出、上一步/下一步 | 详情头部的切换和翻步 | `convo-1920.png`（实现时补齐四种） |
| 超过 12 段的回合分"轮"、Enter 折叠 | 现在所有回合都按轮画；单回合 40 轮以上时的折叠 | 实现时（B1 没单画） |
| 未识别的 JSON（"每条记录照原样显示"）、拖进来的文件 | 对话页逐条 + 原文页 | 实现时 |
| 单独打开一个文件的窗口（没有 ‹ 主页、没有导出） | 同样的阅读器，标题栏没有返回 | 实现时 |
| 对话里的思考行（"思考 · N 字"）、说明行（中断 / 压缩 / 离开 / 分支 / 命令 / 消息 / 未识别 / 坏行）、读文件合并行 | 对话页中栏的行，样式同"模型说的话"那一行，前面一个小标签 | B3 `b3-states.png` |
| 概览的"模型写的摘要""规则检测到的" | 概览页；回合摘要放在"每个回合做了什么"那一行下面 | B3 `b3-states.png` |
| 问这条会话的 等待中 / 失败 | 右侧面板里一行状态 + 再试一次 | 实现时 |
| 标题栏下的提示条（已标注、已复制、导出好了等） | 底部一行，几秒后消失 | 实现时 |

## 终端版

v4 的终端稿子（`tui-convo.png`、`tui-changes.png`、`tui-raw.png`、`tui-home.png`、`tui-sessions.png`、`tui-stats.png`）补上的：目录栏（对话页左栏）、改动 / 原文三栏、会话条、主页的接着看（Enter）和列表（j）、会话筛选可改（Tab）、统计的按天柱图和花得最多。题目表、采样、判定列也画了（`tui-tasks.png`、`tui-group.png`、`tui-judges.png`）。还没补、实现时要加的：第一次打开（和桌面版同一张清单，添加目录直接打路径、Tab 补全）、数据集列表 / 两条对比 / 审查 / 设置 / 对话框（照桌面版布局）、帮助、复制（剪贴板）、详情的四种模式和展开、跟随最新、设置的地址和 key。

## 外壳（B2、B3 都画了）

| 现在 | 批次 / 稿子 |
|---|---|
| 第一次打开 / 建索引（只有桌面版） | B2 `b2-first.png`；某个来源"没找到"和路径输入 B3 `b3-states.png` |
| 主页（接着看、这一周、最近的会话、数据集） | B2 `b2-home.png`、`tui-home.png`；索引还在建 B3 `b3-states.png` |
| 会话（全部会话、搜索、筛选 项目/时间/来源/结果） | B2 `b2-sessions.png`、`b2-search.png`、`tui-sessions.png`；筛选菜单、搜不到、筛掉了 N 个 B3 `b3-states.png` |
| 统计（周/月、查询、用一句话问、按项目、按天、花得最多） | B2 `b2-stats.png`、`tui-stats.png`；月、正在算 B3 `b3-states.png` |
| 数据集、题目表、一道题的采样、两条对比 | B3 `b3-datasets.png`、`b3-tasks.png`、`b3-group.png`、`b3-compare.png`；终端 `tui-tasks.png`、`tui-group.png` |
| 有奖励的数据集（奖励、分项、平均奖励）；题目表某类为空、审查队列看完、没有数据集 | B3 `b3-states.png` 最下面一排 |
| 设置（来源 / 模型 / 发送 / 快捷键） | B3 `b3-settings.png`（一整页两栏）；快捷键改成设置里的第 5 节，统一配置所有按键（12-21 用户要求，见 `IMPLEMENT.md`，稿子第 6 步画） |
| 判定列（新建、试跑、全部运行、发送确认） | B3 `b3-judges.png`、`b3-dialogs.png`、`b3-states.png`（空）；终端 `tui-judges.png` |
| 审查队列 | B3 `b3-review.png` |
| 打开 HuggingFace 数据集、改映射、拖进来的文件 | B3 `b3-dialog-data.png`、`b3-dialogs.png` |

## 实现时要一起修的（清单里发现的不一致）

- 提示文字和按键对不上：一道题的采样页提示 ←/→ 但没绑定，也没写 `c` 对比；设置 › 快捷键漏了 `p` `r`；桌面版帮助漏了 End 和回放键，并把 g/b/u/i 写成固定键（其实是用户的标注表）；终端版阅读器提示漏了 `?` `c` `/` `o` `v`。
- 终端版缺的：第一次打开、目录栏、帮助、复制菜单（没有剪贴板）、详情模式和展开、跟随最新（终端版打开会话用的不是跟随器，文件长了不更新）、会话筛选只能看不能改、接着看没有按键、设置只有 4 行。
- 两套实现：打开 HuggingFace 数据集和改映射，桌面版和终端版各写了一份。
- 只能用鼠标的：会话筛选、设置的页签、主页的接着看和数据集行、采样页的打开和返回。v4 每个都要有键。

## 附录：现状清单（逐条，带代码位置）

清单由一个只读的检索代理整理（2026-12-21），英文原样保留。

# TrajScope UI inventory (as of the current tree, read-only)

Paths below are relative to `~/work/experiments/trajscope/`. Line numbers are file-absolute. Abbreviations: **SH** = `crates/tscope-service/src/shell.rs` (the state behind the terminal app), **NAV** = `crates/tscope-service/src/nav.rs`, **APP** = `crates/tscope-gpui/src/app.rs`, **VIEW** = `crates/tscope-gpui/src/view.rs`, **PG** = `tui/src/pages.ts`.

**How the two apps are built**
- **Desktop (GPUI):** its own shell, `AppView` (APP:119). The reader uses the shared `ReaderNav`.
- **Terminal (TUI):** draws only what `Shell` (SH) sends over JSON-RPC.
  - RPC methods: `state`, `key`, `type`, `open`, `drop`, `goto`, `filter`, `rows` (`crates/tscope-rpc/src/lib.rs:44-100`).
  - `goto` and `filter` are only used by tests; no key reaches them.

---

## 1. Screens in the app shell

| Screen (enum) | UI name | GPUI | TUI | Refs |
|---|---|---|---|---|
| `First` | First open / indexing (找到了这些会话) | yes | **no** (SH has no `First`) | APP:39, APP:326, APP:1332; `home.rs:15` `is_first_open` |
| `Home` | 主页 | yes | yes | SH:25, APP:40, APP:1499, PG:534 |
| `Sessions` | 会话 (search every session + filters) | yes | yes | SH:26, APP:42, APP:1685, PG:561 |
| `Reader` | Reader (§2 below) | yes | yes | SH:27, APP:43, VIEW, PG:772 |
| `Datasets` | 数据集 | yes | yes | SH:28, APP:45, APP:1900, PG:600 |
| `Tasks` | Task table (题目表) | yes | yes | SH:29, APP:47, APP:1946, PG:628 |
| `Group` | One task's samples side by side | yes | yes | SH:30, APP:49, APP:2105, PG:656 |
| `Stats` | 统计 | yes | yes | SH:31, APP:51, APP:2242, PG:709 |
| `Compare` | 两条对比 | yes | yes | SH:33, APP:53, APP:2042, PG:681 |
| `Settings` | 设置 | yes | yes (4 rows only) | SH:36, APP:55, `app/settings.rs:199`, PG:272 |
| `Judges` | 判定列 | yes | yes | SH:38, APP:57, `app/judges.rs:113`, PG:303 |
| `Review` | 审查队列 | yes | yes | SH:40, APP:59, `app/review.rs:79`, PG:741 |

**Navigation**
- **GPUI left nav** (APP:1397-1472) lists 主页, 会话, 数据集, 统计, 判定列, 审查, 设置. The 数据集 item stays highlighted on Tasks, Group and Compare (APP:1452).
- **TUI top line** (PG:121-127, PG:140-148) lists `主页 h`, `会话 s`, `数据集 d`, `统计 t`, `判定列 p`, `审查 r`, `设置 ,`. 数据集 stays highlighted on tasks and group, but **not** on compare.

**Where Backspace in the reader returns to**
- GPUI (APP:1017-1020): Sessions, Tasks, Group, Stats or Review; anything else goes to Home. Handled at APP:957.
- TUI (SH:469-471, SH:479-495): any screen.
- Returning to Review re-runs the queue, so a row you just labelled drops off.
- Returning to Tasks or Group reloads the results, because a verdict given in the reader can change them (SH:289, APP:695).

**Ways to start the app**
- `tscope-gpui` with no argument opens the app shell (`crates/tscope-gpui/src/main.rs:123`).
- `tscope-gpui <file>` opens a **reader-only window with no shell** (main.rs:121-167):
  - no `‹ 主页` link and no back target (VIEW:770 only draws it when `on_back` is set);
  - **no Ctrl+E export**, because export lives in `AppView` only;
  - labels and LLM are still attached (main.rs:129-134).
- Start states set by environment variables:
  - `TSCOPE_SEARCH`: start on Sessions with a query (APP:399);
  - `TSCOPE_DATASET` / `TSCOPE_TASK`: start on Tasks or Group (APP:404);
  - `TSCOPE_OPEN`: start with the HF dialog open and a name typed (APP:410);
  - also `TSCOPE_KEYS`, `TSCOPE_FOLLOW`, `TSCOPE_INDEX_HOLD`, `TSCOPE_THEME`, `TSCOPE_REPORT` (main.rs:5-20).
- TUI: `tscope-tui [--data DIR]` starts `tscope serve --stdio` (`tui/src/main.ts`; `tscope-cli/src/main.rs:1332`). Until the first answer arrives it shows "正在连接 tscope serve……" (PG:136).

### 1.1 First open / indexing (GPUI only), APP:1332-1395
- **When it shows:** the index has no files yet (`home.rs:15`).
- **Content:**
  - "找到了这些会话": one row per source folder, with `建索引 done / total` progress (APP:1264-1330);
  - the line "只读取，不改动原文件。索引在后台继续，现在就可以进去看。";
  - buttons `+ 添加目录` (folder picker, APP:578), `进入主页`, and the link `打开 HuggingFace 数据集` (goes to Datasets and opens the dialog, APP:1381-1389).
- **Keys:** Enter goes to Home (APP:1168). Nothing else.

### 1.2 Home (主页)
- **GPUI** (APP:1499-1680):
  - search box with a `/` hint (APP:1477); typing in it switches to Sessions (APP:251);
  - `接着看` card with `继续`, which opens the saved place (APP:533, APP:1539-1559);
  - `这一周` figures: 个会话, 运行, 花费, plus "其中 N 个会话没有记花费" (APP:1578-1587, APP:1672);
  - `最近的会话`: 8 rows, a live dot on sessions still being written (APP:1513), "正在建索引 x / y", and a `全部` button to Sessions (APP:1601-1622);
  - `数据集` section: rows that open their task table, and `打开 HuggingFace 数据集` (APP:1637-1669).
  - Re-indexes when entered if the last pass was more than 30 s ago (APP:224, APP:597).
- **TUI** (PG:534-559):
  - `接着看` is drawn but **no key reaches it** (the list is `recent` only, SH:1084);
  - 最近的会话 shows `●` for live and `✗` for errors;
  - `这一周` is one text line;
  - `数据集` is one text line and not selectable.

### 1.3 Sessions (会话)
- **GPUI** (APP:1685-1826):
  - with no query: a list of every session (harness · project · N 个回合 · M 步); rows are mouse-clickable only (APP:1796);
  - with a query: results grouped by session, each hit with an excerpt (APP:2610) and "还有 N 处";
  - count lines such as "N 处，列出最相关的…" and "筛掉了 N 个会话" (APP:1765-1780).
  - Filter menus 项目 / 时间 / 来源 / 结果 (APP:1828-1893) are **mouse only**.
  - Enter in the box opens the hit under the cursor (APP:259). The reader opens on 对话 at that hit with the words marked (APP:948, VIEW:460).
- **TUI** (PG:561-598):
  - the filter is shown as one line (`项目 … · 时间 … · 来源 … · 结果 …`) and **cannot be changed**;
  - list or hits as above; Enter on a hit opens 对话 at it with the search set (SH:1112-1123).

### 1.4 Datasets (数据集)
- **GPUI** (APP:1900-1944): rows show name and "N 行 · N 条轨迹 · 预设 X"; button `打开 HuggingFace 数据集`; empty state "还没有打开过数据集。".
- **TUI** (PG:600-615): the same rows; empty state "…按 o 打开…".

### 1.5 Tasks (题目表)
- **GPUI** (APP:1946-2040):
  - header "N 道题，每题 k 条采样";
  - tabs by verdict: 全部 / 有对有错 / 全对 / 全错 / 未评测 / 环境问题, each with a count (`tasks.rs:34-39`);
  - columns 题目 / 通过 / 平均步数 / one column per judge / 结束方式;
  - empty state "这一类没有题".
- **TUI**: the same (PG:628-654).

### 1.6 Group (one task's samples)
- **GPUI** (APP:2105-2240):
  - the back link `‹ dataset` (APP:2201);
  - the prompt;
  - rows 结果 / 奖励 / 奖励分项 / 步数 / 结束方式 / 第 k 步 (where the samples split, "（没有这一步）");
  - `打开 ›` per sample (APP:2195).
  - **There is no button for compare; it is the `c` key only.**
- **TUI**: the same, with columns turned into rows (PG:656-679).

### 1.7 Compare (两条对比)
- Opened by `c` on Group. It compares the cursor's sample with the first one, or with the second if the cursor is on the first (SH:313-328, APP:1149-1161).
- **GPUI** (APP:2042-2103): the line "‹ 回到这道题的采样（Backspace）", step-aligned rows marked `= ≠ ‹ ›`, and a summary "N 步一样，…".
- **TUI**: the same (PG:681-707).

### 1.8 Stats (统计)
- **GPUI** (APP:2242-2431):
  - 周 / 月 toggle;
  - `查询` TQL box, `用一句话问` button (only when LLM is ready, `app/tql_ask.rs:135`), and `运行`;
  - figures 花费 (with "N 个会话没记"), 用时, 个会话;
  - `按项目，花费` bars, `按天，花费（美元）` chart, `花得最多的会话` list (clickable);
  - "正在算……" while computing.
- **TUI** (PG:709-739): text, a sparkline and a table.

### 1.9 Settings (设置)
- **GPUI** (`app/settings.rs`):
  - four tabs 来源 / 模型 / 发送 / 快捷键 (:31), **mouse-only switching**, opens on 模型 (:71);
  - **来源** (:246): the folders being read;
  - **模型 and 发送 show the same body**, `model_part` (:225-227, :273):
    - switch "打开 LLM 功能（问这条会话、回合摘要）";
    - 服务: Anthropic or OpenAI 兼容;
    - 地址 box;
    - API key box (masked) with 保存/更换, stored in the keychain;
    - `测试连接`;
    - 默认模型 list;
    - 发送: "第一次在一个项目里用时，先给我看发什么、多少钱", and the count "N 个项目勾了以后不用再问".
  - **快捷键** (:432-448): a static list.
- **TUI** (PG:272-301): the 4 rows from `SETTING_ROWS` (`llm.rs:269`: LLM 功能 / 服务 / 默认模型 / 发送前先给我看), toggled by Enter. The address is read-only. The key cannot be entered ("在桌面版的设置里填，或 tscope llm key").

### 1.10 Judges (判定列)
- **GPUI** (`app/judges.rs`):
  - empty state with an explanation and `加一列判定` (:113-145);
  - judge chips plus `+ 加一列` (:243);
  - tabs (`Tab::All / Trial / Disagree`, `judge.rs:588`; :289);
  - table 轨迹 / 人工标的 / 模型写的 / 和人工比 (:512);
  - side panel (:316) in three stages:
    - 问题;
    - 在人工标过的轨迹上试跑: 一致, 判"是"的准确率, "是"的召回率;
    - 对全部运行: model, "正在运行 a / b · Esc 停下", "正在算要发多少……", "LLM 功能没打开…只能看".
  - The new-judge form (:171): 问题, then pick the label that means 是, then the one that means 否, then the hint about trial size.
  - A send box, 发送给模型之前 (:436).
- **TUI**: the same flow (PG:303-426).

### 1.11 Review (审查队列)
- **GPUI** (`app/review.rs:79-142`):
  - `查询` box (default `labels::ALL`) and `运行`;
  - the line "打开一条，标注或写笔记，退回来它就从队列里拿掉；往下移就是跳过。";
  - rows, and "另有 N 条没列出".
- **TUI** (PG:741-762).

---

## 2. Reader

### 2.1 Pages (tabs)
`Page` enum (NAV:112-121). Tabs are switched with the number keys (NAV:49-54) or by clicking (VIEW:821-825).

| # | Page | GPUI | TUI |
|---|---|---|---|
| 1 | 概览 `Overview` | VIEW:1646. Sections: 你问了什么 (:1783), 模型写的摘要 (`view/ask.rs:364`), 值得看的地方 with n/p (:1790), 规则检测到的（只说看到了什么，要你看证据）(:1827), 改了哪些文件 · +/− with rows that open 改动 (:1838), 时间花在哪 bars (:1847); facts and result from `overview.rs:19` | PG:935. Text version; its sections include `s 让模型写回合摘要` (PG:957) |
| 2 | 对话 `Convo` | outline + rows + detail or ask panel (VIEW:2203-2211) | rows + detail on the right (PG:825) |
| 3 | 改动 `Changes` | VIEW:1459. File list ("已撤销" :1513), per-file hunks with "第 N 回合里改了 M 次", "最后改回了原样", click a hunk to open 对话 | `changes::dump` as text (SH:1264) |
| 4 | 时间线 `Timeline` | VIEW:1308. Lanes 你 / 模型 / 工具 / 子代理, a "你中断 · 纠正" row, "⋯ 离开 X ⋯" breaks, clickable bars, replay playhead and hint (:1433-1436) | `lanes::dump` as characters, plus the replay line (SH:1267-1274) |
| 5 | 原文 `Raw` | VIEW:1890. Location (file · line · bytes), record tree, `回到对话` (:1925), "后面还有，没有全部列出" | tree as indented text (PG:816-819) |

**Opening page**
- A session written in the last 2 minutes opens following on 对话. Otherwise it opens on 概览 (SH:457-466, APP:1003-1006).
- Dropped unrecognised JSON opens on 对话 with "每条记录照原样显示" (SH:683-691, `app/dropped.rs:39-47`).

### 2.2 Reader states
- **Turn shown, one at a time.** It starts on the first turn you wrote (NAV:290). The header reads "第 N 回合 · 你/系统/主代理/开场", then the clock, 做了 X, 分 N 轮, N 步, tags, and 逐条（按 v 切回）(VIEW:558-582).
- **Rows** (`RowKind`, NAV:148-158): Prompt, Text, Reply, Thinking ("思考 · N 字" or "这段没有记录正文…", NAV:2080-2087), Note, Round, Segment, Step, Reads.
- **Note tags** (NAV:2090-2100): 中断, 压缩, 离开, 分支, 命令, 消息, 未识别, 坏行.
  - An 未识别 note can be focused; Enter on it opens 原文 (NAV:2103-2106, NAV:1591).
- **Fold vs flat (`v`).** Toggles `flat_turns` for this turn (NAV:1501-1508).
- **Rounds layer.** A turn with more than 12 segments shows "第 N 轮" rows, unless it is flat (`reader.rs:16` `ROUND_THRESHOLD = 12`; `reader.rs:754`; NAV:2140-2142).
  - Enter on a Round or Segment row folds or unfolds it (NAV:1573-1578).
- **Outline** (GPUI only; NAV:1834, VIEW:863-990):
  - search box with "第 i / c 处" and n/p;
  - "值得看的地方 N 处" card with n/p (a single count; no category chips);
  - 回合 list: index, headline, "clock · duration · N 步", tag, red dot when flagged;
  - sub-items under each turn: 子代理 (with step and error counts), compaction, 离开 X;
  - footer "? 全部快捷键".
  - Clicking a turn shows it; clicking a 子代理 enters it (NAV:1905).
- **Detail pane** (GPUI VIEW:1016-1298; TUI PG:825-858):
  - opens on Enter on a step;
  - location "第 N 回合 · 第 M 步" and 关闭;
  - mode segments 渲染 / 源文本 / 原始写法 / 解析后, the last only when there is nested JSON (NAV:131-144, VIEW:1095-1098);
  - 复制 ▾ menu (VIEW:1109);
  - output folded to head and tail, "中间 N 行已折叠 · 展开" (NAV:642, VIEW:1237);
  - source location with "在原文里打开 o" (VIEW:1261);
  - footer 上一步 / 下一步 (VIEW:1293).
  - With the detail open, j/k onto another step selects that step (NAV:1564-1567).
  - The TUI draws status, exit code and "中间还有 N 行" only: no modes, no 展开, no copy menu.
- **Search (`/`).** State `searching`, `query`, `hits` (NAV:236-243, NAV:479).
  - GPUI shows a box in the outline; TUI shows a line `/ q ▏ 第 i / n 处` (PG:791-793).
  - Rows that match get a dot (VIEW:2160).
  - The search is dropped when you enter or leave a subagent (NAV:498).
- **Highlights, 值得看的地方 (`n`/`p`).** Without a query, n/p walk `model.highlights`. With a query they walk the hits (NAV:1490-1494).
- **Replay (回放), 时间线 page only** (NAV:784-858):
  - space starts, pauses or resumes; at the end it restarts;
  - `+` / `=` faster, `-` slower;
  - Esc stops; Enter pauses and opens 对话 at the replay's step (NAV:1407-1427);
  - status line such as "▶ 回放 10× · 12:03:15 · 工具在跑 · 第 3 回合第 5 步" (NAV:748);
  - GPUI ticks every 100 ms (VIEW:407); TUI polls every 250 ms (`tui/src/app.ts:84`).
- **Follow live (End).** `following` (NAV:248).
  - End jumps to the latest turn and follows it (NAV:1496-1499).
  - Any other move stops following (NAV:1433-1435); scrolling up does too in GPUI (VIEW:2183).
  - GPUI shows a badge "● 正在写入" and a clickable "End 跟到最新" (VIEW:830-856).
  - Live growth reaches the GPUI only (`Follower`, VIEW:252-320). **The TUI shell opens with `crate::open`, not `Follower` (SH:447), so a TUI reader does not grow.**
  - Growth that arrives while inside a subagent is held until you come back up (NAV:381-385, NAV:410-414, NAV:1700-1707).
- **Copy menu (`c`).** Only when a step is selected on 对话 (NAV:1515).
  - Number keys copy an item; Esc or `c` closes (NAV:949-958).
  - GPUI writes the clipboard and shows "已复制：…" (VIEW:487-494).
  - **The TUI draws no menu and has no clipboard path.** `copy_menu` changes state but is not in the view model (SH:1281-1299).
- **Raw (`o`, `5`).** Pushes history. Esc on 原文 goes back (NAV:1478-1479). Coming back from 原文 keeps the current step (NAV:690-698).
- **Back history (Backspace).** Covers places in this reader and levels up from subagents (NAV:191-197, NAV:1673-1710).
  - 概览, 改动 and 时间线 jump into 对话 with history; Backspace returns (NAV:720, NAV:871).
  - At the root with no history, Backspace leaves the reader (SH:1075, VIEW:2261-2269).
- **Help (`?`).** Toggles `nav.help` (NAV:1509).
  - GPUI overlay (VIEW:1965-2008): its list includes a, s, Ctrl+E and the g/b/u/i line.
  - **The TUI never draws help.** `help` is in the view model (SH:1293) but PG does not use it.
- **Labels (codebook keys).**
  - The default codebook is `g` 通过, `b` 失败, `u` 首个失败, `i` 环境问题 (`crates/tscope-store/src/labels.rs:67-71`). **These keys come from `labels.db`'s codebook and are not in `keymap.toml`.**
  - A lowercase key toggles the label on the focused step, else the open step, else the turn's prompt. It works on 对话 only (NAV:1340-1376).
  - An uppercase key labels the whole trajectory, on any page.
  - The status line reads "标了 X" or "去掉 X".
  - Marks show on rows ("标了：…", VIEW:2042; TUI `[…]`, PG:838) and in the header (TUI "整条标了：…", PG:790).
  - Labels feed the task outcomes (SH:287).
- **Notes (`m` / `M`).**
  - `m` writes a note on the focused step or prompt, 对话 only. `M` writes on the whole trajectory (NAV:960, NAV:978-1031).
  - The box is modal: Enter saves (an empty draft deletes), Esc drops the edit, Backspace deletes a character.
  - GPUI shows a band "笔记 · X … Enter 记下 · 清空就删掉 · Esc 不改了" (`view/note.rs:40-56`). TUI shows one line (PG:795).
  - A note appears as the mark "笔记：…" (NAV:1387-1390).
- **问这条会话 / 回合摘要 (`a` / `s`).**
  - Offered only when LLM is ready and you are at depth 0 (NAV:919-931, NAV:1061).
  - Panel stages Typing → Confirm → Waiting → Answer / Failed (NAV:1176-1243).
  - GPUI: right-side panel (`view/ask.rs:176`), a top-bar button (:97), and a send-confirm modal "发送给模型之前" with "这个项目以后不用再问" (:259-360).
  - TUI: right panel (PG:866) plus a confirm overlay (PG:906).
  - Citations jump to steps (`view/ask.rs:89`; keys 1–9).
  - Summaries appear on 概览 (`view/ask.rs:364`).
- **Subagents.**
  - Enter on a step that has a subagent opens a nested reader level (NAV:1579-1581, NAV:1714-1742). This closes the ask panel and drops the search.
  - The breadcrumb is `["主会话", "子代理 …"]` (NAV:1750-1763). GPUI shows it with a Backspace hint (VIEW:797-808); TUI shows `a › b › title` (PG:778).
  - The prompt row says 主代理 inside a subagent (NAV:1771).
- **Claude Code rewind card** (`reader.rs:609-679`).
  - When two prompts share a `parentUuid`, the later turn gets a 分支 note: "回头重来：这一句是退回到第 a 回合之前重新发的。上面…那条路线（N 行记录，M 步）没有接着走；它的第一句是…".
  - That turn gets the tag `回头重来`, and the abandoned turns get `没接着走`.
  - **Both routes are shown in file order; nothing is folded or switchable.**
  - GPUI wraps 分支 notes up to 3 lines (VIEW:2150-2155).
- **pi branch note** (`reader.rs:367-372`).
  - `EventKind::Branch` becomes a 分支 note: "从这里回到了前面重来；另一条路线上的 N 条记录没有显示", plus pi's summary if it wrote one.
  - Only the current route is shown. **There is no route switching.**
- **pi fork.**
  - A fork's header `parentSession` sets `parent_id` (`tscope-adapters/src/pi.rs:355-356`). Copied entries are not double-counted in home and stats (`home.rs:39`, `home.rs:254`, `stats.rs:5`). The index stores `parent_native_id` (`index.rs:163`, `index.rs:176`).
  - **No UI shows the fork link.** A fork is simply its own session row.
- **Sample card on dataset rows** (`sample::card`, NAV:346).
  - A header and "verdict：detail" (reward, ending, patch) above the conversation (VIEW:2328, VIEW:1011; PG:784-788).
  - `[` / `]` switch to the same task's other samples, keeping the page (NAV:356-376, NAV:1437-1440).
- **Export sheet.** Ctrl+E in the reader exports "这一条轨迹" as HTML, TSM or STS (`export.rs:921`, `export.rs:1108`). See §3.
- **Dropping a file onto the reader (GPUI).** The reader has its own drop target that replaces the session in place and keeps the labels (VIEW:612-640, VIEW:2224-2233). The shell also wraps the reader in its drop target (APP:2647).
- **Notice and status lines.** GPUI shows `marked` and the notice as bands under the top bar (VIEW:2298-2319). TUI shows them in the footer (PG:190-193).

---

## 3. Overlays, dialogs and sheets

| Overlay | Where it opens | GPUI | TUI / service | Notes |
|---|---|---|---|---|
| **Export sheet (导出)** | Ctrl+E on Sessions, Tasks, Review, Reader | `app/export.rs:14`, :96-168. Fields 大小 / 格式 / 写到 / 脱敏; buttons 导出 and 取消/关掉; titles 导出 / 正在导出…… / 导出好了 | `export.rs:1225` (keys), :1296 (help), PG:428 | Lists offer Parquet / CSV / TSM / STS (`export.rs:919`). The reader offers HTML / TSM / STS (:921). Fails without an export dir, with the notice "没有放导出文件的目录（设 TSCOPE_EXPORT_DIR）" (SH:387) |
| **打开 HuggingFace 数据集 dialog** | `o` on Datasets; buttons on Home, First and Datasets | `Opening` enum (APP:63-87), APP:749-873, render APP:2433-2530. Stages: typing → "正在问 Hub…" → listed ("…已经都在本机" or "要下载…") → downloading progress → "下载好了，正在导入和建索引……" → failed. Shows a preview of the first 3 rows (APP:2502). Buttons 查看 / 打开 / 下载并打开 / 再试一次, 取消, 改映射 | **A separate implementation** in `hub_open.rs` (Stage :18, key :240, help :411); drawn at PG:494 | Two implementations of the same dialog |
| **Mapping editor (改映射)** | GPUI: the 改映射 button. TUI: `m` when listed | `app/mapping.rs:29-211`. One box per field; "步骤的样子" cycles shapes on click; `存为我的映射`, `返回`; Tab and Shift+Tab move between boxes (APP:2696) | `hub_open.rs:273-310`: j/k pick a row, Enter edits it, `w` saves, Esc goes back | Each field is a column name, dot-joined for nested fields (`mapping.rs:176`) |
| **Judge creation** | `n` or `加一列判定` on 判定列 | `app/judges.rs:171` | `judge.rs:812`, :838 | Steps: question → 是 label → 否 label. Needs at least 2 codes; 是 and 否 must differ |
| **Judge send box** | Enter on 判定列 (trial or run) | `app/judges.rs:436` | PG:405 | Modal: Enter sends, Esc cancels (`judge.rs:754-764`) |
| **Settings** | `,` / nav | page, not an overlay (§1.9) | — | |
| **TQL box (the query box on 统计 / 审查)** | `/` on Stats or Review | an `Input` in the page (APP:278-292); Enter runs it | `editing` flag (SH:76, SH:889-924) | Review: Esc in the box restores the last query that was run (SH:914-917) |
| **用一句话问 (tql_ask)** | `a` or the button on Stats or Review, only when LLM is ready | `app/tql_ask.rs:141-242`: Typing → Confirm (大小 / 发给, ☐ 以后不用再问, 返回 / 发送) → Waiting → Failed | `tql_ask.rs:98` keys, :177 help; PG:458 | The result goes **into the page's query box, not run** (SH:803-821) |
| **问这条会话 send box** | reader `a` / `s` | `view/ask.rs:259` | PG:906 | §2.2 |
| **Dropped file / pasted path** | drop on the window (GPUI); paste a path (TUI, `tui/src/app.ts:112-119` → RPC `drop`) | `app/dropped.rs:20-107` | SH:666-758 | By kind (`sniff::Kind`): Session opens the reader; Unknown opens 对话 with "每条记录照原样显示"; Rows are imported, then their task table opens; Folder is added as a source and goes Home; No gives a notice. Refused with "先关掉上面的框" or "上一个拖进来的还没导入好" while an overlay or import is open. Text pasted while typing is typed, not dropped |
| **First open / indexing** | first launch | §1.1 | — | GPUI only |
| **Help overlay** | `?` in the reader | VIEW:1965-2008 | not drawn | Settings › 快捷键 is a separate static list (`settings.rs:432`) |

**Which overlay takes the keys first**
- SH:848-877 (TUI): export → hub_open → (`o` on Datasets) → tql_ask → Ctrl+E → reader → judges.
- APP:1031-1055 (GPUI): tql_ask → export → Ctrl+E → HF dialog (Esc closes 改映射 first, then the dialog; other keys go to its box) → judges.

---

## 4. Key bindings by screen

Keys come from the handlers, not from the hint strings.

### Global (outside the reader, where no text box has focus)
Refs: SH:925-959, APP:1060-1092.

| Key | Action | Condition |
|---|---|---|
| `h` | Home | not on Sessions (its box takes typing) |
| `s` | Sessions | same |
| `d` | Datasets | same |
| `t` | Stats | not already on Stats |
| `,` | Settings | |
| `p` | 判定列 | |
| `r` | 审查队列 | |
| `j` / `↓`, `k` / `↑` | move the cursor | On Home the first key only shows the cursor (SH:965, APP:1169). On Sessions only the arrows move it |
| Enter | open the row | |
| Ctrl+E | export sheet | Sessions, Tasks, Review, Reader |
| Ctrl+C | quit | TUI (`tui/src/app.ts:123`) |

### Per screen

| Screen | Key | Action | Ref |
|---|---|---|---|
| First (GPUI) | Enter | go Home | APP:1168 |
| Home | `/` | TUI: go to Sessions. GPUI: focus the search box | SH:978, APP:1178 |
| Home | Enter | open the recent row | SH:1100, APP:1191 |
| Sessions | typing | edits the query (each change searches) | SH:513-516 |
| Sessions | ↑ / ↓ | move over hits (GPUI) or rows (TUI) | SH:960-961, APP:1179-1182 |
| Sessions | Enter | open the row or hit | SH:1106-1123, APP:259 |
| Sessions | Backspace | delete a character | SH:994 |
| Sessions | Esc | clear the query, or go Home if it is empty | SH:1000, APP:1183 |
| Datasets | `o` | HF dialog | SH:862, APP:1115 |
| Datasets | Enter | task table | SH:1125, APP:1116 |
| Datasets | Esc | Home | SH:1029, APP:1167 |
| Tasks | Tab / → and Shift+Tab / ← | next / previous verdict tab | SH:1008, APP:1129 |
| Tasks | Enter | Group | SH:1130, APP:1122 |
| Tasks | Backspace / Esc | Datasets | SH:1013, APP:1148 |
| Group | j / k | pick a sample (**←/→ are not bound**) | SH:960 |
| Group | Enter | open the sample in the reader | SH:1135, APP:1134 |
| Group | `c` | Compare | SH:1021, APP:1149 |
| Group | Backspace / Esc | Tasks | SH:1017, APP:1163 |
| Compare | Backspace / Esc | Group | SH:1025, APP:1162 |
| Stats | `w` / `m` | week / month span | SH:1033-1040, APP:1144-1145 |
| Stats | `/` | edit the query (Enter runs, Esc stops editing, Backspace deletes) | SH:1041, SH:889-901 |
| Stats | `a` | 用一句话问 (when offered) | SH:1049, APP:1097 |
| Stats | Enter | open the top session | SH:1140, APP:1139 |
| Stats | Esc | Home | SH:1029, APP:1147 |
| Settings | Enter / space | toggle the row | SH:982, APP:1101 |
| Settings | Esc / Backspace | Home | SH:986, APP:1105 |
| Judges (idle) | `n` | new judge | `judge.rs:779` |
| Judges (idle) | j / k | change judge column | `judge.rs:783-791` |
| Judges (idle) | Tab / → and Shift+Tab / ← | tab 全部 / 试跑 / 不一致 | `judge.rs:792-801` |
| Judges (idle) | Enter | start the next stage (trial or run) | `judge.rs:802` |
| Judges (idle) | Esc / Backspace | Home | SH:986, APP:1100 |
| Judges (confirm) | Enter | send | `judge.rs:754` |
| Judges (confirm) | Esc / Backspace | cancel | `judge.rs:754` |
| Judges (planning / running) | Esc | stop | `judge.rs:766` |
| Judges (new) | Esc | step back | `judge.rs:841` |
| Judges (new) | Backspace / Enter on the question | edit / next step | `judge.rs:855-859` |
| Judges (new) | j / k + Enter on the label steps | pick 是 then 否 | `judge.rs:872-886` |
| Review | `/` | edit the query | SH:1045, APP:1096 |
| Review | `a` | 用一句话问 | SH:1049 |
| Review | Enter | open the row in the reader | SH:1145, APP:1095 |
| Review | j / k | move (moving down is skipping) | |
| Review | Esc / Backspace | Home; in GPUI, Esc in the box leaves the box first | SH:1050, APP:1093 |

### Overlays

| Overlay | Key | Action | Ref |
|---|---|---|---|
| Export | Tab / → / `l` and Shift+Tab / ← / `h` | change format | `export.rs:1233-1234` |
| Export | Enter | export | `export.rs:1235` |
| Export | Esc / Backspace | close | `export.rs:1253` |
| Export (done / failed) | Enter / Esc / Backspace | close | `export.rs:1228` |
| HF dialog (TUI) | Enter | list, then download | `hub_open.rs:240-266` |
| HF dialog (TUI) | `m` | 改映射 (when listed) | `hub_open.rs:240-266` |
| HF dialog (TUI) | Backspace | delete; when listed, also goes back to typing | `hub_open.rs:240-266` |
| HF dialog (TUI) | Esc | close | `hub_open.rs:240-266` |
| 改映射 (TUI) | j / k | pick a row | `hub_open.rs:273-310` |
| 改映射 (TUI) | Enter | edit the row (row 0 cycles the shape) | `hub_open.rs:273-310` |
| 改映射 (TUI) | `w` | save | `hub_open.rs:273-310` |
| 改映射 (TUI) | Esc | back | `hub_open.rs:273-310` |
| HF dialog (GPUI) | Enter in the box | list or get | APP:266-277 |
| HF dialog (GPUI) | Esc | close 改映射 first, then the dialog | APP:1044-1054 |
| HF dialog (GPUI) | Tab / Shift+Tab in 改映射 | move between fields | APP:2696 |
| 用一句话问 (typing) | Enter / Esc / Backspace | submit / close / delete | `tql_ask.rs:98-139` |
| 用一句话问 (confirm) | Enter or `y` | send | `tql_ask.rs:98-139` |
| 用一句话问 (confirm) | Esc or `n` | back to typing | `tql_ask.rs:98-139` |
| 用一句话问 (confirm) | space or `x` | toggle "never ask again" | `tql_ask.rs:98-139` |
| 用一句话问 (waiting) | Esc | close | `tql_ask.rs:98-139` |
| 用一句话问 (failed) | Enter | edit again | `tql_ask.rs:98-139` |
| 用一句话问 (failed) | Esc | close | `tql_ask.rs:98-139` |

### Reader

`shared/keymap.toml` covers navigation only. Codebook, note, ask and copy-menu keys are hard-coded in NAV. Keys go through layers in this order (NAV:901-974): note box → ask panel → `a` / `s` → search box → copy menu → `m` / `M` → keymap → codebook.

| Key | Action | Condition / page differences |
|---|---|---|
| `j` / `↓`, `k` / `↑` | move focus | On 改动: pick a file. On 概览 / 时间线: no-op (NAV:1441-1462) |
| Enter | fold or unfold a Round or Segment; select a step; enter a subagent; on an 未识别 note open 原文 | On 改动: open the file's first change in 对话. On 时间线 with a replay: open the replay's step. On 概览 / 时间线 otherwise: no-op |
| Esc | in order: close help → stop the replay (时间线) → leave 原文 → close the detail → clear the search | NAV:1475-1486 |
| Backspace | back in history or up from a subagent; at the root, leave the reader | |
| `[` / `]` | previous / next turn | On a dataset sample: previous / next sample. On summary pages: go to 对话 first |
| `n` / `p` | next / previous hit when there is a query, else next / previous highlight | On summary pages: go to 对话 first |
| `o` | 原文 | |
| `v` | flat ↔ fold for this turn | no-op on summary pages |
| `?` | help | GPUI draws it only |
| `1`–`5` | 概览 / 对话 / 改动 / 时间线 / 原文 | In the copy menu: pick an item. In the ask Answer stage: jump to a citation (NAV:1232) |
| `c` | copy menu | needs a selected step on 对话; the TUI draws no menu |
| `/` | search; while searching, Enter jumps to the first hit and Esc clears | NAV:932-947 |
| End | follow live | not in the GPUI help list |
| space, `+` / `=`, `-` | replay toggle, faster, slower | **时间线 only.** Elsewhere these fall through to the codebook (NAV:965-967) |
| `g` `b` `u` `i` (default codebook) | toggle a label on the focus | lowercase: 对话 only. Uppercase G B U I: whole trajectory, any page |
| `m` / `M` | note on the step / note on the whole trajectory | `m`: 对话 only |
| `a` | ask panel | LLM ready and depth 0. In Answer / Failed: ask again |
| `s` | 回合摘要 | LLM ready and depth 0 |
| Ask panel keys | Typing: Enter submits, Backspace deletes, Esc closes. Confirm: Enter / `y` sends, Esc / `n` goes back, space / `x` toggles "never again". Answer: 1–9 jump to citations. Keys the panel does not use move the reader, except in Confirm (NAV:912-918) | |
| Ctrl+E | export this trajectory | Not in the standalone reader window |

### Mouse-only in GPUI (no key)
- Reader: detail mode segments; 展开 under folded output; 上一步 / 下一步; outline clicks; timeline bar clicks; 改动 file and hunk clicks; 跟到最新 (End does the same); the top-bar ask button; 让模型写回合摘要 on 概览 (`s` does the same).
- Sessions: filter menus; rows of the unfiltered list.
- Home: 接着看 / 继续; 全部; dataset rows.
- Settings: tabs; the address, key and model inputs; 测试连接.
- Group: the `‹` back link and `打开 ›`.
- First open: `+ 添加目录`.
- 改映射: the "步骤的样子" shape button.

### Where hint and help text disagree with the handlers
- PG:211 (Group) advertises "←/→", but only Tasks binds left/right (SH:1008). The hint also omits `c` 对比.
- `settings.rs:434-441` lists `h s d t ,` and leaves out `p` 判定列 and `r` 审查.
- The GPUI help (VIEW:1965-1990) omits End and the replay keys. It also presents g/b/u/i as fixed, although they are the user's editable codebook.
- The TUI reader hint (PG:235) omits `?`, `c`, `/`, `o` and `v`.

---

## 5. GPUI vs TUI parity gaps

| Item | GPUI | TUI |
|---|---|---|
| First-open screen | yes | **no** |
| Reader outline (left pane) | yes | **no** (`outline` is sent in the view model, SH:1284, but not drawn) |
| Help overlay | yes | **no** |
| Copy menu and clipboard | yes | **no** |
| Detail modes and 展开 | yes | **no** |
| Live follow and file growth | yes | **no** (SH:447 uses `crate::open`) |
| Session filters | editable menus | display only |
| 接着看 | clickable | shown, no key |
| Settings | 4 tabs, address and key inputs, test connection | 4 toggle rows |
| HF dialog / 改映射 | `Opening` + `app/mapping.rs` | `hub_open.rs` (a separate implementation) |
| 改动 / 时间线 / 原文 | rich pages | text dumps |
| Dropping a file into the reader | replaces the session in place | goes through the shell |

---

## 6. `docs/03-UIUX方案.md` vs code

### Described in the doc but not found in code
- §7 keys (doc:372): `b` 切换路线（分叉时）. In code `b` is the 失败 label (`labels.rs:68`); there is no route switch.
- §7 keys (doc:373) and §7 terminal layout (doc:357-358): `Tab` 切换窗格, a three-pane TUI (目录 / 对话 / 详情), and responsive widths. The TUI has no outline pane, and the detail is a right column, not the overlay §12.3 Read-step (doc:499) describes.
- §6.2 (doc:279-281): the pi fork card "⑂ 这里分叉了" listing each route, with the routes in the outline marked "已离开". Code only has the 分支 note row (§2.2 above).
- §6.1 rewind (doc:272): the dropped steps collapsed into one grey row "你在这里回退了，丢掉 N 步". Code shows both routes with a card and tags (`reader.rs:609-679`).
- §6.1 (doc:271): the "模型当时看到的" toggle after compaction. Not found.
- §2.2 (doc:84, doc:90): category chips that filter n/p, and a "会话概览" entry at the top of the outline. Code has one "值得看的地方 N 处" card, and the tabs instead of the entry.
- §3.1 (doc:136-139): the 上下文 and 工具 blocks on 概览. Not present.
- §3.3 (doc:148, doc:150): the two views 最终结果 / 按回合 on 改动, and comparison with the git commit. Code has one per-file view.
- §6.2 (doc:283): a model or thinking-level change as an event row and in the header. Not found among the note kinds.
- §11.2 (doc:434): a one-line model summary under each turn header. Summaries appear on 概览 only.
- §11.2 (doc:436): "让模型解释" in the highlight panel. Not found.
- §11.3 (doc:444): 失败归类. Not found.
- §12.3 Home (doc:495): a 正在运行的会话 section. Code has a live dot on recent rows only (APP:1513).
- §12.3 Stats (doc:503): reaching Stats from 主页's "本周". The 这一周 block on Home is not clickable.
- §12.3 Home-first, terminal column (doc:494): "同样的清单" in the TUI. The TUI has no First screen.
- §12.3 Sessions, terminal column (doc:496): "筛选写成查询语句". TUI filters are display only.
- §12.4 Data-judge (doc:513): the entry point is listed as 题目表. In code 判定列 is its own nav screen (`p`); results appear as a column in the task table.
- §12.5 Settings, terminal column (doc:519): "同样". The TUI cannot set the address or key.
- §12.5 Ask-answer, terminal column (doc:521): "回答是浮层". In the TUI the answer is a right panel; only the confirm box is an overlay.

### In code but not in the doc's screen tables (§12.3-12.5, doc:492-521)
- Screens: **审查队列** (Review); **两条对比** (Compare). Doc §9 (doc:394) and §12.2 (doc:488) still call these 还没画.
- Nav: §12.2 (doc:484) lists 主页 / 会话 / 数据集 / 统计 / 设置. Code adds **判定列** and **审查** to the nav.
- Overlays and flows:
  - **Export sheet** (Ctrl+E, including the reader's HTML / TSM / STS);
  - **用一句话问**;
  - **改映射** (mapping editor);
  - **dropped-file / pasted-path handling**;
  - the **judge send box**.
  - §11.3 (doc:445) mentions natural-language queries, but they have no row in the §12 tables.
- Reader features not in §7's key table:
  - labels g/b/u/i and uppercase whole-trajectory labels;
  - notes m/M;
  - `s` 回合摘要;
  - 回放 (space, + / =, -);
  - End to follow live;
  - Ctrl+E;
  - `[` / `]` switching samples (doc:512 mentions this only in the Data-rollout row).
- Settings tabs 来源 and 快捷键 (`settings.rs:31`). §12.5 describes 设置 · 模型 only.
- Task tabs 全部 and 环境问题 (`tasks.rs:34-39`). Doc:510 lists 有对有错 / 全对 / 全错 / 未评测.
- The standalone reader window (`tscope-gpui <file>`).
