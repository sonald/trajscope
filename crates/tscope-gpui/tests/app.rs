//! 05 M2-5: with no index, the app starts on the first-open page, finds the harness folders,
//! indexes them to the end, takes an added folder, and goes on to the home page and a reader.
//! A synthetic home in a temporary folder; the real one is never read.

use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use tscope_gpui::AppView;
use tscope_gpui::app::{AppOpts, Screen, source_status};
use tscope_gpui::theme::Theme;
use tscope_service::llm::{MemoryKeys, Settings};
use tscope_service::shell::LlmEnv;

/// A model service never reached (nothing here sends).
struct NoNet;

impl tscope_analysis::llm::Http for NoNet {
    fn post(
        &self,
        _url: &str,
        _h: &[(&str, String)],
        _body: &serde_json::Value,
    ) -> anyhow::Result<(u16, serde_json::Value)> {
        panic!("nothing is sent from these tests")
    }
}

fn home_with_sessions(home: &Path) {
    let projects = home.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    fixtures_gen::write_all(&projects, &fixtures_gen::basic()).unwrap();
    fixtures_gen::write_all(&projects, &fixtures_gen::rounds()).unwrap();
    let pi = home.join(".pi/agent/sessions/--work-demo--");
    fs::create_dir_all(&pi).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/tree.jsonl");
    fs::copy(src, pi.join("2026-03-01T10-00-00-000Z_tree.jsonl")).unwrap();
}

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

/// Look at the job (as the window's timer does) until it has finished.
fn wait_job(app: &Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    while !app.update(cx, |v, cx| v.look_at_job(cx)) {
        assert!(start.elapsed() < Duration::from_secs(20), "indexing did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui::test]
fn first_open_indexes_and_leads_home(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    home_with_sessions(&dir.path().join("home"));
    cx.update(gpui_kit::init);
    let o = opts(dir.path());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::First);
    wait_job(&app, cx);
    let rows = app.read_with(cx, |v, _| {
        v.job_state
            .sources
            .iter()
            .map(|s| (source_status(s).split(" · ").next().unwrap().to_string(), s.done, s.total))
            .collect::<Vec<_>>()
    });
    assert_eq!(rows, [("2 个会话".to_string(), 2, 2), ("没找到".to_string(), 0, 0), ("1 个会话".to_string(), 1, 1)]);
    // A bar a month: they add up to the sessions; what is indexed is listed to open now.
    let months = app.read_with(cx, |v, _| {
        v.job_state
            .sources
            .iter()
            .map(|s| (s.months.iter().map(|m| m.1).sum::<usize>(), s.sessions))
            .collect::<Vec<_>>()
    });
    assert!(months.iter().all(|(m, s)| m == s), "{months:?}");
    cx.run_until_parked();
    app.update(cx, |v, cx| v.look_at_job(cx));
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.first_recent.len()), 3);

    // Add a folder of pi sessions from somewhere else: it gets a row and is indexed.
    let extra = dir.path().join("elsewhere");
    fs::create_dir_all(&extra).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/fork.jsonl");
    fs::copy(src, extra.join("2026-03-01T10-00-00-000Z_fork.jsonl")).unwrap();
    app.update_in(cx, |v, window, cx| v.add_source(&extra, window, cx));
    wait_job(&app, cx);
    let st = app.read_with(cx, |v, _| v.job_state.clone());
    assert_eq!(st.sources.len(), 4);
    assert!(st.sources[3].source.added && st.sources[3].finished);
    // A folder with nothing in it is refused, with a reason on the page.
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    app.update_in(cx, |v, window, cx| v.add_source(&empty, window, cx));
    assert!(app.read_with(cx, |v, _| v.notice.clone()).is_some_and(|n| n.contains("没有认得的会话文件")));

    // Enter goes home: the four sessions, newest first.
    cx.simulate_keystrokes("enter");
    let recent =
        app.read_with(cx, |v, _| (v.screen, v.home.recent.iter().map(|r| r.title.clone()).collect::<Vec<_>>()));
    assert_eq!(recent.0, Screen::Home);
    assert_eq!(recent.1.len(), 4);

    // Open the first, and come back with Backspace.
    cx.simulate_keystrokes("enter");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Reader);
    let reader = app.read_with(cx, |v, _| v.reader().cloned()).unwrap();
    let title = reader.read_with(cx, |r, _| r.nav.model.title.clone());
    assert_eq!(title, app.read_with(cx, |v, _| v.home.recent[0].title.clone()));
    cx.simulate_keystrokes("j backspace");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Home);

    // Started again on the same index: straight to the home page; the added folder is kept.
    let o = opts(dir.path());
    let (again, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    assert_eq!(again.read_with(cx, |v, _| v.screen), Screen::Home);
    wait_job(&again, cx);
    let st = again.read_with(cx, |v, _| v.job_state.clone());
    assert_eq!(st.sources.len(), 4);
    assert!(st.sources.iter().all(|s| s.finished));
}

