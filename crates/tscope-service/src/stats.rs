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
        ..Default::default()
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

/// The 统计 page's span (board Stats: 周 / 月).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Span {
    #[default]
    Week,
    Month,
}

impl Span {
    pub fn days(self) -> i64 {
        match self {
            Span::Week => 7,
            Span::Month => 30,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Span::Week => "这一周",
            Span::Month => "这个月",
        }
    }

    /// The query the page starts from for this span.
    pub fn tql(self) -> String {
        format!("| where started_at > -{}d", self.days())
    }
}

/// The 统计 page (05 M3-7, board Stats): spend, time and sessions of the sessions a TQL
/// filter picks, by project, by day, and the costliest sessions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub span: Span,
    /// The query the numbers are of (the page shows it; editing it works them out again).
    pub tql: String,
    /// "12月6日 – 12月12日".
    pub range: String,
    pub cost_usd: f64,
    pub active_ms: i64,
    pub sessions: usize,
    /// Sessions without a recorded cost among them.
    pub without_cost: usize,
    /// (project, cost), most first; the rest folded into "其他 N 个项目".
    pub by_project: Vec<(String, f64)>,
    /// (day, cost) for each day of the span, oldest first: "6日".
    pub by_day: Vec<(String, f64)>,
    /// The costliest sessions: (path, title, project, cost, active ms).
    pub top: Vec<(String, String, String, f64, i64)>,
}

fn f(r: &[Option<String>], i: usize) -> f64 {
    r.get(i).and_then(|v| v.as_deref()).and_then(|v| v.parse().ok()).unwrap_or(0.0)
}

