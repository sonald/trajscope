//! Two trajectories side by side (05 M5-3, design/v4 b3-compare): their steps lined up where
//! they ran the same command (the longest common run of commands, earliest first), each row a
//! step of the left, of the right, or both — `=` the same command with the same result, `≠` the
//! same command with a different one, `‹` `›` a step only one of them took.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;
use tscope_analysis::align::signature;
use tscope_model::{EventKind, ToolCall, Trajectory};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    /// The same command, the same result.
    Same,
    /// The same command, a different result.
    Changed,
    OnlyLeft,
    OnlyRight,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Side {
    pub seq: u32,
    /// 第 N 步, counted over the whole trajectory.
    pub step: usize,
    pub title: String,
    /// What came back, in a few words ([`crate::group::brief`]).
    pub result: String,
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub mark: Mark,
    pub left: Option<Side>,
    pub right: Option<Side>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Compare {
    pub left: String,
    pub right: String,
    pub rows: Vec<Row>,
    pub same: usize,
    pub changed: usize,
    pub only_left: usize,
    pub only_right: usize,
}

fn calls(t: &Trajectory) -> Vec<(u32, &ToolCall)> {
    t.events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolCall(c) => Some((e.seq, c)),
            _ => None,
        })
        .collect()
}

fn side(cs: &[(u32, &ToolCall)], i: usize) -> Side {
    let (seq, c) = cs[i];
    let what = c.description.as_deref().or(c.command.as_deref()).or(c.path.as_deref()).unwrap_or(&c.name);
    Side {
        seq,
        step: i + 1,
        title: what.lines().next().unwrap_or_default().chars().take(100).collect(),
        result: crate::group::brief(c),
        failed: c.result.as_ref().is_some_and(|r| r.is_error),
    }
}

/// One row of two lined-up runs of commands: a step of each (the same command), or of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Both(usize, usize),
    OnlyA(usize),
    OnlyB(usize),
}

/// `a` and `b` lined up on their longest common run of commands. Walking from the start, a
/// command both take next pairs as early as it can; where they part, the right side's own steps
/// come before the left's (design/v4 b3-compare).
fn line_up(a: &[String], b: &[String]) -> Vec<Op> {
    let (n, m) = (a.len(), b.len());
    // rest[i][j]: the longest common run of a[i..] and b[j..].
    let mut rest = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            rest[i][j] = if a[i] == b[j] { rest[i + 1][j + 1] + 1 } else { rest[i + 1][j].max(rest[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut ops) = (0, 0, Vec::with_capacity(n.max(m)));
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] && rest[i][j] == rest[i + 1][j + 1] + 1 {
            ops.push(Op::Both(i, j));
            (i, j) = (i + 1, j + 1);
        } else if j < m && (i == n || rest[i][j + 1] == rest[i][j]) {
            ops.push(Op::OnlyB(j));
            j += 1;
        } else {
            ops.push(Op::OnlyA(i));
            i += 1;
        }
    }
    ops
}

/// What a trajectory is called in the header: its title, else its file.
fn name(t: &Trajectory) -> String {
    t.title
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| Path::new(&t.path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default())
}

pub fn compare(a: &Trajectory, b: &Trajectory) -> Compare {
    let (ca, cb) = (calls(a), calls(b));
    let sa: Vec<String> = ca.iter().map(|(_, c)| signature(c)).collect();
    let sb: Vec<String> = cb.iter().map(|(_, c)| signature(c)).collect();
    let mut out =
        Compare { left: name(a), right: name(b), rows: Vec::new(), same: 0, changed: 0, only_left: 0, only_right: 0 };
    for op in line_up(&sa, &sb) {
        let row = match op {
            Op::Both(i, j) => {
                let (l, r) = (side(&ca, i), side(&cb, j));
                let mark = if (l.failed, &l.result) == (r.failed, &r.result) { Mark::Same } else { Mark::Changed };
                match mark {
                    Mark::Same => out.same += 1,
                    _ => out.changed += 1,
                }
                Row { mark, left: Some(l), right: Some(r) }
            }
            Op::OnlyA(i) => {
                out.only_left += 1;
                Row { mark: Mark::OnlyLeft, left: Some(side(&ca, i)), right: None }
            }
            Op::OnlyB(j) => {
                out.only_right += 1;
                Row { mark: Mark::OnlyRight, left: None, right: Some(side(&cb, j)) }
            }
        };
        out.rows.push(row);
    }
    out
}

pub fn compare_files(a: &Path, b: &Path) -> Result<Compare> {
    Ok(compare(&crate::open(a)?, &crate::open(b)?))
}

impl Compare {
    /// "12 步一样，3 步结果不同，左边多 2 步，右边多 1 步".
    pub fn summary(&self) -> String {
        let mut parts = vec![format!("{} 步一样", self.same)];
        if self.changed > 0 {
            parts.push(format!("{} 步结果不同", self.changed));
        }
        if self.only_left > 0 {
            parts.push(format!("左边多 {} 步", self.only_left));
        }
        if self.only_right > 0 {
            parts.push(format!("右边多 {} 步", self.only_right));
        }
        parts.join("，")
    }
}

/// Text for `tscope compare`: one row per line, `=` same, `~` the same command with another
/// result, `<` only left, `>` only right.
pub fn dump(c: &Compare) -> String {
    let cell = |s: &Option<Side>| {
        s.as_ref().map_or(String::new(), |s| format!("{:>3} {}{}", s.step, s.title, if s.failed { " ✗" } else { "" }))
    };
    let mut out = format!("左：{}\n右：{}\n{}\n", c.left, c.right, c.summary());
    for r in &c.rows {
        let m = match r.mark {
            Mark::Same => '=',
            Mark::Changed => '~',
            Mark::OnlyLeft => '<',
            Mark::OnlyRight => '>',
        };
        let l: String = cell(&r.left).chars().take(48).collect();
        out += &format!("{m} {:<50}{}\n", l, cell(&r.right));
    }
    out
}
