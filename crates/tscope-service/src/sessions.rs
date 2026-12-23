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
}

/// Reads the session (front ends keep the last few).
pub fn preview(path: &str, tz_offset_min: i32) -> Option<Preview> {
    let t = crate::open(Path::new(path)).ok()?;
    let nav = crate::nav::ReaderNav::new(t, false, tz_offset_min);
    Some(Preview { path: path.into(), overview: nav.overview(), strip: nav.top_strip() })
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

/// A row as JSON for the terminal (主页 and 会话 draw the same).
pub fn row_json(r: &HomeRow) -> Value {
    json!({
        "path": r.path, "title": r.title, "sub": r.sub, "when": r.when, "live": r.live, "errors": r.errors > 0,
        "day": r.day, "clock": r.clock, "meta": r.meta, "span": r.span,
        "fails": r.track.failed(), "active": r.active, "money": r.money, "has_cost": r.has_cost,
        "corrected": r.corrected, "track": crate::track::json(&r.track), "long": r.track.ms > crate::home::TRACK_FULL,
    })
}
