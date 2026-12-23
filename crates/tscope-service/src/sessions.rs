//! The 会话 page (design/v4 B2): every session, newest first, in days ("今天 3 个会话 · 1 小时
//! 19 分 · $3.45"), each a row with its small strip; on the right the selected one's preview
//! (the 概览's sentence, numbers, what is worth a look, files, turns, and its strip).

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use serde_json::{Value, json};

use crate::home::{HomeRow, money_text, session_row};
use crate::overview::Overview;
use crate::reader::duration_text;
use crate::strip::Strip;

/// Sessions the page lists at most (newest first).
pub const MAX_ROWS: usize = 2000;

/// The sessions on this machine, newest first by when they began.
pub fn rows(data: &Path, now: i64, tz_offset_min: i32) -> Result<Vec<HomeRow>> {
    let store = crate::index::open_store_reader(data)?;
    let mut all: Vec<_> = store
        .all_trajectories()?
        .into_iter()
        // Subagents and Codex threads another started are part of their session; datasets
        // are on their own pages.
        .filter(|t| {
            t.harness != "dataset" && t.agent_id.is_none() && !(t.harness == "codex" && t.parent_traj_id.is_some())
        })
        .collect();
    all.sort_by_key(|t| std::cmp::Reverse(t.started.or(t.ended).unwrap_or(0)));
    all.truncate(MAX_ROWS);
    Ok(all.iter().map(|t| session_row(&store, t, now, tz_offset_min)).collect())
}

/// A day of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct DayGroup {
    /// 今天, 昨天, 12月10日 周四.
    pub label: String,
    /// "3 个会话 · 1 小时 19 分 · $3.45".
    pub text: String,
    /// Its rows: `start..start + len` of the list.
    pub start: usize,
    pub len: usize,
}

/// The list's days (its rows are newest first, so a day's rows are together).
pub fn groups(rows: &[HomeRow]) -> Vec<DayGroup> {
    let mut out: Vec<DayGroup> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        match out.last_mut() {
            Some(g) if rows[g.start].day == r.day => g.len += 1,
            _ => out.push(DayGroup {
                label: if r.day.is_empty() { "今天".into() } else { r.day.clone() },
                text: String::new(),
                start: i,
                len: 1,
            }),
        }
    }
    for g in &mut out {
        let day = &rows[g.start..g.start + g.len];
        let ms: i64 = day.iter().map(|r| r.track.ms).sum();
        let cost: f64 = day.iter().filter_map(|r| r.cost).sum();
        let mut parts = vec![format!("{} 个会话", g.len)];
        if ms > 0 {
            parts.push(duration_text(ms));
        }
        if day.iter().any(|r| r.cost.is_some()) {
            parts.push(money_text(cost));
        }
        g.text = parts.join(" · ");
    }
    out
}

/// The selected session on the right.
#[derive(Clone, Debug)]
pub struct Preview {
    pub path: String,
    pub overview: Overview,
    pub strip: Arc<Strip>,
    /// The session as read, and its steps as the reader shows them (a search hit's).
    pub traj: Arc<tscope_model::Trajectory>,
    pub steps: std::collections::HashMap<u32, crate::reader::StepVm>,
}

/// Reads the session (front ends keep the last few).
pub fn preview(path: &str, tz_offset_min: i32) -> Option<Preview> {
    let t = crate::open(Path::new(path)).ok()?;
    let nav = crate::nav::ReaderNav::new(t, false, tz_offset_min);
    let steps = nav
        .model
        .turns
        .iter()
        .flat_map(|t| crate::reader::steps_in(t).into_iter().map(|s| (s.seq, s.clone())))
        .collect();
    let (overview, strip) = (nav.overview(), nav.top_strip());
    Some(Preview { path: path.into(), overview, strip, traj: Arc::new(nav.traj), steps })
}

