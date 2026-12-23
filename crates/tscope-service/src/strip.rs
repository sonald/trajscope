//! The session strip (design/v4 §v4.1): the whole session on one track, turn by turn, round by
//! round. Blue while the model works, teal while a tool runs (hatched for a subagent), red where
//! a test or check did not pass; long absences cut out and written ("离开 35 分").
//!
//! Who had each moment is the timeline's rule ([`crate::lanes`]): every gap between two records
//! goes to what the later one says happened. [`build`] keeps times, not pixels, so the same
//! strip is laid out at any width ([`Strip::layout`]); a session without clock times is drawn
//! one step to a cell.

use std::collections::HashMap;

use serde::Serialize;
use tscope_model::{EventKind, Millis, Trajectory};

use crate::lanes::Lane;
use crate::reader::ReaderModel;

/// What a stretch of a round was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Model,
    Tool,
    Subagent,
    /// A test or check that did not pass; on a step axis, a tool that reported an error.
    Fail,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Part {
    pub kind: Kind,
    pub a: Millis,
    pub b: Millis,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Round {
    /// From 0, in the turn.
    pub index: usize,
    pub a: Millis,
    pub b: Millis,
    pub parts: Vec<Part>,
    /// The first event in it (what a click opens).
    pub seq: u32,
}

impl Round {
    pub fn failed(&self) -> bool {
        self.parts.iter().any(|p| p.kind == Kind::Fail)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Turn {
    /// The reader's turn index.
    pub index: usize,
    pub title: String,
    /// The turn corrects the one before (你纠正).
    pub corrected: bool,
    pub a: Millis,
    pub b: Millis,
    pub rounds: Vec<Round>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Strip {
    /// Clock times (milliseconds since the epoch); false: one step is 1000 "ms" from 0.
    pub timed: bool,
    pub turns: Vec<Turn>,
    /// Absences cut out of the track, (from, to).
    pub gaps: Vec<(Millis, Millis)>,
}

/// One step's width on a step axis.
const STEP: Millis = 1000;

/// The session's strip: from the reader's turns and the timeline's stretches.
pub fn build(m: &ReaderModel, t: &Trajectory) -> Strip {
    let tl = crate::lanes::timeline(m, t, 1.0);
    if tl.spans.iter().any(|s| matches!(s.2, Some(Lane::Model | Lane::Tools | Lane::Subagents))) {
        timed(m, &tl)
    } else {
        steps(m, t)
    }
}

/// Where each event goes: (turn position, round) for calls; text goes to the next call's round.
struct Places {
    /// Turn positions by their first seq, ascending.
    starts: Vec<(u32, usize)>,
    calls: HashMap<u32, (usize, usize, bool, bool)>,
    /// Per turn, its calls' (seq, round) in order.
    order: Vec<Vec<(u32, usize)>>,
}

impl Places {
    fn new(m: &ReaderModel) -> Places {
        let mut starts = Vec::new();
        let mut calls = HashMap::new();
        let mut order = Vec::new();
        for (pos, turn) in m.turns.iter().enumerate() {
            let first = turn.prompt_seq.or_else(|| turn.calls.first().map(|c| c.seq)).unwrap_or(0);
            starts.push((first, pos));
            order.push(turn.calls.iter().map(|c| (c.seq, c.round)).collect());
            for c in &turn.calls {
                calls.insert(c.seq, (pos, c.round, c.check_failed, c.subagent));
            }
        }
        starts.sort();
        Places { starts, calls, order }
    }

    fn turn_of(&self, seq: u32) -> Option<usize> {
        let i = self.starts.partition_point(|&(s, _)| s <= seq);
        (i > 0).then(|| self.starts[i - 1].1)
    }

    /// (turn position, round) of an event that is not a call: the round of the turn's next
    /// call after it, else its last.
    fn round_of(&self, seq: u32) -> Option<(usize, usize)> {
        let pos = self.turn_of(seq)?;
        let calls = &self.order[pos];
        let round = calls.iter().find(|c| c.0 >= seq).or(calls.last()).map_or(0, |c| c.1);
        Some((pos, round))
    }
}

fn timed(m: &ReaderModel, tl: &crate::lanes::Timeline) -> Strip {
    let places = Places::new(m);
    let mut turns: Vec<Option<Turn>> = vec![None; m.turns.len()];
    for &(a, b, lane, seq) in &tl.spans {
        let kind = match lane {
            Some(Lane::Model) => Kind::Model,
            Some(Lane::Tools) => Kind::Tool,
            Some(Lane::Subagents) => Kind::Subagent,
            _ => continue,
        };
        if b <= a {
            continue;
        }
        let (pos, round, kind) = match (kind, places.calls.get(&seq)) {
            (Kind::Tool, Some(&(pos, round, true, _))) => (pos, round, Kind::Fail),
            (Kind::Tool, Some(&(pos, round, _, true))) => (pos, round, Kind::Subagent),
            (k, Some(&(pos, round, _, _))) => (pos, round, k),
            (k, None) => match places.round_of(seq) {
                Some((pos, round)) => (pos, round, k),
                None => continue,
            },
        };
        let vm = &m.turns[pos];
        let turn = turns[pos].get_or_insert_with(|| Turn {
            index: vm.index,
            title: vm.headline.clone(),
            corrected: m
                .highlights
                .iter()
                .any(|h| h.turn == vm.index && h.kind == crate::reader::HighlightKind::Corrected),
            a: vm.ts.unwrap_or(a).min(a),
            b,
            rounds: Vec::new(),
        });
        turn.b = turn.b.max(b);
        add(turn, round, kind, a, b, seq);
    }
    let mut turns: Vec<Turn> = turns.into_iter().flatten().collect();
    turns.sort_by_key(|t| t.a);
    // A turn's start is its prompt, so the first round starts after it; nothing overlaps the
    // turn before.
    for i in 1..turns.len() {
        let prev_end = turns[i - 1].b;
        if turns[i].a < prev_end {
            turns[i].a = prev_end;
        }
    }
    Strip { timed: true, turns, gaps: tl.gaps.clone() }
}

/// Add a stretch to a turn's round (rounds kept in order; neighbours of one kind joined).
fn add(turn: &mut Turn, round: usize, kind: Kind, a: Millis, b: Millis, seq: u32) {
    let r = match turn.rounds.iter().position(|r| r.index == round) {
        Some(i) => &mut turn.rounds[i],
        None => {
            turn.rounds.push(Round { index: round, a, b, parts: Vec::new(), seq });
            turn.rounds.sort_by_key(|r| r.index);
            let i = turn.rounds.iter().position(|r| r.index == round).unwrap();
            &mut turn.rounds[i]
        }
    };
    r.a = r.a.min(a);
    r.b = r.b.max(b);
    r.seq = r.seq.min(seq);
    match r.parts.last_mut() {
        Some(p) if p.kind == kind && p.b == a => p.b = b,
        _ => r.parts.push(Part { kind, a, b }),
    }
}

/// No clock times: one step to a cell, coloured by who acted (a tool's error red).
fn steps(m: &ReaderModel, t: &Trajectory) -> Strip {
    let places = Places::new(m);
    let mut turns: Vec<Option<Turn>> = vec![None; m.turns.len()];
    let mut at: Millis = 0;
    for e in &t.events {
        let (kind, place) = match &e.kind {
            EventKind::ToolCall(c) => {
                let fail = c.result.as_ref().is_some_and(|r| r.is_error);
                let p = places.calls.get(&e.seq).map(|&(pos, round, _, _)| (pos, round));
                (if fail { Kind::Fail } else { Kind::Tool }, p)
            }
            EventKind::AgentText { .. } => (Kind::Model, places.round_of(e.seq)),
            _ => continue,
        };
        let Some((pos, round)) = place else { continue };
        let vm = &m.turns[pos];
        let turn = turns[pos].get_or_insert_with(|| Turn {
            index: vm.index,
            title: vm.headline.clone(),
            corrected: m
                .highlights
                .iter()
                .any(|h| h.turn == vm.index && h.kind == crate::reader::HighlightKind::Corrected),
            a: at,
            b: at,
            rounds: Vec::new(),
        });
        turn.b = at + STEP;
        add(turn, round, kind, at, at + STEP, e.seq);
        at += STEP;
    }
    Strip { timed: false, turns: turns.into_iter().flatten().collect(), gaps: Vec::new() }
}

// ---- laid out at a width --------------------------------------------------------------------

/// Between two turns without an absence: a small space.
const SPACE_PX: f64 = 6.0;
const SPACE_PX_MANY: f64 = 3.0;
/// An absence cut out.
const GAP_PX: f64 = 84.0;
const GAP_PX_MANY: f64 = 46.0;
/// Room for a turn's number, its 你纠正, its title.
const NUMBER_PX: f64 = 18.0;
const TAG_PX: f64 = 80.0;
const TITLE_PX: f64 = 90.0;
/// Clock times under the track at least this far apart.
const TICK_PX: f64 = 64.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TurnBox {
    pub index: usize,
    /// The number written (from 1).
    pub n: usize,
    pub x0: f64,
    pub x1: f64,
    /// What fits over it: nothing, the number, + 你纠正, + the title.
    pub number: bool,
    pub tag: bool,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoundBox {
    pub turn: usize,
    pub x0: f64,
    pub x1: f64,
    /// (kind, x0, x1), joined where closer than a pixel.
    pub parts: Vec<(Kind, f64, f64)>,
    /// Where a ✗ goes over it.
    pub fail_x: Option<f64>,
    pub seq: u32,
    /// How many rounds were drawn as this one (too narrow to draw apart).
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GapBox {
    pub x: f64,
    pub w: f64,
    pub ms: i64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Layout {
    pub width: f64,
    pub turns: Vec<TurnBox>,
    pub rounds: Vec<RoundBox>,
    pub gaps: Vec<GapBox>,
    /// (x, text) under the track.
    pub ticks: Vec<(f64, String)>,
    /// The end's clock time.
    pub end: String,
    #[serde(skip)]
    cuts: Vec<(Millis, Millis, f64)>,
    #[serde(skip)]
    k: f64,
    #[serde(skip)]
    start: Millis,
}

impl Layout {
    /// Where moment `t` is on the track.
    pub fn x(&self, t: Millis) -> f64 {
        let mut x = 0.0;
        let mut at = self.start;
        for &(a, b, px) in &self.cuts {
            if t <= a {
                break;
            }
            x += (a - at) as f64 * self.k;
            if t < b {
                return x + px * (t - a) as f64 / (b - a).max(1) as f64;
            }
            x += px;
            at = b;
        }
        x + (t - at).max(0) as f64 * self.k
    }
}

/// "离开 35 分", "1 时" where narrow.
fn away(ms: i64, wide: bool) -> String {
    let m = ms / 60_000;
    let s = if m >= 60 { format!("{} 时", m / 60) } else { format!("{m} 分") };
    if wide { format!("离开 {s}") } else { s }
}

impl Strip {
    pub fn start(&self) -> Option<Millis> {
        self.turns.first().map(|t| t.a)
    }

    pub fn end(&self) -> Option<Millis> {
        self.turns.last().map(|t| t.b)
    }

    /// The strip on a track `width` pixels wide; `tz_offset_min` for the clock times.
    pub fn layout(&self, width: f64, tz_offset_min: i32) -> Layout {
        let empty = Layout {
            width,
            turns: Vec::new(),
            rounds: Vec::new(),
            gaps: Vec::new(),
            ticks: Vec::new(),
            end: String::new(),
            cuts: Vec::new(),
            k: 0.0,
            start: 0,
        };
        let (Some(start), Some(end)) = (self.start(), self.end()) else { return empty };
        // What is cut out: absences, and the time between turns (a small space).
        let n_gaps = self.gaps.iter().filter(|g| g.0 >= start && g.1 <= end).count();
        let gap_px = if n_gaps <= 4 { GAP_PX } else { GAP_PX_MANY };
        let space = if self.turns.len() < 20 { SPACE_PX } else { SPACE_PX_MANY };
        let mut cuts: Vec<(Millis, Millis, f64)> = Vec::new();
        for w in self.turns.windows(2) {
            let (a, b) = (w[0].b, w[1].a);
            let absent = self.gaps.iter().any(|g| g.0 < b && g.1 > a);
            cuts.push((a, b.max(a), if absent { gap_px } else { space }));
        }
        for &(a, b) in &self.gaps {
            // Absences inside a turn.
            if a >= start && b <= end && !cuts.iter().any(|c| c.0 <= a && b <= c.1) {
                cuts.push((a, b, gap_px));
            }
        }
        cuts.sort_by_key(|c| c.0);
        let fixed: f64 = cuts.iter().map(|c| c.2).sum();
        let cut_ms: i64 = cuts.iter().map(|c| c.1 - c.0).sum();
        let k = (width - fixed).max(1.0) / ((end - start - cut_ms).max(1) as f64);
        let mut l = Layout { cuts, k, start, ..empty };

        for (i, t) in self.turns.iter().enumerate() {
            let (x0, x1) = (l.x(t.a), l.x(t.b));
            let room = x1 - x0;
            l.turns.push(TurnBox {
                index: t.index,
                n: i + 1,
                x0,
                x1,
                number: room >= NUMBER_PX,
                tag: t.corrected && room >= TAG_PX,
                title: (room >= TITLE_PX).then(|| t.title.clone()),
            });
            for r in &t.rounds {
                let (rx0, rx1) = (l.x(r.a), l.x(r.b));
                let mut parts: Vec<(Kind, f64, f64)> = Vec::new();
                for p in &r.parts {
                    let (a, b) = (l.x(p.a), l.x(p.b));
                    match parts.last_mut() {
                        Some(last) if last.0 == p.kind || b - a < 1.0 => {
                            last.2 = b;
                            if p.kind == Kind::Fail {
                                last.0 = Kind::Fail;
                            }
                        }
                        _ => parts.push((p.kind, a, b)),
                    }
                }
                let fail_x = r.parts.iter().rev().find(|p| p.kind == Kind::Fail).map(|p| (l.x(p.a) + l.x(p.b)) / 2.0);
                match l.rounds.last_mut() {
                    // Rounds too narrow to draw apart become one.
                    Some(last) if last.turn == t.index && (rx1 - rx0 < 3.0 || last.x1 - last.x0 < 3.0) => {
                        last.x1 = rx1;
                        last.parts.extend(parts);
                        last.fail_x = fail_x.or(last.fail_x);
                        last.count += 1;
                    }
                    _ => {
                        l.rounds.push(RoundBox { turn: t.index, x0: rx0, x1: rx1, parts, fail_x, seq: r.seq, count: 1 })
                    }
                }
            }
        }
        for c in &l.cuts {
            if c.2 >= GAP_PX_MANY {
                // How long you were away: the absences in it, as the overview counts them.
                let ms: i64 = self.gaps.iter().map(|g| (g.1.min(c.1) - g.0.max(c.0)).max(0)).sum();
                let x = l.x(c.0);
                l.gaps.push(GapBox { x, w: c.2, ms, text: away(ms, c.2 > 60.0) });
            }
        }
        let mut last = f64::NEG_INFINITY;
        for (i, t) in self.turns.iter().enumerate() {
            let x = l.turns[i].x0;
            if x - last > TICK_PX && x < width - TICK_PX {
                last = x;
                let text = if self.timed {
                    crate::reader::clock(t.a, tz_offset_min)
                } else {
                    format!("第 {} 步", t.a / STEP + 1)
                };
                l.ticks.push((x, text));
            }
        }
        l.end = if self.timed { crate::reader::clock(end, tz_offset_min) } else { format!("第 {} 步", end / STEP) };
        l
    }
}
