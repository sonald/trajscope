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
        Some(7) => "这一周".into(),
        Some(d) => format!("最近 {d} 天"),
        None => "全部".into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// The working folders' last parts, as the list shows them; none is 全部.
    pub projects: Vec<String>,
    /// Active in the last this many days.
    pub days: Option<u32>,
    /// `claude_code`, `codex`, `pi`; none is 全部.
    pub harnesses: Vec<String>,
    pub outcome: Outcome,
}

impl Default for Filter {
    /// design/v4 B2: this week, everything else 全部.
    fn default() -> Self {
        Filter { projects: Vec::new(), days: Some(7), harnesses: Vec::new(), outcome: Outcome::All }
    }
}

impl Filter {
    /// Nothing filtered out.
    pub fn everything() -> Self {
        Filter { days: None, ..Filter::default() }
    }

    /// Anything filtered out (清掉筛选 has something to clear).
    pub fn is_on(&self) -> bool {
        *self != Filter::everything()
    }
}

/// One of the four menus as a front end draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    /// 项目, 时间, 来源, 结果.
    pub name: &'static str,
    /// What is chosen: 全部, shop-api, 2 个, 这一周.
    pub value: String,
    /// Several can be ticked (space ticks one; Enter is done).
    pub multi: bool,
    pub items: Vec<MenuItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: String,
    /// Sessions with it (项目, 来源).
    pub count: Option<usize>,
    pub on: bool,
}

/// The four menus for `f`, their items from `c`.
pub fn menus(f: &Filter, c: &Choices) -> Vec<Menu> {
    let many = |on: &[String], name: &dyn Fn(&str) -> String| match on {
        [] => "全部".to_string(),
        [one] => name(one),
        _ => format!("{} 个", on.len()),
    };
    vec![
        Menu {
            name: "项目",
            value: many(&f.projects, &|p| p.to_string()),
            multi: true,
            items: c
                .projects
                .iter()
                .map(|(p, n)| MenuItem { label: p.clone(), count: Some(*n), on: f.projects.contains(p) })
                .collect(),
        },
        Menu {
            name: "时间",
            value: span_text(f.days),
            multi: false,
            items: SPANS.iter().map(|d| MenuItem { label: span_text(*d), count: None, on: f.days == *d }).collect(),
        },
        Menu {
            name: "来源",
            value: many(&f.harnesses, &|h| harness_name(h).to_string()),
            multi: true,
            items: c
                .harnesses
                .iter()
                .map(|(id, name, n)| MenuItem {
                    label: name.to_string(),
                    count: Some(*n),
                    on: f.harnesses.contains(id),
                })
                .collect(),
        },
        Menu {
            name: "结果",
            value: f.outcome.text().into(),
            multi: false,
            items: OUTCOMES
                .iter()
                .map(|o| MenuItem { label: o.text().into(), count: None, on: f.outcome == *o })
                .collect(),
        },
    ]
}

pub const OUTCOMES: [Outcome; 3] = [Outcome::All, Outcome::Errors, Outcome::Interrupted];

/// Item `item` of menu `menu` picked (space or a click): a multi menu ticks or unticks it, the
/// others choose it.
pub fn pick(f: &mut Filter, c: &Choices, menu: usize, item: usize) {
    let flip = |on: &mut Vec<String>, v: &str| match on.iter().position(|x| x == v) {
        Some(i) => {
            on.remove(i);
        }
        None => on.push(v.to_string()),
    };
    match menu {
        0 => {
            if let Some((p, _)) = c.projects.get(item) {
                flip(&mut f.projects, p);
            }
        }
        1 => {
            if let Some(d) = SPANS.get(item) {
                f.days = *d;
            }
        }
        2 => {
            if let Some((id, _, _)) = c.harnesses.get(item) {
                flip(&mut f.harnesses, id);
            }
        }
        3 => {
            if let Some(o) = OUTCOMES.get(item) {
                f.outcome = *o;
            }
        }
        _ => {}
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
    let any_of = |v: &[String]| v.iter().map(|x| quote(x)).collect::<Vec<_>>().join(", ");
    if !f.projects.is_empty() {
        cond.push(format!("{PROJECT} IN ({})", any_of(&f.projects)));
    }
    if let Some(d) = f.days {
        cond.push(format!("coalesce(ended, started) > {}", now - d as i64 * 86_400_000));
    }
    if !f.harnesses.is_empty() {
        cond.push(format!("harness IN ({})", any_of(&f.harnesses)));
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
