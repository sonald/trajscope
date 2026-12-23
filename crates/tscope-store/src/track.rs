//! A session as a small strip in a list (design/v4 B2): one capsule per turn, the model's share
//! blue and the tools' teal (hatched for a subagent), a red line where a check did not pass.
//! The axis is working time: what the agent did, turn after turn; waiting for you is not on it
//! (a list draws a small fixed space between turns, a wider one after an absence over
//! [`AWAY_AFTER`]).
//!
//! Worked out when a file is indexed, from its step rows, and kept on the trajectory's row
//! ([`crate::rows::TrajRow::track`]), so a list of hundreds reads no steps. The rule is the
//! reader's (tscope-service `lanes`): every gap between two records goes to what the later one
//! says happened.

use serde::{Deserialize, Serialize};

use crate::rows::StepRow;

/// A wait for you longer than this is time away (the reader's cut, tscope-service `overview`).
pub const AWAY_AFTER: i64 = 5 * 60_000;
/// A gap between two records longer than this is not counted as active time.
pub const IDLE: i64 = 5 * 60_000;
/// Working time is kept by quarter hours (UTC), so any offset can sum it by local day.
const QUARTER: i64 = 15 * 60_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackTurn {
    /// The reader's turn number (0: before the first prompt).
    pub turn: u32,
    /// Where it starts and ends on the axis (milliseconds of working time).
    pub a: i64,
    pub b: i64,
    /// Its time by who had it; `tool` includes `sub`.
    pub model: i64,
    pub tool: i64,
    pub sub: i64,
    /// You were away (over [`AWAY_AFTER`]) before it.
    pub after_away: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Working time: the axis's length (the sum of the turns).
    pub ms: i64,
    pub turns: Vec<TrackTurn>,
    /// Where a check did not pass, on the axis.
    pub fails: Vec<i64>,
    pub model_ms: i64,
    pub tool_ms: i64,
    /// You were away: absences, and waits for you past the first [`AWAY_AFTER`].
    pub away_ms: i64,
    /// Working time by quarter hour: (quarters since 1970-01-01 UTC, ms).
    pub quarters: Vec<(i64, i64)>,
    /// Time between records, each gap counted up to [`IDLE`] (the 统计 page's 用时).
    pub active_ms: i64,
}

impl Track {
    /// Checks that did not pass.
    pub fn failed(&self) -> usize {
        self.fails.len()
    }

    /// Working time by local day at `tz_offset_min`: (days since 1970-01-01, ms), oldest first.
    pub fn days(&self, tz_offset_min: i32) -> Vec<(i64, i64)> {
        let mut out: Vec<(i64, i64)> = Vec::new();
        for &(q, ms) in &self.quarters {
            let day = (q * QUARTER + tz_offset_min as i64 * 60_000).div_euclid(86_400_000);
            match out.last_mut() {
                Some((d, m)) if *d == day => *m += ms,
                _ => out.push((day, ms)),
            }
        }
        out
    }

