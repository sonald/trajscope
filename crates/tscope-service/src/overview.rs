//! The 概览 page (03 §3.1, board Read-overview, 05 M2-8): what the session did, how it ended,
//! where to look, which files changed and where the time went. Assembled from the records
//! with fixed rules; no model writes any of it.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use tscope_model::{EventKind, Millis, ToolKind, Trajectory, TurnOrigin};

use crate::changes::{by_file, file_changes};
use crate::home::civil;
use crate::reader::{HighlightKind, ReaderModel, StepStatus, StepVm, clock, duration_text, first_line, steps_in};

/// Said on the page: where this came from.
pub const SOURCE_NOTE: &str = "根据记录整理，没有用模型";

#[derive(Clone, Debug, Serialize)]
pub struct Overview {
    /// One or two sentences: committed or not, the last test and check.
    pub result: String,
    /// 时间, 模型, 工具调用, 花费 (only when recorded).
    pub facts: Vec<(&'static str, String)>,
    pub asks: Vec<Ask>,
    pub moments: Vec<Moment>,
    pub files: Vec<FileRow>,
    pub lines_added: u32,
    pub lines_removed: u32,
    pub time: Vec<TimeShare>,
    pub time_total_ms: i64,
}

/// A turn you started, and what came of it.
#[derive(Clone, Debug, Serialize)]
pub struct Ask {
    pub turn: usize,
    pub text: String,
    pub outcome: String,
    pub seq: Option<u32>,
}

/// A 值得看的地方, or a failure that did not matter (grey).
#[derive(Clone, Debug, Serialize)]
pub struct Moment {
    pub label: String,
    pub detail: String,
    /// "第 3 回合 · 第 23 步".
    pub at: String,
    pub seq: u32,
    /// Failed, but it did not matter (`rg` with no match): grey, not a highlight.
    pub minor: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileRow {
    pub path: String,
    /// "+96 −21", "新文件 +22".
    pub change: String,
    /// "第 3、4 回合".
    pub turns: String,
    pub seq: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TimeShare {
    pub label: &'static str,
    pub ms: i64,
}

static COMMIT_HASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]\n]*?\b([0-9a-f]{7,40})\]").unwrap());

/// A gap before your message longer than this is time away (03 §5.5; 5 minutes since design/v4,
/// the same cut as the session strip).
pub const AWAY_AFTER: i64 = 5 * 60_000;

/// A step that committed: its command runs `git commit` and the whole command succeeded.
/// Some(hash) when git's "[main 1a2b3c4] …" line is in the output (not with `-q`), else
/// Some("").
fn commit_of(s: &StepVm, t: &Trajectory) -> Option<String> {
    if s.status != StepStatus::Ok {
        return None;
    }
    let Some(EventKind::ToolCall(c)) = t.event(s.seq).map(|e| &e.kind) else { return None };
    let cmd = c.command.as_deref()?;
    if !cmd.contains("git commit") || cmd.contains("--dry-run") {
        return None;
    }
    let hash = c
        .result
        .as_ref()
        .and_then(|r| COMMIT_HASH.captures(&r.head))
        .and_then(|m| m.get(1))
        .map(|h| h.as_str()[..7.min(h.as_str().len())].to_string());
    Some(hash.unwrap_or_default())
}

fn committed(hash: &str) -> String {
    if hash.is_empty() { "已提交".into() } else { format!("已提交 {hash}") }
}

