//! v4 5a in the window: 数据集 lists the imported datasets as cards and draws the chosen one;
//! j/k change it, Enter opens its task table, Delete asks then takes it out of the index (the
//! file it came from stays), `m` opens 改映射 on its own files. Synthetic rows only.

use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use tscope_gpui::AppView;
use tscope_gpui::app::{AppOpts, Screen};
use tscope_gpui::theme::Theme;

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

fn wait(app: &Entity<AppView>, cx: &mut VisualTestContext, what: &str, busy: impl Fn(&AppView) -> bool) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        if !app.read_with(cx, |v, _| busy(v)) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_job(app: &Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    while !app.update(cx, |v, cx| v.look_at_job(cx)) {
        assert!(start.elapsed() < Duration::from_secs(20), "indexing did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui::test]
fn the_datasets_page(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(d.join("home")).unwrap();
    let data = d.join("index");
    let mut files = Vec::new();
    for (preset, rows) in fixtures_gen::dataset_rows().into_iter().take(2) {
        let f = d.join(format!("{}.jsonl", preset.replace('/', "_")));
        fs::write(&f, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
        tscope_service::datasets::import(&data, &f, None, Some(preset)).unwrap();
        files.push((preset, f));
    }
    cx.update(gpui_kit::init);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(opts(d), window, cx));
    wait_job(&app, cx);
    app.update_in(cx, |v, window, cx| v.enter_home(window, cx));

    cx.simulate_keystrokes("d");
    wait(&app, cx, "the page did not load", |v| v.is_loading_datasets());
    let (screen, names, cards, page) = app.read_with(cx, |v, _| {
        (
            v.screen,
            v.ds_list.iter().map(|l| l.name.clone()).collect::<Vec<_>>(),
            v.ds_cards.len(),
            v.ds_page.as_ref().map(|p| p.card.name.clone()),
        )
    });
    assert_eq!(screen, Screen::Datasets);
    assert_eq!(names.len(), 2);
    assert_eq!(cards, 2);
    assert_eq!(page.as_deref(), Some(names[0].as_str()), "the first is chosen and drawn");
    // The page draws (a frame, both cards and the chosen one).
    cx.update(|window, cx| window.draw(cx).clear(cx));

    // j: the other one.
    cx.simulate_keystrokes("j");
    wait(&app, cx, "the second page did not load", |v| v.is_loading_datasets());
    assert_eq!(app.read_with(cx, |v, _| v.ds_page.as_ref().map(|p| p.card.name.clone())), Some(names[1].clone()));

    // Enter: its task table.
    cx.simulate_keystrokes("enter");
    wait(&app, cx, "the task table did not load", |v| v.is_loading_tasks());
    assert_eq!(app.read_with(cx, |v, _| (v.screen, v.dataset.clone())), (Screen::Tasks, Some(names[1].clone())));
    cx.simulate_keystrokes("escape");
    if app.read_with(cx, |v, _| v.screen) != Screen::Datasets {
        cx.simulate_keystrokes("d");
    }
    wait(&app, cx, "back on 数据集", |v| v.is_loading_datasets());

    // `m`: 改映射 on the dataset's own files.
    cx.simulate_keystrokes("m");
    assert_eq!(
        app.read_with(cx, |v, _| v.hub.as_ref().map(|h| (h.stage, h.local.is_some()))),
        Some((tscope_service::hub_open::Stage::Mapping, true)),
        "改映射 opened on its own files"
    );
    app.update_in(cx, |v, window, cx| v.close_dialog(window, cx));

    // Delete asks; another key takes the question back; Delete twice removes it.
    let chosen = app.read_with(cx, |v, _| v.ds_list[v.cursor].name.clone());
    cx.simulate_keystrokes("delete");
    let (removing, notice) = app.read_with(cx, |v, _| (v.ds_removing.clone(), v.notice.clone()));
    assert_eq!(removing.as_deref(), Some(chosen.as_str()));
    assert!(notice.is_some_and(|n| n.starts_with("再按一次 Delete 移除")));
    cx.simulate_keystrokes("k");
    assert_eq!(app.read_with(cx, |v, _| v.ds_removing.clone()), None);
    wait(&app, cx, "page", |v| v.is_loading_datasets());
    let chosen = app.read_with(cx, |v, _| v.ds_list[v.cursor].name.clone());
    let file = &files.iter().find(|(p, _)| *p == chosen).unwrap().1;
    let before = fs::read(file).unwrap();
    cx.simulate_keystrokes("delete delete");
    wait_job(&app, cx);
    wait(&app, cx, "the list did not reload", |v| v.is_loading_datasets());
    let left = app.read_with(cx, |v, _| v.ds_list.iter().map(|l| l.name.clone()).collect::<Vec<_>>());
    assert_eq!(left.len(), 1);
    assert!(!left.contains(&chosen));
    assert_eq!(fs::read(file).unwrap(), before, "the file it came from is untouched");
    let store = tscope_service::index::open_store_reader(&data).unwrap();
    let dir = tscope_service::datasets::root(&data).join(tscope_service::datasets::slug(&chosen));
    let n = store.all_trajectories().unwrap().iter().filter(|t| Path::new(&t.path).starts_with(&dir)).count();
    assert_eq!(n, 0, "the index forgot its rows");
}
