//! 06 M6-11 回放 (on the session strip, design/v4): space plays the session at its recorded pace. Playing up to a moment,
//! in ticks of any size, shows the same as jumping straight there; an absence is passed at once;
//! what came after the playhead is not drawn yet. Synthetic sessions only.

use fixtures_gen::Fixture;
use tscope_service::nav::{Page, ReaderNav};
use tscope_service::open;

fn nav_of(fixtures: Vec<Fixture>, name: &str) -> (tempfile::TempDir, ReaderNav) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let n = ReaderNav::new(open(&dir.path().join(name)).unwrap(), false, 0);
    (dir, n)
}

fn keys(n: &mut ReaderNav, script: &str) {
    for k in script.split_whitespace() {
        let k = if k == "space" { " " } else { k };
        assert!(n.key(k), "key {k:?} not taken");
    }
}

/// Everything a front end shows of the reader at the replay's moment.
fn state(n: &ReaderNav) -> String {
    let mut expand: Vec<_> = n.opts.expand.iter().collect();
    expand.sort();
    let rows: Vec<String> = n.rows().iter().map(|r| format!("{}{:?}", r.key, r.open)).collect();
    let m = n.replay_moment(100.0).unwrap();
    format!(
        "turn {} selected {:?} expand {expand:?}\nrows {rows:?}\nmoment {} {:?} {:?}\n{}",
        n.turn,
        n.selected(),
        m.at,
        m.lane,
        m.seq,
        tscope_service::lanes::dump_at(&n.timeline(100.0), 100, Some(m.x))
    )
}

/// A synthetic session's files.
type Make = fn() -> Vec<Fixture>;

/// A small deterministic stream of tick sizes.
fn ticks(seed: u64) -> impl Iterator<Item = i64> {
    let mut x = seed;
    std::iter::from_fn(move || {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        Some(((x >> 33) % 900) as i64 + 1)
    })
}

#[test]
fn playing_to_a_moment_shows_the_same_as_jumping_there() {
    let sessions: [(Make, &str); 3] = [
        (fixtures_gen::basic, "basic.jsonl"),
        (fixtures_gen::messy, "messy.jsonl"),
        (fixtures_gen::rounds, "rounds.jsonl"),
    ];
    for (fx, name) in sessions {
        let (_d, mut a) = nav_of(fx(), name);
        // Folds you opened before the replay stay as you left them, in both.
        keys(&mut a, "space");
        assert_eq!(a.page, Page::Convo);
        assert!(a.replay_playing(), "{name}");
        let tl = a.timeline(100.0);
        let end = tl.played(tl.end.unwrap());
        assert!(end > 0, "{name}");
        // As fast as still leaves a dozen ticks or so (ticks are 1–900 ms).
        while a.replay.as_ref().unwrap().speed < 1800 {
            let s = a.replay.as_ref().unwrap().speed;
            keys(&mut a, "+");
            if end / (a.replay.as_ref().unwrap().speed * 450) < 12 {
                keys(&mut a, "-");
                assert_eq!(a.replay.as_ref().unwrap().speed, s);
                break;
            }
        }
        let speed = a.replay.as_ref().unwrap().speed;
        let mut seen = 0;
        let mut checks = 0;
        for dt in ticks(name.len() as u64) {
            a.replay_tick(dt);
            let played = a.replay.as_ref().unwrap().played;
            // Now and then, a reader that jumps straight to the same place.
            if played - seen > end / 9 || !a.replay_playing() {
                seen = played;
                checks += 1;
                let (_d2, mut b) = nav_of(fx(), name);
                b.replay_seek(played);
                assert_eq!(state(&a), state(&b), "{name} at {played} of {end}");
            }
            if !a.replay_playing() {
                break;
            }
        }
        assert!(checks >= 5, "{name}: {checks}");
        let line = a.replay_line().unwrap();
        assert!(line.starts_with(&format!("回放完了 {speed}×")), "{name}: {line}");
        // At the end every lane is drawn as on the page without a replay.
        let whole = tscope_service::lanes::timeline(&a.model, &a.traj, 100.0);
        assert_eq!(a.timeline(100.0).lanes, whole.lanes, "{name}");
        // Space again: from the beginning.
        keys(&mut a, "space");
        assert_eq!(a.replay.as_ref().unwrap().played, 0);
        assert!(a.replay_playing());
    }
}

#[test]
fn an_absence_is_passed_at_once_and_what_comes_after_is_not_drawn() {
    let (_d, mut n) = nav_of(fixtures_gen::messy(), "messy.jsonl");
    keys(&mut n, "space");
    let tl = n.timeline(100.0);
    let &(a, b) = tl.gaps.first().expect("messy has a 42-minute absence");
    assert!(b - a >= 40 * 60_000);
    // A moment before the absence and one after it are a second apart in the replay.
    let before = tl.played(a) - 500;
    assert_eq!(tl.at_played(before), a - 500);
    assert_eq!(tl.at_played(before + 1000), b + 500);
    assert_eq!(tl.played(b + 500), before + 1000);
    // Before the absence the lanes stop at the playhead; its break is not drawn yet.
    n.replay_seek(before);
    let part = n.timeline(100.0);
    let x = part.x_at(a - 500);
    assert!(part.lanes.iter().flat_map(|l| &l.bars).all(|bar| bar.x1 <= x + 1e-6));
    assert!(part.breaks.is_empty());
    assert!(tscope_service::lanes::dump_at(&part, 100, Some(x)).contains('│'));
    n.replay_seek(before + 1000);
    assert_eq!(n.timeline(100.0).breaks.len(), 1);
}

#[test]
fn space_replays_on_any_page_and_enter_or_esc_stop_it() {
    let (_d, mut n) = nav_of(fixtures_gen::rounds(), "rounds.jsonl");
    // Without a replay, + and - are not the reader's (the codebook may have them).
    assert!(!n.key("+"));
    keys(&mut n, "1");
    let before = (n.turn, n.selected());
    keys(&mut n, "space");
    assert_eq!(n.page, Page::Convo, "a replay plays in the conversation");
    n.replay_tick(5_000);
    keys(&mut n, "space");
    assert!(!n.replay_playing(), "space pauses");
    let line = n.replay_line().unwrap();
    assert!(line.starts_with("⏸ 回放停着 1× · "), "{line}");
    assert!(line.contains(" · 第 "), "{line}");
    n.replay_tick(5_000);
    assert_eq!(n.replay.as_ref().unwrap().played, 5_000, "paused: no further");
    keys(&mut n, "- - space");
    assert_eq!(n.replay.as_ref().unwrap().speed, 1, "not slower than recorded");
    // Other pages hold it; it goes on wherever you are.
    keys(&mut n, "3");
    n.replay_tick(1_000);
    assert_eq!(n.replay.as_ref().unwrap().played, 6_000);
    keys(&mut n, "2");
    // Enter: stop, staying at the replay's step.
    let at = n.selected();
    keys(&mut n, "enter");
    assert!(n.replay.is_none());
    assert_eq!(n.selected(), at);
    // Esc: stop and go back to where you were before it.
    keys(&mut n, "space");
    n.replay_tick(6_000);
    keys(&mut n, "escape");
    assert!(n.replay.is_none() && n.replay_line().is_none());
    assert_eq!((n.turn, n.selected()), (at.map_or(before.0, |_| n.turn), at));
}
