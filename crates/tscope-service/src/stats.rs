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

/// One day of the 统计 page: its label ("6日", the last "今天"), the time the agents worked on it
/// (the sessions' strips: the model's and the tools' time) and what the sessions begun on it cost.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    pub label: String,
    pub work_ms: i64,
    pub cost_usd: f64,
}

/// A project on the 统计 page: what its sessions cost (and how many recorded none), the time
/// they worked, how many there are, and the checks in them that did not pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectLine {
    pub name: String,
    pub cost_usd: f64,
    pub without_cost: usize,
    pub work_ms: i64,
    pub sessions: usize,
    pub fails: usize,
}

/// The 统计 page (05 M3-7, design/v4 b2-stats): what the sessions a TQL filter picks cost, the
/// time they worked (from their strips, as the home page's 这一周), the checks that did not pass,
/// by day, by project, and the costliest sessions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub span: Span,
    /// The query the numbers are of (the page shows it; editing it works them out again).
    pub tql: String,
    /// "12月6日–12日".
    pub range: String,
    pub cost_usd: f64,
    /// Sessions without a recorded cost, and the tokens they used.
    pub without_cost: usize,
    pub tokens_without_cost: u64,
    /// The sessions' strips added up: the model's time, the tools', and you away.
    pub model_ms: i64,
    pub tool_ms: i64,
    pub away_ms: i64,
    pub sessions: usize,
    pub projects: usize,
    /// Checks that did not pass, and in how many sessions.
    pub fails: usize,
    pub failed_sessions: usize,
    /// Each day of the span, oldest first.
    pub days: Vec<Day>,
    /// Most cost first; past [`PROJECTS`] folded into "其他 N 个项目".
    pub by_project: Vec<ProjectLine>,
    /// The costliest sessions (their subagents' part included), as the session list shows them.
    pub top: Vec<crate::home::HomeRow>,
}

impl Page {
    /// Working time: the model's and the tools'.
    pub fn work_ms(&self) -> i64 {
        self.model_ms + self.tool_ms
    }
}

/// Projects listed by name on the 统计 page; the rest are one line.
pub const PROJECTS: usize = 6;
/// The costliest sessions listed.
pub const TOP: usize = 8;

