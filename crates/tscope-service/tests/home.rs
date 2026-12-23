//! 05 M2-7: the home page from the index. Synthetic sessions only.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use tscope_service::home::{Place, dump, home, load_place, save_place};
use tscope_service::index::{index_scan, open_store, scan};
use tscope_service::nav::ReaderNav;
use tscope_service::sources;

fn indexed(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let home_dir = dir.join("home");
    let projects = home_dir.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    for f in [fixtures_gen::basic(), fixtures_gen::rounds(), fixtures_gen::subagent(), fixtures_gen::messy()] {
        fixtures_gen::write_all(&projects, &f).unwrap();
    }
    let data = dir.join("index");
    let mut store = open_store(&data).unwrap();
    for s in sources::defaults(&home_dir) {
        index_scan(&mut store, &scan(&s), &mut |_| {}).unwrap();
    }
    (projects, data)
}

/// The fixtures start at 2026-12-12 10:00 UTC; look at the page an hour later.
const NOW: i64 = fixtures_gen::START + 3_600_000;

#[test]
fn home_page_text() {
    let dir = tempfile::tempdir().unwrap();
    let (projects, data) = indexed(dir.path());
    let basic = projects.join("basic.jsonl");
    save_place(
        &data,
        &Place {
            path: basic.to_string_lossy().into(),
            title: "修复解析器的空行问题".into(),
            turn: 1,
            step: Some(4),
            ..Default::default()
        },
    )
    .unwrap();
    let h = home(&data, NOW, 10, 8 * 60).unwrap();
    insta::assert_snapshot!("home", dump(&h));
}

#[test]
fn a_session_being_written_comes_first() {
    let dir = tempfile::tempdir().unwrap();
    let (projects, data) = indexed(dir.path());
    let rounds = projects.join("rounds.jsonl");
    let now = SystemTime::now();
    // Written a day ago, all but one.
    for e in fs::read_dir(&projects).unwrap().flatten().filter(|e| e.path().is_file()) {
        fs::File::options()
            .write(true)
            .open(e.path())
            .unwrap()
            .set_modified(now - Duration::from_secs(86_400))
            .unwrap();
    }
    fs::File::options().write(true).open(&rounds).unwrap().set_modified(now - Duration::from_secs(30)).unwrap();
    let ms = now.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as i64;
    let h = home(&data, ms, 10, 0).unwrap();
    assert!(h.recent[0].live);
    assert_eq!(h.recent[0].title, "把配置加载改成分层");
    assert!(h.recent[0].sub.starts_with("正在运行 · 第 1 回合第 "), "{}", h.recent[0].sub);
    assert!(h.recent[1..].iter().all(|r| !r.live));
}

#[test]
fn the_place_is_kept_and_found_again() {
    let dir = tempfile::tempdir().unwrap();
    let (projects, data) = indexed(dir.path());
    let basic = projects.join("basic.jsonl");
    let mut n = ReaderNav::new(tscope_service::open(&basic).unwrap(), false, 0);
    n.show_turn(1);
    n.select_step(1);
    let (turn, step) = n.place();
    assert_eq!((turn, step), (2, Some(1)));
    let here = n.here(&basic.to_string_lossy(), &n.model.title, NOW);
    assert_eq!((here.turn, here.step), (2, Some(1)));
    assert!(here.what.as_deref().is_some_and(|w| !w.is_empty()) && here.seq.is_some(), "{here:?}");
    save_place(&data, &here).unwrap();

    let p = load_place(&data).unwrap();
    assert_eq!(p.text(), "停在第 2 回合第 1 步");
    assert!(p.line(NOW + 60_000, 0).ends_with(" · 1 分钟前看过"), "{}", p.line(NOW + 60_000, 0));
    // A place kept before it had these is still read.
    let old = r#"{"path":"x","title":"t","turn":1,"step":null}"#;
    let before: Place = serde_json::from_str(old).unwrap();
    assert_eq!((before.what, before.seq, before.at), (None, None, None));
    let mut again = ReaderNav::new(tscope_service::open(&basic).unwrap(), false, 0);
    again.go_to_place(p.turn, p.step);
    assert_eq!(again.place(), (2, Some(1)));
    assert!(again.take_reveal().is_some());

    // The session is gone: nothing to go back to.
    fs::remove_file(&basic).unwrap();
    assert!(load_place(&data).is_none());
}

