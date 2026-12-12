//! `tscope`: the command-line front end (05 M1-2, M1-4).
//!
//! `check` and `seg-counts` print counts only, never content, so they are safe to run on a
//! real `~/.claude` and paste the output anywhere.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tscope_adapters::claude_code;
use tscope_model::IngestCounts;
use tscope_service::dump::{DumpOpts, dump};
use tscope_service::reader::turn_counts;
use tscope_service::{ReaderOpts, Rules, build, is_subagent_path, open};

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
        /// Mark a step as selected: TURN.STEP
        #[arg(long)]
        select: Option<String>,
        /// Print the view model as JSON instead.
        #[arg(long)]
        json: bool,
    },
    /// Read every session under a directory and print record counts (no content).
    Check { root: PathBuf },
    /// Per-turn call, segment and round counts as TSV (no content), for scripts/seg-compare.sh.
    SegCounts {
        /// Session files, or directories to search.
        paths: Vec<PathBuf>,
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
        Cmd::Read { file, dump: _, turn, expand, flat, select, json } => {
            let t = open(&file).with_context(|| format!("读不了 {}", file.display()))?;
            let mut opts = ReaderOpts { subagent: is_subagent_path(&file), ..Default::default() };
            opts.flat_turns.extend(flat);
            if let Some(sel) = select {
                let (a, b) = sel.split_once('.').context("--select 要写成 回合.步，比如 2.5")?;
                opts.selected = Some((a.parse()?, b.parse()?));
            }
            let m = build(&t, &Rules::builtin(), &opts);
            if json {
                println!("{}", serde_json::to_string_pretty(&m)?);
            } else {
                let o = DumpOpts { expand_all: expand.as_deref() == Some("all"), turn };
                print!("{}", dump(&m, o));
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Check { root } => check(&root),
        Cmd::SegCounts { paths } => {
            let rules = Rules::builtin();
            println!("file\tturn\tcalls\tsegments\trounds");
            for f in session_files(&paths) {
                let sub = is_subagent_path(&f);
                let t = claude_code::read_file(&f, sub)?;
                for (i, c) in turn_counts(&t, &rules, sub).iter().enumerate() {
                    println!("{}\t{}\t{}\t{}\t{}", f.display(), i + 1, c.calls, c.segments, c.rounds);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
    }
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

fn check(root: &Path) -> Result<ExitCode> {
    let files = claude_code::discover(root);
    let mut total = IngestCounts::default();
    let (mut sessions, mut subagents, mut bad, mut events) = (0usize, 0usize, 0usize, 0usize);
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
        let t = match claude_code::read_session(f) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("读不了一个文件：{}", e.kind());
                bad += 1;
                continue;
            }
        };
        sessions += 1;
        events += t.events.len();
        if !t.counts.conserved() {
            bad += 1;
        }
        add(&t.counts);
        for s in &t.subagents {
            subagents += 1;
            events += s.trajectory.events.len();
            if !s.trajectory.counts.conserved() {
                bad += 1;
            }
            add(&s.trajectory.counts);
        }
    }
    println!("会话文件 {sessions}，子代理文件 {subagents}，事件 {events}");
    println!(
        "行 {} = 记录 {} + 坏行 {}；记录 = 显示 {} + 旁支 {} + 元数据 {} + 未知 {}",
        total.lines, total.records, total.broken, total.shown, total.sidechain, total.meta, total.unknown
    );
    let ok = bad == 0 && total.conserved();
    println!("守恒：{}", if ok { "是" } else { "否" });
    if bad > 0 {
        println!("不守恒或读不了的文件 {bad} 个");
    }
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}
