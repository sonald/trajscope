//! 06 M6-8 / v4 6c in the window: the 打开 HuggingFace 数据集 dialog, against a fake Hub on
//! localhost. Listing the dataset also reads its first rows (Range requests); the dialog says
//! what they are recognised as; 改映射 changes a row at a time (Enter: the next column; e: write
//! one) and row 1 follows; Ctrl+S writes it to the config folder; the download imports with it
//! and the window indexes it, then shows its tasks. Synthetic rows only.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{TestAppContext, VisualTestContext};
use serde_json::json;
use tscope_gpui::AppView;
use tscope_gpui::app::{AppOpts, Screen};
use tscope_gpui::theme::Theme;
use tscope_service::hub_open::Stage;
use tscope_service::mapedit::Field;

const SHA: &str = "feedbeef";

/// Answers the revision, the file list and Range requests for `demo/qa`.
fn fake_hub(files: Vec<(&'static str, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let files: HashMap<String, Vec<u8>> = files.into_iter().map(|(p, b)| (p.to_string(), b)).collect();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let mut reader = BufReader::new(conn.try_clone().unwrap());
            let mut first = String::new();
            if reader.read_line(&mut first).is_err() {
                continue;
            }
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
            let mut range = None::<(usize, usize)>;
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).is_err() || h.trim().is_empty() {
                    break;
                }
                if let Some(v) = h.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    let (a, b) = v.trim().split_once('-').unwrap();
                    range = Some((a.parse().unwrap(), b.parse::<usize>().map_or(usize::MAX, |b| b + 1)));
                }
            }
            let mut send = |status: &str, body: &[u8]| {
                let _ =
                    write!(conn, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = conn.write_all(body);
            };
            if path == "/api/datasets/demo/qa/revision/main" {
                send("200 OK", json!({ "sha": SHA }).to_string().as_bytes());
            } else if path.starts_with("/api/datasets/demo/qa/tree/") {
                let list: Vec<_> =
                    files.iter().map(|(p, b)| json!({"type": "file", "path": p, "size": b.len()})).collect();
                send("200 OK", json!(list).to_string().as_bytes());
            } else if let Some(bytes) = path
                .strip_prefix("/datasets/demo/qa/resolve/")
                .and_then(|r| r.split_once('/'))
                .and_then(|(_, p)| files.get(p))
            {
                match range {
                    Some((a, b)) => send("206 Partial Content", &bytes[a..b.min(bytes.len())]),
                    None => send("200 OK", bytes),
                }
            } else {
                send("404 Not Found", b"");
            }
        }
    });
    url
}

fn rows() -> Vec<u8> {
    (0..6)
        .map(|i| {
            json!({"q_id": format!("q{}", i / 3), "meta": {"score": (i % 3) as f64},
                "conv": [{"role": "user", "content": format!("Question {}", i / 3)}, {"role": "assistant", "content": "an answer"}]})
            .to_string()
                + "\n"
        })
        .collect::<String>()
        .into_bytes()
}

