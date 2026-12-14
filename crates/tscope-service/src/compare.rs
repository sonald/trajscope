//! Two trajectories side by side (05 M5-3, 01 A-5): their steps aligned (Needleman–Wunsch on
//! step signatures), each row a step of the left, of the right, or both.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;
use tscope_analysis::align::{Op, align, signature};
use tscope_model::{EventKind, ToolCall, Trajectory};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Same,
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
        failed: c.result.as_ref().is_some_and(|r| r.is_error),
    }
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
    let (ops, _) = align(&sa, &sb);
    let mut out =
        Compare { left: name(a), right: name(b), rows: Vec::new(), same: 0, changed: 0, only_left: 0, only_right: 0 };
    for op in ops {
        let row = match op {
            Op::Same(i, j) => {
                out.same += 1;
                Row { mark: Mark::Same, left: Some(side(&ca, i)), right: Some(side(&cb, j)) }
            }
            Op::Changed(i, j) => {
                out.changed += 1;
                Row { mark: Mark::Changed, left: Some(side(&ca, i)), right: Some(side(&cb, j)) }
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
    /// "12 步一样，3 步不同，左边多 2 步，右边多 1 步".
    pub fn summary(&self) -> String {
        let mut parts = vec![format!("{} 步一样", self.same)];
        if self.changed > 0 {
            parts.push(format!("{} 步不同", self.changed));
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

/// Text for `tscope compare`: one row per line, `=` same, `~` changed, `<` only left, `>` only
/// right.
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