/// 05 M2-6: `/` on the home page searches every session; a hit opens the reader at its step,
/// and the reader's back key comes back to the results.
#[gpui::test]
fn a_hit_opens_the_reader_at_its_step(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    home_with_sessions(&dir.path().join("home"));
    cx.update(gpui_kit::init);
    let o = opts(dir.path());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    wait_job(&app, cx);
    // The fixtures have a fixed date: do not let 最近 30 天 drop them as time goes by.
    app.update(cx, |v, _| v.filter = tscope_service::filter::Filter::everything());
    // `/` puts the keys in the home page's search box; typing goes on in the search page.
    cx.simulate_keystrokes("enter /");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Home);
    cx.simulate_input("parse_line");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Sessions);
    let start = Instant::now();
    while app.read_with(cx, |v, _| v.found_for.is_empty() || v.is_searching()) {
        assert!(start.elapsed() < Duration::from_secs(10), "the search did not finish");
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    let (titles, labels, tags) = app.read_with(cx, |v, _| {
        (
            v.found.iter().map(|s| s.session.title.clone()).collect::<Vec<_>>(),
            v.found.iter().flat_map(|s| s.hits.iter().map(|h| h.label.clone())).collect::<Vec<_>>(),
            v.found.iter().flat_map(|s| s.hits.iter().map(|h| h.tag)).collect::<Vec<_>>(),
        )
    });
    assert_eq!(titles, ["修复解析器的空行问题"]);
    assert_eq!(labels, ["第 1 回合 · 第 2 步"]);
    // What the hit is: a search of the code, the words in it.
    assert_eq!(tags, ["搜索"]);

    // Enter opens it: the reader is on turn 1 with step 2 open.
    cx.simulate_keystrokes("enter");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Reader);
    let reader = app.read_with(cx, |v, _| v.reader().cloned()).unwrap();
    let (selected, query) = reader.read_with(cx, |r, _| (r.nav.selected(), r.nav.query.clone()));
    assert_eq!(selected, Some((1, 2)));
    assert_eq!(query, "parse_line");

    // Back: the results again, and Esc twice goes home.
    cx.simulate_keystrokes("escape backspace");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Sessions);
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| (v.screen, v.found.len())), (Screen::Sessions, 0));
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Home);
}

