//! 标注 (05 M5-4, 01 L-1–L-4): what the CLI and the reader show of the labels in the index
//! folder, and the review queue: the trajectories a query picks that nobody has labelled yet.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use tscope_store::labels::{Code, Label, Labels};

/// The queue's query when none is given: every session, newest first (not subagents).
pub const ALL: &str = "| where parent_traj_id == null | sort -started_at | select traj_id, path, title";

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
    let name = |c: &str| codebook.iter().find(|x| x.code == c).map_or(c.to_string(), |x| x.name.clone());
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