/// The page for `span`, its sessions picked by `tql` (the span's own query when None): only
/// `where` steps make sense here. Days are counted at `tz_offset_min`.
pub fn page(q: &Query, now: i64, span: Span, tql: Option<&str>, tz_offset_min: i32) -> Result<Page> {
    let tql = tql.map(str::to_string).unwrap_or_else(|| span.tql());
    let picked = tscope_query::tql::compile(&tql, now)?;
    if !picked.contains("SELECT * FROM s0") || picked.contains("GROUP BY") {
        anyhow::bail!("统计页的查询只能写 where（选出哪些会话），不能分组或选列");
    }
    // The sessions picked (this machine's main sessions), and every file of them (subagents
    // pay their part).
    let sel = format!("sel AS (SELECT traj_id, path FROM ({picked}) WHERE {MAIN})");
    let files = "files AS (SELECT t.* FROM trajectories t WHERE t.harness <> 'dataset' \
        AND (t.traj_id IN (SELECT traj_id FROM sel) OR t.path IN (SELECT path FROM sel) \
        OR (t.agent_id IS NOT NULL AND EXISTS (SELECT 1 FROM sel s WHERE t.path LIKE regexp_replace(s.path, '\\.jsonl$', '') || '/%'))))";
    let active = format!(
        "act AS (SELECT traj_id, coalesce(sum(least(gap, {IDLE})), 0)::BIGINT AS ms FROM (
            SELECT traj_id, ts - lag(ts) OVER (PARTITION BY traj_id ORDER BY ts) AS gap FROM steps
            WHERE ts IS NOT NULL AND traj_id IN (SELECT traj_id FROM files)) WHERE gap IS NOT NULL GROUP BY 1)"
    );
    let with = format!("WITH {sel}, {files}, {active}");
    let one =
        |sql: String| -> Result<Vec<Option<String>>> { Ok(q.table(&sql)?.rows.into_iter().next().unwrap_or_default()) };
    let r = one(format!(
        "{with} SELECT coalesce(sum({OWN_COST}), 0), (SELECT coalesce(sum(ms), 0) FROM act),
           (SELECT count(*) FROM sel), (SELECT count(*) FROM trajectories WHERE traj_id IN (SELECT traj_id FROM sel) AND cost_usd IS NULL)
         FROM files"
    ))?;
    let mut p = Page {
        span,
        tql,
        cost_usd: f(&r, 0),
        active_ms: f(&r, 1) as i64,
        sessions: f(&r, 2) as usize,
        without_cost: f(&r, 3) as usize,
        ..Default::default()
    };
    // By project: the working folder's last part.
    let projects = q.table(&format!(
        "{with} SELECT coalesce(nullif(regexp_extract(rtrim(cwd, '/'), '[^/]*$'), ''), '（没有项目）') p, sum({OWN_COST}) c
         FROM files WHERE cost_usd IS NOT NULL GROUP BY 1 ORDER BY 2 DESC, 1"
    ))?;
    let all: Vec<(String, f64)> = projects.rows.iter().map(|r| (r[0].clone().unwrap_or_default(), f(r, 1))).collect();
    if all.len() > 4 {
        let rest: f64 = all[3..].iter().map(|x| x.1).sum();
        p.by_project = all[..3].to_vec();
        p.by_project.push((format!("其他 {} 个项目", all.len() - 3), rest));
    } else {
        p.by_project = all;
    }
    // By day, every day of the span, at the given offset.
    let tz_ms = tz_offset_min as i64 * 60_000;
    let today = (now + tz_ms).div_euclid(86_400_000);
    let first = today - span.days() + 1;
    let days = q.table(&format!(
        "{with} SELECT floor((started + {tz_ms}) / 86400000)::BIGINT d, sum({OWN_COST}) FROM files
         WHERE started IS NOT NULL AND cost_usd IS NOT NULL GROUP BY 1"
    ))?;
    let cost_on = |d: i64| days.rows.iter().find(|r| f(r, 0) as i64 == d).map_or(0.0, |r| f(r, 1));
    p.by_day = (first..=today)
        .map(|d| {
            let (_, _, day) = crate::home::civil(d * 86_400_000 - tz_ms, tz_offset_min);
            (format!("{day}日"), cost_on(d))
        })
        .collect();
    let (_, m1, d1) = crate::home::civil(first * 86_400_000 - tz_ms, tz_offset_min);
    let (_, m2, d2) = crate::home::civil(today * 86_400_000 - tz_ms, tz_offset_min);
    p.range = format!("{m1}月{d1}日 – {m2}月{d2}日");
    // The costliest sessions (their own files' cost).
    let top = q.table(&format!(
        "{with} SELECT t.path, coalesce(t.title, ''), coalesce(regexp_extract(rtrim(t.cwd, '/'), '[^/]*$'), ''),
           {OWN_COST} c, coalesce(a.ms, 0) FROM trajectories t LEFT JOIN act a USING (traj_id)
         WHERE t.traj_id IN (SELECT traj_id FROM sel) AND t.cost_usd IS NOT NULL ORDER BY c DESC, t.path LIMIT 8"
    ))?;
    p.top = top
        .rows
        .iter()
        .map(|r| {
            let s = |i: usize| r[i].clone().unwrap_or_default();
            (s(0), s(1), s(2), f(r, 3), f(r, 4) as i64)
        })
        .collect();
    Ok(p)
}

/// For a front end: the page from the index at `data`.
pub fn page_at(data: &std::path::Path, now: i64, span: Span, tql: Option<&str>, tz_offset_min: i32) -> Result<Page> {
    let store = crate::index::open_store_reader(data)?;
    page(&Query::open_loaded(&store)?, now, span, tql, tz_offset_min)
}

/// Text for `tscope stats --page`.
pub fn page_dump(p: &Page) -> String {
    let mut s = format!("{} · {}\n查询：{}\n", p.span.title(), p.range, p.tql);
    s += &format!(
        "花费 {}（{} 个会话没记花费）· 用时 {} · {} 个会话\n",
        money(p.cost_usd),
        p.without_cost,
        crate::reader::duration_text(p.active_ms),
        p.sessions
    );
    s += "按项目：";
    s += &p.by_project.iter().map(|(n, c)| format!("{n} {}", money(*c))).collect::<Vec<_>>().join("，");
    s += "\n按天：";
    s += &p.by_day.iter().map(|(d, c)| format!("{d} {}", money(*c))).collect::<Vec<_>>().join("，");
    s += "\n花得最多的会话：\n";
    for (_, title, project, c, ms) in &p.top {
        s += &format!("  {title} · {project} · {} · {}\n", money(*c), crate::reader::duration_text(*ms));
    }
    s
}
