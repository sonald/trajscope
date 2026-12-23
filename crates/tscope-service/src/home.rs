//! What the home page shows (board Home, 05 M2-7): 接着看 (where you last were in a session),
//! the latest sessions with the ones still being written first, and this week's sessions,
//! active time and recorded cost. All from the index's catalog and the reading place kept
//! beside it; nothing is read from the session files.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::reader::{clock, duration_text};

/// The clock (milliseconds since the epoch), or `TSCOPE_NOW` (an RFC 3339 time or
/// milliseconds) when set: screenshots and demos of a fixed week.
pub fn now_ms() -> i64 {
    if let Ok(v) = std::env::var("TSCOPE_NOW")
        && let Some(ms) = v.trim().parse::<i64>().ok().or_else(|| tscope_adapters::parse_iso_millis(v.trim()))
    {
        return ms;
    }
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Whether this is the first open: no index yet, or one with no files in it.
pub fn is_first_open(data: &Path) -> bool {
    match crate::index::open_store_reader(data) {
        Ok(s) => s.files().map_or(true, |f| f.is_empty()),
        Err(_) => true,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecentRow {
    pub path: String,
    pub title: String,
    /// "Claude Code", "Codex", "pi".
    pub harness: &'static str,
    /// The working folder's last part.
    pub project: String,
    /// "12-12 10:14", in the given offset.
    pub when: String,
    pub turns: u32,
    pub steps: u32,
    pub errors: u32,
}

/// The `limit` most recently active sessions in the index, newest first. Claude Code
/// subagents and Codex threads started by another (guardian reviews) are part of their
/// session, not rows of their own; a pi session forked from another is a session of its own.
pub fn recent(data: &Path, limit: usize, tz_offset_min: i32) -> Result<Vec<RecentRow>> {
    let store = crate::index::open_store_reader(data)?;
    let part_of_another =
        |t: &tscope_store::rows::TrajRow| t.agent_id.is_some() || (t.harness == "codex" && t.parent_traj_id.is_some());
    // A dataset's trajectories are on the 数据集 pages, not among this machine's sessions.
    let not_dataset = |t: &tscope_store::rows::TrajRow| t.harness != "dataset";
    let mut rows: Vec<_> =
        store.all_trajectories()?.into_iter().filter(|t| not_dataset(t) && !part_of_another(t)).collect();
    rows.sort_by_key(|t| std::cmp::Reverse(t.ended.or(t.started).unwrap_or(0)));
    rows.truncate(limit);
    Ok(rows.into_iter().map(|t| row(t, tz_offset_min)).collect())
}

/// A session's line in a list.
pub(crate) fn row(t: tscope_store::rows::TrajRow, tz_offset_min: i32) -> RecentRow {
    let harness = match t.harness.as_str() {
        "claude_code" => "Claude Code",
        "codex" => "Codex",
        "pi" => "pi",
        _ => "其他",
    };
    let project = t
        .cwd
        .as_deref()
        .and_then(|c| Path::new(c).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let when = t.ended.or(t.started).map(|ts| date_time(ts, tz_offset_min)).unwrap_or_default();
    let title = t
        .title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| t.first_prompt.clone())
        .unwrap_or_else(|| "（没有标题）".to_string());
    RecentRow {
        path: t.path,
        title,
        harness,
        project,
        when,
        turns: t.n_turns,
        steps: t.n_tool_calls,
        errors: t.n_tool_errors,
    }
}

/// "12-12 10:14".
pub fn date_time(ts: i64, tz_offset_min: i32) -> String {
    let (_, month, day) = civil(ts, tz_offset_min);
    format!("{month:02}-{day:02} {}", clock(ts, tz_offset_min))
}

/// Year, month, day at `ts` in the given offset.
pub(crate) fn civil(ts: i64, tz_offset_min: i32) -> (i64, i64, i64) {
    let secs = ts.div_euclid(1000) + tz_offset_min as i64 * 60;
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

pub(crate) fn day_number(ts: i64, tz_offset_min: i32) -> i64 {
    (ts.div_euclid(1000) + tz_offset_min as i64 * 60).div_euclid(86_400)
}

/// When, as a list says it: 刚刚, 5 分钟前, 今天 11:31, 昨天, 12月9日, 2025年12月9日.
pub fn when_text(ts: i64, now: i64, tz_offset_min: i32) -> String {
    let ago = now - ts;
    if (0..60_000).contains(&ago) {
        return "刚刚".into();
    }
    if (60_000..3_600_000).contains(&ago) {
        return format!("{} 分钟前", ago / 60_000);
    }
    let days = day_number(now, tz_offset_min) - day_number(ts, tz_offset_min);
    let (y, m, d) = civil(ts, tz_offset_min);
    match days {
        0 => format!("今天 {}", clock(ts, tz_offset_min)),
        1 => "昨天".into(),
        _ if y == civil(now, tz_offset_min).0 => format!("{m}月{d}日"),
        _ => format!("{y}年{m}月{d}日"),
    }
}

/// Where you were in a session when you last left it (kept in `reading.json` beside the
/// index: the index can be rebuilt, this is yours).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    pub title: String,
    /// The turn shown (its number, from 1; 0 for what comes before the first prompt).
    pub turn: usize,
    /// The step whose detail was open in it.
    pub step: Option<usize>,
    /// That step in a few words: "cargo test 失败的那一步".
    #[serde(default)]
    pub what: Option<String>,
    /// The event it is at (the strip's mark).
    #[serde(default)]
    pub seq: Option<u32>,
    /// When you left it (milliseconds since the epoch).
    #[serde(default)]
    pub at: Option<i64>,
}

impl Place {
    /// "停在第 3 回合第 5 步".
    pub fn text(&self) -> String {
        match (self.turn, self.step) {
            (0, _) => "停在开头".into(),
            (t, Some(s)) => format!("停在第 {t} 回合第 {s} 步"),
            (t, None) => format!("停在第 {t} 回合"),
        }
    }

    /// The 接着看 card's first line: "停在第 2 回合第 12 步 · cargo test 失败的那一步 · 今天 20:40 看过".
    pub fn line(&self, now: i64, tz_offset_min: i32) -> String {
        let mut out = self.text();
        if let Some(w) = &self.what {
            out += &format!(" · {w}");
        }
        if let Some(at) = self.at {
            let w = when_text(at, now, tz_offset_min);
            let gap = if w.ends_with(|c: char| c.is_ascii_digit()) { " " } else { "" };
            out += &format!(" · {w}{gap}看过");
        }
        out
    }
}

fn place_file(data: &Path) -> PathBuf {
    data.join("reading.json")
}

/// Remember where you are (written whole, then renamed into place).
pub fn save_place(data: &Path, place: &Place) -> Result<()> {
    std::fs::create_dir_all(data)?;
    let tmp = data.join("reading.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(place)?)?;
    std::fs::rename(tmp, place_file(data))?;
    Ok(())
}

/// Where you last were, if that session is still there.
pub fn load_place(data: &Path) -> Option<Place> {
    let p: Place = serde_json::from_slice(&std::fs::read(place_file(data)).ok()?).ok()?;
    Path::new(&p.path).exists().then_some(p)
}

/// A session's row on the home page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeRow {
    pub path: String,
    pub title: String,
    /// The project, or what it is doing now ("正在运行 · 第 3 回合第 41 步").
    pub sub: String,
    /// 刚刚, 今天 11:31, 昨天, 12月9日.
    pub when: String,
    /// Still being written.
    pub live: bool,
    pub errors: u32,
    /// The day it began when not today: 昨天, 12月10日 周四.
    pub day: String,
    /// When it began: 21:30.
    pub clock: String,
    /// shop-api · Claude Code · 3 个回合.
    pub meta: String,
    pub project: String,
    pub harness: String,
    /// shop-api · Claude Code · 今天 18:02–19:01 (a preview's first line).
    pub span: String,
    /// The small strip (design/v4 B2).
    pub track: crate::track::Track,
    /// Working time: "31 分钟".
    pub active: String,
    /// "$1.61"; "0.6 M token" when the harness recorded no cost.
    pub money: String,
    pub has_cost: bool,
    /// What the harness recorded it cost (its own part: a pi fork's copied entries are not).
    pub cost: Option<f64>,
    /// Your message right after you interrupted it (你纠正, as far as the index can tell).
    pub corrected: bool,
}

/// Sessions that began this week (the last 7 days).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Week {
    pub sessions: usize,
    /// Time the agents were working: gaps between records over [`IDLE`] are not counted.
    pub active_ms: i64,
    /// Cost the harnesses recorded, and how many of the sessions recorded none.
    pub cost_usd: f64,
    pub without_cost: usize,
    /// The sessions' strips added up: the model's time and the tools' (working time is the
    /// two), and the time you were away.
    pub model_ms: i64,
    pub tool_ms: i64,
    pub away_ms: i64,
    /// Working time on each of the last 7 days, oldest first: ("6日" … "今天", ms).
    pub days: Vec<(String, i64)>,
    /// "12月6日–12日".
    pub range: String,
}

impl Week {
    pub fn work_ms(&self) -> i64 {
        self.model_ms + self.tool_ms
    }
}

/// A dataset on the home page: its tasks and the share of its samples that passed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeDataset {
    pub name: String,
    pub tasks: usize,
    /// Of the samples with an outcome; None when none has one.
    pub passed: Option<f64>,
}

/// A longer gap between two records is time away, not work.
pub const IDLE: i64 = 5 * 60_000;
pub const WEEK: i64 = 7 * 86_400_000;
/// A small strip this long (working time) fills its column; longer ones end in ›.
pub const TRACK_FULL: i64 = 90 * 60_000;
/// Sessions the home page lists (it shows as many as fit).
pub const HOME_ROWS: usize = 12;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeVm {
    /// Where you left off, and the card's first line ([`Place::line`]).
    pub resume: Option<(Place, String)>,
    /// The session's project · harness · 今天 18:02–19:01.
    pub resume_meta: String,
    pub recent: Vec<HomeRow>,
    pub week: Week,
    pub datasets: Vec<HomeDataset>,
}

/// 周日 … 周六 for a day number (days since 1970-01-01, a Thursday).
fn weekday(day: i64) -> &'static str {
    ["周四", "周五", "周六", "周日", "周一", "周二", "周三"][day.rem_euclid(7) as usize]
}

