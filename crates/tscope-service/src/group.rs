//! One task's samples side by side (05 M3-4, board Data-group): result, reward, steps, how each
//! ended, and where they start to differ.
//!
//! "Where they differ": each step's signature is its kind and command (or path); they part at
//! the first step where they do not all take the same one (the longest common prefix). The
//! pages draw each sample's own steps in a row, one a cell, and a line after the shared ones,
//! so the split is counted the same way. (M5-3 aligned them to a center first; with ties the
//! alignment could put a gap inside steps all samples share — design/v4 5b.)

use std::path::{Path, PathBuf};

use anyhow::Result;
use tscope_model::{EventKind, ToolCall, Trajectory};
use tscope_query::Query;

use crate::tasks::ending;

#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub path: PathBuf,
    /// "采样 1": by the row's sample number when it has one, else in file order.
    pub label: String,
    /// Passed, did not, or neither (not evaluated, or the environment's problem): what counts
    /// (06 M6-15).
    pub passed: Option<bool>,
    /// "通过", "未通过", "环境问题", "未评测"; "改判为…" when a person changed it.
    pub result: String,
    pub reward: Option<f64>,
    pub reward_parts: Vec<(String, f64)>,
    pub steps: usize,
    pub ending: String,
    /// This sample's step where the samples part (its title), if it has one.
    pub at_split: Option<String>,
    /// The one-step-a-cell bar, a [`cell`] a step (tool call).
    pub cells: String,
    /// Every step: its command and what came back, in a line each (design/v4 b3-group).
    pub lines: Vec<StepLine>,
    /// The files its edits changed, by name, in the order it first changed them.
    pub edited: Vec<String>,
}

/// A step in a line: "8  pytest tests/test_runtime.py -q  ✗ 1 failed".
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct StepLine {
    /// 第 n 步 (from 1).
    pub n: usize,
    pub seq: u32,
    /// The command (or path, or the tool's name).
    pub command: String,
    /// What came back, in a few words: the error's line when it failed, else its last line.
    pub result: String,
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub dataset: String,
    pub task_id: String,
    /// The task as the first sample's first prompt says it (one paragraph).
    pub prompt: String,
    pub samples: Vec<Sample>,
    /// Steps all samples share from the start.
    pub same: usize,
    /// The step (from 1) where they part; None when all are the same throughout.
    pub split_at: Option<usize>,
}

impl Group {
    /// "4 条采样，通过 2 条 · 前 8 步都一样，从第 9 步开始走岔".
    pub fn summary(&self) -> String {
        match self.split_text() {
            t if t.is_empty() => self.count_text(),
            t => format!("{} · {t}", self.count_text()),
        }
    }

    /// "4 条采样，通过 2 条".
    pub fn count_text(&self) -> String {
        let n = self.samples.len();
        let evaluated = self.samples.iter().filter(|s| s.passed.is_some()).count();
        let passed = self.samples.iter().filter(|s| s.passed == Some(true)).count();
        let infra = self.samples.iter().filter(|s| s.result.ends_with("环境问题")).count();
        let mut s = format!("{n} 条采样");
        if evaluated > 0 {
            s += &format!("，通过 {passed} 条");
        }
        if infra > 0 {
            s += &format!("，环境问题 {infra} 条");
        }
        if evaluated + infra < n {
            s += &format!("，{} 条未评测", n - evaluated - infra);
        }
        s
    }

    /// "前 3 步都一样，从第 4 步开始走岔"; empty for one sample.
    pub fn split_text(&self) -> String {
        let n = self.samples.len();
        match (self.same, self.split_at) {
            (0, None) => String::new(),
            (_, None) if n > 1 => "每一步都一样".into(),
            (0, Some(_)) => "第 1 步就不一样".into(),
            (k, Some(at)) => format!("前 {k} 步{}都一样，从第 {at} 步开始走岔", if n == 2 { "两条" } else { "" }),
            _ => String::new(),
        }
    }
}

