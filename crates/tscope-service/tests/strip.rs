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
    assert_eq!(rounds, [1, 6, 2, 1]);
    let failed: Vec<usize> = s.turns[1].rounds.iter().filter(|r| r.failed()).map(|r| r.index).collect();
    assert_eq!(failed, [0, 2, 3], "two test runs and a build that fail");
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

/// The strip in a terminal: whole cells, a ✗ always over a failed cell, nothing past the edge.
#[test]
fn in_cells_a_cross_is_always_on_red_and_nothing_overflows() {
    let (_d, n) = nav_of(fixtures_gen::strip(), "strip.jsonl");
    let s = strip::build(&n.model, &n.traj);
    let c = s.layout_in(211.0, 480, &strip::CELLS).cells();
    assert_eq!(c.width, 211);
    assert_eq!(c.fails.len(), 3);
    let kind_at = |x: usize| c.runs.iter().find(|r| r.x0 <= x && x < r.x1).and_then(|r| r.kind);
    for &x in &c.fails {
        assert_eq!(kind_at(x), Some(Kind::Fail), "✗ at {x}");
    }
    assert!(c.runs.windows(2).all(|w| w[0].x1 <= w[1].x0));
    assert!(c.runs.iter().all(|r| r.x1 <= 211));
    assert_eq!(c.gaps.len(), 1);
    assert_eq!(c.gaps[0].2, "离开 30 分");
    assert!(c.gaps[0].1 >= 10, "the absence has room for its words");
    // The long turn has its title over it; every turn its number.
    assert!(c.turns[1].title.is_some() && c.turns.iter().all(|t| t.number));
    assert!(c.ticks.iter().all(|t| t.0 + 5 <= 211));
}

#[test]
fn three_hundred_turns_in_two_hundred_cells() {
    let turns: Vec<strip::Turn> = (0..300)
        .map(|i| {
            let a = i as i64 * 60_000;
            let part = |kind, x: i64, y: i64| strip::Part { kind, a: a + x, b: a + y };
            strip::Turn {
                index: i + 1,
                title: format!("turn {i}"),
                corrected: i % 7 == 0,
                left: false,
                again: false,
                a,
                b: a + 50_000,
                rounds: vec![strip::Round {
                    index: 0,
                    a,
                    b: a + 50_000,
                    parts: vec![
                        part(Kind::Model, 0, 20_000),
                        part(if i % 5 == 0 { Kind::Fail } else { Kind::Tool }, 20_000, 50_000),
                    ],
                    seq: i as u32,
                }],
            }
        })
        .collect();
    // An absence every 10 turns.
    let gaps = (1..30).map(|g| (g * 600_000 - 10_000 + 50_000, g * 600_000)).collect();
    let s = strip::Strip { timed: true, turns, gaps, at: Vec::new() };
    for width in [200.0, 120.0, 40.0] {
        let c = s.layout_in(width, 0, &strip::CELLS).cells();
        let w = width as usize;
        assert!(c.runs.iter().all(|r| r.x1 <= w), "runs past {w}");
        assert!(c.turns.iter().all(|t| t.x1 <= w), "turns past {w}");
        assert!(c.gaps.iter().all(|g| g.0 + g.1 <= w), "gaps past {w}");
        let kind_at = |x: usize| c.runs.iter().find(|r| r.x0 <= x && x < r.x1).and_then(|r| r.kind);
        assert!(c.fails.iter().all(|&x| kind_at(x) == Some(Kind::Fail)));
        assert!(!c.runs.is_empty());
    }
}

/// design/v4 对话: what both front ends draw around the rows, from the mock session.
#[test]
fn the_conversation_around_the_rows() {
    let (_d, mut n) = nav_of(fixtures_gen::strip(), "strip.jsonl");
    n.page = tscope_service::nav::Page::Convo;
    while n.current().map(|t| t.index) != Some(2) {
        n.key("]");
    }
    // Nothing picked: the pane shows the turn's first failure.
    let p = n.pane().expect("the pane is always open on the conversation");
    assert!(p.preview);
    assert_eq!(p.head, format!("第 2 回合 · 第 1 轮 · 第 {} 步", p.step.n));
    assert_eq!(p.title, "cargo test -p config");
    assert_eq!(p.facts[0], ("✗ 1 项失败".to_string(), true));
    assert_eq!(p.facts[1], ("退出码 101".to_string(), true));
    let d = p.detail.as_ref().unwrap();
    let lines: Vec<&str> = d.output_head.lines().collect();
    let bad: Vec<&str> = p.bad.iter().map(|&i| lines[i].trim()).collect();
    assert!(bad.contains(&"test layers::tests::file_overrides_default ... FAILED"), "{bad:?}");
    assert!(bad.contains(&"left: 3000") && bad.contains(&"right: 8080"), "{bad:?}");
    assert!(!bad.iter().any(|l| l.ends_with("... ok") || l.starts_with("running")), "{bad:?}");
    // 失败前最后一次改这里: the edit of mod.rs, numbered as the file is.
    let e = p.last_edit.expect("a change before the failure");
    assert_eq!(e.path, "src/config/mod.rs");
    let numbers: Vec<Option<u32>> = e.lines.iter().map(|l| l.1).collect();
    assert_eq!(&numbers[..5], [Some(52), Some(53), Some(54), Some(53), Some(54)]);
    assert!(e.lines[0].2.contains("pub fn load"));
    // 值得看的地方 say what happened, and the shown one is marked.
    let m = n.moments();
    let texts: Vec<&str> = m.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["✗ 1 项失败", "✗ 2 项失败", "✗ 1 个编译错误", "不对，环境变量前缀是 SHOP_，不是 APP_"]);
    assert!(m[0].on && !m[1].on);
    // Rounds have their place in the turn and their time; steps their moment.
    let rows = n.rows();
    let rounds: Vec<_> = rows.iter().filter(|r| r.kind == tscope_service::nav::RowKind::Round).collect();
    assert!(rounds.iter().all(|r| r.track.is_some() && r.right.ends_with('钟') || r.right.ends_with('秒')));
    assert!(rounds.windows(2).all(|w| w[0].track.as_ref().unwrap().b <= w[1].track.as_ref().unwrap().a + 1e-6));
    let axis = n.axis();
    assert_eq!(axis.first().map(|a| a.1.as_str()), Some("10:02"), "UTC here");
    assert!(axis.windows(2).all(|w| w[0].0 < w[1].0));
}
