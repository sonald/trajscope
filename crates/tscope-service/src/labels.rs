//! 标注 (05 M5-4, 01 L-1–L-4): what the CLI and the reader show of the labels in the index
//! folder, and the review queue: the trajectories a query picks that nobody has labelled yet.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use tscope_store::labels::{Code, Label, Labels};

/// The queue's query when none is given: every session, newest first (not subagents).
pub const ALL: &str = "| where parent_traj_id == null | sort -started_at, path | select traj_id, path, title";

#[derive(Clone, Debug, PartialEq)]
pub struct Queue {
    /// What the query picked.
    pub total: usize,
    /// How many of those carry a label.
    pub done: usize,
    /// The rest, in the query's order: (path, title).
    pub todo: Vec<(String, String)>,
}

/// The trajectories `tql` picks (it must give `traj_id`) that have no label yet.
pub fn queue(data: &Path, tql: &str, now: i64) -> Result<Queue> {
    let labelled: HashSet<String> = if Labels::exists(data) {
        Labels::open(data)?.list(None)?.into_iter().map(|l| l.traj.to_string()).collect()
    } else {
        HashSet::new()
    };
    let store = crate::index::open_store_reader(data)?;
    let q = tscope_query::Query::open(&store)?;
    let t = q.tql(tql, now)?;
    let col = |name: &str| t.columns.iter().position(|c| c == name);
    let id = col("traj_id").context("队列的查询结果里要有 traj_id 这一列（比如 | select traj_id, path, title）")?;
    let p = col("path");
    let title = col("title");
    let mut out = Queue { total: t.rows.len(), done: 0, todo: Vec::new() };
    for r in &t.rows {
        let path = p.and_then(|i| r[i].clone()).unwrap_or_default();
        if r[id].as_ref().is_some_and(|i| labelled.contains(i)) {
            out.done += 1;
        } else {
            let name = title.and_then(|i| r[i].clone()).unwrap_or_default();
            out.todo.push((path, name));
        }
    }
    Ok(out)
}

/// Labels as lines for the terminal: `path  seq  name  note`.
pub fn dump(labels: &[Label], codebook: &[Code]) -> String {
    let name = |c: &str| {
        if c == tscope_store::labels::NOTE {
            return "笔记".to_string();
        }
        codebook.iter().find(|x| x.code == c).map_or(c.to_string(), |x| x.name.clone())
    };
    let mut out = String::new();
    for l in labels {
        let at = l.seq.map_or("整条".to_string(), |s| format!("#{s}"));
        let note = if l.note.is_empty() { String::new() } else { format!("  {}", l.note) };
        out += &format!("{}  {at}  {}{note}\n", l.path, name(&l.code));
    }
    out
}

/// The codebook as lines: `g  通过  pass`.
pub fn dump_codebook(codebook: &[Code]) -> String {
    codebook.iter().map(|c| format!("{}  {}  {}\n", c.key, c.name, c.code)).collect()
}

/// The most queue rows a page holds (the count above says how many are left in all).
pub const SHOWN: usize = 500;

/// 审查队列 (01 L-3): the queue for a query, as a page. Opening one from it and labelling it
/// takes it off when the page is worked out again (on the way back), so the cursor, kept where
/// it was, is on the next one; moving on without a label is skipping.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    /// The query in the box (being edited, or a bad one with `failed` saying why).
    pub query: String,
    /// The query the queue is from.
    pub ran: String,
    pub queue: Option<Queue>,
    pub failed: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ReviewVm {
    pub query: String,
    /// "已标 3 / 10 · 还有 7 条"
    pub progress: String,
    pub rows: Vec<ReviewRow>,
    /// How many more there are past the rows given.
    pub more: usize,
    pub failed: Option<String>,
    /// When nothing is left: why the list is empty.
    pub empty: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ReviewRow {
    pub title: String,
    pub path: String,
}

impl Review {
    pub fn open(data: &Path, now: i64) -> Review {
        let mut r = Review { query: ALL.to_string(), ran: ALL.to_string(), queue: None, failed: None };
        r.run(data, now);
        r
    }

    /// Work the queue out for the query in the box; a bad query keeps the last queue and
    /// says what is wrong.
    pub fn run(&mut self, data: &Path, now: i64) {
        if self.query.trim().is_empty() {
            self.query = ALL.to_string();
        }
        match queue(data, &self.query, now) {
            Ok(q) => {
                self.queue = Some(q);
                self.ran = self.query.clone();
                self.failed = None;
            }
            Err(e) => self.failed = Some(format!("{e:#}")),
        }
    }

    /// Work the queue out again from the query it came from (after a label); an edit that
    /// did not run is dropped.
    pub fn refresh(&mut self, data: &Path, now: i64) {
        self.query = self.ran.clone();
        self.run(data, now);
    }

    pub fn len(&self) -> usize {
        self.queue.as_ref().map_or(0, |q| q.todo.len().min(SHOWN))
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The path of row `i`.
    pub fn path(&self, i: usize) -> Option<&str> {
        self.queue.as_ref()?.todo.get(i).map(|(p, _)| p.as_str())
    }

    pub fn vm(&self) -> ReviewVm {
        let (progress, rows, more, empty) = match &self.queue {
            None => (String::new(), Vec::new(), 0, None),
            Some(q) => {
                let left = q.todo.len();
                let rows: Vec<_> = q
                    .todo
                    .iter()
                    .take(SHOWN)
                    .map(|(path, title)| ReviewRow {
                        title: if title.is_empty() {
                            path.rsplit('/').next().unwrap_or(path).to_string()
                        } else {
                            title.clone()
                        },
                        path: path.clone(),
                    })
                    .collect();
                let empty = match (q.total, left) {
                    (0, _) => Some("这个查询没有挑出任何轨迹".to_string()),
                    (_, 0) => Some("都标过了".to_string()),
                    _ => None,
                };
                (format!("已标 {} / {} · 还有 {left} 条", q.done, q.total), rows, left.saturating_sub(SHOWN), empty)
            }
        };
        ReviewVm { query: self.query.clone(), progress, rows, more, failed: self.failed.clone(), empty }
    }
}
