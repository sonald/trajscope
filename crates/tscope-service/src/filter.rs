//! The session list's filters (board Sessions: 项目, 时间, 来源, 结果), answered in SQL on the
//! index (05 M2-11). A filter keeps sessions; search hits are kept when their session is.

use std::collections::HashSet;

use anyhow::Result;
use tscope_query::Query;

use crate::stats::MAIN;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    #[default]
    All,
    /// A tool call failed.
    Errors,
    /// You stopped it at least once.
    Interrupted,
}

impl Outcome {
    pub fn text(self) -> &'static str {
        match self {
            Outcome::All => "全部",
            Outcome::Errors => "有报错",
            Outcome::Interrupted => "被你中断过",
        }
    }
}

/// Days the 时间 filter offers; None is 全部.
pub const SPANS: [Option<u32>; 4] = [Some(7), Some(30), Some(90), None];

pub fn span_text(days: Option<u32>) -> String {
    match days {
        Some(d) => format!("最近 {d} 天"),
        None => "全部".into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// The working folder's last part, as the list shows it.
    pub project: Option<String>,
    /// Active in the last this many days.
    pub days: Option<u32>,
    /// `claude_code`, `codex`, `pi`.
    pub harness: Option<String>,
    pub outcome: Outcome,
}

impl Default for Filter {
    /// The board's default: the last 30 days, everything else 全部.
    fn default() -> Self {
        Filter { project: None, days: Some(30), harness: None, outcome: Outcome::All }
    }
}

impl Filter {
    /// Nothing filtered out.
    pub fn everything() -> Self {
        Filter { days: None, ..Filter::default() }
    }
}

/// What the menus list: projects and harnesses with their session counts, most first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    pub projects: Vec<(String, usize)>,
    /// (id, name, sessions)
    pub harnesses: Vec<(String, &'static str, usize)>,
}

pub fn harness_name(id: &str) -> &'static str {
    match id {
        "claude_code" => "Claude Code",
        "codex" => "Codex",
        "pi" => "pi",
        _ => "其他",
    }
}

/// The working folder's last part, in SQL (as `home::row` gives it).
const PROJECT: &str = "coalesce(regexp_extract(rtrim(cwd, '/'), '[^/]*$'), '')";

pub fn choices(q: &Query) -> Result<Choices> {
    let count = |r: &[Option<String>]| r[1].as_deref().and_then(|v| v.parse().ok()).unwrap_or(0);
    let projects = q
        .table(&format!("SELECT {PROJECT} p, count(*) n FROM trajectories WHERE {MAIN} GROUP BY 1 ORDER BY 2 DESC, 1"))?
        .rows
        .iter()
        .filter(|r| r[0].as_deref().is_some_and(|p| !p.is_empty()))
        .map(|r| (r[0].clone().unwrap_or_default(), count(r)))
        .collect();
    let harnesses = q
        .table(&format!("SELECT harness, count(*) FROM trajectories WHERE {MAIN} GROUP BY 1 ORDER BY 2 DESC, 1"))?
        .rows
        .iter()
        .map(|r| {
            let id = r[0].clone().unwrap_or_default();
            let name = harness_name(&id);
            (id, name, count(r))
        })
        .collect();
    Ok(Choices { projects, harnesses })
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The paths of the sessions the filter keeps, at `now` (milliseconds since the epoch).
pub fn matching(q: &Query, f: &Filter, now: i64) -> Result<HashSet<String>> {
    let mut cond = vec![MAIN.to_string()];
    if let Some(p) = &f.project {
        cond.push(format!("{PROJECT} = {}", quote(p)));
    }
    if let Some(d) = f.days {
        cond.push(format!("coalesce(ended, started) > {}", now - d as i64 * 86_400_000));
    }
    if let Some(h) = &f.harness {
        cond.push(format!("harness = {}", quote(h)));
    }
    match f.outcome {
        Outcome::All => {}
        Outcome::Errors => cond.push("n_tool_errors > 0".into()),
        Outcome::Interrupted => cond.push("n_interrupts > 0".into()),
    }
    let t = q.table(&format!("SELECT path FROM trajectories WHERE {}", cond.join(" AND ")))?;
    Ok(t.rows.into_iter().filter_map(|mut r| r.swap_remove(0)).collect())
}

/// For a front end: the menus' choices and the sessions the filter keeps, from the index at
/// `data` (read-only).
pub fn apply(data: &std::path::Path, f: &Filter, now: i64) -> Result<(Choices, HashSet<String>)> {
    let store = crate::index::open_store_reader(data)?;
    let q = Query::open(&store)?;
    Ok((choices(&q)?, matching(&q, f, now)?))
}