/// 05 M2-7: leaving the reader keeps the place; 接着看 on the home page opens it there.
#[gpui::test]
fn the_home_page_takes_you_back_where_you_were(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    home_with_sessions(&dir.path().join("home"));
    cx.update(gpui_kit::init);
    let o = opts(dir.path());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    wait_job(&app, cx);
    cx.simulate_keystrokes("enter");
    assert!(app.read_with(cx, |v, _| v.home.resume.is_none()));
    let title = app.read_with(cx, |v, _| v.home.recent.iter().position(|r| r.title == "修复解析器的空行问题")).unwrap();
    app.update_in(cx, |v, window, cx| {
        v.cursor = title;
        v.press("enter", window, cx);
    });
    // The second turn, its first step open; then back home.
    let reader = app.read_with(cx, |v, _| v.reader().cloned()).unwrap();
    reader.update(cx, |r, _| {
        r.nav.show_turn(1);
        r.nav.select_step(1);
    });
    cx.simulate_keystrokes("escape backspace");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Home);
    let (place, text) = app.read_with(cx, |v, _| v.home.resume.clone()).unwrap();
    assert_eq!(place.title.as_str(), "修复解析器的空行问题");
    assert!(text.starts_with("停在第 2 回合 · ") && text.ends_with("看过"), "{text}");

    // 接着看: the same turn again.
    app.update_in(cx, |v, window, cx| v.resume(window, cx));
    let reader = app.read_with(cx, |v, _| v.reader().cloned()).unwrap();
    assert_eq!(reader.read_with(cx, |r, _| r.nav.place()).0, 2);
}

/// 05 M2-11: the session list's filters cut the list and the search results.
#[gpui::test]
fn filters_cut_the_list_and_the_results(cx: &mut TestAppContext) {
    use tscope_service::filter::{Filter, Outcome};
    let dir = tempfile::tempdir().unwrap();
    home_with_sessions(&dir.path().join("home"));
    cx.update(gpui_kit::init);
    let o = opts(dir.path());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    wait_job(&app, cx);
    app.update_in(cx, |v, window, cx| {
        v.filter = Filter::everything();
        v.enter_sessions(window, cx);
    });
    wait_filter(&app, cx);
    let every = app.read_with(cx, |v, _| v.all.len());
    assert!(every > 1);
    app.update(cx, |v, cx| v.set_filter(Filter { outcome: Outcome::Errors, ..Filter::everything() }, cx));
    wait_filter(&app, cx);
    let errors: Vec<u32> = app.read_with(cx, |v, _| v.all.iter().map(|r| r.errors).collect());
    assert!(!errors.is_empty() && errors.iter().all(|e| *e > 0), "{errors:?}");
    app.update(cx, |v, cx| v.set_filter(Filter { harnesses: vec!["pi".into()], ..Filter::everything() }, cx));
    wait_filter(&app, cx);
    // The harness is the second part of a row's meta: "project · pi · 2 个回合".
    let pi: Vec<String> =
        app.read_with(cx, |v, _| v.all.iter().map(|r| r.meta.split(" · ").nth(1).unwrap_or("").to_string()).collect());
    assert_eq!(pi, ["pi"]);
    app.update(cx, |v, cx| v.set_filter(Filter { projects: vec!["nope".into()], ..Filter::everything() }, cx));
    wait_filter(&app, cx);
    assert_eq!(app.read_with(cx, |v, _| v.all.len()), 0);
}