/// 会话 (design/v4 B2): the sessions by day, the four filters from the keyboard (Tab, Enter,
/// j, space, Enter), Ctrl+Backspace clears them; the selected one's preview.
#[test]
fn sessions_page_by_day_filters_from_keys_and_preview() {
    use tscope_service::shell::Shell;
    let dir = tempfile::tempdir().unwrap();
    let (_, data) = indexed(dir.path());
    let mut sh = Shell::new(&data, 8 * 60);
    sh.now = Some(NOW);
    sh.enter_sessions();
    let n = sh.all.len();
    assert_eq!(n, 4);
    assert_eq!(sh.groups.len(), 1);
    assert_eq!(sh.groups[0].label, "今天");
    assert!(sh.groups[0].text.starts_with("4 个会话 · "), "{}", sh.groups[0].text);
    // Every row has its strip from the index.
    assert!(sh.all.iter().all(|r| r.track.ms > 0), "{:?}", sh.all.iter().map(|r| r.track.ms).collect::<Vec<_>>());
    // The first one's preview: the 概览's numbers and its strip.
    let p = sh.preview().expect("preview");
    assert_eq!(p.path, sh.all[0].path);
    assert!(p.overview.numbers.len() >= 3);
    assert!(!p.strip.turns.is_empty());
    // ↓ moves to the next; its preview.
    sh.key("down");
    assert_eq!(sh.preview().unwrap().path, sh.all[1].path);

    // Tab onto 项目, again onto 时间 … 结果; Enter opens its menu at what is chosen (全部).
    assert_eq!(sh.scopes(), vec!["sessions"]);
    sh.key("tab");
    assert_eq!((sh.filter_at, sh.menu), (Some(0), None));
    assert_eq!(sh.scopes(), vec!["sessions.filters"]);
    for _ in 0..3 {
        sh.key("right");
    }
    sh.key("enter");
    assert_eq!((sh.filter_at, sh.menu), (Some(3), Some(0)));
    assert_eq!(sh.scopes(), vec!["sessions.menu"]);
    // j to 有报错, Enter takes it (a menu of one choice).
    sh.key("j");
    sh.key("enter");
    assert_eq!(sh.menu, None);
    assert_eq!(sh.filter.outcome, tscope_service::filter::Outcome::Errors);
    let kept = sh.all.len();
    assert!(kept < n && kept > 0, "{kept}");
    let v = sh.vm();
    assert_eq!(v["page"]["filters"]["menus"][3]["value"], "有报错");
    assert_eq!(v["page"]["filters"]["dropped"], n - kept);
    // 项目 ticks with space: one ticked shows its name.
    sh.key("shift+tab");
    sh.key("shift+tab");
    sh.key("shift+tab");
    sh.key("enter");
    sh.key("space");
    assert_eq!(sh.filter.projects, vec!["demo".to_string()]);
    assert_eq!(sh.vm()["page"]["filters"]["menus"][0]["value"], "demo");
    // Ctrl+Backspace: every filter off; Esc: back in the box (again: home).
    sh.key("ctrl+r");
    assert!(!sh.filter.is_on());
    assert_eq!(sh.all.len(), n);
    sh.key("escape");
    assert_eq!(sh.filter_at, None);
    assert_eq!(sh.vm()["screen"], "sessions");
    // F1: what the keys do here; Esc closes it.
    sh.key("f1");
    assert!(sh.vm()["help_card"]["groups"][0]["rows"].as_array().is_some_and(|r| !r.is_empty()));
    sh.key("escape");
    assert!(sh.vm()["help_card"].is_null());
}
