//! design/v4 session strip: turns, rounds and what each stretch was, from the records; laid out
//! at a width with the absence cut and written. Synthetic sessions only.

use tscope_service::nav::ReaderNav;
use tscope_service::open;
use tscope_service::strip::{self, Kind};

fn nav_of(fixtures: Vec<fixtures_gen::Fixture>, name: &str) -> (tempfile::TempDir, ReaderNav) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let n = ReaderNav::new(open(&dir.path().join(name)).unwrap(), false, 0);
    (dir, n)
}

#[test]
fn the_mock_session_reads_as_drawn() {
    let (_d, n) = nav_of(fixtures_gen::strip(), "strip.jsonl");
    let s = strip::build(&n.model, &n.traj);
    assert!(s.timed);
    assert_eq!(s.turns.len(), 4);
    let rounds: Vec<usize> = s.turns.iter().map(|t| t.rounds.len()).collect();
    assert_eq!(rounds, [1, 8, 2, 1]);
    let failed: Vec<usize> = s.turns[1].rounds.iter().filter(|r| r.failed()).map(|r| r.index).collect();
    assert_eq!(failed, [0, 1, 2], "two test runs and a build that fail");
    assert!(s.turns[2].corrected && !s.turns[1].corrected);
    assert!(s.turns[2].rounds[0].parts.iter().any(|p| p.kind == Kind::Subagent));
    // Every round starts with the model, and the turns follow each other.
    for t in &s.turns {
        assert_eq!(t.rounds[0].parts[0].kind, Kind::Model, "turn {}", t.index);
        for r in &t.rounds {
            assert!(t.a <= r.a && r.b <= t.b);
            assert!(r.parts.windows(2).all(|w| w[0].b <= w[1].a));
        }
    }
    assert!(s.turns.windows(2).all(|w| w[0].b <= w[1].a));

    let l = s.layout(1872.0, 480);
    assert_eq!(l.gaps.len(), 1);
    assert_eq!(l.gaps[0].text, "离开 30 分", "the first 5 minutes of a wait are yours");
    assert!((l.turns.last().unwrap().x1 - 1872.0).abs() < 1e-6, "the strip fills the track");
    assert!(l.turns.windows(2).all(|w| w[0].x1 < w[1].x0));
    assert_eq!(l.rounds.iter().filter(|r| r.fail_x.is_some()).count(), 3);
    assert_eq!(l.ticks.first().map(|t| t.1.as_str()), Some("18:00"));
    // Narrow: short turns lose their titles first, every turn stays.
    let narrow = s.layout(300.0, 480);
    assert_eq!(narrow.turns.len(), 4);
    assert!(narrow.turns[0].title.is_none() && narrow.turns[1].number);
    assert!(l.turns[0].title.is_some());
}

#[test]
fn without_clock_times_one_step_is_one_cell() {
    // The mock session with its timestamps taken out.
    let dir = tempfile::tempdir().unwrap();
    let body = &fixtures_gen::strip()[0].body;
    let untimed: String = body
        .lines()
        .map(|l| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            v.as_object_mut().unwrap().remove("timestamp");
            format!("{v}\n")
        })
        .collect();
    let path = dir.path().join("untimed.jsonl");
    std::fs::write(&path, untimed).unwrap();
    let n = ReaderNav::new(open(&path).unwrap(), false, 0);
    let s = strip::build(&n.model, &n.traj);
    assert!(!s.timed);
    assert_eq!(s.turns.len(), 4);
    let cells: usize =
        s.turns.iter().flat_map(|t| &t.rounds).flat_map(|r| &r.parts).map(|p| ((p.b - p.a) / 1000) as usize).sum();
    let events = n
        .traj
        .events
        .iter()
        .filter(|e| matches!(e.kind, tscope_model::EventKind::ToolCall(_) | tscope_model::EventKind::AgentText { .. }))
        .count();
    assert_eq!(cells, events);
    let l = s.layout(600.0, 0);
    assert_eq!(l.ticks[0].1, "第 1 步");
}

#[test]
fn six_thousand_steps_stay_a_track_of_pixels() {
    let (_d, n) = nav_of(fixtures_gen::big(1), "big.jsonl");
    let s = strip::build(&n.model, &n.traj);
    let l = s.layout(1872.0, 0);
    let parts: usize = l.rounds.iter().map(|r| r.parts.len()).sum();
    assert!(l.rounds.len() < 1872 && parts < 4000, "{} rounds, {parts} parts", l.rounds.len());
}