fn wait(app: &gpui::Entity<AppView>, cx: &mut VisualTestContext, done: impl Fn(&AppView) -> bool) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        if app.read_with(cx, |v, _| done(v)) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "still waiting: {:?}",
            app.read_with(cx, |v, _| (
                v.hub.as_ref().map(|h| (h.stage, h.note.clone())),
                v.hub_indexing,
                v.job_state.finished
            ))
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[gpui::test]
fn the_dialog_previews_and_the_mapping_is_changed_saved_and_used(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let hub = fake_hub(vec![("data/train.jsonl", rows())]);
    let config = dir.path().join("config");
    let o = AppOpts {
        theme: Rc::new(Theme::load(&[])),
        forced_dark: Some(false),
        home: Some(dir.path().join("home")),
        config: Some(config.clone()),
        data: dir.path().join("index"),
        hold_at: None,
        tz_offset_min: 0,
        start_search: None,
        start_dataset: None,
        start_open: Some("demo/qa".into()),
        start_drop: None,
        start_task: None,
        report: None,
        llm: None,
    };
    cx.update(gpui_kit::init);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    app.update(cx, |v, _| v.set_hub(&hub));
    app.update_in(cx, |v, window, cx| assert!(v.hub_typing(window, cx), "the name box has the keys"));
    cx.simulate_keystrokes("enter");
    wait(&app, cx, |v| v.hub.as_ref().is_some_and(|h| h.stage == Stage::Listed));
    let line = |app: &gpui::Entity<AppView>, cx: &mut VisualTestContext| {
        app.read_with(cx, |v, _| v.hub.as_ref().and_then(|h| h.edit.as_ref()).map(|e| (e.status(), e.found_line())))
    };
    let get = |app: &gpui::Entity<AppView>, cx: &mut VisualTestContext, f: Field| {
        app.read_with(cx, |v, _| v.hub.as_ref().and_then(|h| h.edit.as_ref()).map(|e| e.get(f)).unwrap_or_default())
    };
    // Nothing knows these columns: the steps are guessed (the first list), the rest is empty.
    let (status, found) = line(&app, cx).unwrap();
    assert_eq!(status, "你改的映射 我的/demo/qa，还没存");
    assert_eq!(found, "5 行 → 5 条轨迹 · 题目 0/5 · 奖励 0/5 · 步骤 5/5");
    app.update_in(cx, |v, window, cx| assert!(!v.hub_typing(window, cx), "looked at: the keys are the box's"));

    // 改映射: Enter on 题目 takes the next column until it is q_id; row 1 follows.
    cx.simulate_keystrokes("m");
    assert_eq!(app.read_with(cx, |v, _| v.hub.as_ref().map(|h| h.stage)), Some(Stage::Mapping));
    for _ in 0..6 {
        if get(&app, cx, Field::Task) == "q_id" {
            break;
        }
        cx.simulate_keystrokes("enter");
    }
    assert_eq!(get(&app, cx, Field::Task), "q_id");
    assert_eq!(line(&app, cx).unwrap().1, "5 行 → 5 条轨迹 · 题目 5/5 · 奖励 0/5 · 步骤 5/5");
    let first = app.read_with(cx, |v, _| v.hub.as_ref().and_then(|h| h.edit.as_ref()).and_then(|e| e.first_read()));
    assert_eq!(first.map(|f| f.task), Some("q0".to_string()));
    // e on 奖励: its box has the keys; Esc leaves it as it was, Enter keeps what was written.
    let reward = app.read_with(cx, |v, _| {
        let h = v.hub.as_ref().unwrap();
        h.edit.as_ref().unwrap().items(h.more).iter().position(|(_, l)| *l == "奖励").unwrap()
    });
    for _ in 0..reward {
        cx.simulate_keystrokes("j");
    }
    cx.simulate_keystrokes("e");
    app.update_in(cx, |v, window, cx| assert!(v.hub_typing(window, cx), "the row's box has the keys"));
    cx.simulate_input("nope");
    cx.simulate_keystrokes("escape");
    assert_eq!(get(&app, cx, Field::Reward), "");
    app.update_in(cx, |v, window, cx| assert!(!v.hub_typing(window, cx)));
    cx.simulate_keystrokes("e");
    cx.simulate_input("meta.score");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(get(&app, cx, Field::Reward), "meta.score");
    assert_eq!(line(&app, cx).unwrap().1, "5 行 → 5 条轨迹 · 题目 5/5 · 奖励 5/5 · 步骤 5/5");
    // Ctrl+S: 存为我的映射.
    cx.simulate_keystrokes("ctrl-s");
    let note = app.read_with(cx, |v, _| v.hub.as_ref().and_then(|h| h.note.clone()));
    assert!(note.is_some_and(|n| n.starts_with("存好了")));
    let saved = config.join("mappings/__demo__qa.toml");
    let saved = if saved.is_file() {
        saved
    } else {
        std::fs::read_dir(config.join("mappings")).unwrap().next().unwrap().unwrap().path()
    };
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(text.contains("task_id = \"q_id\"") && text.contains("reward = \"meta.score\""), "{text}");
    // Esc goes back to what it would download, with the mapping saved.
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| v.hub.as_ref().map(|h| h.stage)), Some(Stage::Listed));
    assert_eq!(line(&app, cx).unwrap().0, "用你的映射 我的/demo/qa");

    // 下载并打开: imported with it, indexed, its tasks shown.
    cx.simulate_keystrokes("enter");
    wait(&app, cx, |v| v.hub_indexing);
    // The window's job indexes it (the test reads the job instead of the timer).
    let start = Instant::now();
    while app.read_with(cx, |v, _| v.hub.is_some()) {
        app.update(cx, |v, cx| v.look_at_job(cx));
        cx.run_until_parked();
        assert!(start.elapsed() < Duration::from_secs(30), "not indexed");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.read_with(cx, |v, _| (v.screen, v.dataset.clone())), (Screen::Tasks, Some("demo/qa".into())));
    let toml = dir.path().join("index/datasets");
    let about: String = std::fs::read_dir(&toml)
        .unwrap()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("dataset.toml")).ok())
        .collect();
    assert!(about.contains("preset = \"我的/demo/qa\"") && about.contains("rows = 6"), "{about}");
}

#[gpui::test]
fn o_on_the_datasets_page_opens_the_dialog_as_in_the_terminal(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let o = AppOpts {
        theme: Rc::new(Theme::load(&[])),
        forced_dark: Some(false),
        home: Some(dir.path().join("home")),
        config: Some(dir.path().join("config")),
        data: dir.path().join("index"),
        hold_at: None,
        tz_offset_min: 0,
        start_search: None,
        start_dataset: None,
        start_open: None,
        start_drop: None,
        start_task: None,
        report: None,
        llm: None,
    };
    cx.update(gpui_kit::init);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    cx.run_until_parked();
    app.update_in(cx, |v, window, cx| v.enter_datasets(window, cx));
    assert!(app.read_with(cx, |v, _| v.hub.is_none()));
    cx.simulate_keystrokes("o");
    assert_eq!(app.read_with(cx, |v, _| v.hub.as_ref().map(|h| h.stage)), Some(Stage::Typing));
    app.update_in(cx, |v, window, cx| assert!(v.hub_typing(window, cx), "the name box has the keys"));
    // Letters are the name's; Esc closes it.
    cx.simulate_input("demo/qa");
    assert_eq!(app.read_with(cx, |v, _| v.hub.as_ref().map(|h| h.name.clone())), Some("demo/qa".into()));
    cx.simulate_keystrokes("escape");
    assert!(app.read_with(cx, |v, _| v.hub.is_none()));
}