fn wait_filter(app: &Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    while app.read_with(cx, |v, _| v.is_filtering()) {
        assert!(start.elapsed() < Duration::from_secs(10), "the filter did not finish");
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// 05 M3-3: 数据集 → a dataset's task table (board Data-tasks) → a task opens its first sample;
/// Backspace comes back to the table.
#[gpui::test]
fn the_task_table_opens_a_sample_and_comes_back(cx: &mut TestAppContext) {
    use tscope_service::tasks::Verdict;
    let dir = tempfile::tempdir().unwrap();
    home_with_sessions(&dir.path().join("home"));
    let (preset, rows) = fixtures_gen::dataset_rows().remove(1);
    let file = dir.path().join("rows.jsonl");
    fs::write(&file, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    tscope_service::datasets::import(&dir.path().join("index"), &file, None, Some(preset)).unwrap();
    cx.update(gpui_kit::init);
    let o = opts(dir.path());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    wait_job(&app, cx);
    app.update_in(cx, |v, window, cx| v.enter_datasets(window, cx));
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Datasets);
    app.update(cx, |v, cx| v.show_tasks(preset, cx));
    wait_tasks(&app, cx);
    let (counts, ids) = app.read_with(cx, |v, _| {
        let t = v.task_table.as_ref().unwrap();
        (t.counts, t.rows.iter().map(|r| r.task_id.clone()).collect::<Vec<_>>())
    });
    assert_eq!(counts, [2, 1, 0, 1, 0, 0]);
    assert_eq!(ids, ["demo__list-1", "demo__list-2"]);
    // design/v4 5b: the page shows the same rows; the chosen task beside them, and j moves it.
    wait_preview(&app, cx);
    let (shown, head) = app.read_with(cx, |v, _| {
        (v.task_page.as_ref().unwrap().ids(), v.task_preview.as_ref().map(|p| (p.task.clone(), p.head.clone())))
    });
    assert_eq!(shown, ids);
    assert_eq!(head, Some(("demo__list-1".to_string(), "第 1 题 · 2 条采样，通过 1 条".to_string())));
    cx.simulate_keystrokes("j");
    wait_preview(&app, cx);
    let (cursor, task) = app.read_with(cx, |v, _| (v.cursor, v.task_preview.as_ref().map(|p| p.task.clone())));
    assert_eq!((cursor, task.as_deref()), (1, Some("demo__list-2")));
    app.update(cx, |v, cx| v.set_task_tab(Verdict::AllFailed, cx));
    wait_tasks(&app, cx);
    let only: Vec<String> =
        app.read_with(cx, |v, _| v.task_table.as_ref().unwrap().rows.iter().map(|r| r.task_id.clone()).collect());
    assert_eq!(only, ["demo__list-2"]);
    // A row opens its first sample in the reader; Backspace comes back here.
    let path = app.read_with(cx, |v, _| std::path::PathBuf::from(&v.task_table.as_ref().unwrap().rows[0].first_path));
    app.update_in(cx, |v, window, cx| v.open_session(&path, window, cx));
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Reader);
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| (v.screen, v.task_tab)), (Screen::Tasks, Verdict::AllFailed));
    // 05 M3-4: a task's samples side by side; one opens in the reader; Backspace comes back.
    app.update(cx, |v, cx| v.show_group("demo__list-1", cx));
    let (screen, n, summary) = app.read_with(cx, |v, _| {
        let g = v.group.as_ref().unwrap();
        (v.screen, g.samples.len(), g.summary())
    });
    assert_eq!((screen, n), (Screen::Group, 2));
    assert_eq!(summary, "2 条采样，通过 1 条 · 每一步都一样");
    // design/v4 5c: c puts the cursor's sample beside the one with the other result; Esc comes
    // back on it.
    app.update(cx, |v, cx| {
        v.cursor = 1;
        cx.notify();
    });
    cx.simulate_keystrokes("c");
    let (screen, title, said) = app.read_with(cx, |v, _| {
        (v.screen, v.compare.as_ref().map(|c| c.title.clone()), v.compare.as_ref().map(|c| c.said.clone()))
    });
    assert_eq!(
        (screen, title.as_deref(), said.as_deref()),
        (Screen::Compare, Some("采样 2 和采样 1"), Some("每一步都一样"))
    );
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| (v.screen, v.cursor)), (Screen::Group, 1));
    let path = app.read_with(cx, |v, _| v.group.as_ref().unwrap().samples[1].path.clone());
    app.update_in(cx, |v, window, cx| v.open_session(&path, window, cx));
    // 05 M3-5: ] goes to the task's other sample, and the card says which.
    let reader = app.read_with(cx, |v, _| v.reader().cloned()).unwrap();
    cx.simulate_keystrokes("]");
    let (now, head) = reader.read_with(cx, |r, _| (r.nav.traj.path.clone(), r.nav.card().unwrap().head));
    assert_ne!(std::path::PathBuf::from(&now), path);
    assert_eq!(head, "题目 demo__list-1 · 采样 1 / 2");
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Group);
    cx.simulate_keystrokes("backspace");
    assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Tasks);
}

