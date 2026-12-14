//! The 时间线 page (05 M5-1, 03 §3.4, board Read-timeline): four lanes — 你, 模型, 工具,
//! 子代理 — over the session's time, with long absences squeezed into a short break, cut into
//! pixels by the core so a front end only draws.
//!
//! Who had each moment is the overview's rule (03 §5.5): every gap between two records goes to
//! what the later one says happened, so the lanes never overlap and add up to the session. A
//! wait for you over 15 minutes, and an absence the record states, become a break of fixed
//! width; the first 15 minutes of a long wait stay in 你.
//!
//! Spans closer than a pixel to each other in a lane are drawn as one (`count` says how many),
//! so a 6000-step turn costs as many rectangles as the track has pixels.

use serde::Serialize;
use tscope_model::{EventKind, Millis, ToolKind, Trajectory, TurnOrigin};

use crate::overview::AWAY_AFTER;
use crate::reader::{HighlightKind, ReaderModel};

/// Width of a squeezed absence, in pixels.
pub const BREAK_PX: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    You,
    Model,
    Tools,
    Subagents,
}

impl Lane {
    pub const ALL: [Lane; 4] = [Lane::You, Lane::Model, Lane::Tools, Lane::Subagents];

    pub fn name(self) -> &'static str {
        match self {
            Lane::You => "你",
            Lane::Model => "模型",
            Lane::Tools => "工具",
            Lane::Subagents => "子代理",
        }
    }
}

/// One drawn rectangle: a span, or several closer than a pixel.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Bar {
    pub x0: f64,
    pub x1: f64,
    pub count: usize,
    /// A tool run in it failed (drawn red).
    pub failed: bool,
    /// The event to open on a click (the first in the bar).
    pub seq: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LaneView {
    pub lane: Lane,
    pub name: &'static str,
    pub total_ms: i64,
    pub bars: Vec<Bar>,
}

/// An absence squeezed into [`BREAK_PX`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Break {
    pub x: f64,
    pub ms: i64,
}

/// Where a turn is on the track.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TurnBand {
    pub index: usize,
    pub x0: f64,
    pub x1: f64,
}

/// The human-turn event layer: interruptions and corrections.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Event {
    pub x: f64,
    pub label: &'static str,
    pub seq: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Timeline {
    pub start: Option<Millis>,
    pub end: Option<Millis>,
    pub width: f64,
    pub lanes: Vec<LaneView>,
    pub breaks: Vec<Break>,
    pub turns: Vec<TurnBand>,
    pub events: Vec<Event>,
}

/// Who had a stretch of time, and the event it ends with.
#[derive(Clone, Copy, PartialEq)]
enum Who {
    Lane(Lane),
    Away,
    /// Waiting for a background task: no lane.
    Nobody,
}

/// The compressed axis: time → x.
struct Axis {
    start: Millis,
    /// (from, to) of each squeezed absence, in time order.
    gaps: Vec<(Millis, Millis)>,
    /// Pixels per millisecond outside the gaps.
    k: f64,
}

impl Axis {
    fn x(&self, t: Millis) -> f64 {
        let mut x = 0.0;
        let mut at = self.start;
        for &(a, b) in &self.gaps {
            if t <= a {
                break;
            }
            x += (a - at) as f64 * self.k;
            if t < b {
                return x + BREAK_PX * (t - a) as f64 / (b - a).max(1) as f64;
            }
            x += BREAK_PX;
            at = b;
        }
        x + (t - at).max(0) as f64 * self.k
    }
}