/// "0.6 M token", "35 K token".
pub fn tokens_text(n: u64) -> String {
    if n >= 100_000 {
        format!("{:.1} M token", n as f64 / 1e6)
    } else if n >= 1000 {
        format!("{} K token", n / 1000)
    } else {
        format!("{n} token")
    }
}

/// "$1.61", "$37".
pub fn money_text(usd: f64) -> String {
    if usd >= 10.0 { format!("${usd:.0}") } else { format!("${usd:.2}") }
}

/// The home page at `now` (milliseconds since the epoch), `limit` sessions listed.
pub fn home(data: &Path, now: i64, limit: usize, tz_offset_min: i32) -> Result<HomeVm> {
    let store = crate::index::open_store_reader(data)?;
    let all: Vec<_> = store.all_trajectories()?;
    let part_of_another =
        |t: &tscope_store::rows::TrajRow| t.agent_id.is_some() || (t.harness == "codex" && t.parent_traj_id.is_some());
    let datasets = home_datasets(data, &all);
    // A dataset's trajectories are on the 数据集 pages, not among this machine's sessions.
    let not_dataset = |t: &tscope_store::rows::TrajRow| t.harness != "dataset";
    let all: Vec<_> = all.into_iter().filter(not_dataset).collect();
    let mut sessions: Vec<_> = all.iter().filter(|t| !part_of_another(t)).cloned().collect();
    sessions.sort_by_key(|t| std::cmp::Reverse(t.ended.or(t.started).unwrap_or(0)));

    let resume = load_place(data).map(|p| {
        let line = p.line(now, tz_offset_min);
        (p, line)
    });
    let resume_meta = resume
        .as_ref()
        .and_then(|(p, _)| sessions.iter().find(|t| t.path == p.path))
        .map(|t| span_meta(t, now, tz_offset_min))
        .unwrap_or_default();

    // The session of 接着看 is on its card, not again in the list.
    let resumed = resume.as_ref().map(|(p, _)| p.path.clone());
    let mut recent: Vec<HomeRow> = sessions
        .iter()
        .filter(|t| resumed.as_deref() != Some(t.path.as_str()))
        .take(limit)
        .map(|t| session_row(&store, t, now, tz_offset_min))
        .collect();
    // The ones still being written first, newest first otherwise.
    recent.sort_by_key(|r| !r.live);

    let today = day_number(now, tz_offset_min);
    let mut week = Week::default();
    let this_week = |t: &&tscope_store::rows::TrajRow| t.started.is_some_and(|s| now - s < WEEK && s <= now);
    let mut by_day = [0i64; 7];
    for t in sessions.iter().filter(this_week) {
        week.sessions += 1;
        // A pi fork's copied entries were paid for in the session it came from.
        match t.cost_usd {
            Some(c) => week.cost_usd += c - t.cost_inherited_usd.unwrap_or(0.0),
            None => week.without_cost += 1,
        }
        // The session's strip: a subagent's work is its call's time there.
        let tr = crate::track::of_row(t);
        week.model_ms += tr.model_ms;
        week.tool_ms += tr.tool_ms;
        week.away_ms += tr.away_ms;
        for (d, ms) in tr.days(tz_offset_min) {
            if let Some(i) = (6 - (today - d)).try_into().ok().filter(|i: &usize| *i < 7) {
                by_day[i] += ms;
            }
        }
    }
    let (_, m0, d0) = civil(now - 6 * 86_400_000, tz_offset_min);
    let (_, m1, d1) = civil(now, tz_offset_min);
    week.range =
        if m0 == m1 { format!("{m0}月{d0}日–{d1}日") } else { format!("{m0}月{d0}日–{m1}月{d1}日") };
    week.days = (0..7)
        .map(|i| {
            let label = if i == 6 {
                "今天".to_string()
            } else {
                format!("{}日", civil(now - (6 - i) as i64 * 86_400_000, tz_offset_min).2)
            };
            (label, by_day[i])
        })
        .collect();
    // Active time and cost of the week's files, subagents included (their work is the
    // session's).
    for t in all.iter().filter(this_week) {
        if part_of_another(t)
            && let Some(c) = t.cost_usd
        {
            week.cost_usd += c;
        }
        week.active_ms += crate::track::of_row(t).active_ms;
    }
    Ok(HomeVm { resume, resume_meta, recent, week, datasets })
}