fn calls(t: &Trajectory) -> Vec<&ToolCall> {
    t.events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolCall(c) => Some(c),
            _ => None,
        })
        .collect()
}

/// A step's one-line title for the 第 N 步 row.
fn title(c: &ToolCall) -> String {
    let what = c.description.as_deref().or(c.command.as_deref()).or(c.path.as_deref()).unwrap_or(&c.name);
    let line = what.lines().next().unwrap_or_default();
    let mut s: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        s.push('…');
    }
    s
}

/// What a step got back, in a few words (design/v4 b3-group's right column): when it failed,
/// the line that says so ("1 failed", "AssertionError: …"); else its last line.
pub fn brief(c: &ToolCall) -> String {
    let Some(r) = &c.result else { return String::new() };
    let body = format!("{}\n{}", r.head, r.tail);
    let lines: Vec<&str> =
        body.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("Exit code")).collect();
    let said = |l: &str| {
        let head = l.split(':').next().unwrap_or_default();
        let bare = l.trim_matches(|c: char| c == '=' || c.is_whitespace());
        (l.contains(':') && !head.contains(' ') && (head.ends_with("Error") || head.ends_with("Exception")))
            || (bare.split_whitespace().nth(1).is_some_and(|w| w.starts_with("failed") || w.starts_with("error"))
                && bare.split_whitespace().next().is_some_and(|n| n.chars().all(|c| c.is_ascii_digit())))
            || l.ends_with("command not found")
            || l.ends_with("No such file or directory")
    };
    let line = if r.is_error { lines.iter().rev().find(|l| said(l)).or(lines.last()) } else { lines.last() };
    let line = line.map(|l| l.trim_matches(|c: char| c == '=' || c.is_whitespace())).unwrap_or_default();
    let mut s: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        s.push('…');
    }
    s
}

/// The file a step edits, by name: an edit or write call's path, or a text action's
/// `edit path …`, `create path`, `str_replace_editor str_replace path …`.
pub fn edited_file(c: &ToolCall) -> Option<String> {
    use tscope_model::ToolKind;
    let path = match c.kind {
        ToolKind::Edit | ToolKind::Write => c.path.clone(),
        _ => None,
    }
    .or_else(|| {
        let cmd = c.command.as_deref()?;
        let words: Vec<&str> = cmd.split_whitespace().collect();
        match words.as_slice() {
            ["edit" | "create" | "insert", p, ..] => Some(p.to_string()),
            ["str_replace_editor", "str_replace" | "create" | "insert" | "undo_edit", p, ..] => Some(p.to_string()),
            _ => None,
        }
    })?;
    Some(path.rsplit('/').next().unwrap_or(&path).to_string()).filter(|n| !n.is_empty())
}

/// A step as a cell of the one-step-a-cell bars: `.` a tool call, `x` one that reported an
/// error, `~` one whose output says it failed where the record says nothing (12-24 1C: drawn
/// light red and hatched, 按输出认出来的).
pub fn cell(c: &ToolCall) -> char {
    match &c.result {
        Some(r) if r.is_error && r.guessed => '~',
        Some(r) if r.is_error => 'x',
        _ => '.',
    }
}

/// Every step of `t` in a line.
pub fn step_lines(t: &Trajectory) -> Vec<StepLine> {
    t.events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolCall(c) => Some((e.seq, c)),
            _ => None,
        })
        .enumerate()
        .map(|(i, (seq, c))| StepLine {
            n: i + 1,
            seq,
            command: title(c),
            result: brief(c),
            failed: c.result.as_ref().is_some_and(|r| r.is_error),
        })
        .collect()
}