/// The page for `span`, its sessions picked by `tql` (the span's own query when None): only
/// `where` steps make sense here. Days are counted at `tz_offset_min`.
pub fn page(
    store: &tscope_store::Store,
    q: &Query,
    now: i64,
    span: Span,
    tql: Option<&str>,
    tz_offset_min: i32,
) -> Result<Page> {
    let tql = tql.map(str::to_string).unwrap_or_else(|| span.tql());
    let picked = tscope_query::tql::compile(&tql, now)?;
    if !picked.contains("SELECT * FROM s0") || picked.contains("GROUP BY") {
        anyhow::bail!("统计页的查询只能写 where（选出哪些会话），不能分组或选列");
    }
    // The sessions picked (this machine's main sessions).
    let sel = q.table(&format!("SELECT traj_id FROM ({picked}) WHERE {MAIN}"))?;
    let sel: std::collections::HashSet<u64> =
        sel.rows.into_iter().filter_map(|r| r.into_iter().next().flatten()?.parse().ok()).collect();
    let all: Vec<tscope_store::rows::TrajRow> =
        store.all_trajectories()?.into_iter().filter(|t| t.harness != "dataset").collect();
    let mut sessions: Vec<&tscope_store::rows::TrajRow> = all.iter().filter(|t| sel.contains(&t.traj_id)).collect();
    sessions.sort_by(|a, b| a.path.cmp(&b.path).then(a.traj_id.cmp(&b.traj_id)));
    // Every other file of them pays its part to its session: a subagent's (in the session's
    // folder), a Codex thread another started, another trajectory of the same file.
    let index_of = |t: &tscope_store::rows::TrajRow| -> Option<usize> {
        if let Some(i) = sessions.iter().position(|s| s.traj_id == t.traj_id) {
            return Some(i);
        }
        if let Some(p) = &t.parent_traj_id
            && t.harness == "codex"
            && let Some(i) = sessions.iter().position(|s| &s.traj_id == p)
        {
            return Some(i);
        }
        if let Some(i) = sessions.iter().position(|s| s.path == t.path) {
            return Some(i);
        }
        t.agent_id.as_ref()?;
        sessions.iter().position(|s| {
            let dir = s.path.strip_suffix(".jsonl").unwrap_or(&s.path);
            t.path.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/'))
        })
    };
    let own = |t: &tscope_store::rows::TrajRow| t.cost_usd.map(|c| c - t.cost_inherited_usd.unwrap_or(0.0));
    let mut cost = vec![0.0f64; sessions.len()];
    for t in &all {
        if let (Some(i), Some(c)) = (index_of(t), own(t)) {
            cost[i] += c;
        }
    }

    let tz_ms = tz_offset_min as i64 * 60_000;
    let today = crate::home::day_number(now, tz_offset_min);
    let first = today - span.days() + 1;
    let mut p = Page { span, tql, sessions: sessions.len(), ..Default::default() };
    p.days = (first..=today)
        .map(|d| {
            let label = if d == today {
                "今天".to_string()
            } else {
                format!("{}日", crate::home::civil(d * 86_400_000 - tz_ms, tz_offset_min).2)
            };
            Day { label, ..Default::default() }
        })
        .collect();
    let (_, m0, d0) = crate::home::civil(first * 86_400_000 - tz_ms, tz_offset_min);
    let (_, m1, d1) = crate::home::civil(now, tz_offset_min);
    p.range = if m0 == m1 { format!("{m0}月{d0}日–{d1}日") } else { format!("{m0}月{d0}日–{m1}月{d1}日") };
    let mut projects: Vec<ProjectLine> = Vec::new();
    for (i, t) in sessions.iter().enumerate() {
        let tr = crate::track::of_row(t);
        let recorded = own(t).is_some();
        p.cost_usd += cost[i];
        if !recorded {
            p.without_cost += 1;
            p.tokens_without_cost += t.tok_in + t.tok_out + t.tok_cache_read + t.tok_cache_write;
        }
        p.model_ms += tr.model_ms;
        p.tool_ms += tr.tool_ms;
        p.away_ms += tr.away_ms;
        p.fails += tr.failed();
        p.failed_sessions += usize::from(tr.failed() > 0);
        for (d, ms) in tr.days(tz_offset_min) {
            if let Some(day) = usize::try_from(d - first).ok().and_then(|k| p.days.get_mut(k)) {
                day.work_ms += ms;
            }
        }
        if let Some(day) = t
            .started
            .map(|s| crate::home::day_number(s, tz_offset_min))
            .and_then(|d| usize::try_from(d - first).ok())
            .and_then(|k| p.days.get_mut(k))
        {
            day.cost_usd += cost[i];
        }
        let name = crate::home::row((*t).clone(), tz_offset_min).project;
        let name = if name.is_empty() { "（没有项目）".to_string() } else { name };
        let line = match projects.iter_mut().find(|x| x.name == name) {
            Some(x) => x,
            None => {
                projects.push(ProjectLine { name, ..Default::default() });
                projects.last_mut().expect("just pushed")
            }
        };
        line.cost_usd += cost[i];
        line.without_cost += usize::from(!recorded);
        line.work_ms += tr.model_ms + tr.tool_ms;
        line.sessions += 1;
        line.fails += tr.failed();
    }
    p.projects = projects.len();
    projects
        .sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd).then(b.work_ms.cmp(&a.work_ms)).then(a.name.cmp(&b.name)));
    if projects.len() > PROJECTS {
        let rest = projects.split_off(PROJECTS - 1);
        let mut other = ProjectLine { name: format!("其他 {} 个项目", rest.len()), ..Default::default() };
        for x in rest {
            other.cost_usd += x.cost_usd;
            other.without_cost += x.without_cost;
            other.work_ms += x.work_ms;
            other.sessions += x.sessions;
            other.fails += x.fails;
        }
        projects.push(other);
    }
    p.by_project = projects;
    // The costliest: the ones that recorded a cost, most first.
    let mut order: Vec<usize> = (0..sessions.len()).filter(|&i| own(sessions[i]).is_some()).collect();
    order.sort_by(|&a, &b| cost[b].total_cmp(&cost[a]).then(sessions[a].path.cmp(&sessions[b].path)));
    p.top = order
        .into_iter()
        .take(TOP)
        .map(|i| {
            let mut r = crate::home::session_row(store, sessions[i], now, tz_offset_min);
            r.money = crate::home::money_text(cost[i]);
            r
        })
        .collect();
    Ok(p)
}

