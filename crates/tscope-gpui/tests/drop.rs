//! 06 M6-10 in the window: files dropped on it (the platform's drop event) open by what is in
//! them, as in the terminal: a session in the reader; JSON nothing recognises in the reader on
//! the conversation, marked 未识别; rows of a dataset imported under the file's name, then their
//! task table; a folder of sessions added and indexed; anything else said why. Synthetic files.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Entity, ExternalPaths, FileDropEvent, TestAppContext, VisualTestContext, point, px};
use serde_json::json;
use tscope_gpui::AppView;
use tscope_gpui::app::{AppOpts, Screen};
use tscope_gpui::theme::Theme;
use tscope_service::nav::Page;

fn opts(root: &Path) -> AppOpts {
    AppOpts {
        theme: Rc::new(Theme::load(&[])),
        forced_dark: Some(false),
        home: Some(root.join("home")),
        config: Some(root.join("config")),
        data: root.join("index"),
        hold_at: None,
        tz_offset_min: 0,
        start_search: None,
        start_dataset: None,
        start_open: None,
        start_drop: None,
        start_task: None,
        report: None,
        llm: None,
    }
}

fn wait_job(app: &Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    while !app.update(cx, |v, cx| v.look_at_job(cx)) {
        assert!(start.elapsed() < Duration::from_secs(20), "indexing did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What the platform sends when files are dragged in and let go over the window.
fn drop_on(cx: &mut VisualTestContext, path: &Path) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f32;
    let at = point(px(300. + 10. * n), px(200.));
    // Drawn as it is now, so the drop lands on what shows.
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_event(FileDropEvent::Entered {
        position: at,
        paths: ExternalPaths([path.to_path_buf()].into_iter().collect()),
    });
    cx.simulate_event(FileDropEvent::Submit { position: at });
    cx.simulate_event(FileDropEvent::Ended);
    cx.run_until_parked();
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[gpui::test]
fn what_is_dropped_on_the_window_opens_by_what_it_is(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(d.join("home")).unwrap();
    cx.update(gpui_kit::init);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(opts(d), window, cx));
    wait_job(&app, cx);
    app.update_in(cx, |v, window, cx| v.enter_home(window, cx));

    // A session: the reader. Back home.
    drop_on(cx, &repo().join("fixtures/claude_code/basic.jsonl"));
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Reader);
    // What it was taken for, at the foot for a few seconds.
    let n = app.read_with(cx, |v, _| v.drop_note.clone()).unwrap();
    assert_eq!((n.kind.as_str(), n.name.as_str(), n.status.as_str()), ("一个会话", "basic.jsonl", "已经打开"));
    assert!(n.about.starts_with("认出来是"), "{}", n.about);
    // Dropped on the reader, after a key: the app takes it (sniffed), not the reader alone.
    fs::write(d.join("other.jsonl"), "{\"event\":\"x\"}\n").unwrap();
    cx.simulate_keystrokes("j");
    drop_on(cx, &d.join("other.jsonl"));
    let reader = app.read_with(cx, |v, _| v.reader().cloned()).unwrap();
    let (title, notice) = reader.read_with(cx, |r, _| (r.nav.model.title.clone(), r.notice().map(str::to_string)));
    assert_eq!(title, "other.jsonl");
    assert!(notice.is_some_and(|n| n.starts_with("未识别")));
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();

    // JSON nothing recognises: the reader on the conversation, its notice says 未识别.
    fs::write(d.join("log.jsonl"), "{\"level\":\"info\"}\n{\"level\":\"warn\"}\n").unwrap();
    // The keys were the last input (Backspace): a drop must still land (gpui's own `on_drop`
    // would not, as nothing counts as hovered after a key until the mouse moves).
    drop_on(cx, &d.join("log.jsonl"));
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Reader);
    let reader = app.read_with(cx, |v, _| v.reader().cloned()).unwrap();
    let (page, harness, notice) =
        reader.read_with(cx, |r, _| (r.nav.page, r.nav.model.harness.to_string(), r.notice().map(str::to_string)));
    assert_eq!((page, harness.as_str()), (Page::Convo, "other"));
    assert!(notice.is_some_and(|n| n.starts_with("未识别")));
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();

    // Not something to open: said why, and nothing else changes.
    fs::write(d.join("pic.png"), [0x89, b'P', b'N', b'G', 0]).unwrap();
    let before = app.read_with(cx, |v, _| v.screen);
    drop_on(cx, &d.join("pic.png"));
    assert_eq!(app.read_with(cx, |v, _| v.screen), before);
    assert_eq!(app.read_with(cx, |v, _| v.drop_note.as_ref().map(|n| n.kind.clone())).as_deref(), Some("打不开"));
    assert!(app.read_with(cx, |v, _| v.notice.clone()).is_some_and(|n| n.contains("打不开")));

    // Rows of a dataset: imported under the file's name, indexed, its task table.
    let rows: Vec<_> = (0..3)
        .map(|i| {
            json!({"example_id": 7, "prompt": [{"role": "user", "content": "Question 7"}], "task": "t", "answer": "a",
                "completion": [{"role": "assistant", "content": format!("answer {i}")}],
                "reward": i as f64, "metrics": {}, "num_turns": 1.0, "generation_ms": 12.0,
                "is_completed": true, "is_truncated": false, "stop_condition": "done", "timing": {}, "info": {}})
        })
        .collect();
    fs::write(d.join("vf-results.jsonl"), rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    drop_on(cx, &d.join("vf-results.jsonl"));
    let start = Instant::now();
    while app.read_with(cx, |v, _| v.is_importing()) {
        assert!(start.elapsed() < Duration::from_secs(20), "the import did not finish");
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    wait_job(&app, cx);
    let start = Instant::now();
    while app.read_with(cx, |v, _| v.screen != Screen::Tasks || v.is_loading_tasks()) {
        assert!(start.elapsed() < Duration::from_secs(20), "the task table did not show");
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    let (name, n) = app.read_with(cx, |v, _| (v.dataset.clone(), v.task_table.as_ref().map(|t| t.rows.len())));
    assert_eq!((name.as_deref(), n), (Some("vf-results"), Some(1)));

    // A folder of sessions: added to this config folder and indexed; home lists it.
    let sessions = d.join("elsewhere/proj");
    fs::create_dir_all(&sessions).unwrap();
    fs::copy(repo().join("fixtures/pi/tree.jsonl"), sessions.join("2026-03-01T10-00-00-000Z_tree.jsonl")).unwrap();
    drop_on(cx, &d.join("elsewhere"));
    wait_job(&app, cx);
    let (screen, added, recent) =
        app.read_with(cx, |v, _| (v.screen, v.job_state.sources.iter().any(|s| s.source.added), v.home.recent.len()));
    assert_eq!((screen, added, recent), (Screen::Home, true, 1));

    // Over the 打开 HuggingFace 数据集 dialog nothing opens underneath it.
    app.update_in(cx, |v, window, cx| {
        v.enter_datasets(window, cx);
        v.open_dialog(window, cx);
    });
    drop_on(cx, &repo().join("fixtures/claude_code/basic.jsonl"));
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Datasets);
    assert!(app.read_with(cx, |v, _| v.notice.clone()).is_some_and(|n| n.contains("先关掉上面的框")));
    app.update_in(cx, |v, window, cx| {
        v.hub = None;
        v.enter_home(window, cx);
    });

    // A drag that leaves the window again opens nothing, then or at a later click.
    let at = point(px(400.), px(300.));
    cx.simulate_event(FileDropEvent::Entered {
        position: at,
        paths: ExternalPaths([d.join("log.jsonl")].into_iter().collect()),
    });
    cx.simulate_event(FileDropEvent::Exited);
    // The click on the top bar's empty middle (the page below has 接着看's card, which opens).
    cx.simulate_click(point(px(740.), px(28.)), gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Home);
}

/// A reader in a window of its own (`tscope-gpui FILE`) takes a dropped session too, after keys.
#[gpui::test]
fn the_reader_window_opens_a_dropped_session(cx: &mut TestAppContext) {
    use tscope_service::nav::ReaderNav;
    cx.update(gpui_kit::init);
    let first = repo().join("fixtures/claude_code/basic.jsonl");
    let nav = ReaderNav::new(tscope_service::open(&first).unwrap(), false, 0);
    let theme = Rc::new(Theme::load(&[]));
    let (view, cx) = cx.add_window_view(|window, cx| tscope_gpui::ReaderView::new(nav, theme, Some(false), window, cx));
    cx.simulate_keystrokes("2 j j");
    let other = repo().join("fixtures/claude_code/rounds.jsonl");
    drop_on(cx, &other);
    assert_eq!(view.read_with(cx, |v, _| v.nav.traj.path.clone()), other.display().to_string());
}