/// A session's row (主页 and 会话): when, what, its small strip, its time and cost. Reads
/// the index's steps only for a session still being written (where it is now).
pub fn session_row(
    store: &tscope_store::Store,
    t: &tscope_store::rows::TrajRow,
    now: i64,
    tz_offset_min: i32,
) -> HomeRow {
    let live_for = crate::follow::LIVE_FOR.as_millis() as i64;
    let written = std::fs::metadata(&t.path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64);
    let live = written.is_some_and(|w| (0..live_for).contains(&(now - w)));
    let r = row(t.clone(), tz_offset_min);
    let sub = if live {
        // Where it is now: its last step.
        let steps = store.steps(Path::new(&t.path)).unwrap_or_default();
        let last = steps.iter().rev().find(|s| s.traj_id == t.traj_id && s.step > 0);
        match last {
            Some(s) => format!("正在运行 · 第 {} 回合第 {} 步", s.turn, s.step),
            None => "正在运行".into(),
        }
    } else {
        r.project.clone()
    };
    let when = t.ended.or(t.started).map(|ts| when_text(ts, now, tz_offset_min)).unwrap_or_default();
    let track = crate::track::of_row(t);
    let begun = t.started.or(t.ended);
    let today = day_number(now, tz_offset_min);
    let day = begun.map(|ts| day_word(ts, today, tz_offset_min, true)).unwrap_or_default();
    let meta = [r.project.clone(), r.harness.to_string(), format!("{} 个回合", r.turns)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let own = t.cost_usd.map(|c| c - t.cost_inherited_usd.unwrap_or(0.0));
    let tokens = t.tok_in + t.tok_out + t.tok_cache_read + t.tok_cache_write;
    let money = match own {
        Some(c) => money_text(c),
        None if tokens > 0 => tokens_text(tokens),
        None => String::new(),
    };
    HomeRow {
        path: r.path,
        title: r.title,
        sub,
        when,
        live,
        errors: r.errors,
        day,
        clock: begun.map(|ts| clock(ts, tz_offset_min)).unwrap_or_default(),
        meta,
        project: r.project.clone(),
        harness: r.harness.to_string(),
        span: span_meta(t, now, tz_offset_min),
        active: duration_text(track.ms),
        track,
        money,
        has_cost: own.is_some(),
        cost: own,
        corrected: corrected(&t.glyphs),
    }
}

/// "shop-api · Claude Code · 今天 18:02–19:01": where, with what, when.
pub fn span_meta(t: &tscope_store::rows::TrajRow, now: i64, tz_offset_min: i32) -> String {
    let r = row(t.clone(), tz_offset_min);
    let span = match (t.started, t.ended) {
        (Some(a), Some(b)) => {
            let day = match day_word(a, day_number(now, tz_offset_min), tz_offset_min, false) {
                d if d.is_empty() => "今天".to_string(),
                d => d,
            };
            format!("{day} {}–{}", clock(a, tz_offset_min), clock(b, tz_offset_min))
        }
        _ => String::new(),
    };
    [r.project, r.harness.to_string(), span].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// The day `ts` is in, said from `today`: "" (today), 昨天, 12月10日 周四 (the weekday when
/// `weekday`).
fn day_word(ts: i64, today: i64, tz_offset_min: i32, with_weekday: bool) -> String {
    let d = day_number(ts, tz_offset_min);
    let (_, m, dd) = civil(ts, tz_offset_min);
    match today - d {
        0 => String::new(),
        1 => "昨天".into(),
        _ if with_weekday => format!("{m}月{dd}日 {}", weekday(d)),
        _ => format!("{m}月{dd}日"),
    }
}

/// The 接着看 card's strip: the session's strip as the reader draws it, where you stopped on
/// it and the turn you were on.
#[derive(Clone, Debug)]
pub struct ResumeStrip {
    pub path: String,
    pub strip: std::sync::Arc<crate::strip::Strip>,
    pub at: Option<tscope_model::Millis>,
    pub turn: usize,
}

/// Reads the session (once per place: front ends keep it).
pub fn resume_strip(p: &Place, tz_offset_min: i32) -> Option<ResumeStrip> {
    let t = crate::open(Path::new(&p.path)).ok()?;
    let nav = crate::nav::ReaderNav::new(t, false, tz_offset_min);
    let strip = nav.top_strip();
    let at = p.seq.and_then(|s| strip.time_of(s));
    Some(ResumeStrip { path: p.path.clone(), strip, at, turn: p.turn })
}

/// Your message right after an interrupt, from the index's glyphs (the reader also goes by the
/// words of a message, which the index does not keep).
fn corrected(glyphs: &str) -> bool {
    let g: Vec<char> = glyphs.chars().filter(|c| *c != '!').collect();
    g.windows(2).any(|w| w[0] == 'I' && w[1] == 'U')
}

/// Datasets with their tasks and how many samples passed (the outcome rule of
/// [`crate::outcome`], your verdicts included).
fn home_datasets(data: &Path, all: &[tscope_store::rows::TrajRow]) -> Vec<HomeDataset> {
    let labels = crate::outcome::labels_at(data);
    let mut by: std::collections::BTreeMap<&str, (std::collections::HashSet<&str>, usize, usize)> = Default::default();
    for t in all.iter().filter(|t| t.harness == "dataset") {
        let Some(name) = t.dataset.as_deref() else { continue };
        let e = by.entry(name).or_default();
        e.0.insert(t.task_id.as_deref().unwrap_or(&t.native_id));
        let raw = match (t.resolved, t.reward, t.pass_at) {
            (Some(r), _, _) => Some(r),
            (None, Some(r), Some(p)) => Some(r >= p - 1e-9),
            (None, Some(r), None) => Some(r > 0.0),
            _ => None,
        };
        let (human, note) = labels.as_ref().map(|l| crate::outcome::human_of(l, t.traj_id)).unwrap_or_default();
        let o = crate::outcome::decide(
            raw,
            t.infra.unwrap_or(false),
            t.exit_status.as_deref(),
            human.as_deref(),
            note.as_deref(),
        );
        match o.outcome {
            Some("pass") => {
                e.1 += 1;
                e.2 += 1;
            }
            Some(_) => e.2 += 1,
            None => {}
        }
    }
    by.into_iter()
        .map(|(name, (tasks, pass, judged))| HomeDataset {
            name: name.to_string(),
            tasks: tasks.len(),
            passed: (judged > 0).then(|| pass as f64 / judged as f64),
        })
        .collect()
}

/// The home page as text (`tscope home`), for snapshots and scripts.
pub fn dump(h: &HomeVm) -> String {
    let mut out = String::new();
    if let Some((p, text)) = &h.resume {
        out.push_str(&format!("接着看  {}  {text}\n", p.title));
        out.push_str(&format!("        {}\n\n", h.resume_meta));
    }
    out.push_str("最近的会话\n");
    for r in &h.recent {
        let mark = if r.live { "● " } else { "  " };
        let err = if r.errors > 0 { format!("  报错 {}", r.errors) } else { String::new() };
        out.push_str(&format!("{mark}{}  ·  {}  ·  {}{err}\n", r.title, r.sub, r.when));
        let fails = if r.track.failed() > 0 { format!("  ✗ {}", r.track.failed()) } else { String::new() };
        let corrected = if r.corrected { "  你纠正" } else { "" };
        out.push_str(&format!(
            "    {}{}  {}  {}{corrected}  {} 段{fails}  {}  {}\n",
            r.day,
            if r.day.is_empty() { "" } else { " " },
            r.clock,
            r.meta,
            r.track.turns.len(),
            r.active,
            r.money
        ));
    }
    out.push_str(&format!("\n这一周  {}\n", week_text(&h.week)));
    let w = &h.week;
    out.push_str(&format!(
        "  {}  在干活 {}：模型在想 {}，跑工具 {}，你离开 {}\n",
        w.range,
        duration_text(w.work_ms()),
        duration_text(w.model_ms),
        duration_text(w.tool_ms),
        duration_text(w.away_ms)
    ));
    let days: Vec<String> = w.days.iter().map(|(l, ms)| format!("{l} {}", duration_text(*ms))).collect();
    out.push_str(&format!("  每天：{}\n", days.join(" · ")));
    for d in &h.datasets {
        let pass = d.passed.map(|p| format!("{:.0}%", p * 100.0)).unwrap_or_else(|| "没有评测".into());
        out.push_str(&format!("数据集  {}  {} 题 · {pass}\n", d.name, d.tasks));
    }
    out
}

/// "41 个会话 · 运行 18 小时 · 花费 $63（2 个会话没有记花费）".
pub fn week_text(w: &Week) -> String {
    format!("{} 个会话 · 运行 {} · {}", w.sessions, duration_text(w.active_ms), cost_text(w))
}

pub fn cost_text(w: &Week) -> String {
    let cost = if w.cost_usd >= 10.0 { format!("${:.0}", w.cost_usd) } else { format!("${:.2}", w.cost_usd) };
    if w.without_cost > 0 {
        format!("花费 {cost}（{} 个会话没有记花费）", w.without_cost)
    } else {
        format!("花费 {cost}")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn when_texts() {
        let now = 1_797_070_440_000; // 2026-12-12 10:14 UTC
        let w = |ago: i64| super::when_text(now - ago, now, 0);
        assert_eq!(w(10_000), "刚刚");
        assert_eq!(w(5 * 60_000), "5 分钟前");
        assert_eq!(w(2 * 3_600_000), "今天 08:14");
        assert_eq!(w(20 * 3_600_000), "昨天");
        assert_eq!(w(3 * 86_400_000), "12月9日");
        assert_eq!(w(400 * 86_400_000), "2025年11月7日");
    }

    #[test]
    fn dates() {
        // 2026-12-12T10:14:00Z
        assert_eq!(super::date_time(1_797_070_440_000, 0), "12-12 10:14");
        assert_eq!(super::date_time(1_797_070_440_000, 14 * 60), "12-13 00:14");
        assert_eq!(super::date_time(0, 0), "01-01 00:00");
    }
}