/// For a front end: the page from the index at `data`.
pub fn page_at(data: &std::path::Path, now: i64, span: Span, tql: Option<&str>, tz_offset_min: i32) -> Result<Page> {
    let store = crate::index::open_store_reader(data)?;
    let q = Query::open_loaded(&store)?;
    page(&store, &q, now, span, tql, tz_offset_min)
}

/// Text for `tscope stats --page`.
pub fn page_dump(p: &Page) -> String {
    use crate::reader::duration_text;
    let mut s = format!("{} · {}\n查询：{}\n", p.span.title(), p.range, p.tql);
    s += &format!(
        "花费 {}（{} 个会话没记花费）· 在干活 {}（你离开 {}）· {} 个会话，{} 个项目 · {} 次检查没通过，在 {} 个会话里\n",
        money(p.cost_usd),
        p.without_cost,
        duration_text(p.work_ms()),
        duration_text(p.away_ms),
        p.sessions,
        p.projects,
        p.fails,
        p.failed_sessions,
    );
    s += "按项目：";
    s += &p
        .by_project
        .iter()
        .map(|x| format!("{} {} · {}", x.name, money(x.cost_usd), duration_text(x.work_ms)))
        .collect::<Vec<_>>()
        .join("，");
    s += "\n按天：";
    s += &p
        .days
        .iter()
        .map(|d| format!("{} {} {}", d.label, duration_text(d.work_ms), money(d.cost_usd)))
        .collect::<Vec<_>>()
        .join("，");
    s += "\n花得最多的会话：\n";
    for r in &p.top {
        s += &format!("  {} · {} · {} · {}\n", r.title, r.project, r.money, r.active);
    }
    s
}

/// One of the four numbers on top: the number, what it is, and a line under it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Figure {
    pub big: String,
    pub label: &'static str,
    pub sub: String,
}

impl Page {
    /// 花费, 在干活, 个会话, 次检查没通过 — as both front ends show them.
    pub fn figures(&self) -> [Figure; 4] {
        use crate::reader::duration_text;
        let cost_sub = if self.without_cost > 0 && self.tokens_without_cost > 0 {
            format!(
                "另有 {} 个会话没记花费，用了 {}",
                self.without_cost,
                crate::home::tokens_text(self.tokens_without_cost)
            )
        } else if self.without_cost > 0 {
            format!("另有 {} 个会话没记花费", self.without_cost)
        } else {
            "每个会话都记了花费".into()
        };
        let away =
            if self.away_ms > 0 { format!("另有 {}你离开", duration_text(self.away_ms)) } else { String::new() };
        let fails =
            if self.fails > 0 { format!("在 {} 个会话里", self.failed_sessions) } else { "都通过了".into() };
        [
            Figure { big: cents_text(self.cost_usd), label: "花费", sub: cost_sub },
            Figure { big: duration_text(self.work_ms()), label: "在干活", sub: away },
            Figure { big: self.sessions.to_string(), label: "个会话", sub: format!("{} 个项目", self.projects) },
            Figure { big: self.fails.to_string(), label: "次检查没通过", sub: fails },
        ]
    }

    /// 时间花在哪: (kind, what, ms) — the model's, the tools', you away.
    pub fn split(&self) -> [(&'static str, &'static str, i64); 3] {
        [("model", "模型在想", self.model_ms), ("tool", "跑工具", self.tool_ms), ("away", "你离开", self.away_ms)]
    }
}

/// "$37.29": the 统计 page's dollars, with cents.
pub fn cents_text(usd: f64) -> String {
    format!("${usd:.2}")
}

/// A day's working time over its bar: "8.5 时", "40 分"; nothing for none.
pub fn hours_text(ms: i64) -> String {
    if ms <= 0 {
        String::new()
    } else if ms < 3_600_000 {
        format!("{} 分", ((ms + 30_000) / 60_000).max(1))
    } else {
        format!("{:.1} 时", ms as f64 / 3_600_000.0)
    }
}

/// A day's cost over its bar: "$10", "$0.42"; nothing for none.
pub fn dollars_text(usd: f64) -> String {
    if usd <= 0.0 {
        String::new()
    } else if usd < 1.0 {
        format!("${usd:.2}")
    } else {
        format!("${usd:.0}")
    }
}