/// Build the group from its samples' files, with what people said in `labels`.
pub fn group_of(
    dataset: &str,
    task_id: &str,
    files: &[PathBuf],
    labels: Option<&tscope_store::labels::Labels>,
) -> Result<Group> {
    let mut trajs: Vec<Trajectory> = files.iter().map(|f| crate::open(f)).collect::<std::io::Result<_>>()?;
    trajs.sort_by_key(|t| (t.eval.as_ref().and_then(|e| e.sample), t.path.clone()));
    let seqs: Vec<Vec<String>> =
        trajs.iter().map(|t| calls(t).iter().map(|c| tscope_analysis::align::signature(c)).collect()).collect();
    let longest = seqs.iter().map(Vec::len).max().unwrap_or(0);
    let shared =
        (0..longest).take_while(|&i| seqs.iter().all(|q| q.get(i).is_some() && q.get(i) == seqs[0].get(i))).count();
    let split_at = (seqs.len() > 1 && shared < longest).then_some(shared + 1);
    let same = split_at.map_or(longest, |k| k - 1);
    // Each sample's step where they part (None: it has no more steps).
    let at_column: Vec<Option<usize>> =
        seqs.iter().map(|q| split_at.filter(|k| *k <= q.len()).map(|k| k - 1)).collect();
    let prompt = trajs
        .first()
        .and_then(|t| {
            t.events.iter().find_map(|e| match &e.kind {
                EventKind::Prompt { text, .. } => {
                    Some(text.split("\n\n").next().unwrap_or_default().trim().to_string())
                }
                _ => None,
            })
        })
        .unwrap_or_default();
    let samples = trajs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let e = t.eval.clone().unwrap_or_default();
            let cs = calls(t);
            let o = crate::outcome::of(t, labels);
            let word = o.outcome.map_or("未评测", crate::outcome::word);
            Sample {
                path: PathBuf::from(&t.path),
                label: format!("采样 {}", e.sample.map_or(i + 1, |s| s as usize + 1)),
                passed: match o.outcome {
                    Some("pass") => Some(true),
                    Some("fail") => Some(false),
                    _ => None,
                },
                result: if o.overridden { format!("改判为{word}") } else { word.to_string() },
                reward: e.reward,
                reward_parts: e.reward_parts.clone(),
                steps: cs.len(),
                ending: e.exit_status.as_deref().map(ending).unwrap_or_default(),
                at_split: at_column.get(i).copied().flatten().and_then(|j| cs.get(j)).map(|c| title(c)),
                cells: cs.iter().map(|c| cell(c)).collect(),
                lines: step_lines(t),
                edited: cs.iter().filter_map(|c| edited_file(c)).fold(Vec::new(), |mut v, f| {
                    if !v.contains(&f) {
                        v.push(f);
                    }
                    v
                }),
            }
        })
        .collect();
    Ok(Group { dataset: dataset.to_string(), task_id: task_id.to_string(), prompt, samples, same, split_at })
}

/// A task's samples from the index at `data`.
pub fn group_at(data: &Path, dataset: &str, task_id: &str) -> Result<Group> {
    let store = crate::index::open_store_reader(data)?;
    let q = Query::open(&store)?;
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let t = q.table(&format!(
        "SELECT path FROM trajectories WHERE harness = 'dataset' AND dataset = {} AND coalesce(task_id, native_id) = {}
         ORDER BY sample_idx, path",
        quote(dataset),
        quote(task_id)
    ))?;
    let files: Vec<PathBuf> = t.rows.into_iter().filter_map(|mut r| r.swap_remove(0)).map(PathBuf::from).collect();
    group_of(dataset, task_id, &files, crate::outcome::labels_at(data).as_ref())
}

/// Text for `tscope dataset group`.
pub fn dump(g: &Group) -> String {
    let mut s = format!("{} · {}\n{}\n", g.dataset, g.task_id, g.summary());
    for x in &g.samples {
        let result = &x.result;
        let reward = x
            .reward
            .map_or("—".to_string(), |r| format!("{r:.3}").trim_end_matches('0').trim_end_matches('.').to_string());
        s += &format!("{}  {result}  奖励 {reward}  {} 步  {}", x.label, x.steps, x.ending);
        if let (Some(k), Some(t)) = (g.split_at, &x.at_split) {
            s += &format!("  第 {k} 步：{t}");
        }
        s.push('\n');
    }
    s
}