pub fn build(m: &ReaderModel, t: &Trajectory) -> Overview {
    let changes = file_changes(m, t);
    let files_sum = by_file(&changes);

    // How it ended.
    let all_steps: Vec<&StepVm> = m.turns.iter().flat_map(steps_in).collect();
    let commit = all_steps.iter().rev().find_map(|s| commit_of(s, t));
    let last_of = |tag: &str| all_steps.iter().rev().find(|s| s.tag == tag).copied();
    let mut result = Vec::new();
    match (&commit, files_sum.len()) {
        (Some(h), _) => result.push(format!("{}。", committed(h))),
        (None, 0) => result.push("没有编辑文件的调用。".to_string()),
        (None, n) => result.push(format!("改了 {n} 个文件，没有提交。")),
    }
    if let Some(s) = last_of("测试") {
        result.push(match s.status {
            StepStatus::Failed => {
                format!("最后一次测试没过（{}）。", s.outcome.clone().unwrap_or_else(|| "失败".into()))
            }
            StepStatus::Interrupted => "最后一次测试被中断。".into(),
            _ => "最后一次测试通过。".into(),
        });
    }
    if let Some(s) = last_of("检查") {
        result.push(if s.status == StepStatus::Failed {
            "最后一次检查没过。".into()
        } else {
            "最后一次检查通过。".into()
        });
    }
    if m.turns.last().is_some_and(|t| t.tags.iter().any(|g| g == "被你中断")) {
        result.push("最后一个回合被你中断。".into());
    }

    // Facts.
    let tz = m.tz_offset_min;
    let first_ts = t.events.iter().find_map(|e| e.ts);
    let last_ts = t.events.iter().rev().find_map(|e| e.ts);
    let mut facts = Vec::new();
    if let (Some(a), Some(b)) = (first_ts, last_ts) {
        let (_, ma, da) = civil(a, tz);
        let (_, mb, db) = civil(b, tz);
        let when = if (ma, da) == (mb, db) {
            format!("{ma}月{da}日 {}–{}", clock(a, tz), clock(b, tz))
        } else {
            format!("{ma}月{da}日 {} – {mb}月{db}日 {}", clock(a, tz), clock(b, tz))
        };
        facts.push(("时间", when));
    }
    if let Some(model) = &m.model {
        facts.push(("模型", model.trim_start_matches("claude-").to_string()));
    }
    facts.push(("工具调用", format!("{} 次", m.n_steps)));
    if let Some(c) = m.cost_usd {
        facts.push(("花费", format!("${c:.2}")));
    }

    // What you asked, and what came of each.
    let asks = m
        .turns
        .iter()
        .filter(|tv| tv.origin == TurnOrigin::Human && tv.prompt_seq.is_some())
        .map(|tv| {
            let steps = steps_in(tv);
            let commit = steps.iter().rev().find_map(|s| commit_of(s, t));
            let outcome = if tv.tags.iter().any(|g| g == "被你中断") {
                "被你中断".to_string()
            } else if let Some(h) = commit {
                if h.is_empty() { "提交了".to_string() } else { format!("提交 {h}") }
            } else if tv.files_edited > 0 {
                // The last test, check or build of the turn failed: say which.
                let tail = match steps.iter().rev().find(|s| matches!(s.tag, "测试" | "检查" | "构建")) {
                    Some(s) if tv.ends_failed => format!("，最后的{}没过", s.tag),
                    _ => String::new(),
                };
                format!("改了 {} 个文件{tail}", tv.files_edited)
            } else if tv.n_steps > 0 {
                format!("用了 {} 步，没有编辑文件的调用", tv.n_steps)
            } else {
                "只回复".to_string()
            };
            Ask { turn: tv.index, text: first_line(&tv.headline, 80), outcome, seq: tv.prompt_seq }
        })
        .collect();

    // Where to look: one row per kind per turn (03 §5.4), then the failures that did not matter.
    let mut moments: Vec<Moment> = Vec::new();
    let mut seen: Vec<(usize, HighlightKind)> = Vec::new();
    for h in &m.highlights {
        let n = m.highlights.iter().filter(|x| x.turn == h.turn && x.kind == h.kind).count();
        if seen.contains(&(h.turn, h.kind)) {
            continue;
        }
        seen.push((h.turn, h.kind));
        let label = if n > 1 { format!("{} {n} 次", h.kind.label()) } else { h.kind.label().to_string() };
        moments.push(Moment {
            label,
            detail: first_line(&h.evidence, 120),
            at: at(h.turn, h.step),
            seq: h.seq,
            minor: false,
        });
    }
    for tv in &m.turns {
        for s in steps_in(tv).into_iter().filter(|s| s.status == StepStatus::Minor) {
            let what = s.detail.clone().unwrap_or_else(|| s.title.clone());
            moments.push(Moment {
                label: "报错但不影响结果".into(),
                detail: first_line(&format!("{what} · {}", s.outcome.clone().unwrap_or_default()), 120),
                at: at(tv.index, Some(s.n)),
                seq: s.seq,
                minor: true,
            });
        }
    }

    let files: Vec<FileRow> = files_sum
        .iter()
        .map(|f| FileRow {
            path: f.path.clone(),
            change: if f.created && f.removed == 0 {
                format!("新文件 +{}", f.added)
            } else {
                format!("+{} −{}", f.added, f.removed)
            },
            turns: format!("第 {} 回合", f.turns.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("、")),
            seq: f.seq,
        })
        .collect();
    let (mut time, time_total_ms) = time_shares(t);
    // Under a second is not worth a bar; it still counts in the total.
    time.retain(|s| s.ms >= 1000);
    Overview {
        result: result.join(""),
        facts,
        asks,
        moments,
        lines_added: files_sum.iter().map(|f| f.added).sum(),
        lines_removed: files_sum.iter().map(|f| f.removed).sum(),
        files,
        time,
        time_total_ms,
    }
}

fn at(turn: usize, step: Option<usize>) -> String {
    match step {
        Some(n) => format!("第 {turn} 回合 · 第 {n} 步"),
        None => format!("第 {turn} 回合"),
    }
}

/// What the time between two records was spent on, named by the later record.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// The agent wrote something: the model was working.
    Model,
    /// A command finished.
    Shell,
    /// A file was read or written, a search ran.
    Files,
    Subagent,
    /// Your message, or a command you ran yourself.
    You,
    /// A background task's notification started a turn.
    Background,
    Other,
    Away,
}