    /// As kept on the row.
    pub fn encode(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// From the row; an empty track when there is none.
    pub fn decode(s: Option<&str>) -> Track {
        s.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Who {
    You,
    Model,
    Tool,
    Sub,
    Away,
}

/// The track of trajectory `traj_id` from its file's step rows.
pub fn of(steps: &[StepRow], traj_id: u64) -> Track {
    walk(steps, traj_id).0
}

/// Where each record of trajectory `traj_id` falls on its track (working time, ms), by seq:
/// a search hit's tick on a small strip. Records with no time are not on it.
pub fn positions(steps: &[StepRow], traj_id: u64) -> std::collections::HashMap<u32, i64> {
    walk(steps, traj_id).1
}

fn walk(steps: &[StepRow], traj_id: u64) -> (Track, std::collections::HashMap<u32, i64>) {
    let mut rows: Vec<&StepRow> = steps.iter().filter(|s| s.traj_id == traj_id).collect();
    rows.sort_by_key(|s| s.seq);
    let calls: std::collections::HashMap<u32, &StepRow> =
        rows.iter().filter(|s| s.kind == "tool_call").map(|s| (s.seq, *s)).collect();
    // (when, who, turn, a check failed here, seq)
    let mut marks: Vec<(i64, Who, u32, bool, u32)> = Vec::new();
    for s in &rows {
        let Some(ts) = s.ts else { continue };
        let who = match s.kind.as_str() {
            "prompt" | "local_command" | "interrupt" | "notification" => Who::You,
            "agent_text" | "thinking" | "compaction" | "tool_call" => Who::Model,
            "away" => Who::Away,
            "tool_result" => {
                let call = s.pair_seq.and_then(|c| calls.get(&c));
                if call.and_then(|c| c.tool_cat.as_deref()) == Some("subagent") { Who::Sub } else { Who::Tool }
            }
            _ => continue,
        };
        let failed = who == Who::Tool
            && s.pair_seq.and_then(|c| calls.get(&c)).is_some_and(|c| c.is_test == Some(true))
            && (s.is_error == Some(true) || s.exit_code.is_some_and(|c| c != 0));
        marks.push((ts, who, s.turn, failed, s.seq));
    }
    // Results can be written after later records (parallel calls): by time, stable.
    marks.sort_by_key(|m| m.0);

    let mut t = Track::default();
    let mut ts: Vec<i64> = rows.iter().filter_map(|s| s.ts).collect();
    ts.sort_unstable();
    t.active_ms = ts.windows(2).map(|w| (w[1] - w[0]).min(IDLE)).sum();
    let mut away = false;
    let mut at: std::collections::HashMap<u32, i64> = marks.first().map(|m| (m.4, 0)).into_iter().collect();
    for w in marks.windows(2) {
        let (a, b) = (w[0].0, w[1].0);
        let gap = b - a;
        let (who, turn, failed) = (w[1].1, w[1].2, w[1].3);
        match who {
            Who::Away => {
                t.away_ms += gap;
                away = true;
                at.insert(w[1].4, t.ms);
                continue;
            }
            Who::You => {
                if gap > AWAY_AFTER {
                    t.away_ms += gap - AWAY_AFTER;
                    away = true;
                }
                at.insert(w[1].4, t.ms);
                continue;
            }
            _ => {}
        }
        let new_turn = t.turns.last().is_none_or(|x| x.turn != turn);
        if new_turn {
            t.turns.push(TrackTurn {
                turn,
                a: t.ms,
                b: t.ms,
                after_away: away && !t.turns.is_empty(),
                ..Default::default()
            });
            away = false;
        }
        let cur = t.turns.last_mut().unwrap();
        match who {
            Who::Model => {
                cur.model += gap;
                t.model_ms += gap;
            }
            Who::Tool | Who::Sub => {
                cur.tool += gap;
                if who == Who::Sub {
                    cur.sub += gap;
                }
                t.tool_ms += gap;
            }
            _ => {}
        }
        t.ms += gap;
        cur.b = t.ms;
        at.insert(w[1].4, t.ms);
        if failed {
            t.fails.push(t.ms);
        }
        let q = a.div_euclid(QUARTER);
        match t.quarters.last_mut() {
            Some((d, ms)) if *d == q => *ms += gap,
            _ => t.quarters.push((q, gap)),
        }
    }
    // A turn with no working time (only a prompt) is not drawn.
    t.turns.retain(|x| x.b > x.a);
    // A record with no time of its own (a call written with its turn) sits where the one
    // before it does.
    let mut last = 0;
    for s in &rows {
        match at.get(&s.seq) {
            Some(&x) => last = x,
            None => {
                at.insert(s.seq, last);
            }
        }
    }
    (t, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(seq: u32, turn: u32, kind: &str, ts: i64) -> StepRow {
        StepRow { traj_id: 1, seq, turn, kind: kind.into(), ts: Some(ts), ..Default::default() }
    }

    #[test]
    fn turns_shares_fails_and_away() {
        let min = 60_000;
        let mut test_call = row(3, 1, "tool_call", 2 * min);
        test_call.is_test = Some(true);
        let mut test_result = row(4, 1, "tool_result", 5 * min);
        test_result.pair_seq = Some(3);
        test_result.exit_code = Some(101);
        let mut task = row(8, 2, "tool_call", 32 * min);
        task.tool_cat = Some("subagent".into());
        let mut task_done = row(9, 2, "tool_result", 40 * min);
        task_done.pair_seq = Some(8);
        let steps = vec![
            row(1, 1, "prompt", 0),
            row(2, 1, "agent_text", min),
            test_call,
            test_result,
            row(5, 1, "agent_text", 6 * min),
            // You were away 25 minutes (the first 5 are yours, not away).
            row(6, 2, "prompt", 31 * min),
            row(7, 2, "thinking", 31 * min + 30_000),
            task,
            task_done,
            row(10, 2, "agent_text", 41 * min),
            // Another trajectory's row in the same file is not this one's.
            StepRow {
                traj_id: 2,
                seq: 11,
                turn: 2,
                kind: "agent_text".into(),
                ts: Some(90 * min),
                ..Default::default()
            },
        ];
        let t = of(&steps, 1);
        assert_eq!(t.turns.len(), 2);
        let (a, b) = (&t.turns[0], &t.turns[1]);
        assert_eq!((a.a, a.b, a.model, a.tool, a.after_away), (0, 6 * min, 3 * min, 3 * min, false));
        assert_eq!((b.a, b.b, b.sub, b.after_away), (6 * min, 16 * min, 8 * min, true));
        assert_eq!(b.model, 2 * min);
        assert_eq!(t.ms, 16 * min);
        assert_eq!((t.model_ms, t.tool_ms), (5 * min, 11 * min));
        assert_eq!(t.away_ms, 20 * min);
        assert_eq!(t.fails, vec![5 * min]);
        assert_eq!(t.days(0), vec![(0, 16 * min)]);
        assert_eq!(Track::decode(Some(&t.encode())), t);
        // Each record on the axis: the failed result at 5, your prompt where the work stopped.
        let at = positions(&steps, 1);
        let on = |seq: u32| at.get(&seq).copied();
        assert_eq!(
            (on(1), on(3), on(4), on(6), on(9), on(10)),
            (Some(0), Some(2 * min), Some(5 * min), Some(6 * min), Some(15 * min), Some(16 * min))
        );
        assert_eq!(on(11), None);
    }

    #[test]
    fn no_times_no_track() {
        let steps = vec![StepRow { traj_id: 1, seq: 1, kind: "prompt".into(), ..Default::default() }];
        let t = of(&steps, 1);
        assert_eq!((t.ms, t.turns.len()), (0, 0));
    }
}