/// A search hit as the 会话 page shows it without opening the session (design/v4 b2-search):
/// the call and how it went, the start of its output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HitView {
    /// 测试, 命令, 读 … (the reader's tag); empty for what is not a tool call.
    pub tag: String,
    /// What it ran or did: the command, "读 src/lib.rs".
    pub title: String,
    /// "✗ 1 项失败 · 退出码 101 · 14 秒", "通过 · 3 秒".
    pub outcome: String,
    pub failed: bool,
    /// The output's first lines, and which of them say something failed.
    pub output: Vec<String>,
    pub bad: Vec<usize>,
}

/// Lines of output a hit's preview shows at most.
pub const HIT_LINES: usize = 40;

impl Preview {
    /// The hit at `seq` (a tool call: its step and output; anything else: nothing more than the
    /// hit's own excerpt).
    pub fn hit(&self, seq: u32) -> Option<HitView> {
        let s = self.steps.get(&seq)?;
        let d = crate::detail::step_detail(&self.traj, seq, 0).ok();
        let failed = matches!(s.status, crate::reader::StepStatus::Failed | crate::reader::StepStatus::Interrupted);
        let mut said: Vec<String> = s.outcome.clone().into_iter().collect();
        if let Some(c) = d.as_ref().and_then(|d| d.exit_code).filter(|c| *c != 0)
            && !said.iter().any(|o| o.contains("退出码"))
        {
            said.push(format!("退出码 {c}"));
        }
        if let Some(ms) = s.duration_ms {
            said.push(duration_text(ms));
        }
        let output: Vec<String> = d
            .map(|d| d.output_head.lines().take(HIT_LINES).map(|l| l.replace('\t', "    ")).collect())
            .unwrap_or_default();
        let bad = output.iter().enumerate().filter(|(_, l)| says_failed(l)).map(|(i, _)| i).collect();
        let title = s.detail.clone().unwrap_or_else(|| s.title.clone());
        Some(HitView { tag: s.tag.into(), title, outcome: said.join(" · "), failed, output, bad })
    }
}

/// An output line that says something failed: `… FAILED`, `panicked at`, `error:`.
fn says_failed(l: &str) -> bool {
    let t = l.trim_start();
    l.contains("FAILED")
        || l.contains("panicked at")
        || t.starts_with("error")
        || t.starts_with("Error")
        || t.starts_with("FAIL ")
        || l.contains("AssertionError")
        || l.contains("Traceback")
}

/// The 概览 as JSON for the terminal, with each turn's rounds at one scale (the longest turn's):
/// `tracks` maps a turn's number to its parts `[kind, from, to]` (0..1).
pub fn overview_json(o: &Overview, strip: &Strip) -> Value {
    let mut v = serde_json::to_value(o).unwrap_or(Value::Null);
    let longest = strip.turns.iter().map(|t| t.b - t.a).max().unwrap_or(1).max(1) as f64;
    let tracks: serde_json::Map<String, Value> = strip
        .turns
        .iter()
        .map(|t| {
            let f = |ms: i64| (ms - t.a) as f64 / longest;
            let parts: Vec<Value> =
                t.rounds.iter().flat_map(|r| &r.parts).map(|p| json!([p.kind, f(p.a), f(p.b)])).collect();
            (t.index.to_string(), Value::Array(parts))
        })
        .collect();
    v["tracks"] = Value::Object(tracks);
    v["source"] = crate::overview::SOURCE_NOTE.into();
    v
}

/// The turn (its index) the record at `seq` is in.
pub fn turn_index(strip: &Strip, seq: u32) -> Option<usize> {
    let t = strip.time_of(seq)?;
    strip.turns.iter().find(|x| x.a <= t && t <= x.b).map(|x| x.index)
}

