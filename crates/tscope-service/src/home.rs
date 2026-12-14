//! What the home page shows (board Home, 05 M2-7): 接着看 (where you last were in a session),
//! the latest sessions with the ones still being written first, and this week's sessions,
//! active time and recorded cost. All from the index's catalog and the reading place kept
//! beside it; nothing is read from the session files.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::reader::{clock, duration_text};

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
    let title = t.title.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "（没有标题）".to_string());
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

fn day_number(ts: i64, tz_offset_min: i32) -> i64 {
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    pub title: String,
    /// The turn shown (its number, from 1; 0 for what comes before the first prompt).
    pub turn: usize,
    /// The step whose detail was open in it.
    pub step: Option<usize>,
}

impl Place {
    /// "读到第 3 回合第 5 步".
    pub fn text(&self) -> String {
        match (self.turn, self.step) {
            (0, _) => "读到开头".into(),
            (t, Some(s)) => format!("读到第 {t} 回合第 {s} 步"),
            (t, None) => format!("读到第 {t} 回合"),
        }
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
#[derive(Clone, Debug, PartialEq)]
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
}

/// A longer gap between two records is time away, not work.
pub const IDLE: i64 = 5 * 60_000;
pub const WEEK: i64 = 7 * 86_400_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeVm {
    pub resume: Option<(Place, String)>,
    pub recent: Vec<HomeRow>,
    pub week: Week,
}

/// The home page at `now` (milliseconds since the epoch), `limit` sessions listed.
pub fn home(data: &Path, now: i64, limit: usize, tz_offset_min: i32) -> Result<HomeVm> {
    let resume = load_place(data).map(|p| {
        let t = p.text();
        (p, t)
    });
    let store = crate::index::open_store_reader(data)?;
    let all: Vec<_> = store.all_trajectories()?;
    let part_of_another =
        |t: &tscope_store::rows::TrajRow| t.agent_id.is_some() || (t.harness == "codex" && t.parent_traj_id.is_some());
    // A dataset's trajectories are on the 数据集 pages, not among this machine's sessions.
    let not_dataset = |t: &tscope_store::rows::TrajRow| t.harness != "dataset";
    let all: Vec<_> = all.into_iter().filter(not_dataset).collect();
    let mut sessions: Vec<_> = all.iter().filter(|t| !part_of_another(t)).cloned().collect();
    sessions.sort_by_key(|t| std::cmp::Reverse(t.ended.or(t.started).unwrap_or(0)));

    let live_for = crate::follow::LIVE_FOR.as_millis() as i64;
    let written = |p: &str| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
    };
    let mut recent: Vec<HomeRow> = sessions
        .iter()
        .take(limit)
        .map(|t| {
            let live = written(&t.path).is_some_and(|w| (0..live_for).contains(&(now - w)));
            let r = row(t.clone(), tz_offset_min);
            let sub = if live {
                // Where it is now: its last step.
                let last = store.steps(Path::new(&t.path)).ok().and_then(|s| s.into_iter().rev().find(|s| s.step > 0));
                match last {
                    Some(s) => format!("正在运行 · 第 {} 回合第 {} 步", s.turn, s.step),
                    None => "正在运行".into(),
                }
            } else {
                r.project.clone()
            };
            let when = t.ended.or(t.started).map(|ts| when_text(ts, now, tz_offset_min)).unwrap_or_default();
            HomeRow { path: r.path, title: r.title, sub, when, live, errors: r.errors }
        })
        .collect();
    // The ones still being written first, newest first otherwise.
    recent.sort_by_key(|r| !r.live);

    let mut week = Week::default();
    for t in sessions.iter().filter(|t| t.started.is_some_and(|s| now - s < WEEK && s <= now)) {
        week.sessions += 1;
        // A pi fork's copied entries were paid for in the session it came from.
        match t.cost_usd {
            Some(c) => week.cost_usd += c - t.cost_inherited_usd.unwrap_or(0.0),
            None => week.without_cost += 1,
        }
    }
    // Active time and cost of the week's files, subagents included (their work is the
    // session's).
    for t in all.iter().filter(|t| t.started.is_some_and(|s| now - s < WEEK && s <= now)) {
        if part_of_another(t)
            && let Some(c) = t.cost_usd
        {
            week.cost_usd += c;
        }
        let Ok(steps) = store.steps(Path::new(&t.path)) else { continue };
        let mut ts: Vec<i64> = steps.iter().filter(|s| s.traj_id == t.traj_id).filter_map(|s| s.ts).collect();
        ts.sort_unstable();
        week.active_ms += ts.windows(2).map(|w| (w[1] - w[0]).min(IDLE)).sum::<i64>();
    }
    Ok(HomeVm { resume, recent, week })
}

/// The home page as text (`tscope home`), for snapshots and scripts.
pub fn dump(h: &HomeVm) -> String {
    let mut out = String::new();
    if let Some((p, text)) = &h.resume {
        out.push_str(&format!("接着看  {}  {text}\n\n", p.title));
    }
    out.push_str("最近的会话\n");
    for r in &h.recent {
        let mark = if r.live { "● " } else { "  " };
        let err = if r.errors > 0 { format!("  报错 {}", r.errors) } else { String::new() };
        out.push_str(&format!("{mark}{}  ·  {}  ·  {}{err}\n", r.title, r.sub, r.when));
    }
    out.push_str(&format!("\n这一周  {}\n", week_text(&h.week)));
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