fn wait_preview(app: &Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    while app.read_with(cx, |v, _| v.is_loading_task_preview()) {
        assert!(start.elapsed() < Duration::from_secs(10), "the task's preview did not finish");
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_tasks(app: &Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    while app.read_with(cx, |v, _| v.is_loading_tasks()) {
        assert!(start.elapsed() < Duration::from_secs(10), "the task table did not finish");
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// 05 M3-7: 统计: the query picks the sessions; 月 has thirty days; a row opens a session and
/// Backspace comes back.
#[gpui::test]
fn the_stats_page_follows_its_query(cx: &mut TestAppContext) {
    use tscope_service::stats::Span;
    let dir = tempfile::tempdir().unwrap();
    home_with_sessions(&dir.path().join("home"));
    cx.update(gpui_kit::init);
    let o = opts(dir.path());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    wait_job(&app, cx);
    app.update_in(cx, |v, window, cx| {
        v.enter_stats(window, cx);
        // The fixtures have a fixed date: no time in the query, so the test does not age.
        v.set_stats_query("| where n_steps > 0", window, cx);
    });
    wait_stats(&app, cx);
    let (screen, all) = app.read_with(cx, |v, _| (v.screen, v.stats.as_ref().unwrap().sessions));
    assert_eq!((screen, all), (Screen::Stats, 3));
    app.update_in(cx, |v, window, cx| v.set_stats_query("| where harness == pi", window, cx));
    wait_stats(&app, cx);
    assert_eq!(app.read_with(cx, |v, _| v.stats.as_ref().unwrap().sessions), 1);
    // A query that groups is not a filter: the page says so and keeps the numbers it had.
    app.update_in(cx, |v, window, cx| v.set_stats_query("| group model | agg n = count()", window, cx));
    wait_stats(&app, cx);
    let (notice, kept) = app.read_with(cx, |v, _| (v.notice.clone(), v.stats.as_ref().unwrap().sessions));
    assert!(notice.unwrap().contains("只能写 where"));
    assert_eq!(kept, 1);
    app.update_in(cx, |v, window, cx| v.set_stats_span(Span::Month, window, cx));
    wait_stats(&app, cx);
    assert_eq!(app.read_with(cx, |v, _| v.stats.as_ref().unwrap().days.len()), 30);
    // The costliest session opens; Backspace comes back.
    app.update_in(cx, |v, window, cx| v.set_stats_query("| where n_steps > 0", window, cx));
    wait_stats(&app, cx);
    let path = app.read_with(cx, |v, _| v.stats.as_ref().unwrap().top.first().map(|t| t.path.clone()));
    if let Some(path) = path {
        app.update_in(cx, |v, window, cx| v.open_session(std::path::Path::new(&path), window, cx));
        cx.simulate_keystrokes("backspace");
        cx.run_until_parked();
        assert_eq!(app.read_with(cx, |v, _| v.screen), Screen::Stats);
    }
}

fn wait_stats(app: &Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    cx.run_until_parked();
    while app.read_with(cx, |v, _| v.is_loading_stats()) {
        assert!(start.elapsed() < Duration::from_secs(10), "the stats page did not finish");
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// v4 6a: 设置 in the window: 1–5 jump to a section, a place asked again after 恢复, 字号
/// typed into its box, and a folder you added removed with Delete twice (the files stay; a
/// default folder is not removed).
#[gpui::test]
fn the_settings_page_on_the_keyboard(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    home_with_sessions(&dir.path().join("home"));
    let config = dir.path().join("config");
    let extra = dir.path().join("elsewhere");
    fs::create_dir_all(&extra).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi/fork.jsonl");
    fs::copy(src, extra.join("2026-03-01T10-00-00-000Z_fork.jsonl")).unwrap();
    tscope_service::sources::add(&config, &extra).unwrap();
    let mut s = Settings { enabled: true, key_set: true, ..Default::default() };
    s.confirm("/work/shop-api");
    s.save(&config).unwrap();
    cx.update(gpui_kit::init);
    let mut o = opts(dir.path());
    o.llm = Some(LlmEnv { config: config.clone(), keys: Arc::new(MemoryKeys::default()), http: Arc::new(NoNet) });
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    wait_job(&app, cx);
    app.update_in(cx, |v, window, cx| v.enter_settings(window, cx));
    cx.run_until_parked();
    let row = |cx: &mut VisualTestContext| app.read_with(cx, |v, _| v.settings_data().row(v.cursor).to_string());
    let notice = |cx: &mut VisualTestContext| app.read_with(cx, |v, _| v.notice.clone().unwrap_or_default());
    assert_eq!(row(cx), "on");
    let page = app.read_with(cx, |v, _| v.settings_data());
    assert_eq!(page.sources.len(), 4);
    assert!(page.sources[3].added && page.sources[3].name == "我加的目录");
    assert_eq!(page.places[0].name, "shop-api");
    for (k, want) in [("1", "source:0"), ("3", "confirm"), ("4", "colors"), ("5", "keys"), ("2", "on")] {
        cx.simulate_keystrokes(k);
        assert_eq!(row(cx), want, "{k}");
    }
    // 恢复: asked there again.
    cx.simulate_keystrokes("3 j");
    assert_eq!(row(cx), "place:0");
    cx.simulate_keystrokes("enter");
    assert!(Settings::load(&config).unwrap().confirmed.is_empty());
    // 字号, in its box: kept beside the theme.
    cx.simulate_keystrokes("4 j");
    assert_eq!(row(cx), "font");
    cx.simulate_keystrokes("enter");
    app.update_in(cx, |v, window, cx| {
        v.settings.as_ref().unwrap().font_box().update(cx, |b, cx| b.set_value("", window, cx))
    });
    cx.simulate_input("17");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(tscope_service::theme::font_size(Some(&config)), Some(17));
    assert_eq!(app.read_with(cx, |v, _| v.settings_data().look.font_size), 17);
    // 重建索引 (Ctrl+R): every folder read again; all four are still listed.
    cx.simulate_keystrokes("ctrl-r");
    assert_eq!(app.read_with(cx, |v, _| v.notice.clone()), None);
    wait_job(&app, cx);
    assert_eq!(app.read_with(cx, |v, _| v.settings_data().sources.len()), 4);
    // Delete: not on a folder looked in by default; on yours, a second press removes it.
    cx.simulate_keystrokes("1 delete");
    assert!(notice(cx).contains("默认"), "{}", notice(cx));
    cx.simulate_keystrokes("j j j");
    assert_eq!(row(cx), "source:3");
    cx.simulate_keystrokes("delete");
    assert!(notice(cx).starts_with("再按一次"), "{}", notice(cx));
    assert_eq!(app.read_with(cx, |v, _| v.settings_data().sources.len()), 4);
    cx.simulate_keystrokes("delete");
    assert_eq!(app.read_with(cx, |v, _| v.settings_data().sources.len()), 3, "{}", notice(cx));
    assert!(extra.join("2026-03-01T10-00-00-000Z_fork.jsonl").is_file());
    assert!(!fs::read_to_string(config.join("sources.toml")).unwrap_or_default().contains("elsewhere"));
}

/// v4 6b: 设置 › 快捷键 on the keyboard: a search, a new key for 下一回合 (saved to keys.json,
/// the old one free), a clash said with the swap offered, and the new key used in the reader.
#[gpui::test]
fn the_key_table_changes_a_key_and_the_reader_takes_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    home_with_sessions(&dir.path().join("home"));
    let config = dir.path().join("config");
    cx.update(gpui_kit::init);
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(opts(dir.path()), window, cx));
    wait_job(&app, cx);
    app.update_in(cx, |v, window, cx| v.enter_settings(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("5 enter");
    let stage = |cx: &mut VisualTestContext| {
        app.read_with(cx, |v, _| {
            let c = v.key_center.as_ref().expect("the table is open");
            let vm = c.vm(&v.keymap, &tscope_service::labels::codebook(&dir.path().join("index")));
            (vm.stage, vm.rows.get(vm.row).map(|r| r.id.clone()), vm.note.map(|n| n.text))
        })
    };
    assert_eq!(stage(cx).0, "browse");
    // A search by name, typed in its box (letters are not keys there).
    cx.simulate_keystrokes("/");
    assert_eq!(stage(cx).0, "search");
    cx.simulate_input("下一回合");
    cx.simulate_keystrokes("enter");
    assert_eq!(stage(cx).1.as_deref(), Some("reader.next_turn"));
    // c is 复制's: said there, and nothing changes until Enter or Esc.
    cx.simulate_keystrokes("enter c");
    let (st, _, _) = stage(cx);
    assert_eq!(st, "conflict");
    let said = app.read_with(cx, |v, _| v.key_center.as_ref().unwrap().vm(&v.keymap, &[]).conflict.unwrap_or_default());
    assert!(said.contains("复制"), "{said}");
    cx.simulate_keystrokes("escape");
    assert_eq!(app.read_with(cx, |v, _| v.keymap.keys("reader.next_turn").to_vec()), vec!["]".to_string()]);
    // x is free: taken, saved, and ] goes back to doing nothing.
    cx.simulate_keystrokes("enter x");
    assert_eq!(app.read_with(cx, |v, _| v.keymap.keys("reader.next_turn").to_vec()), vec!["x".to_string()]);
    let saved = fs::read_to_string(config.join("keys.json")).unwrap();
    assert!(saved.contains("reader.next_turn") && saved.contains("\"x\""), "{saved}");
    // A key the terminal app never gets is taken, and said; Alt with a key is no key at all.
    cx.simulate_keystrokes("enter alt-x");
    let (st, _, note) = stage(cx);
    assert_eq!(st, "capture");
    assert!(note.unwrap_or_default().contains("留给系统"));
    cx.simulate_keystrokes("ctrl-i");
    let (st, _, note) = stage(cx);
    assert_eq!(st, "browse");
    assert!(note.unwrap_or_default().contains("终端版收不到这个键"));
    assert_eq!(app.read_with(cx, |v, _| v.keymap.keys("reader.next_turn").to_vec()), vec!["ctrl+i".to_string()]);
    cx.simulate_keystrokes("enter x");
    // Esc clears the search, Esc again is back on 设置's 快捷键 row.
    cx.simulate_keystrokes("escape escape");
    assert!(app.read_with(cx, |v, _| v.key_center.is_none()));
    assert_eq!(app.read_with(cx, |v, _| v.settings_data().row(v.cursor).to_string()), "keys");
    // In a reader: x is the next turn, ] is nothing now.
    cx.simulate_keystrokes("h j enter 2");
    cx.run_until_parked();
    let turn = |cx: &mut VisualTestContext| {
        let r = app.read_with(cx, |v, _| v.reader().cloned()).expect("a reader");
        r.read_with(cx, |r, _| r.nav.current().map(|t| t.index))
    };
    // (It opens on the last turn: one back first.)
    cx.simulate_keystrokes("[");
    let t0 = turn(cx);
    cx.simulate_keystrokes("x");
    let t1 = turn(cx);
    assert_eq!(t1, t0.map(|t| t + 1));
    cx.simulate_keystrokes("]");
    assert_eq!(turn(cx), t1);
}
