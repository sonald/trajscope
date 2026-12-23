//! 05 M4-4: the same key scripts (tests/parity/scripts.json) on the desktop app (GPUI's test
//! window) and on the core the terminal app talks to (`service::shell::Shell`); the state each
//! ends in, reduced to what both show, must be the same. The desktop's results are written to
//! target/parity/gpui/ for the terminal app's run to compare with (scripts/parity.sh).

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};
use tscope_gpui::AppView;
use tscope_gpui::app::{AppOpts, Screen};
use tscope_gpui::theme::Theme;
use tscope_service::shell::{LlmEnv, Shell};

/// The network in the parity scripts: none. A script that would send fails here.
#[derive(Default)]
struct NoNet(std::sync::atomic::AtomicBool);

impl tscope_analysis::llm::Http for NoNet {
    fn post(&self, url: &str, _h: &[(&str, String)], _b: &Value) -> anyhow::Result<(u16, Value)> {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        anyhow::bail!("a parity script tried to send to {url}")
    }
}

/// The model settings a script with `"llm": true` runs with: on, a key said to be set (the
/// terminal app's core gets a made-up one in `TSCOPE_LLM_KEY`, so no keychain is opened),
/// and an address where nothing listens. Other scripts run with none.
fn llm_settings(config: &Path, on: bool) {
    let _ = fs::remove_file(config.join("llm.toml"));
    if on {
        let mut s = tscope_service::llm::Settings { enabled: true, key_set: true, ..Default::default() };
        s.provider.base_url = "http://127.0.0.1:9".into();
        s.provider.fallbacks = false;
        s.save(config).unwrap();
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The synthetic home and index both sides read (also the terminal app's, in target/parity).
fn prepare() -> PathBuf {
    let dir = root().join("target/parity/data");
    let _ = fs::remove_dir_all(&dir);
    let projects = dir.join("home/.claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    for f in ["basic.jsonl", "messy.jsonl"] {
        fs::copy(root().join("fixtures/claude_code").join(f), projects.join(f)).unwrap();
    }
    let index = dir.join("index");
    let mut store = tscope_service::index::open_store(&index).unwrap();
    for s in tscope_service::sources::defaults(&dir.join("home")) {
        tscope_service::index::index_scan(&mut store, &tscope_service::index::scan(&s), &mut |_| {}).unwrap();
    }
    drop(store);
    let row = |task: &str, ok: bool, cmds: &[&str]| {
        let mut traj =
            vec![json!({"role": "system", "text": "s"}), json!({"role": "user", "text": format!("Fix {task}.")})];
        for c in cmds {
            traj.push(json!({"role": "ai", "text": format!("Next.\n```\n{c}\n```")}));
            traj.push(json!({"role": "user", "text": "ok"}));
        }
        json!({"instance_id": task, "model_name": "m", "target": ok, "exit_status": "submitted", "generated_patch": "", "eval_logs": "", "trajectory": traj})
            .to_string()
    };
    let rows = [
        row("demo__flag", true, &["grep -rn verbose src", "edit 40:40", "submit"]),
        row("demo__flag", false, &["grep -rn verbose src", "python reproduce.py", "submit"]),
        row("demo__sort", false, &["ls", "submit"]),
        row("demo__sort", false, &["ls", "submit"]),
    ];
    fs::write(dir.join("rows.jsonl"), rows.join("\n") + "\n").unwrap();
    tscope_service::datasets::import(&index, &dir.join("rows.jsonl"), None, Some("demo/flags")).unwrap();
    let mut store = tscope_service::index::open_store(&index).unwrap();
    let ds = tscope_service::datasets::source(&index);
    tscope_service::index::index_scan(&mut store, &tscope_service::index::scan(&ds), &mut |_| {}).unwrap();
    drop(store);
    // 05 M5-7: a judge column whose trial passed with the parity model, answers for the two
    // sessions kept (made up here: nothing is sent).
    use tscope_store::judges::{Calibrated, Judge, Judges, Verdict};
    let j = Judges::open(&index).unwrap();
    j.add(&Judge {
        name: "改测试".into(),
        question: "这条轨迹改过测试文件吗？".into(),
        yes_code: "fail".into(),
        no_code: "pass".into(),
        at: 1,
        calibration: None,
    })
    .unwrap();
    let pairs: Vec<(bool, tscope_analysis::judge::Verdict)> = (0..10)
        .map(|i| {
            (i < 5, if i < 5 { tscope_analysis::judge::Verdict::Yes } else { tscope_analysis::judge::Verdict::No })
        })
        .collect();
    let c = tscope_analysis::judge::calibrate(
        &pairs,
        &Default::default(),
        "claude-opus-5-5",
        tscope_analysis::judge::PROMPT_VERSION,
    );
    j.set_calibration(
        "改测试",
        &Calibrated {
            model: c.model.clone(),
            prompt_version: c.prompt_version.clone(),
            passed: c.passed,
            detail: serde_json::to_string(&c).unwrap(),
            at: 2,
        },
    )
    .unwrap();
    let store = tscope_service::index::open_store_reader(&index).unwrap();
    for (i, t) in store
        .all_trajectories()
        .unwrap()
        .iter()
        .filter(|t| t.path.ends_with(".jsonl") && t.path.contains("projects"))
        .enumerate()
    {
        j.put(&Verdict {
            judge: "改测试".into(),
            traj: t.traj_id,
            path: t.path.clone(),
            verdict: if i == 0 { "yes".into() } else { "no".into() },
            seqs: if i == 0 { vec![2] } else { vec![] },
            why: String::new(),
            model: "claude-opus-5-5".into(),
            prompt_version: tscope_analysis::judge::PROMPT_VERSION.into(),
            cost: None,
            at: 3,
        })
        .unwrap();
    }
    j.snapshot().unwrap();
    dir
}

fn screen_name(s: Screen) -> &'static str {
    match s {
        Screen::First | Screen::Home => "home",
        Screen::Sessions => "sessions",
        Screen::Reader => "reader",
        Screen::Datasets => "datasets",
        Screen::Tasks => "tasks",
        Screen::Group => "group",
        Screen::Stats => "stats",
        Screen::Compare => "compare",
        Screen::Settings => "settings",
        Screen::Judges => "judges",
        Screen::Review => "review",
    }
}

/// What both front ends show, from a reader's state.
fn reader_state(n: &tscope_service::nav::ReaderNav) -> Value {
    let page = match n.page {
        tscope_service::nav::Page::Overview => "overview",
        tscope_service::nav::Page::Convo => "convo",
        tscope_service::nav::Page::Changes => "changes",
        tscope_service::nav::Page::Raw => "raw",
    };
    json!({
        "title": n.model.title, "page": page, "turn": n.current().map(|t| t.index), "selected": n.selected(),
        "focus": n.focus_key(), "query": n.query, "card": n.card().map(|c| [c.head, c.verdict]),
        // 05 M5-4: what was just marked, and the rows that carry labels.
        "marked": n.marked, "whole": n.trajectory_marks(),
        "note": n.note.as_ref().map(|b| json!([b.what, b.draft])),
        // 06 M6-11: the replay's speed and whether it plays.
        "replay": n.replay.as_ref().map(|r| json!([r.speed, r.playing])),
        "marks": n.rows().into_iter().filter(|r| !r.marks.is_empty()).map(|r| json!([r.key, r.marks])).collect::<Vec<_>>(),
        // 05 M5-6: whether 问这条会话 is there, and the panel (the send box: how much, to whom).
        "llm": n.llm_ready(),
        "ask": n.ask_vm().map(|a| json!({
            "kind": a.kind, "stage": a.stage, "asked": a.asked, "draft": a.draft,
            "send": a.send.map(|s| json!([s.size, s.to])),
        })),
    })
}

/// What 设置 shows (both read the same file).
fn settings_state(config: &Path) -> Value {
    let v = tscope_service::llm::settings_vm(&tscope_service::llm::Settings::load(config).unwrap());
    json!({"enabled": v.enabled, "kind": v.kind, "model": v.model, "confirm_first": v.confirm_first, "key": v.key})
}

/// 设置 › 快捷键 (v4 6b): what the table says it holds, and, open, where its keys are.
fn keys_state(
    c: Option<&tscope_service::key_center::Center>,
    km: &tscope_service::keymap::Keymap,
    data: &Path,
) -> Value {
    let book = tscope_service::labels::codebook(data);
    let line = tscope_service::key_center::summary(km, &book);
    let open = c.map_or(Value::Null, |c| {
        let vm = c.vm(km, &book);
        json!({
            "group": vm.groups[vm.group].id, "row": vm.rows.get(vm.row).map(|r| r.id.clone()), "stage": vm.stage,
            "query": vm.query, "note": vm.note.map(|n| n.text),
        })
    });
    json!({"line": line, "open": open})
}

/// 05 M6-2: the export sheet, without where it writes (the file name has the minute in it,
/// and the second side's name gets a -2).
fn sheet_state(s: Option<&tscope_service::export::Sheet>) -> Value {
    s.map_or(Value::Null, |s| {
        let vm = s.vm();
        json!({"what": vm.what, "size": vm.size, "formats": vm.formats, "changes": vm.changes, "stage": vm.stage})
    })
}

/// 06 M6-15, design/v4 5b: what the task table says about results, and the chosen task beside it.
fn task_rows(t: Option<&tscope_service::task_view::Page>) -> Value {
    t.map_or(Value::Null, |t| {
        json!(t.rows.iter().map(|r| json!([r.task, r.passed, r.failed, r.steps, r.ending])).collect::<Vec<_>>())
    })
}

fn task_preview(p: Option<&tscope_service::task_view::Preview>) -> Value {
    p.map_or(Value::Null, |p| json!([p.head, p.split, p.same, p.at]))
}

/// 一道题的采样 (design/v4 B3): the counts, where they part, each sample's result and whom `c`
/// puts beside it, its steps' results.
fn group_results(g: Option<&tscope_service::group_view::GroupPage>) -> Value {
    g.map_or(Value::Null, |g| {
        json!([
            g.place,
            g.count,
            g.split,
            g.judge,
            g.samples
                .iter()
                .map(|s| json!([s.result, s.vs_text, s.judged, s.lines.iter().map(|l| &l.result).collect::<Vec<_>>()]))
                .collect::<Vec<_>>()
        ])
    })
}

/// 两条对比: who is on each side, the sentence, the rows' marks.
fn pair_state(c: Option<&tscope_service::group_view::PairPage>) -> Value {
    c.map_or(Value::Null, |c| {
        json!([
            c.title,
            c.said,
            c.folded_span,
            c.rows.iter().map(|r| serde_json::to_value(r.mark).unwrap()).collect::<Vec<_>>(),
            c.summary
        ])
    })
}

/// 会话 (design/v4 B2): the selected session, where Tab put the keys, the filters as set.
type SelectedHit<'a> = Option<(&'a tscope_service::find::SessionHits, &'a tscope_service::find::Hit, usize)>;

fn sessions_state(
    selected: Option<&tscope_service::home::HomeRow>,
    hit: SelectedHit,
    at: Option<usize>,
    menu: Option<usize>,
    f: &tscope_service::filter::Filter,
    c: &tscope_service::filter::Choices,
) -> Value {
    let values: Vec<String> = tscope_service::filter::menus(f, c).into_iter().map(|m| m.value).collect();
    // The selected hit (design/v4 b2-search): its session, where it is, what it is.
    let hit = hit.map(|(s, h, _)| json!([s.session.title, h.label, h.tag]));
    json!({"selected": selected.map(|r| r.title.clone()), "hit": hit, "at": at, "menu": menu, "values": values})
}

/// 统计 (design/v4 b2-stats): the span, the four numbers, the days, the projects, the costliest.
fn stats_state(p: Option<&tscope_service::stats::Page>) -> Value {
    p.map_or(Value::Null, |p| {
        json!({
            "title": p.span.title(),
            "figures": p.figures().iter().map(|f| [f.big.clone(), f.sub.clone()]).collect::<Vec<_>>(),
            "days": p.days.iter().map(|d| [d.label.clone(), tscope_service::stats::hours_text(d.work_ms)]).collect::<Vec<_>>(),
            "projects": p.by_project.iter().map(|x| x.name.clone()).collect::<Vec<_>>(),
            "top": p.top.iter().map(|r| r.title.clone()).collect::<Vec<_>>(),
        })
    })
}

/// 数据集 (design/v4 b3-datasets): the cards and the chosen one as both draw them, and the
/// first Delete's question.
fn datasets_state(
    cards: &[tscope_service::dataset_view::Card],
    page: Option<&tscope_service::dataset_view::Page>,
    removing: Option<&String>,
    notice: Option<&String>,
) -> Value {
    let kinds = |c: &tscope_service::dataset_view::Card| c.kinds.iter().map(|k| k.n).collect::<Vec<_>>();
    json!({
        "cards": cards.iter().map(|c| json!([c.name, c.rate, kinds(c), c.about])).collect::<Vec<_>>(),
        "page": page.map(|p| json!({
            "name": p.card.name,
            "steps": p.steps.as_ref().map(|b| b.note.clone()),
            "endings": p.endings.iter().map(|e| [e.name.clone(), e.n.to_string()]).collect::<Vec<_>>(),
            "format": p.format.iter().map(|f| [f.what.clone(), f.column.clone()]).collect::<Vec<_>>(),
            "judges": p.judges.iter().map(|j| [j.name.clone(), j.trial.clone(), j.run.clone()]).collect::<Vec<_>>(),
            "repos": p.repos.iter().map(|r| [r.name.clone(), r.rate.clone()]).collect::<Vec<_>>(),
        })),
        "removing": removing,
        // Up to where the file is named (each side writes ~ for its own home).
        "question": removing.and(notice).map(|n| n.split('（').next().unwrap_or_default().to_string()),
    })
}

fn shell_state(s: &Shell) -> Value {
    let screen = serde_json::to_value(s.screen).unwrap();
    let mut v = json!({"screen": screen, "export": sheet_state(s.export.as_ref())});
    match s.screen {
        tscope_service::shell::Screen::Reader => v["reader"] = s.reader.as_ref().map_or(Value::Null, reader_state),
        tscope_service::shell::Screen::Home if s.keyed => v["cursor"] = json!(s.cursor),
        tscope_service::shell::Screen::Sessions => {
            v["sessions"] =
                sessions_state(s.selected_session(), s.selected_hit(), s.filter_at, s.menu, &s.filter, &s.choices)
        }
        tscope_service::shell::Screen::Datasets => {
            v["cursor"] = json!(s.cursor);
            v["datasets"] = datasets_state(&s.ds_cards, s.ds_page.as_ref(), s.ds_removing.as_ref(), s.notice.as_ref());
        }
        tscope_service::shell::Screen::Stats => {
            v["cursor"] = json!(s.cursor);
            v["stats"] = stats_state(s.stats.as_ref());
        }
        tscope_service::shell::Screen::Tasks => {
            v["cursor"] = json!(s.cursor);
            v["tab"] = json!(s.task_tab.text());
            v["rows"] = task_rows(s.task_page.as_ref());
            v["preview"] = task_preview(s.task_preview.as_ref());
        }
        tscope_service::shell::Screen::Group => {
            v["cursor"] = json!(s.cursor);
            v["task"] = json!(s.group.as_ref().map(|g| g.task_id.clone()));
            v["results"] = group_results(s.group_page.as_ref());
        }
        tscope_service::shell::Screen::Compare => {
            v["cursor"] = json!(s.cursor);
            v["compare"] = pair_state(s.compare.as_ref());
        }
        tscope_service::shell::Screen::Settings => {
            v["cursor"] = json!(s.cursor);
            v["row"] = json!(s.settings_page().row(s.cursor));
            v["settings"] = settings_state(&s.llm.as_ref().unwrap().config);
            v["keys"] = keys_state(s.key_center.as_ref(), &s.keymap, &s.data);
        }
        tscope_service::shell::Screen::Judges => {
            v["judges"] = s.judges.as_ref().map_or(Value::Null, |p| serde_json::to_value(p.vm()).unwrap());
        }
        tscope_service::shell::Screen::Review => {
            v["cursor"] = json!(s.cursor);
            let book = tscope_service::labels::codebook(&s.data);
            v["review"] = s.review.as_ref().map_or(Value::Null, |r| serde_json::to_value(r.vm(&book)).unwrap());
            v["review_note"] = json!(s.review_note);
        }
        _ => {}
    }
    v
}

fn gpui_state(app: &Entity<AppView>, cx: &mut VisualTestContext) -> Value {
    let (screen, cursor, keyed, tab, task, reader, compare) = app.read_with(cx, |v, _| {
        (
            v.screen,
            v.cursor,
            v.keyed(),
            v.task_tab.text(),
            v.group.as_ref().map(|g| g.task_id.clone()),
            v.reader().cloned(),
            pair_state(v.compare.as_ref()),
        )
    });
    let export = app.read_with(cx, |v, _| sheet_state(v.export.as_ref()));
    let mut out = json!({"screen": screen_name(screen), "export": export});
    match screen {
        Screen::Reader => out["reader"] = reader.map_or(Value::Null, |r| r.read_with(cx, |r, _| reader_state(&r.nav))),
        Screen::Home if keyed => out["cursor"] = json!(cursor),
        Screen::Sessions => {
            out["sessions"] = app.read_with(cx, |v, _| {
                sessions_state(v.selected_session(), v.selected_hit(), v.filter_at, v.menu, &v.filter, &v.choices)
            })
        }
        Screen::Datasets => {
            out["cursor"] = json!(cursor);
            out["datasets"] = app.read_with(cx, |v, _| {
                datasets_state(&v.ds_cards, v.ds_page.as_ref(), v.ds_removing.as_ref(), v.notice.as_ref())
            });
        }
        Screen::Stats => {
            out["cursor"] = json!(cursor);
            out["stats"] = app.read_with(cx, |v, _| stats_state(v.stats.as_ref()));
        }
        Screen::Tasks => {
            out["cursor"] = json!(cursor);
            out["tab"] = json!(tab);
            out["rows"] = app.read_with(cx, |v, _| task_rows(v.task_page.as_ref()));
            out["preview"] = app.read_with(cx, |v, _| task_preview(v.task_preview.as_ref()));
        }
        Screen::Group => {
            out["cursor"] = json!(cursor);
            out["task"] = json!(task);
            out["results"] = app.read_with(cx, |v, _| group_results(v.group_page.as_ref()));
        }
        Screen::Compare => {
            out["cursor"] = json!(cursor);
            out["compare"] = compare;
        }
        Screen::Settings => {
            out["cursor"] = json!(cursor);
            out["row"] = json!(app.read_with(cx, |v, _| v.settings_data().row(cursor).to_string()));
            out["settings"] = settings_state(&root().join("target/parity/data/config"));
            out["keys"] = app.read_with(cx, |v, _| {
                keys_state(v.key_center.as_ref(), &v.keymap, &root().join("target/parity/data/index"))
            });
        }
        // 05 M5-7: the whole page (both draw the service's view model).
        // 01 L-3: the queue and where the cursor is.
        Screen::Review => {
            out["cursor"] = json!(cursor);
            out["review"] =
                app.read_with(cx, |v, _| v.review_vm().map_or(Value::Null, |r| serde_json::to_value(r).unwrap()));
            out["review_note"] = app.read_with(cx, |v, cx| {
                v.review_noting().then(|| v.review_note_input().read(cx).value().to_string()).into()
            });
        }
        Screen::Judges => {
            out["judges"] = app
                .read_with(cx, |v, _| v.judges.as_ref().map_or(Value::Null, |p| serde_json::to_value(p.vm()).unwrap()));
        }
        _ => {}
    }
    out
}

fn settle(app: &Entity<AppView>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        let busy = app.read_with(cx, |v, _| {
            v.is_searching()
                || v.is_loading_tasks()
                || v.is_loading_task_preview()
                || v.is_loading_stats()
                || v.is_loading_datasets()
                || v.is_filtering()
                || v.is_judging()
                || v.is_exporting()
                || v.is_asking_tql()
        });
        if !busy {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "still working");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The keys a script changed (`"keymap": {action: [keys]}`), as the settings would save them;
/// none: no keys.json.
fn keys_json(config: &Path, keymap: Option<&Value>) {
    let file = config.join(tscope_service::keymap::FILE);
    match keymap {
        Some(k) => fs::write(file, serde_json::json!({"version": 1, "keys": k}).to_string()).unwrap(),
        None => {
            let _ = fs::remove_file(file);
        }
    }
}

fn gpui_key(k: &str) -> String {
    match k {
        "shift+tab" => "shift-tab".into(),
        k if k.starts_with("ctrl+") => k.replace('+', "-"),
        k => k.into(),
    }
}

#[gpui::test]
fn the_desktop_app_and_the_core_agree(cx: &mut TestAppContext) {
    let dir = prepare();
    // 05 M6-2: exports go here (the terminal app's run sets the same).
    let exports = root().join("target/parity/exports");
    let _ = fs::remove_dir_all(&exports);
    fs::create_dir_all(&exports).unwrap();

    let scripts: Vec<Value> =
        serde_json::from_slice(&fs::read(root().join("tests/parity/scripts.json")).unwrap()).unwrap();
    let out = root().join("target/parity/gpui");
    fs::create_dir_all(&out).unwrap();
    cx.update(gpui_kit::init);
    let net = std::sync::Arc::new(NoNet::default());
    let llm = LlmEnv {
        config: dir.join("config"),
        keys: std::sync::Arc::new(tscope_service::llm::MemoryKeys::default()),
        http: net.clone(),
    };
    for script in &scripts {
        let name = script["name"].as_str().unwrap();
        llm_settings(&dir.join("config"), script["llm"].as_bool().unwrap_or(false));
        keys_json(&dir.join("config"), script.get("keymap"));
        let _ = fs::remove_file(dir.join("index/llm-cache.ndjson"));
        // No 接着看 from an earlier script (its session would be off the home list).
        let no_place = || {
            let _ = fs::remove_file(dir.join("index/reading.json"));
        };
        no_place();
        // The desktop app.
        let o = AppOpts {
            theme: Rc::new(Theme::load(&[])),
            forced_dark: Some(false),
            home: Some(dir.join("home")),
            config: Some(dir.join("config")),
            data: dir.join("index"),
            hold_at: None,
            tz_offset_min: 0,
            start_search: None,
            start_dataset: None,
            start_open: None,
            start_drop: None,
            start_task: None,
            report: None,
            llm: Some(llm.clone()),
        };
        let (app, vcx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
        // Its index is the one prepared: wait for its own pass over the same files.
        let start = Instant::now();
        while !app.update(vcx, |v, cx| v.look_at_job(cx)) {
            assert!(start.elapsed() < Duration::from_secs(20), "indexing did not finish");
            std::thread::sleep(Duration::from_millis(10));
        }
        app.update(vcx, |v, _| {
            v.filter = tscope_service::filter::Filter::everything();
            v.export_dir = Some(exports.clone());
        });
        settle(&app, vcx);
        // Labels are written to the index folder: each side starts without any.
        let no_labels = || {
            for f in ["labels.db", "labels.db-wal", "labels.db-shm", "labels.parquet"] {
                let _ = fs::remove_file(dir.join("index").join(f));
            }
        };
        no_labels();
        for step in script["steps"].as_array().unwrap() {
            if let Some(keys) = step.get("keys").and_then(Value::as_array) {
                for k in keys.iter().filter_map(Value::as_str) {
                    vcx.simulate_keystrokes(&gpui_key(k));
                    settle(&app, vcx);
                }
            }
            if let Some(t) = step.get("type").and_then(Value::as_str) {
                vcx.simulate_input(t);
                settle(&app, vcx);
            }
        }
        let g = gpui_state(&app, vcx);
        no_labels();
        llm_settings(&dir.join("config"), script["llm"].as_bool().unwrap_or(false));
        // The desktop app may have changed keys (设置 › 快捷键): the core starts from the script's.
        keys_json(&dir.join("config"), script.get("keymap"));
        // The core.
        no_place();
        let mut sh = Shell::new(&dir.join("index"), 0);
        sh.home_dir = Some(dir.join("home"));
        sh.keymap = tscope_service::keymap::Keymap::load(Some(&dir.join("config"))).0;
        sh.set_keys_config(Some(dir.join("config")));
        sh.filter = tscope_service::filter::Filter::everything();
        sh.export_dir = Some(exports.clone());
        sh.llm = Some(llm.clone());
        for step in script["steps"].as_array().unwrap() {
            for k in step.get("keys").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                sh.key(k);
            }
            if let Some(t) = step.get("type").and_then(Value::as_str) {
                sh.type_text(t);
            }
            // The 统计 page is worked out off the thread (v4 6e), as the desktop app's is.
            sh.settle();
        }
        sh.settle();
        let s = shell_state(&sh);
        no_labels();
        fs::write(out.join(format!("{name}.json")), serde_json::to_vec_pretty(&g).unwrap()).unwrap();
        assert_eq!(g, s, "{name}: the desktop app (left) and the core (right) differ");
    }
    assert!(!net.0.load(std::sync::atomic::Ordering::SeqCst), "nothing is sent");
}