const LABELS: [(Mark, &str); 7] = [
    (Mark::Shell, "跑命令"),
    (Mark::You, "等你"),
    (Mark::Model, "模型"),
    (Mark::Files, "读写文件"),
    (Mark::Subagent, "子代理"),
    (Mark::Background, "等后台任务"),
    (Mark::Other, "其他"),
];
const AWAY: usize = LABELS.len();

/// Where the time went (03 §5.5): every gap between two records in the file goes to what the
/// later one says happened, so parallel calls are not counted twice and the shares add up to
/// the time from the first record to the last. Waiting for you over [`AWAY_AFTER`] is 你离开.
pub fn time_shares(t: &Trajectory) -> (Vec<TimeShare>, i64) {
    let mut marks: Vec<(Millis, Mark)> = Vec::new();
    for e in &t.events {
        match &e.kind {
            EventKind::Prompt { origin: TurnOrigin::Human, .. } => marks.extend(e.ts.map(|ts| (ts, Mark::You))),
            EventKind::AgentText { .. } | EventKind::Thinking { .. } | EventKind::Compaction { .. } => {
                marks.extend(e.ts.map(|ts| (ts, Mark::Model)))
            }
            EventKind::ToolCall(c) => {
                marks.extend(e.ts.map(|ts| (ts, Mark::Model)));
                if let Some(ts) = c.result.as_ref().and_then(|r| r.ts) {
                    let m = match c.kind {
                        ToolKind::Shell => Mark::Shell,
                        ToolKind::Subagent => Mark::Subagent,
                        ToolKind::Read | ToolKind::Search | ToolKind::Edit | ToolKind::Write => Mark::Files,
                        _ => Mark::Other,
                    };
                    marks.push((ts, m));
                }
            }
            EventKind::Prompt { .. } => marks.extend(e.ts.map(|ts| (ts, Mark::Background))),
            EventKind::LocalCommand { .. } => marks.extend(e.ts.map(|ts| (ts, Mark::You))),
            // Claude Code's away summary: you were away until then (03 §5.5).
            EventKind::Away { .. } => marks.extend(e.ts.map(|ts| (ts, Mark::Away))),
            EventKind::Interrupt => marks.extend(e.ts.map(|ts| (ts, Mark::Other))),
            _ => {}
        }
    }
    marks.sort_by_key(|(ts, _)| *ts);
    let mut sums = [0i64; LABELS.len() + 1];
    let slot = |m: Mark| LABELS.iter().position(|(x, _)| *x == m).unwrap();
    for w in marks.windows(2) {
        let gap = w[1].0 - w[0].0;
        if w[1].1 == Mark::Away {
            sums[AWAY] += gap;
        } else if w[1].1 == Mark::You && gap > AWAY_AFTER {
            sums[slot(Mark::You)] += AWAY_AFTER;
            sums[AWAY] += gap - AWAY_AFTER;
        } else {
            sums[slot(w[1].1)] += gap;
        }
    }
    let total = match (marks.first(), marks.last()) {
        (Some(a), Some(b)) => b.0 - a.0,
        _ => 0,
    };
    let mut out: Vec<TimeShare> =
        LABELS.iter().enumerate().map(|(i, (_, l))| TimeShare { label: l, ms: sums[i] }).collect();
    out.push(TimeShare { label: "你离开", ms: sums[AWAY] });
    out.retain(|s| s.ms > 0);
    out.sort_by_key(|s| std::cmp::Reverse(s.ms));
    (out, total)
}

/// The overview as text (`tscope read --dump --tab overview`).
pub fn dump(o: &Overview) -> String {
    let mut out = format!("{}\n{}\n", o.result, SOURCE_NOTE);
    out.push_str(&o.facts.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(" · "));
    out.push_str("\n\n你问了什么\n");
    for a in &o.asks {
        out.push_str(&format!("  {:>2}  {}  →  {}\n", a.turn, a.text, a.outcome));
    }
    out.push_str("\n值得看的地方\n");
    if o.moments.is_empty() {
        out.push_str("  （没有）\n");
    }
    for m in &o.moments {
        let grey = if m.minor { "（灰）" } else { "" };
        out.push_str(&format!("  {grey}{} · {}  ·  {}\n", m.label, m.detail, m.at));
    }
    out.push_str(&format!("\n改了哪些文件 · +{} −{}\n", o.lines_added, o.lines_removed));
    for f in &o.files {
        out.push_str(&format!("  {}  {}  ·  {}\n", f.path, f.change, f.turns));
    }
    out.push_str(&format!("\n时间花在哪 · {}\n", duration_text(o.time_total_ms)));
    for s in &o.time {
        out.push_str(&format!("  {}  {}\n", s.label, duration_text(s.ms)));
    }
    out
}