/// The session's timeline on a track `width` pixels wide.
pub fn timeline(m: &ReaderModel, t: &Trajectory, width: f64) -> Timeline {
    // The records' moments, as the overview reads them.
    let mut marks: Vec<(Millis, Who, u32, bool)> = Vec::new();
    for e in &t.events {
        let Some(ts) = e.ts else { continue };
        match &e.kind {
            EventKind::Prompt { origin: TurnOrigin::Human, .. } | EventKind::LocalCommand { .. } => {
                marks.push((ts, Who::Lane(Lane::You), e.seq, false))
            }
            EventKind::Prompt { .. } => marks.push((ts, Who::Nobody, e.seq, false)),
            EventKind::AgentText { .. } | EventKind::Thinking { .. } | EventKind::Compaction { .. } => {
                marks.push((ts, Who::Lane(Lane::Model), e.seq, false))
            }
            EventKind::ToolCall(c) => {
                marks.push((ts, Who::Lane(Lane::Model), e.seq, false));
                if let Some(r) = &c.result
                    && let Some(rts) = r.ts
                {
                    let lane = if c.kind == ToolKind::Subagent { Lane::Subagents } else { Lane::Tools };
                    marks.push((rts, Who::Lane(lane), e.seq, r.is_error));
                }
            }
            EventKind::Away { .. } => marks.push((ts, Who::Away, e.seq, false)),
            EventKind::Interrupt => marks.push((ts, Who::Lane(Lane::You), e.seq, false)),
            _ => {}
        }
    }
    marks.sort_by_key(|m| m.0);
    let (Some(first), Some(last)) = (marks.first().map(|m| m.0), marks.last().map(|m| m.0)) else {
        return Timeline { width, lanes: Lane::ALL.iter().map(|l| empty(*l)).collect(), ..Default::default() };
    };
    // Stretches: (from, to, who, seq, failed); a long wait for you is split.
    let mut spans: Vec<(Millis, Millis, Who, u32, bool)> = Vec::new();
    let mut gaps: Vec<(Millis, Millis)> = Vec::new();
    for w in marks.windows(2) {
        let (a, b) = (w[0].0, w[1].0);
        let (who, seq, failed) = (w[1].1, w[1].2, w[1].3);
        match who {
            Who::Away => gaps.push((a, b)),
            Who::Lane(Lane::You) if b - a > AWAY_AFTER => {
                spans.push((a, a + AWAY_AFTER, who, seq, false));
                gaps.push((a + AWAY_AFTER, b));
            }
            _ => spans.push((a, b, who, seq, failed)),
        }
    }
    gaps.retain(|g| g.1 > g.0);
    let squeezed: i64 = gaps.iter().map(|g| g.1 - g.0).sum();
    let room = (width - BREAK_PX * gaps.len() as f64).max(1.0);
    let k = room / ((last - first - squeezed).max(1) as f64);
    let axis = Axis { start: first, gaps: gaps.clone(), k };
    let lanes = Lane::ALL
        .iter()
        .map(|&lane| {
            let mine: Vec<_> = spans.iter().filter(|s| s.2 == Who::Lane(lane)).collect();
            let mut bars: Vec<Bar> = Vec::new();
            for &&(a, b, _, seq, failed) in &mine {
                let (x0, x1) = (axis.x(a), axis.x(b));
                match bars.last_mut() {
                    // Closer than a pixel: the same bar.
                    Some(bar) if x0 - bar.x1 < 1.0 && (x1 - x0 < 1.0 || bar.x1 - bar.x0 < 1.0) => {
                        bar.x1 = bar.x1.max(x1);
                        bar.count += 1;
                        bar.failed |= failed;
                    }
                    _ => bars.push(Bar { x0, x1, count: 1, failed, seq }),
                }
            }
            LaneView { lane, name: lane.name(), total_ms: mine.iter().map(|s| s.1 - s.0).sum(), bars }
        })
        .collect();
    let breaks = gaps.iter().map(|&(a, b)| Break { x: axis.x(a), ms: b - a }).collect();
    // Turns: from each prompt to the next.
    let starts: Vec<(usize, Millis)> = m.turns.iter().filter_map(|tv| tv.ts.map(|ts| (tv.index, ts))).collect();
    let turns = starts
        .iter()
        .enumerate()
        .map(|(i, &(index, ts))| {
            let end = starts.get(i + 1).map_or(last, |n| n.1);
            TurnBand { index, x0: axis.x(ts), x1: axis.x(end) }
        })
        .collect();
    let events = m
        .highlights
        .iter()
        .filter(|h| matches!(h.kind, HighlightKind::Interrupted | HighlightKind::Corrected))
        .filter_map(|h| {
            let ts = t.event(h.seq)?.ts?;
            Some(Event { x: axis.x(ts), label: h.kind.label(), seq: h.seq })
        })
        .collect();
    Timeline { start: Some(first), end: Some(last), width, lanes, breaks, turns, events }
}

fn empty(lane: Lane) -> LaneView {
    LaneView { lane, name: lane.name(), total_ms: 0, bars: Vec::new() }
}

/// Text for `tscope read --tab timeline`: lanes as rows of characters `cols` wide.
pub fn dump(tl: &Timeline, cols: usize) -> String {
    let scale = cols as f64 / tl.width.max(1.0);
    let mut out = String::new();
    for l in &tl.lanes {
        let mut row = vec![' '; cols];
        for b in &l.bars {
            let (a, z) = ((b.x0 * scale) as usize, ((b.x1 * scale).ceil() as usize).max((b.x0 * scale) as usize + 1));
            for c in row.iter_mut().take(z.min(cols)).skip(a.min(cols)) {
                *c = if b.failed { '✗' } else { '█' };
            }
        }
        for br in &tl.breaks {
            let a = (br.x * scale) as usize;
            if a < cols {
                row[a] = '⋯';
            }
        }
        out += &format!(
            "{:<4} {} {}\n",
            l.name,
            row.iter().collect::<String>().trim_end(),
            crate::reader::duration_text(l.total_ms)
        );
    }
    for br in &tl.breaks {
        out += &format!("⋯ 离开 {}\n", crate::reader::duration_text(br.ms));
    }
    for e in &tl.events {
        out += &format!("{} 在第 {} 列\n", e.label, (e.x * scale) as usize);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_axis_squeezes_gaps() {
        let a = Axis { start: 0, gaps: vec![(100, 1_000_100)], k: 1.0 };
        assert_eq!(a.x(50), 50.0);
        assert_eq!(a.x(100), 100.0);
        assert_eq!(a.x(1_000_100), 100.0 + BREAK_PX);
        assert_eq!(a.x(1_000_150), 150.0 + BREAK_PX);
    }
}
