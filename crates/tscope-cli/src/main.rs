//! `tscope`: the command-line front end (05 M1-2, M1-4).
//!
//! `check` and `seg-counts` print counts only, never content, so they are safe to run on a
//! real `~/.claude` and paste the output anywhere.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tscope_adapters::claude_code;
use tscope_model::{EventKind, IngestCounts, Trajectory, Usage};
use tscope_service::dump::{DumpOpts, dump};
use tscope_service::reader::{numbering, steps_in, turn_counts, verify};
use tscope_service::{ReaderOpts, Rules, build, is_subagent_path, open};
use tscope_store::{Locked, Store};

#[derive(Parser)]
#[command(name = "tscope", version, about = "TrajScope：看、查、分析智能体轨迹")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Read one session.
    Read {
        file: PathBuf,
        /// Print the reader as text.
        #[arg(long)]
        dump: bool,
        /// Only this turn.
        #[arg(long)]
        turn: Option<usize>,
        /// `all` ignores the default fold.
        #[arg(long)]
        expand: Option<String>,
        /// Show these turns one row per call (乙). Comma separated.
        #[arg(long, value_delimiter = ',')]
        flat: Vec<usize>,
        /// Open these rounds or segments (ids like t3.r2, t3.s5). Comma separated.
        #[arg(long, value_delimiter = ',')]
        open: Vec<String>,
        /// Close these rounds or segments.
        #[arg(long, value_delimiter = ',')]
        close: Vec<String>,
        /// Mark a step as selected: TURN.STEP
        #[arg(long)]
        select: Option<String>,
        /// Show clock times at this offset from UTC, like +08:00. Default: TSCOPE_UTC_OFFSET, else UTC.
        #[arg(long, allow_hyphen_values = true)]
        utc_offset: Option<String>,
        /// Print the view model as JSON instead.
        #[arg(long)]
        json: bool,
        /// Print the outline (turns, subagents, compactions, breaks) instead.
        #[arg(long)]
        outline: bool,
        /// Which page to print with --dump: convo (default) or overview.
        #[arg(long, default_value = "convo")]
        tab: String,
    },
    /// Read every session under a directory and print record counts (no content).
    Check { root: PathBuf },
    /// Bring the index up to date with the sessions on this machine.
    Index {
        /// Claude Code projects root. Default: ~/.claude/projects
        #[arg(long)]
        claude: Option<PathBuf>,
        /// Codex home. Default: ~/.codex
        #[arg(long)]
        codex: Option<PathBuf>,
        /// pi sessions folder. Default: ~/.pi/agent/sessions
        #[arg(long)]
        pi: Option<PathBuf>,
        /// Where the index lives. Default: TSCOPE_DATA_DIR, else ~/.local/share/trajscope
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Print the home page as text: 接着看, the latest sessions, this week.
    Home {
        /// Sessions listed.
        #[arg(long, default_value_t = 12)]
        limit: usize,
        /// Show clock times at this offset from UTC. Default: TSCOPE_UTC_OFFSET, else UTC.
        #[arg(long)]
        utc_offset: Option<String>,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Search every indexed session (run `tscope index` first).
    Search {
        query: String,
        /// Only print how many sessions and hits matched, and how long it took (no content).
        #[arg(long)]
        count: bool,
        /// Show clock times at this offset from UTC. Default: TSCOPE_UTC_OFFSET, else UTC.
        #[arg(long)]
        utc_offset: Option<String>,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Datasets: `add` turns a file of rows (Parquet, JSONL, JSON) into trajectories and indexes
    /// them; `list` shows the presets and what is imported.
    Dataset {
        #[command(subcommand)]
        cmd: DatasetCmd,
    },
    /// What files or folders are (06 M6-10): a session of which harness, rows of a dataset (and
    /// which preset), a folder of sessions, or 未识别 (read as records). Reads only.
    Sniff { paths: Vec<PathBuf> },
    /// Themes (06 M6-12): `list` the built-in ones and yours (`<config>/themes/*.json`), `use`
    /// one (or `system` to follow the system), `check` a file at true colour and 256 colours.
    Theme {
        #[command(subcommand)]
        cmd: Option<ThemeCmd>,
    },
    /// The LLM features (off by default): settings, the key, what a question would send, asking.
    Llm {
        #[command(subcommand)]
        cmd: Option<LlmCmd>,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Judge columns (判定列): a yes-or-no question for many trajectories, tried on labelled
    /// ones first, then run on all.
    Judge {
        #[command(subcommand)]
        cmd: Option<JudgeCmd>,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Labels (标注): list them, add one, the codebook, export and import, the review queue.
    Labels {
        #[command(subcommand)]
        cmd: Option<LabelsCmd>,
        /// Only this code.
        #[arg(long)]
        code: Option<String>,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Serve the terminal app: JSON-RPC 2.0, one message per line, on stdin and stdout.
    Serve {
        #[arg(long)]
        stdio: bool,
        #[arg(long)]
        utc_offset: Option<String>,
        #[arg(long)]
        data: Option<PathBuf>,
        /// The config folder (llm.toml); default `$TSCOPE_CONFIG_DIR` or the usual place.
        #[arg(long)]
        config: Option<PathBuf>,
        /// Where the default session folders are (设置 › 来源); default `$TSCOPE_HOME`, then `$HOME`.
        #[arg(long)]
        home: Option<PathBuf>,
    },
    /// The index for coding agents over MCP (stdio): TQL queries, search, reading
    /// trajectories and steps, comparing two. Read-only unless --allow-label.
    Mcp {
        #[arg(long)]
        data: Option<PathBuf>,
        /// Let the agent add labels (off by default).
        #[arg(long)]
        allow_label: bool,
        /// Show clock times at this offset from UTC. Default: TSCOPE_UTC_OFFSET, else UTC.
        #[arg(long, allow_hyphen_values = true)]
        utc_offset: Option<String>,
        /// Print the guide written for agents and stop.
        #[arg(long)]
        guide: bool,
    },
    /// Other steps in the index that used the same tool on the same path as step TURN.STEP.
    Similar {
        file: PathBuf,
        /// `2.5`: turn 2, step 5.
        step: String,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Two sessions or samples side by side, their steps aligned.
    Compare { left: PathBuf, right: PathBuf },
    /// Run the detector rules on a session or a dataset sample (`hf:<dataset>#<row>`).
    Detect {
        file: PathBuf,
        /// Only print which rules fired (no paths or words from the session).
        #[arg(long)]
        count: bool,
    },
    /// Redact a JSONL file (keys, tokens, passwords, user names in paths, e-mail addresses,
    /// account ids): list what would change (values masked), or write the redacted file.
    Redact {
        file: PathBuf,
        /// Write the redacted file here (never over the file read).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Ids (from the list) not to change, comma separated.
        #[arg(long, value_delimiter = ',')]
        skip: Vec<String>,
        /// Only how many per rule and under which keys (no values at all).
        #[arg(long)]
        counts: bool,
    },
    /// Export a TQL query's result: the table as Parquet or CSV, or the trajectories it names as
    /// TSM JSONL, STS-Format files, or training data (SFT, DPO). Redacted unless --no-redact; --dry-run lists what would be
    /// changed and writes nothing.
    Export {
        tql: String,
        /// parquet, csv, tsm (JSONL, one trajectory a line), sts (a folder, one file each), html
        /// (one trajectory as a page; the query must pick exactly one), sft (one conversation a
        /// line, TRL's chat format) or dpo (the best and the worst sample of each group as a
        /// preference pair). Pick by results, labels or judge columns in the query, e.g.
        /// 'outcomes | where outcome == "pass"'.
        #[arg(long)]
        format: String,
        /// The file (the folder, for sts) to write; must not exist yet.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Change ids from the dry run not to make, comma-separated.
        #[arg(long, value_delimiter = ',')]
        skip: Vec<String>,
        #[arg(long)]
        no_redact: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// One trajectory as a static HTML page: no scripts, nothing loaded from elsewhere. Redacted
    /// unless --no-redact; --dry-run lists what redaction would change and writes nothing.
    Html {
        file: PathBuf,
        /// The page to write; must not exist yet.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Change ids from the dry run not to make, comma-separated.
        #[arg(long, value_delimiter = ',')]
        skip: Vec<String>,
        #[arg(long)]
        no_redact: bool,
        #[arg(long)]
        dry_run: bool,
        /// Show times at this UTC offset ("+08:00"); else TSCOPE_UTC_OFFSET, else UTC.
        #[arg(long)]
        utc_offset: Option<String>,
    },
    /// Counts over the whole index (sessions, turns, tools, tokens, cost, this week).
    Stats {
        /// The 统计 page instead: week or month, by project and day, costliest sessions.
        #[arg(long)]
        page: Option<String>,
        /// With --page: the TQL filter that picks the sessions.
        #[arg(long)]
        tql: Option<String>,
        #[arg(long)]
        utc_offset: Option<String>,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// A TQL query (`| where … | group … | agg …`), or SQL with --sql, over the index: views
    /// trajectories, steps, tool_calls, turns (DuckDB).
    Query {
        tql: Option<String>,
        #[arg(long)]
        sql: Option<String>,
        /// Print the SQL a TQL query compiles to, without running it.
        #[arg(long)]
        explain: bool,
        /// Tab-separated, with a header line, for scripts.
        #[arg(long)]
        tsv: bool,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Per-turn call, segment and round counts as TSV (no content), for scripts/seg-compare.sh.
    SegCounts {
        /// Session files, or directories to search.
        paths: Vec<PathBuf>,
    },
}

#[derive(Subcommand)]
enum ThemeCmd {
    /// The themes there are, the chosen one marked, with what can't be read in each.
    List,
    /// Choose a theme by name for both apps; `system` follows the system again.
    Use { name: String },
    /// What can't be read in a theme file (exit 1 if anything).
    Check { file: PathBuf },
}

#[derive(Subcommand)]
enum LlmCmd {
    On,
    Off,
    /// Which service: `anthropic` (with --model), or `openai` with --url, --model, --context.
    Use {
        kind: String,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        url: Option<String>,
        /// The model's context window in tokens (OpenAI-compatible services).
        #[arg(long, default_value_t = 128_000)]
        context: u64,
        /// Dollars per million input and output tokens, when the service is not one this knows.
        #[arg(long)]
        price_in: Option<f64>,
        #[arg(long)]
        price_out: Option<f64>,
    },
    /// Put the API key in the system keychain (read from stdin), or take it out.
    Key {
        #[arg(long)]
        delete: bool,
    },
    /// What asking QUESTION about FILE would send, to whom, for how much (sends nothing).
    Plan {
        file: PathBuf,
        question: String,
    },
    /// Ask QUESTION about FILE. Shows what will be sent and asks first, unless --yes.
    Ask {
        file: PathBuf,
        question: String,
        #[arg(long)]
        yes: bool,
    },
    /// Forget the cached answers.
    ClearCache,
}

#[derive(Subcommand)]
enum LabelsCmd {
    /// Put a label on a trajectory, or on one of its steps.
    Add {
        file: PathBuf,
        code: String,
        /// `2.5`: turn 2, step 5; without it the whole trajectory.
        #[arg(long)]
        step: Option<String>,
        #[arg(long, default_value = "")]
        note: String,
    },
    /// The codes and their keys in the reader.
    Codebook,
    /// Everything (codebook and labels) as JSON Lines, to a file or stdout (`-`).
    Export { file: PathBuf },
    /// Read what export wrote: its codebook replaces this one, its labels are added.
    Import { file: PathBuf },
    /// How two people's labels agree (each exported with `export`): per code, on the
    /// trajectories both labelled — share agreeing and Cohen's kappa.
    Agree { a: PathBuf, b: PathBuf },
    /// What still needs a label: the trajectories a TQL query picks (it must give `path`)
    /// that carry none yet.
    Queue {
        tql: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
}

#[derive(Subcommand)]
enum JudgeCmd {
    /// A new judge: its name, its question, and the whole-trajectory label codes that mean
    /// 是 and 否 (the trial runs on the trajectories labelled with them).
    New {
        name: String,
        question: String,
        #[arg(long)]
        yes_code: String,
        #[arg(long)]
        no_code: String,
    },
    /// The judges and how their trials went.
    List,
    /// One judge: its trial, and its trial set side by side with people's labels.
    Show { name: String },
    /// Run it on the labelled trajectories and compare (sends; asks first).
    Try {
        name: String,
        /// Send without asking.
        #[arg(long)]
        yes: bool,
    },
    /// Run it on the column's dataset (as 对全部运行 on the page), on everything with --all, or
    /// on what a query picks (it must give traj_id and path); only after a trial passed with
    /// this model. Sends; asks first.
    Run {
        name: String,
        #[arg(conflicts_with = "all")]
        tql: Option<String>,
        /// Every session and every dataset's samples, not only the column's dataset.
        #[arg(long)]
        all: bool,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long)]
        yes: bool,
    },
    /// Delete a judge and its answers.
    Remove { name: String },
}

#[derive(Subcommand)]
enum DatasetCmd {
    Add {
        /// A file, or a folder of them (an RL dump: `completions/`, `{step}.jsonl` …).
        file: PathBuf,
        /// A preset's name (`nebius/SWE-agent-trajectories`, or only `SWE-agent-trajectories`).
        /// Default: the one whose columns the rows have.
        #[arg(long)]
        preset: Option<String>,
        /// A mapping file (TOML, like the presets) to use instead of a preset.
        #[arg(long, conflicts_with = "preset")]
        mapping: Option<PathBuf>,
        /// The dataset's name. Default: the preset's.
        #[arg(long)]
        name: Option<String>,
        /// Endings (`exit_status` values, exactly as the rows write them, comma-separated) that
        /// are problems of the environment, not the agent's: counted apart, not as failures.
        #[arg(long, value_delimiter = ',')]
        infra: Vec<String>,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    List {
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// The 数据集 page as text: every dataset, and the one named in full.
    Show {
        name: Option<String>,
        #[arg(long)]
        utc_offset: Option<String>,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Take a dataset out of the index (the files it came from stay).
    Remove {
        name: String,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// A dataset's tasks: samples, passed, average steps, how they ended.
    Tasks {
        name: String,
        /// all, mixed, passed, failed, unevaluated
        #[arg(long, default_value = "all")]
        tab: String,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// One task's samples side by side, and where they part.
    Group {
        name: String,
        task: String,
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Look at a few rows before importing: of a file here, or of a dataset on the Hub
    /// (`org/name`, read with HTTP Range requests, nothing downloaded or imported), and what
    /// the preset (or `--mapping`) makes of them: task, group, step, reward, steps.
    Peek {
        /// A file here, or `org/name` on the Hub.
        source: String,
        #[arg(long, default_value_t = 5)]
        rows: usize,
        #[arg(long)]
        preset: Option<String>,
        #[arg(long, conflicts_with = "preset")]
        mapping: Option<PathBuf>,
        #[arg(long, default_value = "main")]
        revision: String,
        /// The most a Hub preview may read, in MB.
        #[arg(long, default_value_t = 8)]
        cap_mb: u64,
    },
    /// Download a dataset from the Hugging Face Hub (`org/name`), import and index it. Asks
    /// before downloading; a broken download goes on where it stopped when run again.
    Get {
        dataset: String,
        #[arg(long, default_value = "main")]
        revision: String,
        #[arg(long)]
        preset: Option<String>,
        /// Do not ask before downloading.
        #[arg(long)]
        yes: bool,
        /// Only list the data files and their sizes.
        #[arg(long)]
        list: bool,
        #[arg(long)]
        data: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("tscope: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.cmd {
        Cmd::Read {
            file,
            dump: _,
            turn,
            expand,
            flat,
            open: opened,
            close,
            select,
            utc_offset,
            json,
            outline,
            tab,
        } => {
            // hf:<dataset>#<row>[#<sample>]: a dataset sample in the index.
            let file = match file.to_str().filter(|f| f.starts_with("hf:")) {
                Some(loc) => {
                    let data = tscope_service::index::default_root().context("找不到索引的目录")?;
                    tscope_service::datasets::locate(&data, loc)
                        .with_context(|| format!("索引里没有 {loc}（先 tscope dataset add 或 get）"))?
                }
                None => file,
            };
            let t = open(&file).with_context(|| format!("读不了 {}", file.display()))?;
            let labels = tscope_service::index::default_root().and_then(|d| tscope_service::outcome::labels_at(&d));
            let o = tscope_service::outcome::of(&t, labels.as_ref());
            let card = tscope_service::sample::card(&t, &tscope_service::sample::siblings(&file), &o);
            let offset = utc_offset.or_else(|| std::env::var("TSCOPE_UTC_OFFSET").ok());
            let tz_offset_min = match offset {
                Some(s) => parse_offset(&s).with_context(|| format!("时区偏移要写成 +08:00 这样，不是 {s}"))?,
                None => 0,
            };
            let mut opts = ReaderOpts { subagent: is_subagent_path(&file), tz_offset_min, ..Default::default() };
            opts.flat_turns.extend(flat);
            opts.expand.extend(opened.into_iter().map(|id| (id, true)));
            opts.expand.extend(close.into_iter().map(|id| (id, false)));
            if let Some(sel) = select {
                let (a, b) = sel.split_once('.').context("--select 要写成 回合.步，比如 2.5")?;
                opts.selected = Some((a.parse()?, b.parse()?));
            }
            if outline {
                let nav = tscope_service::nav::ReaderNav::new(t, opts.subagent, opts.tz_offset_min);
                print!("{}", tscope_service::dump::dump_outline(&nav.outline()));
                return Ok(ExitCode::SUCCESS);
            }
            let m = build(&t, &Rules::builtin(), &opts);
            match tab.as_str() {
                "convo" => {}
                "overview" => {
                    let o = tscope_service::overview::build(&m, &t);
                    if json {
                        println!("{}", serde_json::to_string_pretty(&o)?);
                    } else {
                        print!("{}", tscope_service::overview::dump(&o));
                    }
                    return Ok(ExitCode::SUCCESS);
                }
                "changes" => {
                    print!("{}", tscope_service::changes::dump(&tscope_service::changes::changes(&m, &t)));
                    return Ok(ExitCode::SUCCESS);
                }
                "timeline" => {
                    let tl = tscope_service::lanes::timeline(&m, &t, 960.0);
                    if json {
                        println!("{}", serde_json::to_string_pretty(&tl)?);
                    } else {
                        print!("{}", tscope_service::lanes::dump(&tl, 96));
                    }
                    return Ok(ExitCode::SUCCESS);
                }
                other => anyhow::bail!("没有 {other} 这一页（有 convo、overview、changes、timeline）"),
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&m)?);
            } else {
                let o = DumpOpts { expand_all: expand.as_deref() == Some("all"), turn };
                if let Some(c) = &card {
                    print!("{}", tscope_service::sample::dump(c));
                }
                print!("{}", dump(&m, o));
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Check { root } => check(&root),
        Cmd::Index { claude, codex, pi, data } => index(claude, codex, pi, data),
        Cmd::Home { limit, utc_offset, data } => {
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            let tz = match utc_offset.or_else(|| std::env::var("TSCOPE_UTC_OFFSET").ok()) {
                Some(o) => parse_offset(&o).with_context(|| format!("看不懂时区偏移 {o}"))?,
                None => 0,
            };
            let now = tscope_service::home::now_ms();
            let h = tscope_service::home::home(&data, now, limit, tz)
                .with_context(|| format!("{} 里没有能用的索引，先运行 tscope index", data.display()))?;
            print!("{}", tscope_service::home::dump(&h));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Search { query, count, utc_offset, data } => {
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            let offset = utc_offset.or_else(|| std::env::var("TSCOPE_UTC_OFFSET").ok());
            let tz = match offset {
                Some(o) => parse_offset(&o).with_context(|| format!("看不懂时区偏移 {o}"))?,
                None => 0,
            };
            let mut store = tscope_service::index::open_store_reader(&data)
                .with_context(|| format!("{} 里没有能用的索引，先运行 tscope index", data.display()))?;
            let start = std::time::Instant::now();
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
            let result = tscope_service::find::search(&mut store, &query, now, tz)?;
            let ms = start.elapsed().as_millis();
            let found = &result.sessions;
            if count {
                let cut = if result.cut() { "（会话只列出最相关的命中所在的）" } else { "" };
                println!("会话 {}，命中 {}，{ms} ms{cut}", found.len(), result.total);
                return Ok(ExitCode::SUCCESS);
            }
            for s in found {
                let r = &s.session;
                println!("{}  {} · {} · {}", r.title, r.harness, r.project, r.when);
                println!("  {}", r.path);
                for h in &s.hits {
                    println!("    {}  {}", h.label, h.excerpt);
                }
                if s.more > 0 {
                    println!("    还有 {} 处", s.more);
                }
            }
            if found.is_empty() {
                println!("没有找到“{query}”");
            }
            Ok(if found.is_empty() { ExitCode::FAILURE } else { ExitCode::SUCCESS })
        }
        Cmd::Dataset { cmd: DatasetCmd::Peek { source, rows, preset, mapping, revision, cap_mb } } => {
            use tscope_service::datasets as ds;
            use tscope_service::remote::{Hub, size_text};
            let local = std::path::Path::new(&source);
            let (got, columns) = if local.exists() {
                let file = ds::files_in(local)?.remove(0);
                let mut got = Vec::new();
                ds::for_each_row(&file, &mut |r| {
                    if got.len() < rows {
                        got.push(r);
                    }
                    Ok(())
                })?;
                println!("{}：前 {} 行", file.display(), got.len());
                let mut cols: Vec<String> = Vec::new();
                for r in &got {
                    for k in r.as_object().into_iter().flat_map(|o| o.keys()) {
                        if !cols.contains(k) {
                            cols.push(k.clone());
                        }
                    }
                }
                (got, cols)
            } else {
                let p = Hub::from_env().peek(&source, &revision, rows, cap_mb * 1_000_000)?;
                println!(
                    "{}@{}：{} 个数据文件共 {}；读了 {} 的前 {} 行，取了 {}（没有下载，没有导入）",
                    p.dataset,
                    &p.sha[..p.sha.len().min(8)],
                    p.manifest.files.len(),
                    size_text(p.manifest.bytes()),
                    p.file.path,
                    p.rows.len(),
                    size_text(p.fetched)
                );
                (p.rows, p.columns)
            };
            println!("列：{}", columns.join("、"));
            let m = match (preset, mapping) {
                (Some(p), _) => ds::preset_named(&p)?,
                (_, Some(f)) => ds::read_mapping(&f)?,
                _ => match got
                    .first()
                    .and_then(|r| ds::sniff(&ds::presets(tscope_service::sources::config_root().as_deref()), r))
                {
                    Some(m) => m,
                    None => {
                        println!("没有一个预设的列都在这些行里：用 --preset 或 --mapping 指定");
                        return Ok(ExitCode::from(1));
                    }
                },
            };
            let pv = ds::preview(&got, &m);
            println!("映射：{}", m.name);
            let n = pv.trajectories.len();
            let found: Vec<String> = ds::PREVIEW_FIELDS
                .iter()
                .zip(&pv.found)
                .map(|((_, label), (_, k))| format!("{label} {k}/{n}"))
                .collect();
            println!("{} 行 → {n} 条轨迹；取到：{}", pv.rows, found.join("，"));
            for t in &pv.trajectories {
                let sample = t.sample.map(|s| format!("#{s}")).unwrap_or_default();
                println!(
                    "  行 {}{sample}  题目 {}  组 {}  步 {}  奖励 {}  {} 步（{} 次调用）  {}",
                    t.row,
                    t.task.as_deref().unwrap_or("—"),
                    t.group.as_deref().unwrap_or("—"),
                    t.step.map_or("—".into(), |s| s.to_string()),
                    t.reward.map_or("—".into(), |r| format!("{r}")),
                    t.events,
                    t.calls,
                    t.first
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Dataset { cmd: DatasetCmd::Add { file, preset, mapping, name, infra, data } } => {
            let data =
                data.or_else(tscope_service::index::default_root).context("找不到放索引的目录，用 --data 指定")?;
            let files = tscope_service::datasets::files_in(&file)?;
            let d = match mapping {
                Some(m) => {
                    let m = tscope_service::datasets::read_mapping(&m)?;
                    tscope_service::datasets::import_mapped(&data, &files, Some(m), name.as_deref(), &infra)?
                }
                None => {
                    tscope_service::datasets::import_with(&data, &files, preset.as_deref(), name.as_deref(), &infra)?
                }
            };
            println!("{}：{} 行，{} 条轨迹（预设 {}）", d.name, d.rows, d.trajectories, d.preset);
            if d.empty > 0 {
                println!("其中 {} 行没有轨迹（没有 trace 的 episode）", d.empty);
            }
            let mut store = tscope_service::index::open_store(&data)?;
            let scan = tscope_service::index::scan(&tscope_service::datasets::source(&data));
            let r = tscope_service::index::index_scan(&mut store, &scan, &mut |_| {})?;
            print_report(&r);
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Dataset { cmd: DatasetCmd::Get { dataset, revision, preset, yes, list, data } } => {
            use tscope_service::remote::{Got, Hub, size_text};
            let data =
                data.or_else(tscope_service::index::default_root).context("找不到放索引的目录，用 --data 指定")?;
            let mapping = preset.as_deref().map(tscope_service::datasets::preset_named).transpose()?;
            let hub = Hub::from_env();
            if list {
                let m = hub.manifest(&dataset, &revision)?;
                for f in &m.files {
                    println!("{:>10}  {}", size_text(f.size), f.path);
                }
                println!("{} 个数据文件，共 {}", m.files.len(), size_text(m.bytes()));
                return Ok(ExitCode::SUCCESS);
            }
            let mut agree = |m: &tscope_service::remote::Manifest, missing: u64| {
                println!(
                    "{}：{} 个数据文件，共 {}，还要下载 {}",
                    m.dataset,
                    m.files.len(),
                    size_text(m.bytes()),
                    size_text(missing)
                );
                if yes {
                    return true;
                }
                print!("下载吗？[y/N] ");
                let _ = std::io::Write::flush(&mut std::io::stdout());
                let mut line = String::new();
                std::io::stdin().read_line(&mut line).is_ok() && matches!(line.trim(), "y" | "Y" | "yes")
            };
            let mut last = std::time::Instant::now();
            let mut progress = |path: &str, have: u64, size: u64| {
                if last.elapsed() > std::time::Duration::from_millis(500) || have == size {
                    eprint!("\r{path}：{} / {}    ", size_text(have), size_text(size));
                    last = std::time::Instant::now();
                }
            };
            match tscope_service::remote::get(&data, &hub, &dataset, &revision, mapping, &mut agree, &mut progress)? {
                Got::Declined => {
                    println!("没有下载");
                    return Ok(ExitCode::FAILURE);
                }
                Got::Ready { files, bytes, offline, imported, .. } => {
                    eprintln!();
                    let how = if offline { "（连不上 Hub，用的是已下载的文件）" } else { "" };
                    println!("{files} 个文件，共 {} 都在本地{how}", size_text(bytes));
                    if let Some(d) = imported {
                        println!("导入：{} 行，{} 条轨迹（预设 {}）", d.rows, d.trajectories, d.preset);
                    }
                }
            }
            let mut store = tscope_service::index::open_store(&data)?;
            let scan = tscope_service::index::scan(&tscope_service::datasets::source(&data));
            print_report(&tscope_service::index::index_scan(&mut store, &scan, &mut |_| {})?);
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Dataset { cmd: DatasetCmd::Tasks { name, tab, data } } => {
            use tscope_service::tasks::Verdict;
            let tab = match tab.as_str() {
                "all" => Verdict::All,
                "mixed" => Verdict::Mixed,
                "passed" => Verdict::AllPassed,
                "failed" => Verdict::AllFailed,
                "unevaluated" => Verdict::NotEvaluated,
                other => anyhow::bail!("没有 {other} 这个筛选（all、mixed、passed、failed、unevaluated）"),
            };
            let data =
                data.or_else(tscope_service::index::default_root).context("找不到放索引的目录，用 --data 指定")?;
            let store = tscope_service::index::open_store_reader(&data)?;
            let q = tscope_query::Query::open(&store)?;
            print!("{}", tscope_service::tasks::dump(&tscope_service::tasks::tasks(&q, &name, tab)?, tab));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Dataset { cmd: DatasetCmd::Group { name, task, data } } => {
            let data =
                data.or_else(tscope_service::index::default_root).context("找不到放索引的目录，用 --data 指定")?;
            print!("{}", tscope_service::group::dump(&tscope_service::group::group_at(&data, &name, &task)?));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Dataset { cmd: DatasetCmd::Show { name, utc_offset, data } } => {
            let data =
                data.or_else(tscope_service::index::default_root).context("找不到放索引的目录，用 --data 指定")?;
            let tz = match utc_offset.or_else(|| std::env::var("TSCOPE_UTC_OFFSET").ok()) {
                Some(o) => parse_offset(&o).with_context(|| format!("看不懂时区偏移 {o}"))?,
                None => 0,
            };
            let (config, home) = (tscope_service::sources::config_root(), std::env::var_os("HOME").map(PathBuf::from));
            let now = tscope_service::home::now_ms();
            let cards = tscope_service::dataset_view::cards(&data, config.as_deref(), now, tz)?;
            let page = name
                .map(|n| tscope_service::dataset_view::page(&data, &n, config.as_deref(), home.as_deref(), now, tz))
                .transpose()?;
            print!("{}", tscope_service::dataset_view::dump(&cards, page.as_ref()));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Dataset { cmd: DatasetCmd::Remove { name, data } } => {
            let data =
                data.or_else(tscope_service::index::default_root).context("找不到放索引的目录，用 --data 指定")?;
            tscope_service::datasets::remove(&data, &name)?;
            println!("移除了 {name}（只删了索引里的，原来的文件没动）");
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Dataset { cmd: DatasetCmd::List { data } } => {
            println!("预设：");
            for m in tscope_adapters::hf::presets() {
                println!("  {}（{:?}）", m.name, m.steps.shape);
            }
            let data =
                data.or_else(tscope_service::index::default_root).context("找不到放索引的目录，用 --data 指定")?;
            let root = tscope_service::datasets::root(&data);
            let mut names: Vec<String> = std::fs::read_dir(&root)
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| e.path().join("dataset.toml").is_file())
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            println!(
                "已导入（{}）：{}",
                root.display(),
                if names.is_empty() { "没有".to_string() } else { names.join("、") }
            );
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Stats { page, tql, utc_offset, data } => {
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            if let Some(span) = page {
                use tscope_service::stats::Span;
                let span = match span.as_str() {
                    "week" => Span::Week,
                    "month" => Span::Month,
                    other => anyhow::bail!("--page 是 week 或 month，不是 {other}"),
                };
                let tz = match utc_offset.or_else(|| std::env::var("TSCOPE_UTC_OFFSET").ok()) {
                    Some(o) => parse_offset(&o).with_context(|| format!("看不懂时区偏移 {o}"))?,
                    None => 0,
                };
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
                let p = tscope_service::stats::page_at(&data, now, span, tql.as_deref(), tz)?;
                print!("{}", tscope_service::stats::page_dump(&p));
                return Ok(ExitCode::SUCCESS);
            }
            let store = tscope_service::index::open_store_reader(&data)
                .with_context(|| format!("{} 里没有能用的索引，先运行 tscope index", data.display()))?;
            let q = tscope_query::Query::open_loaded(&store)?;
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
            print!("{}", tscope_service::stats::dump(&tscope_service::stats::stats(&q, now)?));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Sniff { paths } => {
            let config = tscope_service::sources::config_root();
            for p in &paths {
                println!("{}\t{}", p.display(), tscope_service::sniff::sniff(p, config.as_deref()).label());
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Theme { cmd } => {
            use tscope_service::theme;
            let config = tscope_service::sources::config_root();
            match cmd.unwrap_or(ThemeCmd::List) {
                ThemeCmd::List => {
                    let (chosen, missing) = theme::chosen(config.as_deref());
                    let mark = |t: &theme::Theme| chosen.as_ref().is_some_and(|c| c.name == t.name && c.path == t.path);
                    let system = if chosen.is_none() { "＊" } else { "  " };
                    println!("{system}跟随系统（桌面版按系统的浅色或深色，终端版用终端自己的颜色）");
                    for t in theme::builtin() {
                        let tail = t.alias.as_deref().map(|a| format!("（{a}）")).unwrap_or_default();
                        println!("{}{}{tail}", if mark(&t) { "＊" } else { "  " }, t.name);
                    }
                    if let Some(c) = &config {
                        for r in theme::user_themes(c) {
                            match r {
                                Ok(t) => {
                                    let p = theme::problems(&t);
                                    let file = t.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                                    println!("{}{}  {file}", if mark(&t) { "＊" } else { "  " }, t.name);
                                    for n in t.notes.iter().chain(&p) {
                                        println!("      {n}");
                                    }
                                }
                                Err((p, e)) => println!("  （读不了）{}：{e}", p.display()),
                            }
                        }
                    }
                    if let Some(m) = missing {
                        println!("{m}");
                    }
                    if std::env::var_os("TSCOPE_THEME").is_some() {
                        println!("（现在用的是环境变量 TSCOPE_THEME 选的）");
                    }
                    Ok(ExitCode::SUCCESS)
                }
                ThemeCmd::Use { name } => {
                    let config = config.context("找不到配置目录")?;
                    theme::choose(&config, Some(&name))?;
                    match theme::find(Some(&config), &name) {
                        Some(t) => {
                            println!("两边都用 {}，下次打开时生效", t.name);
                            for n in theme::problems(&t) {
                                println!("  {n}");
                            }
                        }
                        None => println!("跟随系统，下次打开时生效"),
                    }
                    Ok(ExitCode::SUCCESS)
                }
                ThemeCmd::Check { file } => {
                    let text = std::fs::read_to_string(&file).with_context(|| format!("读不了 {}", file.display()))?;
                    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let t = theme::parse(&text, &stem)?;
                    let p = theme::problems(&t);
                    for n in t.notes.iter().chain(&p) {
                        println!("{n}");
                    }
                    if t.notes.is_empty() && p.is_empty() {
                        println!("{}：真彩和 256 色下都看得清", t.name);
                        Ok(ExitCode::SUCCESS)
                    } else {
                        Ok(ExitCode::from(1))
                    }
                }
            }
        }
        Cmd::Llm { cmd, data } => {
            use tscope_service::llm::{Keys, Settings, SystemKeys};
            let config = tscope_service::sources::config_root().context("找不到配置目录")?;
            let mut st = Settings::load(&config)?;
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
            let read = |file: &Path| -> Result<Trajectory> {
                let file = match file.to_str().filter(|f| f.starts_with("hf:")) {
                    Some(loc) => {
                        tscope_service::datasets::locate(&data, loc).with_context(|| format!("索引里没有 {loc}"))?
                    }
                    None => file.to_path_buf(),
                };
                open(&file).with_context(|| format!("读不了 {}", file.display()))
            };
            let manifest = |m: &tscope_analysis::llm::Manifest| {
                println!("{}", m.summary());
                for (i, c) in m.chunks.iter().enumerate() {
                    let rounds = c.rounds.map_or(String::new(), |r| format!(" 第 {}–{} 轮", r.0, r.1));
                    println!(
                        "  请求 {}：第 {}–{} 回合{rounds}，事件 #{}–#{}（{} 个），约 {} token",
                        i + 1,
                        c.turns.0,
                        c.turns.1,
                        c.first_seq,
                        c.last_seq,
                        c.events,
                        c.tokens
                    );
                }
                if m.combine {
                    println!("  最后一次请求把各段的结论合起来");
                }
                for (turn, round, n) in &m.too_big {
                    println!("  放不进：第 {turn} 回合第 {round} 轮约 {n} token");
                }
            };
            match cmd {
                None => {
                    let p = &st.provider;
                    println!("{}", if st.enabled { "已打开" } else { "没有打开（tscope llm on）" });
                    println!("服务 {:?} {}，模型 {}，上下文 {} token", p.kind, p.base_url, p.model, p.context_tokens);
                    let price = match (p.price_in, p.price_out) {
                        (Some(i), Some(o)) => format!("${i} / ${o} 每百万 token（输入 / 输出）"),
                        _ => "价格未知".into(),
                    };
                    println!(
                        "{price}；{}",
                        if st.confirm_first {
                            "第一次在一个项目里用时先确认"
                        } else {
                            "发送前不确认"
                        }
                    );
                    println!("API key：{}", if st.key_set { "存在系统钥匙串里" } else { "还没有（tscope llm key）" });
                }
                Some(LlmCmd::On | LlmCmd::Off) => {
                    st.enabled = matches!(cmd, Some(LlmCmd::On));
                    st.save(&config)?;
                    println!("{}", if st.enabled { "打开了" } else { "关掉了" });
                }
                Some(LlmCmd::Use { kind, model, url, context, price_in, price_out }) => {
                    let mut p = match kind.as_str() {
                        "anthropic" => {
                            let mut p = tscope_analysis::llm::Provider::anthropic(
                                model.as_deref().unwrap_or(tscope_analysis::llm::DEFAULT_MODEL),
                            );
                            if let Some(u) = url {
                                // Through a proxy: fallbacks are a Claude API parameter.
                                p.base_url = u;
                                p.fallbacks = false;
                            }
                            p
                        }
                        "openai" => tscope_analysis::llm::Provider::openai(
                            &url.context("openai 要 --url（比如 http://localhost:8000/v1）")?,
                            &model.context("openai 要 --model")?,
                            context,
                        ),
                        other => anyhow::bail!("没有 {other}（anthropic 或 openai）"),
                    };
                    if price_in.is_some() {
                        p.price_in = price_in;
                    }
                    if price_out.is_some() {
                        p.price_out = price_out;
                    }
                    let moved = st.set_provider(p);
                    st.save(&config)?;
                    if moved {
                        println!("好了。换了服务或地址：key 要重新给（tscope llm key），各个项目发送前会再问一次");
                    } else {
                        println!("好了");
                    }
                }
                Some(LlmCmd::Key { delete }) => {
                    if delete {
                        SystemKeys.delete(&st.key_name())?;
                        st.forget_key();
                        st.save(&config)?;
                        println!("删掉了");
                    } else {
                        let mut key = String::new();
                        std::io::stdin().read_line(&mut key)?;
                        let key = key.trim();
                        anyhow::ensure!(!key.is_empty(), "没有读到 key（从标准输入给）");
                        st.set_key(&SystemKeys, key)?;
                        st.save(&config)?;
                        println!("存进了系统钥匙串");
                    }
                }
                Some(LlmCmd::Plan { file, question }) => {
                    manifest(&tscope_service::llm::plan(&st, &read(&file)?, &question).manifest);
                }
                Some(LlmCmd::Ask { file, question, yes }) => {
                    let t = read(&file)?;
                    let place = tscope_service::llm::place_of(&t);
                    if st.must_confirm(&place) && !yes {
                        manifest(&tscope_service::llm::plan(&st, &t, &question).manifest);
                        print!("发送？[y/N] ");
                        std::io::stdout().flush()?;
                        let mut a = String::new();
                        std::io::stdin().read_line(&mut a)?;
                        if !a.trim().eq_ignore_ascii_case("y") {
                            println!("没有发送");
                            return Ok(ExitCode::SUCCESS);
                        }
                    }
                    let http = tscope_analysis::llm::UreqHttp::default();
                    let a = tscope_service::llm::ask(&http, &st, &SystemKeys, &data, &t, &question, now)?;
                    print!("{}", tscope_service::llm::dump(&a));
                }
                Some(LlmCmd::ClearCache) => {
                    tscope_analysis::llm::Cache::open(&tscope_service::llm::cache_path(&data))?.clear()?;
                    println!("清掉了");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Judge { cmd, data } => {
            use tscope_service::judge::{self, Purpose};
            use tscope_service::llm::{Settings, SystemKeys};
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            let config = tscope_service::sources::config_root().context("找不到配置目录")?;
            let batch = |name: &str,
                         purpose: Purpose,
                         tql: Option<String>,
                         all: bool,
                         limit: Option<usize>,
                         yes: bool|
             -> Result<()> {
                let st = Settings::load(&config)?;
                if !st.enabled {
                    anyhow::bail!("LLM 功能没有打开（tscope llm on）");
                }
                let j = judge::get(&data, name)?;
                let targets = match purpose {
                    Purpose::Trial => judge::trial_targets(&data, &j)?,
                    Purpose::All if tql.is_some() || all => {
                        judge::all_targets(&data, tql.as_deref().unwrap_or(judge::ALL), limit)?
                    }
                    Purpose::All => {
                        let (scope, mut t) = judge::column_targets(&data, &j)?;
                        t.truncate(limit.unwrap_or(usize::MAX));
                        let what = scope.map_or("本机的会话".to_string(), |d| format!("数据集 {d} "));
                        eprintln!("只对这一列的{what}运行（{} 条）；要对全部，加 --all", t.len());
                        t
                    }
                };
                let p = judge::plan(&st, &data, &j, purpose, &targets)?;
                println!("{}", p.summary());
                if p.requests == 0 && p.done + p.skipped == p.targets {
                    println!("没有要发送的");
                } else if !yes {
                    // A batch is always shown first, whatever 发送前先给我看 says.
                    print!("发送？[y/N] ");
                    std::io::stdout().flush()?;
                    let mut a = String::new();
                    std::io::stdin().read_line(&mut a)?;
                    if !a.trim().eq_ignore_ascii_case("y") {
                        println!("没有发送");
                        return Ok(());
                    }
                }
                let http = tscope_analysis::llm::UreqHttp::default();
                let stop = std::sync::atomic::AtomicBool::new(false);
                let d = judge::run(
                    &http,
                    &SystemKeys,
                    &st,
                    &data,
                    &j,
                    purpose,
                    &targets,
                    &|a, b| eprint!("\r{a} / {b}"),
                    &stop,
                )?;
                eprintln!();
                println!(
                    "有回答 {} 条，没判定 {} 条；这次发了 {} 条，花了约 ${:.2}",
                    d.answered, d.undecided, d.sent, d.cost
                );
                if let Some(s) = &d.stopped {
                    println!("{s}");
                }
                print!("{}", judge::dump(&data, &judge::get(&data, name)?)?);
                Ok(())
            };
            match cmd {
                None | Some(JudgeCmd::List) => {
                    let all = tscope_store::judges::Judges::read(&data)?.list()?;
                    for j in &all {
                        print!("{}", judge::dump(&data, j)?);
                    }
                    println!("共 {} 列", all.len());
                }
                Some(JudgeCmd::New { name, question, yes_code, no_code }) => {
                    judge::new(&data, &name, &question, &yes_code, &no_code)?;
                    println!("加好了；先试跑：tscope judge try {name}");
                }
                Some(JudgeCmd::Show { name }) => {
                    let j = judge::get(&data, &name)?;
                    print!("{}", judge::dump(&data, &j)?);
                    let model = judge::calibration(&j).map_or_else(
                        || Settings::load(&config).map(|s| s.provider.model).unwrap_or_default(),
                        |c| c.model,
                    );
                    let yn = |h: Option<bool>| match h {
                        Some(true) => "是",
                        Some(false) => "否",
                        None => "",
                    };
                    for r in judge::trial_rows(&data, &j, &model)? {
                        let agree = match r.agree {
                            Some(true) => "一致",
                            Some(false) => "不一致",
                            None => "",
                        };
                        let seqs = if r.seqs.is_empty() {
                            String::new()
                        } else {
                            format!(" #{}", r.seqs.iter().map(u32::to_string).collect::<Vec<_>>().join(" #"))
                        };
                        println!("  人工 {}  模型 {}{seqs}  {agree}  {}", yn(r.human), r.answer, r.path);
                    }
                }
                Some(JudgeCmd::Try { name, yes }) => batch(&name, Purpose::Trial, None, false, None, yes)?,
                Some(JudgeCmd::Run { name, tql, all, limit, yes }) => batch(&name, Purpose::All, tql, all, limit, yes)?,
                Some(JudgeCmd::Remove { name }) => {
                    if tscope_store::judges::Judges::open(&data)?.remove(&name)? {
                        println!("删掉了");
                    } else {
                        anyhow::bail!("没有叫 {name} 的判定列");
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Labels { cmd: Some(LabelsCmd::Agree { a, b }), .. } => {
            use tscope_service::labels::{agree, dump_agreement, read_export};
            let read = |p: &PathBuf| {
                std::fs::read_to_string(p).with_context(|| format!("读不了 {}", p.display())).and_then(|t| {
                    read_export(&t).with_context(|| format!("{} 不是 tscope labels export 写的", p.display()))
                })
            };
            let ((la, mut cb), (lb, cb_b)) = (read(&a)?, read(&b)?);
            if cb.is_empty() {
                cb = cb_b;
            }
            if cb.is_empty() {
                cb = tscope_store::labels::default_codebook();
            }
            print!("{}", dump_agreement(&agree(&la, &lb, &cb), &cb));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Labels { cmd, code, data } => {
            use tscope_store::labels::Labels;
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            // Only `add` and `import` make the labels file; reading it does not.
            let writes = matches!(cmd, Some(LabelsCmd::Add { .. } | LabelsCmd::Import { .. }));
            let l = if writes { Labels::open(&data)? } else { Labels::read(&data)? };
            match cmd {
                None => {
                    let all: Vec<_> =
                        l.list(None)?.into_iter().filter(|x| code.as_deref().is_none_or(|c| x.code == c)).collect();
                    print!("{}", tscope_service::labels::dump(&all, &l.codebook()?));
                    println!("共 {} 条", all.len());
                }
                Some(LabelsCmd::Codebook) => print!("{}", tscope_service::labels::dump_codebook(&l.codebook()?)),
                Some(LabelsCmd::Agree { .. }) => unreachable!("handled above"),
                Some(LabelsCmd::Add { file, code, step, note }) => {
                    let t = open(&file).with_context(|| format!("读不了 {}", file.display()))?;
                    let is_note = code == tscope_store::labels::NOTE;
                    if is_note && note.trim().is_empty() {
                        anyhow::bail!("笔记要写 --note");
                    }
                    if !is_note && !l.codebook()?.iter().any(|c| c.code == code) {
                        anyhow::bail!("编码本里没有 {code}（tscope labels codebook 看有哪些）");
                    }
                    let seq = match step {
                        None => None,
                        Some(s) => {
                            let m = build(&t, &Rules::builtin(), &ReaderOpts::default());
                            let (turn, n) = s.split_once('.').context("步要写成 回合.步，比如 2.5")?;
                            let (turn, n): (usize, usize) = (turn.parse()?, n.parse()?);
                            let seq = m
                                .turns
                                .iter()
                                .find(|tv| tv.index == turn)
                                .and_then(|tv| steps_in(tv).into_iter().find(|x| x.n == n).map(|x| x.seq))
                                .context("没有这一步")?;
                            Some(seq)
                        }
                    };
                    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
                    let traj = tscope_service::index::traj_id_of(&t);
                    l.add(&tscope_store::labels::Label { traj, path: t.path.clone(), seq, code, note, at })?;
                    l.snapshot()?;
                    println!("标好了");
                }
                Some(LabelsCmd::Export { file }) => {
                    let text = l.export()?;
                    if file.as_os_str() == "-" {
                        print!("{text}");
                    } else {
                        std::fs::write(&file, text)?;
                        println!("写到了 {}", file.display());
                    }
                }
                Some(LabelsCmd::Import { file }) => {
                    let n = l.import(&std::fs::read_to_string(&file)?)?;
                    println!("读进 {n} 条");
                }
                Some(LabelsCmd::Queue { tql, limit }) => {
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
                    let q = tscope_service::labels::queue(
                        &data,
                        tql.as_deref().unwrap_or(tscope_service::labels::ALL),
                        now,
                    )?;
                    println!("已标 {} / {}，还有 {} 条", q.done, q.total, q.todo.len());
                    for t in q.todo.iter().take(limit) {
                        println!("  {}  {}", t.title, t.path);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Similar { file, step, data } => {
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            let t = open(&file).with_context(|| format!("读不了 {}", file.display()))?;
            let m = build(&t, &Rules::builtin(), &ReaderOpts::default());
            let (turn, n) = step.split_once('.').context("步要写成 回合.步，比如 2.5")?;
            let (turn, n): (usize, usize) = (turn.parse()?, n.parse()?);
            let seq = m
                .turns
                .iter()
                .find(|tv| tv.index == turn)
                .and_then(|tv| tscope_service::reader::steps_in(tv).into_iter().find(|s| s.n == n).map(|s| s.seq))
                .context("没有这一步")?;
            let s = tscope_service::similar::similar(&data, &t, seq, 20)?;
            println!("{}：别处有 {} 步", s.what, s.total);
            for (path, title, at) in &s.found {
                println!("  {title} · {at}\n    {path}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Compare { left, right } => {
            let at = |f: PathBuf| -> Result<PathBuf> {
                match f.to_str().filter(|x| x.starts_with("hf:")) {
                    Some(loc) => {
                        let data = tscope_service::index::default_root().context("找不到索引的目录")?;
                        tscope_service::datasets::locate(&data, loc).with_context(|| format!("索引里没有 {loc}"))
                    }
                    None => Ok(f),
                }
            };
            let c = tscope_service::compare::compare_files(&at(left)?, &at(right)?)?;
            print!("{}", tscope_service::compare::dump(&c));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Redact { file, out, skip, counts } => {
            let red = tscope_service::redact::file(&file, &skip)?;
            let (body, changes) = (red.bytes, red.changes);
            if red.left > 0 {
                eprintln!("有 {} 行不是 UTF-8，原样写回、没有检查", red.left);
            }
            if counts {
                print!("{}", tscope_service::redact::counts(&changes));
            } else {
                print!("{}", tscope_service::redact::dump(&changes));
            }
            if let Some(out) = out {
                let same =
                    |a: &Path, b: &Path| a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(x, y)| x == y);
                if out.exists() && same(&out, &file) {
                    anyhow::bail!("不写回读的那个文件：换一个 --out");
                }
                std::fs::write(&out, body).with_context(|| format!("写不了 {}", out.display()))?;
                println!("写好了 {}", out.display());
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Detect { file, count } => {
            let file = match file.to_str().filter(|f| f.starts_with("hf:")) {
                Some(loc) => {
                    let data = tscope_service::index::default_root().context("找不到索引的目录")?;
                    tscope_service::datasets::locate(&data, loc).with_context(|| format!("索引里没有 {loc}"))?
                }
                None => file,
            };
            let t = open(&file).with_context(|| format!("读不了 {}", file.display()))?;
            let m = build(&t, &Rules::builtin(), &ReaderOpts::default());
            let flags = tscope_service::flags::flags(&m, &t);
            if count {
                let ids: Vec<&str> = flags.iter().map(|f| f.hit.rule).collect();
                println!("{}", if ids.is_empty() { "-".to_string() } else { ids.join(" ") });
            } else {
                print!("{}", tscope_service::flags::dump(&flags));
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Serve { stdio, utc_offset, data, config, home } => {
            anyhow::ensure!(stdio, "现在只有 --stdio");
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            let tz = match utc_offset.or_else(|| std::env::var("TSCOPE_UTC_OFFSET").ok()) {
                Some(o) => parse_offset(&o).with_context(|| format!("看不懂时区偏移 {o}"))?,
                None => 0,
            };
            let mut shell = tscope_service::shell::Shell::new(&data, tz);
            shell.home_dir = home
                .or_else(|| std::env::var_os("TSCOPE_HOME").map(PathBuf::from))
                .or_else(|| std::env::var_os("HOME").map(PathBuf::from));
            let config = config.or_else(tscope_service::sources::config_root);
            let (keymap, warning) = tscope_service::keymap::Keymap::load(config.as_deref());
            shell.keymap = keymap;
            shell.set_keys_config(config.clone());
            if warning.is_some() {
                shell.notice = warning;
            }
            if let Some(config) = config {
                shell.llm = Some(tscope_service::shell::LlmEnv {
                    config,
                    keys: std::sync::Arc::new(tscope_service::llm::SystemKeys),
                    http: std::sync::Arc::new(tscope_analysis::llm::UreqHttp::default()),
                });
            }
            // Nothing indexed yet: build it now and show 第一次打开 meanwhile, as the desktop app.
            let hold = std::env::var("TSCOPE_INDEX_HOLD").ok().and_then(|s| s.parse().ok());
            shell.start_first_open(hold);
            tscope_rpc::serve(&mut shell, std::io::stdin().lock(), std::io::stdout().lock())?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Mcp { data, allow_label, utc_offset, guide } => {
            if guide {
                print!("{}", tscope_service::mcp::guide_text());
                return Ok(ExitCode::SUCCESS);
            }
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            let tz = match utc_offset.or_else(|| std::env::var("TSCOPE_UTC_OFFSET").ok()) {
                Some(o) => parse_offset(&o).with_context(|| format!("看不懂时区偏移 {o}"))?,
                None => 0,
            };
            let mut mcp = tscope_service::mcp::Mcp::open(&data, allow_label, tz)?;
            eprintln!("tscope mcp：{}，{}", data.display(), if allow_label { "可以写标注" } else { "只读" });
            tscope_service::mcp::serve(&mut mcp, std::io::stdin().lock(), std::io::stdout().lock())?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Query { tql, sql, explain, tsv, data } => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
            let sql = match (tql, sql) {
                (Some(t), None) => tscope_query::tql::compile(&t, now)?,
                (None, Some(s)) => s,
                _ => anyhow::bail!("给一个 TQL 查询，或者 --sql 加 SQL，二选一"),
            };
            if explain {
                println!("{sql}");
                return Ok(ExitCode::SUCCESS);
            }
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            let store = tscope_service::index::open_store_reader(&data)
                .with_context(|| format!("{} 里没有能用的索引，先运行 tscope index", data.display()))?;
            let q = tscope_query::Query::open(&store)?;
            let t = q.table(&sql)?;
            print!("{}", if tsv { tsv_text(&t) } else { table_text(&t) });
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Export { tql, format, out, skip, no_redact, dry_run, data } => {
            use tscope_service::export::{Format, Options, check_out, describe, export, protected_dirs};
            let f = Format::parse(&format).context("--format 只认 parquet、csv、tsm、sts、html、sft、dpo")?;
            let data = data.or_else(tscope_service::index::default_root).context("找不到索引的目录，用 --data 指定")?;
            let out = match (out, dry_run) {
                (_, true) => None,
                (Some(o), false) => {
                    check_out(&o, &protected_dirs(&data))?;
                    Some(o)
                }
                (None, false) => anyhow::bail!("给 --out，或者先用 --dry-run 看看会导出什么"),
            };
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as i64;
            let sql = tscope_query::tql::compile(&tql, now)?;
            let store = tscope_service::index::open_store_reader(&data)
                .with_context(|| format!("{} 里没有能用的索引，先运行 tscope index", data.display()))?;
            let q = tscope_query::Query::open(&store)?;
            let tz = std::env::var("TSCOPE_UTC_OFFSET").ok().and_then(|o| parse_offset(&o)).unwrap_or(0);
            let opts = Options { redact: !no_redact, skip, tz_offset_min: tz, labels: Some(data.clone()) };
            let o = export(&q, &sql, f, out.as_deref(), &opts)?;
            print!("{}", describe(&o, f, opts.redact));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Html { file, out, skip, no_redact, dry_run, utc_offset } => {
            use tscope_service::export::{Format, Options, check_out, describe, export_files, protected_dirs};
            let tz = match utc_offset.or_else(|| std::env::var("TSCOPE_UTC_OFFSET").ok()) {
                Some(o) => parse_offset(&o).with_context(|| format!("看不懂时区偏移 {o}"))?,
                None => 0,
            };
            let out = match (out, dry_run) {
                (_, true) => None,
                (Some(o), false) => {
                    let data = tscope_service::index::default_root().unwrap_or_default();
                    check_out(&o, &protected_dirs(&data))?;
                    Some(o)
                }
                (None, false) => anyhow::bail!("给 --out，或者先用 --dry-run 看看脱敏会换掉什么"),
            };
            let opts =
                Options { redact: !no_redact, skip, tz_offset_min: tz, labels: tscope_service::index::default_root() };
            let o = export_files(&[file], Format::Html, out.as_deref(), &opts)?;
            print!("{}", describe(&o, Format::Html, opts.redact));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::SegCounts { paths } => {
            let rules = Rules::builtin();
            println!("file\tturn\tcalls\tsegments\trounds");
            for f in session_files(&paths) {
                let sub = is_subagent_path(&f);
                let t = tscope_service::open(&f)?;
                for (i, c) in turn_counts(&t, &rules, sub).iter().enumerate() {
                    println!("{}\t{}\t{}\t{}\t{}", f.display(), i + 1, c.calls, c.segments, c.rounds);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// "+08:00", "-05:30", "+8", "0" → minutes.
fn parse_offset(s: &str) -> Option<i32> {
    let s = s.trim();
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => (1, s),
    };
    let (h, m) = rest.split_once(':').unwrap_or((rest, "0"));
    let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 14 && m < 60).then_some(sign * (h * 60 + m))
}

fn session_files(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            out.extend(claude_code::discover(p));
        } else {
            out.push(p.clone());
        }
    }
    out
}

/// Count lines straight from the bytes, independently of the adapter: newline bytes, plus a
/// last line that has none.
fn raw_lines(path: &Path) -> std::io::Result<usize> {
    let bytes = tscope_payload::record::read_source(path)?;
    let n = bytes.iter().filter(|&&b| b == b'\n').count();
    Ok(n + usize::from(bytes.last().is_some_and(|&b| b != b'\n')))
}

/// Walk every turn with a fixed key script (open, move, select, raw page, back, flat view,
/// highlights). Counts key presses; a panic is caught and counted. Shows nothing.
fn walk_keys(t: &Trajectory, subagent: bool, presses: &mut usize, panics: &mut usize) {
    let t = t.clone();
    let r = std::panic::catch_unwind(move || {
        let mut nav = tscope_service::nav::ReaderNav::new(t, subagent, 0);
        let mut n = 0usize;
        // A search, walked like the 值得看的地方, then cleared.
        nav.key("/");
        nav.set_query("error");
        for k in "enter n n p escape escape escape".split(' ') {
            nav.key(k);
            let _ = nav.rows();
            n += 1;
        }
        for _ in 0..nav.model.turns.len() {
            for k in "enter j enter c 2 c 9 escape j j o backspace k escape v j enter escape v n p".split(' ') {
                nav.key(k);
                let _ = nav.rows();
                if k == "o" {
                    let _ = nav.raw();
                }
                if k == "enter" {
                    let _ = nav.detail();
                }
                n += 1;
            }
            nav.key("]");
            n += 1;
        }
        n
    });
    match r {
        Ok(n) => *presses += n,
        Err(_) => *panics += 1,
    }
}

/// Enter every subagent a session's steps link to, nested ones too, press a few keys inside,
/// and come back (03 §6.1). Counts entries, and returns that left the reader somewhere else.
/// Shows nothing.
fn walk_subagents(t: &Trajectory, entered: &mut usize, distinct: &mut usize, bad_back: &mut usize, panics: &mut usize) {
    use std::collections::HashSet;
    use tscope_service::nav::ReaderNav;
    fn walk(nav: &mut ReaderNav, n: &mut usize, ids: &mut HashSet<String>, bad: &mut usize) {
        let depth = nav.depth();
        let links: Vec<(String, String)> = nav
            .model
            .turns
            .iter()
            .flat_map(|turn| tscope_service::reader::steps_in(turn))
            .filter_map(|s| s.subagent.clone().map(|id| (id, s.title.clone())))
            .collect();
        for (id, title) in links {
            let before = (nav.turn, nav.rows());
            nav.enter_subagent(&id, &title);
            *n += 1;
            ids.insert(id.clone());
            if nav.depth() != depth + 1 {
                *bad += 1;
                continue;
            }
            // `o` and its Backspace cancel out, so the reader must still be inside.
            for k in "enter j enter o backspace v".split(' ') {
                nav.key(k);
                let _ = nav.rows();
            }
            let _ = nav.detail();
            if nav.depth() != depth + 1 {
                *bad += 1;
            }
            nav.key("v");
            if depth < 4 {
                walk(nav, n, ids, bad);
            }
            nav.key("backspace");
            if nav.depth() != depth || (nav.turn, nav.rows()) != before {
                *bad += 1;
            }
        }
    }
    let t = t.clone();
    let r = std::panic::catch_unwind(move || {
        let mut nav = ReaderNav::new(t, false, 0);
        let (mut n, mut bad, mut ids) = (0usize, 0usize, HashSet::new());
        walk(&mut nav, &mut n, &mut ids, &mut bad);
        (n, ids.len(), bad)
    });
    match r {
        Ok((n, d, b)) => {
            *entered += n;
            *distinct += d;
            *bad_back += b;
        }
        Err(_) => *panics += 1,
    }
}

/// How long the first search of a session takes (reading every tool output back), and how many
/// events match a common word. Shows nothing but numbers.
fn time_search(t: &Trajectory, slowest_ms: &mut f64, total_ms: &mut f64, hits: &mut usize) {
    let mut nav = tscope_service::nav::ReaderNav::new(t.clone(), false, 0);
    let start = std::time::Instant::now();
    nav.set_query("error");
    let ms = start.elapsed().as_secs_f64() * 1e3;
    *slowest_ms = slowest_ms.max(ms);
    *total_ms += ms;
    *hits += nav.hits().0;
}

/// For every tool call: the literal input and output (03 §8 C1) must be slices of their lines
/// and parse back to the decoded values. Counts calls checked and ones that do not. Shows
/// nothing.
fn check_literals(t: &Trajectory, checked: &mut usize, bad: &mut usize) {
    use serde_json::Value;
    let parse = |s: &str| serde_json::from_str::<Value>(s).ok();
    for e in &t.events {
        if !matches!(e.kind, EventKind::ToolCall(_)) {
            continue;
        }
        *checked += 1;
        let Ok(d) = tscope_service::detail::step_detail(t, e.seq, 0) else {
            *bad += 1;
            continue;
        };
        // Every harness writes some input for a call ({} at least): not finding it is wrong.
        let input_ok = if d.input_literal.is_empty() {
            false
        } else {
            let decoded = if d.input_is_string { Some(Value::String(d.input.clone())) } else { parse(&d.input) };
            d.call_line.contains(&d.input_literal)
                && parse(&d.input_literal).is_some()
                && parse(&d.input_literal) == decoded
        };
        let output_ok = match &d.result_line {
            None => d.output_literal.is_empty(),
            Some(line) => {
                !d.output_literal.is_empty()
                    && line.contains(&d.output_literal)
                    && (!d.output_is_string || parse(&d.output_literal) == Some(Value::String(d.output_text.clone())))
            }
        };
        if !(input_ok && output_ok) {
            *bad += 1;
        }
    }
}

#[derive(Default)]
struct ChangeTally {
    files: usize,
    changes: usize,
    from_subagents: usize,
    unread: usize,
    counts_differ: usize,
    cut: usize,
    bad_links: usize,
    applied: usize,
    not_matching: usize,
    undone: usize,
}

/// The 改动 page of a session: hunks read back from the records add up to the line counts the
/// adapters keep, every change links to a step the reader shows, and Claude Code's patches
/// match the file they were made to.
fn check_changes(t: &Trajectory, c: &mut ChangeTally) {
    use tscope_service::changes::{Mark, changes};
    let m = build(t, &Rules::builtin(), &ReaderOpts::default());
    let mut shown = std::collections::HashSet::new();
    for tv in &m.turns {
        shown.extend(steps_in(tv).iter().map(|s| s.seq));
    }
    let ch = changes(&m, t);
    c.unread += ch.unread;
    c.applied += ch.patches_applied;
    c.not_matching += ch.patches_not_matching;
    for f in &ch.files {
        c.files += 1;
        c.undone += f.undone as usize;
        let (mut added, mut removed, mut hidden) = (0, 0, 0);
        for v in &f.changes {
            c.changes += 1;
            c.from_subagents += v.change.by.is_some() as usize;
            c.bad_links += !shown.contains(&v.change.seq) as usize;
            for h in &v.hunks {
                hidden += h.hidden;
                added += h.lines.iter().filter(|(k, _)| *k == Mark::Added).count() as u32;
                removed += h.lines.iter().filter(|(k, _)| *k == Mark::Removed).count() as u32;
            }
        }
        if hidden > 0 {
            c.cut += 1;
        } else if (added, removed) != (f.sum.added, f.sum.removed) {
            c.counts_differ += 1;
        }
    }
}

/// Build the reader for one trajectory, default and all-flat, and check it against the counts.
fn verify_reader(t: &Trajectory, subagent: bool, turns: &mut usize, bad: &mut usize) {
    let rules = Rules::builtin();
    let mut opts = ReaderOpts { subagent, ..Default::default() };
    let (n, b) = verify(t, &rules, &opts);
    *turns += n;
    *bad += b.len();
    opts.flat_turns = (0..=n).collect();
    let (_, b) = verify(t, &rules, &opts);
    *bad += b.len();
    // The index stores turn and step numbers; they must be the ones the reader shows.
    let numbers = numbering(t, subagent, &mut Default::default());
    let m = build(t, &rules, &opts);
    // The overview's time shares add up to the time from the first record to the last, and
    // every row it links to is one the reader shows.
    let (shares, total) = tscope_service::overview::time_shares(t);
    if shares.iter().map(|s| s.ms).sum::<i64>() != total {
        *bad += 1;
    }
    let o = tscope_service::overview::build(&m, t);
    let mut shown = std::collections::HashSet::new();
    for tv in &m.turns {
        shown.extend(tv.prompt_seq);
        shown.extend(steps_in(tv).iter().map(|s| s.seq));
    }
    let links = o.files.iter().map(|f| f.seq).chain(o.asks.iter().filter_map(|a| a.seq));
    *bad += links.filter(|s| !shown.contains(s)).count();
    for turn in &m.turns {
        let wrong_prompt = turn.prompt_seq.is_some_and(|s| numbers[s as usize] != (turn.index as u32, 0));
        let wrong_steps =
            steps_in(turn).iter().filter(|s| numbers[s.seq as usize] != (turn.index as u32, s.n as u32)).count();
        if wrong_prompt || wrong_steps > 0 {
            *bad += 1;
        }
    }
}

fn index(
    claude: Option<PathBuf>,
    codex: Option<PathBuf>,
    pi: Option<PathBuf>,
    data: Option<PathBuf>,
) -> Result<ExitCode> {
    use tscope_model::Harness;
    let data = data.or_else(tscope_service::index::default_root).context("找不到放索引的目录，用 --data 指定")?;
    let home = std::env::var_os("HOME").map(PathBuf::from).context("没有 HOME")?;
    // The defaults (or the folders given), then the folders added in the app.
    let config = tscope_service::sources::config_root();
    let mut sources = match &config {
        Some(c) => tscope_service::sources::load(&home, c),
        None => tscope_service::sources::defaults(&home),
    };
    for (h, given) in [(Harness::ClaudeCode, claude), (Harness::Codex, codex), (Harness::Pi, pi)] {
        if let (Some(root), Some(s)) = (given, sources.iter_mut().find(|s| s.harness == h && !s.added)) {
            s.root = root;
        }
    }
    let mut store = match tscope_service::index::open_store(&data) {
        Ok(s) => s,
        Err(e) if e.downcast_ref::<Locked>().is_some() => {
            eprintln!("另一个进程正在写索引（{}），这次不写", data.display());
            return Ok(ExitCode::from(3));
        }
        Err(e) => return Err(e),
    };
    if tscope_service::datasets::root(&data).is_dir() {
        sources.push(tscope_service::datasets::source(&data));
    }
    let mut failed = 0;
    for s in &sources {
        let scan = tscope_service::index::scan(s);
        let r = tscope_service::index::index_scan(&mut store, &scan, &mut |_| {})?;
        print!("{}{}：", tscope_service::sources::label(s.harness), if s.added { "（添加的目录）" } else { "" });
        print_report(&r);
        failed += r.failed;
    }
    Ok(if failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn print_report(r: &tscope_service::index::Report) {
    println!(
        "索引：{} 个文件，新的 {}，追加 {}，重读 {}，没变 {}，移除 {}，失败 {}；用时 {} ms",
        r.files, r.new, r.appended, r.rebuilt, r.unchanged, r.removed, r.failed, r.ms
    );
}

/// Index a root into a throwaway directory and compare every file's segments with a fresh
/// read. Never touches the real index.
/// Codex and pi, read whole on every change: index into a throwaway directory, compare with a
/// fresh read, index again.
fn check_index_whole(root: &Path, kind: Kind) -> Result<(usize, usize)> {
    use tscope_service::index::{codex_parse, index_codex, index_pi, pi_parse};
    let dir = tempfile::tempdir()?;
    let mut store = Store::open_writer(dir.path())?;
    let run = |store: &mut Store| if kind == Kind::Pi { index_pi(store, root) } else { index_codex(store, root) };
    let r = run(&mut store)?;
    print_report(&r);
    let again = run(&mut store)?;
    let (mut checked, mut bad) = (0usize, r.failed);
    for f in kind.files(root) {
        let fresh = if kind == Kind::Pi {
            let bytes = std::fs::read(&f)?;
            let end = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
            pi_parse(&f, &bytes[..end])
        } else {
            codex_parse(&f)?
        };
        checked += 1;
        let source = tscope_payload::record::read_source(&f)?;
        let texts = tscope_service::search::event_texts(&fresh.docs[0].traj, &source).len();
        if store.steps(&f)? != tscope_store::rows::step_rows(&fresh.docs[0])
            || store.trajectories(&f)? != [tscope_store::rows::traj_row(&fresh.docs[0])]
            || store.fts_count(&f)? != texts
        {
            bad += 1;
        }
    }
    println!(
        "索引核对：{checked} 个文件的段、全文文档数和直接读的结果对照，不一致 {bad} 个；第二遍没变 {} 个，用时 {} ms（有变化就整个重读）",
        again.unchanged, again.ms
    );
    Ok((checked, bad))
}

fn check_index(root: &Path) -> Result<(usize, usize)> {
    let dir = tempfile::tempdir()?;
    let mut store = Store::open_writer(dir.path())?;
    let r = tscope_service::index::index_claude(&mut store, root)?;
    print_report(&r);
    let again = tscope_service::index::index_claude(&mut store, root)?;
    let (mut checked, mut bad) = (0usize, r.failed);
    for f in tscope_service::index::claude_files(root) {
        let bytes = std::fs::read(&f)?;
        let done = &bytes[..bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1)];
        let parsed = tscope_service::index::claude_parse(&f, tscope_store::Input::Whole(done))?;
        let doc = &parsed.docs[0];
        checked += 1;
        // A file still being written may have grown since it was indexed; compare only what
        // was indexed then.
        let stored = store.steps(&f)?;
        let fresh = tscope_store::rows::step_rows(doc);
        let texts = tscope_service::search::event_texts(&doc.traj, done).len();
        if stored.len() > fresh.len() || stored[..] != fresh[..stored.len()] || store.fts_count(&f)? > texts {
            bad += 1;
        }
    }
    println!(
        "索引核对：{checked} 个文件的段、全文文档数和直接读的结果对照，不一致 {bad} 个；第二遍没变 {} 个、追加 {} 个，用时 {} ms",
        again.unchanged, again.appended, again.ms
    );
    // Read on from a checkpoint: each file is indexed with its first half of lines, then the
    // rest is appended and read from the checkpoint; the rows must be a fresh read's.
    let copies = tempfile::tempdir()?;
    let mut tail_store = Store::open_writer(&copies.path().join("index"))?;
    let (mut resumed, mut bad_resume) = (0usize, 0usize);
    for f in tscope_service::index::claude_files(root) {
        let bytes = std::fs::read(&f)?;
        let done = &bytes[..bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1)];
        let ends: Vec<usize> = done.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1).collect();
        if ends.len() < 2 {
            continue;
        }
        let half = ends[ends.len() / 2 - 1];
        let copy = copies.path().join("src").join(f.strip_prefix(root).unwrap_or(&f));
        std::fs::create_dir_all(copy.parent().unwrap())?;
        std::fs::write(&copy, &done[..half])?;
        let claude = tscope_model::Harness::ClaudeCode;
        tscope_service::index::sync_one(&mut tail_store, claude, &copy)?;
        std::fs::OpenOptions::new().append(true).open(&copy)?.write_all(&done[half..])?;
        let change = tscope_service::index::sync_one(&mut tail_store, claude, &copy)?;
        tail_store.fts_commit()?;
        let fresh = tscope_service::index::claude_parse(&copy, tscope_store::Input::Whole(done))?;
        let fresh_traj = tscope_store::rows::traj_row(&fresh.docs[0]);
        resumed += 1;
        let texts = tscope_service::search::event_texts(&fresh.docs[0].traj, done).len();
        // A failed call read before the checkpoint gets its `!` where its result is (rows.rs
        // `glyph`): the same marks, maybe later in the string, are what a fresh read has.
        let mut got = tail_store.trajectories(&copy)?;
        if let [g] = got.as_mut_slice() {
            let plain = |s: &str| s.replace('!', "");
            let marks = |s: &str| s.matches('!').count();
            if plain(&g.glyphs) == plain(&fresh_traj.glyphs) && marks(&g.glyphs) == marks(&fresh_traj.glyphs) {
                g.glyphs = fresh_traj.glyphs.clone();
            }
        }
        if change != tscope_store::Change::Appended
            || tail_store.fts_count(&copy)? != texts
            || tail_store.steps(&copy)? != tscope_store::rows::step_rows(&fresh.docs[0])
            || got != [fresh_traj]
        {
            bad_resume += 1;
        }
    }
    println!(
        "断点续读：{resumed} 个文件先读前一半行、再从断点读其余的，段和全文文档数与从头读的结果不一致的 {bad_resume} 个"
    );
    Ok((checked, bad + bad_resume))
}

/// Which harness's sessions a directory holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    ClaudeCode,
    Codex,
    Pi,
}

impl Kind {
    /// Which harness wrote most of the session files under `root`, by sniffing each file
    /// (a Codex home also has a few plain .jsonl files at its top; a pi session is .jsonl too).
    fn of(root: &Path) -> Kind {
        match tscope_service::sources::detect(root) {
            Some(tscope_model::Harness::Codex) => Kind::Codex,
            Some(tscope_model::Harness::Pi) => Kind::Pi,
            _ => Kind::ClaudeCode,
        }
    }

    fn files(self, root: &Path) -> Vec<PathBuf> {
        match self {
            Kind::ClaudeCode => claude_code::discover(root),
            Kind::Codex => tscope_adapters::codex::discover(root),
            Kind::Pi => {
                tscope_adapters::pi::discover(root).into_iter().filter(|f| tscope_adapters::pi::is_session(f)).collect()
            }
        }
    }
}

fn check(root: &Path) -> Result<ExitCode> {
    // Panic messages could quote session text; check prints counts only.
    std::panic::set_hook(Box::new(|_| {}));
    let kind = Kind::of(root);
    let codex = kind != Kind::ClaudeCode;
    let files = kind.files(root);
    let mut segs_per_turn: Vec<usize> = Vec::new();
    let mut total = IngestCounts::default();
    let (mut sessions, mut subagents, mut bad, mut events) = (0usize, 0usize, 0usize, 0usize);
    let (mut raw, mut turns, mut bad_turns) = (0usize, 0usize, 0usize);
    let mut tally = ChangeTally::default();
    let (mut presses, mut panics) = (0usize, 0usize);
    let (mut entered, mut linked, mut bad_back) = (0usize, 0usize, 0usize);
    let (mut literals, mut bad_literals) = (0usize, 0usize);
    let (mut search_slowest, mut search_total, mut search_hits) = (0f64, 0f64, 0usize);
    let (mut model_calls, mut call_records, mut ungrouped) = (0usize, 0usize, 0usize);
    let (mut usage, mut side_usage, mut side_calls) = (Usage::default(), Usage::default(), 0usize);
    // Resumed or forked sessions copy history into another file, so the same response can
    // appear in several files; anything summing usage across files must dedupe on the id.
    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut repeated_ids = 0usize;
    let mut count_calls = |t: &Trajectory| {
        model_calls += t.model_calls.len();
        for c in &t.model_calls {
            if let Some(id) = &c.message_id
                && !seen_ids.insert(id.clone())
            {
                repeated_ids += 1;
            }
            side_calls += usize::from(!c.side.is_empty());
            c.side.iter().for_each(|s| side_usage.add(&s.usage));
        }
        call_records += t.model_calls.iter().map(|c| c.records as usize).sum::<usize>();
        usage.add(&t.usage);
        // Agent output without a model call would be left out of every token count.
        ungrouped += t
            .events
            .iter()
            .filter(|e| {
                matches!(e.kind, EventKind::AgentText { .. } | EventKind::Thinking { .. } | EventKind::ToolCall(_))
                    && e.call_group.is_none()
            })
            .count();
    };
    let mut add = |c: &IngestCounts| {
        total.lines += c.lines;
        total.records += c.records;
        total.broken += c.broken;
        total.shown += c.shown;
        total.sidechain += c.sidechain;
        total.meta += c.meta;
        total.unknown += c.unknown;
    };
    for f in &files {
        let read = match kind {
            Kind::Codex => tscope_adapters::codex::read_file(f),
            Kind::Pi => tscope_adapters::pi::read_file(f),
            Kind::ClaudeCode => claude_code::read_session(f),
        };
        if codex && let Ok(t) = &read {
            segs_per_turn.extend(turn_counts(t, &Rules::builtin(), false).iter().map(|c| c.segments));
        }
        let t = match read {
            Ok(t) => t,
            Err(e) => {
                eprintln!("读不了一个文件：{}", e.kind());
                bad += 1;
                continue;
            }
        };
        sessions += 1;
        events += t.events.len();
        raw += raw_lines(f)?;
        if !t.counts.conserved() {
            bad += 1;
        }
        add(&t.counts);
        count_calls(&t);
        verify_reader(&t, false, &mut turns, &mut bad_turns);
        check_changes(&t, &mut tally);
        walk_keys(&t, false, &mut presses, &mut panics);
        walk_subagents(&t, &mut entered, &mut linked, &mut bad_back, &mut panics);
        check_literals(&t, &mut literals, &mut bad_literals);
        time_search(&t, &mut search_slowest, &mut search_total, &mut search_hits);
        for (s, path) in t.subagents.iter().zip(claude_code::subagent_files(f)) {
            subagents += 1;
            events += s.trajectory.events.len();
            raw += raw_lines(&path)?;
            if !s.trajectory.counts.conserved() {
                bad += 1;
            }
            add(&s.trajectory.counts);
            count_calls(&s.trajectory);
            verify_reader(&s.trajectory, true, &mut turns, &mut bad_turns);
            walk_keys(&s.trajectory, true, &mut presses, &mut panics);
            check_literals(&s.trajectory, &mut literals, &mut bad_literals);
        }
    }
    println!("会话文件 {sessions}，子代理文件 {subagents}，事件 {events}");
    println!(
        "行 {} = 记录 {} + 坏行 {}；记录 = 显示 {} + 旁支 {} + 元数据 {} + 未知 {}",
        total.lines, total.records, total.broken, total.shown, total.sidechain, total.meta, total.unknown
    );
    println!(
        "直接数文件里的行：{raw}（{}）",
        if raw == total.lines as usize { "和读入数相同" } else { "和读入数不同" }
    );
    println!(
        "阅读器：建了 {turns} 个回合（默认和逐条各一遍），步骤号或段数、轮数不对的，以及概览的时间加起来不等于首尾时间差、链到不显示的行的，共 {bad_turns} 个"
    );
    println!(
        "改动：{} 个文件 {} 处改动（子代理的 {}）；读不回内容的 {}，读回的增删行数和记录的不同的文件 {}（另有 {} 个文件只显示了开头，没比），链到不显示的行的 {}；补丁套到改之前的文件上 {} 次，对不上 {} 次；能证明改回原样的文件 {}",
        tally.files,
        tally.changes,
        tally.from_subagents,
        tally.unread,
        tally.counts_differ,
        tally.cut,
        tally.bad_links,
        tally.applied,
        tally.not_matching,
        tally.undone
    );
    println!("按键脚本：每个回合按一遍，共 {presses} 次按键，崩溃 {panics} 次");
    println!(
        "子代理：{subagents} 个子代理文件里，能从步骤进入的 {linked} 个；进出 {entered} 次，按 Backspace 没回到原处的 {bad_back} 次"
    );
    println!(
        "搜索：每个会话第一次搜索（读回全部工具输出）合计 {search_total:.0} ms，最慢 {search_slowest:.0} ms；一个常见词命中 {search_hits} 处"
    );
    println!(
        "模型调用：{model_calls} 次，来自 {call_records} 条助手记录（同一 message.id 合并了 {} 条）；没归到调用的智能体输出 {ungrouped} 个",
        call_records - model_calls
    );
    println!(
        "用量（每个文件里每次调用只算一次）：输入 {}，输出 {}，缓存读 {}，缓存写 {}；同一 message.id 在别的文件里又出现 {repeated_ids} 次",
        usage.input, usage.output, usage.cache_read, usage.cache_write
    );
    println!(
        "另记的用量（advisor 等，不在调用自己的用量里）：{side_calls} 次调用，输入 {}，输出 {}",
        side_usage.input, side_usage.output
    );
    println!("原始写法：查了 {literals} 个工具调用，切出的字节不在原行里或解析后对不上的 {bad_literals} 个");
    if codex {
        segs_per_turn.sort();
        let at =
            |q: f64| segs_per_turn.get(((segs_per_turn.len() as f64 - 1.0) * q).round() as usize).copied().unwrap_or(0);
        println!(
            "分段（03 §9 只在 Claude Code 上测过）：{} 个回合，每回合段数 p50 {}，p90 {}，最多 {}；超过 12 段（要分轮）的回合 {} 个",
            segs_per_turn.len(),
            at(0.5),
            at(0.9),
            segs_per_turn.last().copied().unwrap_or(0),
            segs_per_turn.iter().filter(|&&n| n > 12).count()
        );
    }
    let (_, bad_index) = if codex { check_index_whole(root, kind)? } else { check_index(root)? };
    let ok = bad == 0
        && bad_index == 0
        && total.conserved()
        && raw == total.lines as usize
        && bad_turns == 0
        && panics == 0
        && bad_back == 0
        && bad_literals == 0
        && ungrouped == 0;
    println!("守恒：{}", if ok { "是" } else { "否" });
    if bad > 0 {
        println!("不守恒或读不了的文件 {bad} 个");
    }
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn cell(c: &Option<String>) -> &str {
    c.as_deref().unwrap_or("NULL")
}

fn tsv_text(t: &tscope_query::Table) -> String {
    let mut s = t.columns.join("\t") + "\n";
    for r in &t.rows {
        s += &(r.iter().map(|c| cell(c).replace(['\t', '\n'], " ")).collect::<Vec<_>>().join("\t") + "\n");
    }
    s
}

/// Columns padded to their widest cell (a CJK character counts two); numbers to the right.
fn table_text(t: &tscope_query::Table) -> String {
    let width = |s: &str| s.chars().map(|c| if c.len_utf8() > 1 { 2 } else { 1 }).sum::<usize>();
    let mut w: Vec<usize> = t.columns.iter().map(|c| width(c)).collect();
    for r in &t.rows {
        for (i, c) in r.iter().enumerate() {
            w[i] = w[i].max(width(cell(c)));
        }
    }
    let numeric: Vec<bool> = (0..t.columns.len())
        .map(|i| t.rows.iter().all(|r| r[i].as_deref().is_none_or(|v| v.parse::<f64>().is_ok())))
        .collect();
    let line = |cells: Vec<&str>| {
        let parts: Vec<String> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let pad = " ".repeat(w[i] - width(c));
                if numeric[i] { format!("{pad}{c}") } else { format!("{c}{pad}") }
            })
            .collect();
        parts.join("  ").trim_end().to_string() + "\n"
    };
    let mut s = line(t.columns.iter().map(String::as_str).collect());
    s += &(w.iter().map(|n| "-".repeat(*n)).collect::<Vec<_>>().join("  ") + "\n");
    for r in &t.rows {
        s += &line(r.iter().map(cell).collect());
    }
    s += &format!("（{} 行）\n", t.rows.len());
    s
}
