//! design/v4 B1 states of the session strip: a rewind (the route left grey, the card's Enter
//! shows it), inside a subagent (the session's own strip stays, the subagent's stretch framed),
//! and a session being written, followed by the terminal's core. Synthetic sessions only.

use std::io::Write;

use tscope_service::nav::{Page, ReaderNav};
use tscope_service::open;
use tscope_service::reader::Block;
use tscope_service::strip::CELLS;

fn nav_of(fixtures: Vec<fixtures_gen::Fixture>, name: &str) -> (tempfile::TempDir, ReaderNav) {
    let dir = tempfile::tempdir().unwrap();
    fixtures_gen::write_all(dir.path(), &fixtures).unwrap();
    let n = ReaderNav::new(open(&dir.path().join(name)).unwrap(), false, 0);
    (dir, n)
}

#[test]
fn a_rewind_on_the_strip_and_its_card() {
    let (_d, mut n) = nav_of(fixtures_gen::strip_states(), "rewind.jsonl");
    let s = n.strip();
    let flags: Vec<(usize, bool, bool)> = s.turns.iter().map(|t| (t.index, t.left, t.again)).collect();
    assert_eq!(flags, [(1, false, false), (2, true, false), (3, true, false), (4, false, true), (5, false, false)]);
    let tags: Vec<Option<&str>> = s.turns.iter().map(|t| t.tag()).collect();
    assert_eq!(tags[1], Some("没接着走"));
    assert_eq!(tags[3], Some("回头重来"));
    // Laid out wide, the words fit and the left turns say they are left; in cells too.
    let l = s.layout(1800.0, 0);
    assert!(l.turns.iter().filter(|t| t.left).count() == 2);
    assert_eq!(l.turns[3].tag, Some("回头重来"));
    let c = s.layout_in(200.0, 0, &CELLS).cells();
    assert_eq!(c.turns.iter().filter(|t| t.left).count(), 2);

    // The card: three lines, the failures on the route left counted.
    let Block::Note { text, .. } = &n.model.turns[3].blocks[0] else { panic!("no card") };
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "回头重来：这一句是退回到第 2 回合之前重新发的");
    assert!(lines[1].starts_with("第 2–3 回合那条路线没有接着走") && lines[1].contains("没通过 3 次"), "{}", lines[1]);
    assert_eq!(lines[2], "它的第一句：“用 offset 分页就行”");

    // On turn 4 the card is the first row and can be focused; Enter shows turn 2; Backspace
    // comes back.
    n.show_page(Page::Convo);
    for _ in 0..3 {
        n.key("]");
    }
    assert_eq!(n.current().unwrap().index, 4);
    let rows = n.rows();
    let card = rows.iter().position(|r| r.tag == "分支").expect("card row");
    assert!(rows[card].focusable);
    while n.focus_key() != Some(rows[card].key.as_str()) {
        assert!(n.key("k") || n.key("j"));
        if n.focus_key() == Some(rows[card].key.as_str()) {
            break;
        }
    }
    n.key("enter");
    assert_eq!(n.current().unwrap().index, 2);
    n.key("backspace");
    assert_eq!(n.current().unwrap().index, 4);
}

#[test]
fn inside_a_subagent_the_strip_stays_the_sessions() {
    let (_d, mut n) = nav_of(fixtures_gen::strip(), "strip.jsonl");
    let root = n.strip();
    assert!(n.strip_frame().is_none());
    n.show_page(Page::Convo);
    // On turn 2, open its subagent (as Enter on its step does).
    n.key("]");
    let parent_turn = n.current().unwrap().index;
    assert_eq!(parent_turn, 2);
    n.enter_subagent("c9d8e7f6", "Find env var reads");
    assert_eq!(n.depth(), 1);
    // The top row keeps the session's strip; the subagent's own is for its outline.
    assert_eq!(n.top_strip().turns.len(), root.turns.len());
    assert_ne!(n.strip().turns.len(), root.turns.len());
    assert_eq!(n.strip_focus(), Some(parent_turn));
    let (a, b) = n.strip_frame().expect("framed");
    assert!(b - a >= 19_000 && b - a <= 21_000, "{a} {b}");
    // A search inside the subagent marks the top strip inside the frame.
    n.set_query("env::var");
    let marks = n.strip_marks();
    assert!(!marks.is_empty());
    assert!(marks.iter().all(|&t| t >= a && t <= b), "{marks:?} not in {a}..{b}");
    let facts = n.subagent_facts().unwrap();
    assert!(facts.starts_with("7 步 · ") && facts.ends_with("没有出错"), "{facts}");
    // Back in the session: its own strip, nothing framed.
    n.key("escape");
    n.key("backspace");
    assert_eq!(n.depth(), 0);
    assert!(n.strip_frame().is_none());
    assert_eq!(n.top_strip().turns.len(), root.turns.len());
}

#[test]
fn the_terminal_core_follows_a_session_being_written() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let file = dir.path().join("live.jsonl");
    // The first two turns now, the rest appended later.
    let all = fixtures_gen::strip().remove(0).body;
    let lines: Vec<&str> = all.lines().collect();
    let cut = lines.iter().position(|l| l.contains("README 里的配置说明也更新一下")).unwrap();
    std::fs::write(&file, lines[..cut].join("\n") + "\n").unwrap();
    let mut sh = tscope_service::shell::Shell::new(&dir.path().join("index"), 0);
    sh.config_dir = Some(dir.path().join("config"));
    let _ = home;
    sh.open_dropped(&file);
    let vm = sh.vm();
    assert_eq!(vm["page"]["live"], true);
    assert_eq!(vm["page"]["following"], true);
    let turns = vm["page"]["turns"].as_u64().unwrap();
    let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
    f.write_all((lines[cut..].join("\n") + "\n").as_bytes()).unwrap();
    drop(f);
    std::thread::sleep(std::time::Duration::from_millis(600));
    sh.poll();
    let vm = sh.vm();
    assert_eq!(vm["page"]["turns"].as_u64().unwrap(), turns + 1);
    // Following: on the new turn.
    assert_eq!(vm["page"]["turn"].as_u64().unwrap(), turns + 1);
}
