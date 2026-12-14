//! One task's samples side by side (05 M3-4, board Data-group): result, reward, steps, how each
//! ended, and where they start to differ.
//!
//! "Where they differ" is the simple version the plan asks for: each step's signature is its
//! kind and command (or path), and the samples agree up to the longest common prefix of their
//! signature sequences; the step after it is where they part. M5-3 replaces this with an
//! alignment.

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
    /// Passed, did not, or not evaluated.
    pub passed: Option<bool>,
    pub reward: Option<f64>,
    pub reward_parts: Vec<(String, f64)>,
    pub steps: usize,
    pub ending: String,
    /// This sample's step where the samples part (its title), if it has one.
    pub at_split: Option<String>,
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
    /// "4 条采样，通过 2 条 · 前 8 步四条都一样，从第 9 步开始走岔".
    pub fn summary(&self) -> String {
        let n = self.samples.len();
        let evaluated = self.samples.iter().filter(|s| s.passed.is_some()).count();
        let passed = self.samples.iter().filter(|s| s.passed == Some(true)).count();
        let mut s = format!("{n} 条采样");
        if evaluated > 0 {
            s += &format!("，通过 {passed} 条");
        }
        if evaluated < n {
            s += &format!("，{} 条未评测", n - evaluated);
        }
        match (self.same, self.split_at) {
            (_, None) if n > 1 => s += " · 每一步都一样",
            (0, Some(_)) => s += " · 第 1 步就不一样",
            (k, Some(at)) => {
                s += &format!(" · 前 {k} 步{}都一样，从第 {at} 步开始走岔", if n == 2 { "两条" } else { "" })
            }
            _ => {}
        }
        s
    }
}

/// A step's signature: what it did, not how it was worded around it.
fn signature(c: &ToolCall) -> String {
    let what = c.command.as_deref().or(c.path.as_deref()).or(c.pattern.as_deref()).unwrap_or_default();
    format!("{:?}:{}", c.kind, what.split_whitespace().collect::<Vec<_>>().join(" "))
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

/// The longest prefix all sequences share, and where they part (from 1).
pub fn split(seqs: &[Vec<String>]) -> (usize, Option<usize>) {
    let mut same = 0;
    while seqs.iter().all(|s| s.len() > same) && seqs.iter().all(|s| s[same] == seqs[0][same]) {
        same += 1;
    }
    let parts = seqs.iter().any(|s| s.len() > same) && seqs.len() > 1;
    (same, parts.then_some(same + 1))
}

fn passed(t: &Trajectory) -> Option<bool> {
    let e = t.eval.as_ref()?;
    e.resolved.or_else(|| {
        let r = e.reward?;
        Some(match e.pass_at {
            Some(p) => r >= p - 1e-9,
            None => r > 0.0,
        })
    })
}

/// Build the group from its samples' files.
pub fn group_of(dataset: &str, task_id: &str, files: &[PathBuf]) -> Result<Group> {
    let mut trajs: Vec<Trajectory> = files.iter().map(|f| crate::open(f)).collect::<std::io::Result<_>>()?;
    trajs.sort_by_key(|t| (t.eval.as_ref().and_then(|e| e.sample), t.path.clone()));
    let seqs: Vec<Vec<String>> = trajs.iter().map(|t| calls(t).iter().map(|c| signature(c)).collect()).collect();
    let (same, split_at) = split(&seqs);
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
            Sample {
                path: PathBuf::from(&t.path),
                label: format!("采样 {}", e.sample.map_or(i + 1, |s| s as usize + 1)),
                passed: passed(t),
                reward: e.reward,
                reward_parts: e.reward_parts.clone(),
                steps: cs.len(),
                ending: e.exit_status.as_deref().map(ending).unwrap_or_default(),
                at_split: split_at.and_then(|k| cs.get(k - 1)).map(|c| title(c)),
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
    group_of(dataset, task_id, &files)
}

/// Text for `tscope dataset group`.
pub fn dump(g: &Group) -> String {
    let mut s = format!("{} · {}\n{}\n", g.dataset, g.task_id, g.summary());
    for x in &g.samples {
        let result = match x.passed {
            Some(true) => "通过",
            Some(false) => "未通过",
            None => "未评测",
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_they_part() {
        let v = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(split(&[v(&["a", "b", "c"]), v(&["a", "b", "d"])]), (2, Some(3)));
        assert_eq!(split(&[v(&["a", "b"]), v(&["a", "b"])]), (2, None));
        assert_eq!(split(&[v(&["a"]), v(&["a", "b"])]), (1, Some(2)));
        assert_eq!(split(&[v(&["x"]), v(&["y"])]), (0, Some(1)));
    }
}
