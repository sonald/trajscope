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
    /// On a step axis, a tool whose output says it failed where the record says nothing (a
    /// dataset of text actions, 12-24 1C): a failure all the same, drawn light red and hatched.
    Guess,
}

impl Kind {
    /// A failure, stated or read off the output.
    pub fn failed(self) -> bool {
        matches!(self, Kind::Fail | Kind::Guess)
    }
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

impl Turn {
    /// The word written before the title: 回头重来, 没接着走, 你纠正.
    pub fn tag(&self) -> Option<&'static str> {
        if self.again {
            Some("回头重来")
        } else if self.left {
            Some("没接着走")
        } else if self.corrected {
            Some("你纠正")
        } else {
            None
        }
    }
}

impl Round {
    pub fn failed(&self) -> bool {
        self.parts.iter().any(|p| p.kind.failed())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Turn {
    /// The reader's turn index.
    pub index: usize,
    pub title: String,
    /// The turn corrects the one before (你纠正).
    pub corrected: bool,
    /// On a route the session went back from (没接着走): drawn grey and hatched.
    pub left: bool,
    /// Sent again from an earlier point (回头重来).
    pub again: bool,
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
    /// When each event happened on this strip's axis, (seq, time), by seq: clock times, or
    /// the step axis's place.
    #[serde(skip)]
    pub at: Vec<(u32, Millis)>,
}

impl Strip {
    /// Where an event is on the strip's axis: its own time, else the last one before it.
    pub fn time_of(&self, seq: u32) -> Option<Millis> {
        let i = self.at.partition_point(|&(s, _)| s <= seq);
        i.checked_sub(1).map(|i| self.at[i].1)
    }
}

/// One step's width on a step axis.
pub const STEP: Millis = 1000;

/// The session's strip: from the reader's turns and the timeline's stretches.
pub fn build(m: &ReaderModel, t: &Trajectory) -> Strip {
    let tl = crate::lanes::timeline(m, t, 1.0);
    if tl.spans.iter().any(|s| matches!(s.2, Some(Lane::Model | Lane::Tools | Lane::Subagents))) {
        let mut s = timed(m, &tl);
        s.at = t.events.iter().filter_map(|e| Some((e.seq, e.ts?))).collect();
        s.at.sort();
        s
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
            left: vm.tags.iter().any(|x| x == "没接着走"),
            again: vm.tags.iter().any(|x| x == "回头重来"),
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
    Strip { timed: true, turns, gaps: tl.gaps.clone(), at: Vec::new() }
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
    let mut times = Vec::new();
    for e in &t.events {
        let (kind, place) = match &e.kind {
            EventKind::ToolCall(c) => {
                let kind = match &c.result {
                    Some(r) if r.is_error && r.guessed => Kind::Guess,
                    Some(r) if r.is_error => Kind::Fail,
                    _ => Kind::Tool,
                };
                (kind, places.calls.get(&e.seq).map(|&(pos, round, _, _)| (pos, round)))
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
            left: vm.tags.iter().any(|x| x == "没接着走"),
            again: vm.tags.iter().any(|x| x == "回头重来"),
            a: at,
            b: at,
            rounds: Vec::new(),
        });
        turn.b = at + STEP;
        add(turn, round, kind, at, at + STEP, e.seq);
        times.push((e.seq, at + STEP / 2));
        at += STEP;
    }
    Strip { timed: false, turns: turns.into_iter().flatten().collect(), gaps: Vec::new(), at: times }
}

// ---- laid out at a width --------------------------------------------------------------------

/// The sizes a layout works in: pixels on the desktop ([`PX`]), cells in a terminal ([`CELLS`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// Between two turns without an absence: a small space; less with many turns.
    pub space: f64,
    pub space_many: f64,
    /// An absence cut out; narrower with many of them.
    pub gap: f64,
    pub gap_many: f64,
    /// Wider than this, an absence says "离开 35 分", else "35 分".
    pub gap_words: f64,
    /// Room for a turn's number, its 你纠正, its title.
    pub number: f64,
    pub tag: f64,
    pub title: f64,
    /// Clock times under the track at least this far apart.
    pub tick: f64,
    /// Rounds narrower than this are drawn as one; parts narrower than `join` join the last.
    pub merge: f64,
    pub join: f64,
}

pub const PX: Metrics = Metrics {
    space: 6.0,
    space_many: 3.0,
    gap: 84.0,
    gap_many: 46.0,
    gap_words: 60.0,
    number: 18.0,
    tag: 80.0,
    title: 90.0,
    tick: 64.0,
    merge: 3.0,
    join: 1.0,
};

/// A terminal cell: "离开 35 分" is 10 cells, a clock time 5.
pub const CELLS: Metrics = Metrics {
    space: 1.0,
    space_many: 0.0,
    gap: 11.0,
    gap_many: 6.0,
    gap_words: 10.0,
    number: 2.0,
    tag: 9.0,
    title: 10.0,
    tick: 7.0,
    merge: 1.0,
    join: 0.5,
};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TurnBox {
    pub index: usize,
    /// The number written (from 1).
    pub n: usize,
    pub x0: f64,
    pub x1: f64,
    /// What fits over it: nothing, the number, + its tag (你纠正 / 没接着走 / 回头重来), + the title.
    pub number: bool,
    pub tag: Option<&'static str>,
    pub title: Option<String>,
    /// On a route left behind (drawn grey, hatched).
    pub left: bool,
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
    /// (from, to, width, an absence).
    #[serde(skip)]
    cuts: Vec<(Millis, Millis, f64, bool)>,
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
        for &(a, b, px, _) in &self.cuts {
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
        (x + (t - at).max(0) as f64 * self.k).min(self.width)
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
        self.layout_in(width, tz_offset_min, &PX)
    }

    /// The strip on a track `width` units wide, in `m`'s units.
    pub fn layout_in(&self, width: f64, tz_offset_min: i32, m: &Metrics) -> Layout {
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
        let mut cuts: Vec<(Millis, Millis, bool)> = Vec::new();
        for w in self.turns.windows(2) {
            let (a, b) = (w[0].b, w[1].a);
            let absent = self.gaps.iter().any(|g| g.0 < b && g.1 > a);
            cuts.push((a, b.max(a), absent));
        }
        for &(a, b) in &self.gaps {
            // Absences inside a turn.
            if a >= start && b <= end && !cuts.iter().any(|c| c.0 <= a && b <= c.1) {
                cuts.push((a, b, true));
            }
        }
        cuts.sort_by_key(|c| c.0);
        // The spaces and absences take at most half the track: with many turns or absences
        // they narrow, then go.
        let n_gaps = cuts.iter().filter(|c| c.2).count() as f64;
        let n_spaces = cuts.len() as f64 - n_gaps;
        let space0 = if self.turns.len() < 20 { m.space } else { m.space_many };
        let gap0 = if n_gaps <= 4.0 { m.gap } else { m.gap_many };
        let (space, gap) =
            [(space0, gap0), (m.space_many, gap0), (m.space_many, m.gap_many), (0.0, m.gap_many), (0.0, 0.0)]
                .into_iter()
                .find(|(s, g)| s * n_spaces + g * n_gaps <= width / 2.0)
                .unwrap_or((0.0, 0.0));
        let cuts: Vec<(Millis, Millis, f64, bool)> =
            cuts.into_iter().map(|(a, b, absent)| (a, b, if absent { gap } else { space }, absent)).collect();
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
                number: room >= m.number,
                tag: t.tag().filter(|s| room >= m.tag * s.chars().count() as f64 / 3.0),
                title: (room >= m.title).then(|| t.title.clone()),
                left: t.left,
            });
            for r in &t.rounds {
                let (rx0, rx1) = (l.x(r.a), l.x(r.b));
                let mut parts: Vec<(Kind, f64, f64)> = Vec::new();
                for p in &r.parts {
                    let (a, b) = (l.x(p.a), l.x(p.b));
                    match parts.last_mut() {
                        Some(last) if last.0 == p.kind || b - a < m.join => {
                            last.2 = b;
                            if p.kind == Kind::Fail || (p.kind == Kind::Guess && last.0 != Kind::Fail) {
                                last.0 = p.kind;
                            }
                        }
                        _ => parts.push((p.kind, a, b)),
                    }
                }
                let fail_x = r.parts.iter().rev().find(|p| p.kind.failed()).map(|p| (l.x(p.a) + l.x(p.b)) / 2.0);
                match l.rounds.last_mut() {
                    // Rounds too narrow to draw apart become one.
                    Some(last) if last.turn == t.index && (rx1 - rx0 < m.merge || last.x1 - last.x0 < m.merge) => {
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
            if c.3 && c.2 > 0.0 {
                // How long you were away: the absences in it, as the overview counts them.
                let ms: i64 = self.gaps.iter().map(|g| (g.1.min(c.1) - g.0.max(c.0)).max(0)).sum();
                let x = l.x(c.0);
                l.gaps.push(GapBox { x, w: c.2, ms, text: away(ms, c.2 >= m.gap_words) });
            }
        }
        let mut last = f64::NEG_INFINITY;
        for (i, t) in self.turns.iter().enumerate() {
            let x = l.turns[i].x0;
            if x - last > m.tick && x < width - m.tick {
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

// ---- in whole cells, for a terminal -----------------------------------------------------------

/// Cells `x0..x1` of the track, one kind, one turn. `kind` None: the turn's track with nothing
/// recorded on it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Run {
    pub x0: usize,
    pub x1: usize,
    pub kind: Option<Kind>,
    pub turn: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TurnCells {
    pub index: usize,
    pub n: usize,
    pub x0: usize,
    pub x1: usize,
    pub number: bool,
    pub tag: Option<&'static str>,
    pub title: Option<String>,
    pub left: bool,
}

/// The strip in whole cells (a layout made with [`CELLS`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cells {
    pub width: usize,
    pub runs: Vec<Run>,
    /// Where a ✗ goes; the cell is always a [`Kind::Fail`] or [`Kind::Guess`] one.
    pub fails: Vec<usize>,
    pub turns: Vec<TurnCells>,
    /// (x, width, text).
    pub gaps: Vec<(usize, usize, String)>,
    pub ticks: Vec<(usize, String)>,
    pub end: String,
}

fn slot(k: Kind) -> usize {
    match k {
        Kind::Model => 0,
        Kind::Tool => 1,
        Kind::Subagent => 2,
        Kind::Fail => 3,
        Kind::Guess => 4,
    }
}

const KINDS: [Kind; 5] = [Kind::Model, Kind::Tool, Kind::Subagent, Kind::Fail, Kind::Guess];

/// Each cell `a..b` covers, with how much of it.
fn each_cell(a: f64, b: f64, n: usize, mut f: impl FnMut(usize, f64)) {
    if n == 0 {
        return;
    }
    // Something with no width still takes the cell it is in.
    let a = a.clamp(0.0, n as f64 - 0.01);
    let b = b.max(a + 0.01).min(n as f64);
    let mut c = a.floor() as usize;
    while c < n && (c as f64) < b {
        f(c, (b.min(c as f64 + 1.0) - a.max(c as f64)).max(0.0));
        c += 1;
    }
}

impl Layout {
    /// The layout in whole cells: each cell takes the kind that covers most of it, but a
    /// failure anywhere in a cell makes it a failed one (a ✗ is never under another colour).
    pub fn cells(&self) -> Cells {
        let n = self.width.floor().max(0.0) as usize;
        let mut weight = vec![[0f64; 5]; n];
        let mut owner: Vec<Option<(usize, f64)>> = vec![None; n];
        for r in &self.rounds {
            each_cell(r.x0, r.x1, n, |c, o| {
                if owner[c].is_none_or(|(_, x)| x < o) {
                    owner[c] = Some((r.turn, o));
                }
            });
            for &(k, a, b) in &r.parts {
                each_cell(a, b, n, |c, o| weight[c][slot(k)] += o.max(0.001));
            }
        }
        let mut runs: Vec<Run> = Vec::new();
        for c in 0..n {
            let Some((turn, _)) = owner[c] else { continue };
            let w = weight[c];
            let kind = if w[3] > 0.0 {
                Some(Kind::Fail)
            } else if w[4] > 0.0 {
                Some(Kind::Guess)
            } else {
                (0..3).filter(|&i| w[i] > 0.0).max_by(|&i, &j| w[i].total_cmp(&w[j])).map(|i| KINDS[i])
            };
            match runs.last_mut() {
                Some(r) if r.x1 == c && r.kind == kind && r.turn == turn => r.x1 = c + 1,
                _ => runs.push(Run { x0: c, x1: c + 1, kind, turn }),
            }
        }
        let mut fails: Vec<usize> = Vec::new();
        for r in &self.rounds {
            if let Some(x) = r.fail_x {
                let c = (x.max(0.0).floor() as usize).min(n.saturating_sub(1));
                if n > 0 && !fails.contains(&c) {
                    fails.push(c);
                }
            }
        }
        let cell = |x: f64| (x.max(0.0).round() as usize).min(n);
        Cells {
            width: n,
            runs,
            fails,
            turns: self
                .turns
                .iter()
                .map(|t| TurnCells {
                    index: t.index,
                    n: t.n,
                    x0: cell(t.x0),
                    x1: cell(t.x1),
                    number: t.number,
                    tag: t.tag,
                    title: t.title.clone(),
                    left: t.left,
                })
                .collect(),
            gaps: self.gaps.iter().map(|g| (cell(g.x), cell(g.x + g.w) - cell(g.x), g.text.clone())).collect(),
            ticks: self.ticks.iter().map(|(x, s)| (cell(*x), s.clone())).collect(),
            end: self.end.clone(),
        }
    }
}
