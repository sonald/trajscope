//! Numbers over the whole index (05 M2-10 `tscope stats`, M2-11), worked out in SQL on the
//! DuckDB views, so they are the numbers `tscope query --sql` gives.
//!
//! A session is a main file: a Claude Code subagent file and a Codex thread started by another
//! are part of their session (their tools, tokens and cost count for it). A pi fork is its own
//! session, but the cost of the entries it copied from its parent counts once, in the parent.

use anyhow::Result;
use tscope_query::Query;

use crate::home::{IDLE, WEEK};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Per harness: (harness, sessions, files).
    pub harnesses: Vec<(String, i64, i64)>,
    pub sessions: i64,
    pub turns: i64,
    pub tool_calls: i64,
    pub tool_errors: i64,
    pub interrupts: i64,
    pub tok_in: i64,
    pub tok_out: i64,
    pub tok_cache_read: i64,
    pub cost_usd: f64,
    /// Sessions without a recorded cost.
    pub without_cost: i64,
    pub week: crate::home::Week,
    /// Datasets imported, and their trajectories (not counted above).
    pub datasets: i64,
    pub dataset_trajectories: i64,
}

/// A main session (not a part of another, and not a dataset's trajectory).
pub(crate) const MAIN: &str =
    "agent_id IS NULL AND NOT (harness = 'codex' AND parent_traj_id IS NOT NULL) AND harness <> 'dataset'";
/// This machine's sessions, parts included (not datasets).
const LOCAL: &str = "harness <> 'dataset'";
/// Rows of a view over steps that belong to this machine's sessions.
const LOCAL_TRAJ: &str = "traj_id IN (SELECT traj_id FROM trajectories WHERE harness <> 'dataset')";
/// Cost a file paid itself.
const OWN_COST: &str = "cost_usd - coalesce(cost_inherited_usd, 0)";

pub fn stats(q: &Query, now: i64) -> Result<Stats> {
    let mut s = Stats::default();
    let t = q.table(&format!(
        "SELECT harness, count(*) FILTER (WHERE {MAIN}), count(*) FROM trajectories WHERE {LOCAL} GROUP BY 1 ORDER BY 2 DESC, 1"
    ))?;
    for r in t.rows {
        let n = |i: usize| r[i].as_deref().and_then(|v| v.parse().ok()).unwrap_or(0);
        s.harnesses.push((r[0].clone().unwrap_or_default(), n(1), n(2)));
    }
    let n = |sql: &str| q.number(sql);
    s.sessions = n(&format!("SELECT count(*) FROM trajectories WHERE {MAIN}"))?;
    s.turns = n(&format!("SELECT count(*) FROM turns WHERE {LOCAL_TRAJ}"))?;
    s.tool_calls = n(&format!("SELECT count(*) FROM tool_calls WHERE {LOCAL_TRAJ}"))?;
    s.tool_errors = n(&format!("SELECT count(*) FROM tool_calls WHERE is_error AND {LOCAL_TRAJ}"))?;
    let sum = |c: &str| format!("SELECT coalesce(sum({c}), 0)::BIGINT FROM trajectories WHERE {LOCAL}");
    s.interrupts = n(&sum("n_interrupts"))?;
    s.tok_in = n(&sum("tok_in"))?;
    s.tok_out = n(&sum("tok_out"))?;
    s.tok_cache_read = n(&sum("tok_cache_read"))?;
    s.cost_usd = cost(q, LOCAL)?;
    s.datasets = n("SELECT count(DISTINCT dataset) FROM trajectories WHERE harness = 'dataset'")?;
    s.dataset_trajectories = n("SELECT count(*) FROM trajectories WHERE harness = 'dataset'")?;
    s.without_cost = n(&format!("SELECT count(*) FROM trajectories WHERE {MAIN} AND cost_usd IS NULL"))?;
    s.week = week(q, now)?;
    Ok(s)
}

fn cost(q: &Query, filter: &str) -> Result<f64> {
    let t = q.table(&format!("SELECT coalesce(sum({OWN_COST}), 0) FROM trajectories WHERE {filter}"))?;
    Ok(t.rows.first().and_then(|r| r[0].as_deref()).and_then(|v| v.parse().ok()).unwrap_or(0.0))
}

/// The home page's 这一周: sessions started in the 7 days before `now`, the time they were
/// active (gaps between records longer than [`IDLE`] left out) and what they cost (their
/// subagents included).
pub fn week(q: &Query, now: i64) -> Result<crate::home::Week> {
    let since = format!("{LOCAL} AND started IS NOT NULL AND started > {} AND started <= {now}", now - WEEK);
    let sessions = q.number(&format!("SELECT count(*) FROM trajectories WHERE {since} AND {MAIN}"))?;
    let without =
        q.number(&format!("SELECT count(*) FROM trajectories WHERE {since} AND {MAIN} AND cost_usd IS NULL"))?;
    let active = q.number(&format!(
        // least() skips NULL: leave out each file's first record, which has no gap.
        "SELECT coalesce(sum(least(gap, {IDLE})), 0)::BIGINT FROM (
           SELECT ts - lag(ts) OVER (PARTITION BY traj_id ORDER BY ts) AS gap
           FROM steps WHERE ts IS NOT NULL AND traj_id IN (SELECT traj_id FROM trajectories WHERE {since}))
         WHERE gap IS NOT NULL"
    ))?;
    Ok(crate::home::Week {
        sessions: sessions as usize,
        active_ms: active,
        cost_usd: cost(q, &since)?,
        without_cost: without as usize,
    })
}

/// Text for `tscope stats`.
pub fn dump(s: &Stats) -> String {
    let mut out = String::new();
    for (h, sessions, files) in &s.harnesses {
        let name = match h.as_str() {
            "claude_code" => "Claude Code",
            "codex" => "Codex",
            "pi" => "pi",
            other => other,
        };
        out += &format!("{name}：{sessions} 个会话（{files} 个文件）\n");
    }
    out += &format!(
        "会话 {}，回合 {}，工具调用 {}（报错 {}），你中断 {} 次\n",
        s.sessions, s.turns, s.tool_calls, s.tool_errors, s.interrupts
    );
    out += &format!("token：输入 {}，输出 {}，读缓存 {}\n", s.tok_in, s.tok_out, s.tok_cache_read);
    out += &format!("花费 {}（{} 个会话没记花费）\n", money(s.cost_usd), s.without_cost);
    out += &format!("这一周：{}\n", crate::home::week_text(&s.week));
    if s.datasets > 0 {
        out += &format!("数据集 {} 个，{} 条轨迹（不算在上面）\n", s.datasets, s.dataset_trajectories);
    }
    out
}

fn money(usd: f64) -> String {
    if usd >= 10.0 { format!("${usd:.0}") } else { format!("${usd:.2}") }
}