/// A search hit as JSON for the terminal.
/// The line over a search's results: how many, in how many sessions, how many the filters
/// dropped.
pub fn found_status(
    found: &[crate::find::SessionHits],
    every: usize,
    total: usize,
    query: &str,
    searching: bool,
) -> String {
    let query = query.trim();
    let filtered = found.len() < every;
    let shown: usize = found.iter().map(|s| s.hits.len() + s.more).sum();
    if searching && found.is_empty() {
        "正在找…".into()
    } else if found.is_empty() && filtered {
        format!("筛选后没有“{query}”")
    } else if found.is_empty() {
        format!("没有找到“{query}”")
    } else if filtered {
        format!("{shown} 处，在 {} 个会话里 · 筛掉了 {} 个会话", found.len(), every - found.len())
    } else if total > crate::find::MAX_HITS {
        format!("{total} 处，列出最相关的 {} 处所在的 {} 个会话", crate::find::MAX_HITS, found.len())
    } else {
        format!("{total} 处，在 {} 个会话里 · 最相关的在前", found.len())
    }
}

/// A search that found nothing (design/v4 b3-states 搜不到): said in the middle of the list.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NoHits {
    /// "13 个会话里没有“kubernetes rollout”"
    pub title: String,
    /// "筛选正在筛掉 11 个会话；清掉筛选再找一次", when the filters hide sessions.
    pub sub: Option<String>,
    /// The filters hide sessions where it is found: "在全部会话里找" (clear the filters) helps.
    pub clear: bool,
}

/// What to say when `query` found nothing among the `kept` sessions the filters keep, out
/// of `every`; `hidden_hits` sessions the filters hide do have it.
pub fn no_hits(query: &str, kept: usize, every: usize, hidden_hits: usize) -> NoHits {
    let query = query.trim();
    let dropped = every.saturating_sub(kept);
    let title = format!("{kept} 个会话里没有“{query}”");
    let sub = match (dropped, hidden_hits) {
        (0, _) => None,
        (d, 0) => Some(format!("筛选正在筛掉 {d} 个会话，那里面也没有")),
        (d, h) => Some(format!("筛选正在筛掉 {d} 个会话，其中 {h} 个有；清掉筛选再找一次")),
    };
    NoHits { title, sub, clear: dropped > 0 && hidden_hits > 0 }
}

/// Nothing indexed at all (the first time, or every folder empty): one line on 主页 and 会话.
pub const NO_SESSIONS: &str = "没找到会话。去设置 › 来源添加目录";

pub fn hit_json(h: &crate::find::Hit) -> Value {
    json!({
        "label": h.label, "excerpt": h.excerpt, "mark": h.mark, "tag": h.tag, "code": h.code,
        "outcome": h.outcome, "failed": h.failed, "at": h.at, "path": h.path,
    })
}

/// A row as JSON for the terminal (主页 and 会话 draw the same).
pub fn row_json(r: &HomeRow) -> Value {
    json!({
        "path": r.path, "title": r.title, "sub": r.sub, "when": r.when, "live": r.live, "errors": r.errors > 0,
        "day": r.day, "clock": r.clock, "meta": r.meta, "span": r.span,
        "fails": r.track.failed(), "active": r.active, "money": r.money, "has_cost": r.has_cost,
        "corrected": r.corrected, "track": crate::track::json(&r.track), "long": r.track.ms > crate::home::TRACK_FULL,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_found_says_whether_clearing_the_filters_helps() {
        let n = no_hits(" kubernetes rollout ", 13, 24, 2);
        assert_eq!(n.title, "13 个会话里没有“kubernetes rollout”");
        assert_eq!(n.sub.as_deref(), Some("筛选正在筛掉 11 个会话，其中 2 个有；清掉筛选再找一次"));
        assert!(n.clear);
        let n = no_hits("x", 13, 24, 0);
        assert_eq!(n.sub.as_deref(), Some("筛选正在筛掉 11 个会话，那里面也没有"));
        assert!(!n.clear);
        let n = no_hits("x", 24, 24, 0);
        assert_eq!((n.sub, n.clear), (None, false));
    }
}
