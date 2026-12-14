//! 查找类似步骤 (05 M5-3, 01 Q-5): other steps in the index that used the same tool on the same
//! path. The index keeps tool names and paths, not commands, so a shell step without a path
//! matches by its tool alone and says so.

use std::path::Path;

use anyhow::{Context, Result};
use tscope_model::{EventKind, Trajectory};
use tscope_query::Query;

#[derive(Clone, Debug, PartialEq)]
pub struct Similar {
    /// What was looked for: "Edit · src/dur.rs".
    pub what: String,
    /// (path of the trajectory, its title, 第 N 回合 · 第 M 步), most recent first.
    pub found: Vec<(String, String, String)>,
    pub total: usize,
}

pub fn similar(data: &Path, t: &Trajectory, seq: u32, limit: usize) -> Result<Similar> {
    let EventKind::ToolCall(c) = &t.event(seq).context("没有这一步")?.kind else {
        anyhow::bail!("这不是一次工具调用")
    };
    let store = crate::index::open_store_reader(data)?;
    let q = Query::open(&store)?;
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let mut cond = format!("c.tool_name = {}", quote(&c.name));
    if let Some(p) = &c.path {
        cond += &format!(" AND c.path = {}", quote(p));
    }
    let me = quote(&t.path);
    let sql = format!(
        "SELECT t.path, coalesce(t.title, ''), c.turn, c.step FROM tool_calls c JOIN trajectories t USING (traj_id)
         WHERE {cond} AND t.path <> {me} ORDER BY t.started DESC NULLS LAST, c.seq"
    );
    let rows = q.table(&sql)?.rows;
    let total = rows.len();
    let found = rows
        .into_iter()
        .take(limit)
        .map(|r| {
            let s = |i: usize| r[i].clone().unwrap_or_default();
            (s(0), s(1), format!("第 {} 回合 · 第 {} 步", s(2), s(3)))
        })
        .collect();
    let what = match &c.path {
        Some(p) => format!("{} · {p}", c.name),
        None => format!("{}（没有路径，只按工具名找）", c.name),
    };
    Ok(Similar { what, found, total })
}
