//! 05 M2-11: SQL over the index. The views give the same numbers as the catalog and the reader.
//! Synthetic sessions only.

use std::fs;
use std::path::Path;

use tscope_query::Query;
use tscope_service::index::{index_scan, open_store, scan};
use tscope_service::sources;

fn indexed(dir: &Path) -> std::path::PathBuf {
    let home_dir = dir.join("home");
    let projects = home_dir.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    for f in [fixtures_gen::basic(), fixtures_gen::subagent(), fixtures_gen::messy(), fixtures_gen::changes()] {
        fixtures_gen::write_all(&projects, &f).unwrap();
    }
    let pi = home_dir.join(".pi/agent/sessions/--work-demo--");
    fs::create_dir_all(&pi).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi");
    fs::copy(src.join("tree.jsonl"), pi.join("2026-03-01T10-00-00-000Z_01a26a4f-1fe7-77ea-a16e-f3e8eeaad3b4.jsonl"))
        .unwrap();
    fs::copy(src.join("fork.jsonl"), pi.join("2026-03-01T11-00-00-000Z_01a26a4f-1fea-77ea-a16e-f3ea7b204736.jsonl"))
        .unwrap();
    let data = dir.join("index");
    let mut store = open_store(&data).unwrap();
    for s in sources::defaults(&home_dir) {
        index_scan(&mut store, &scan(&s), &mut |_| {}).unwrap();
    }
    data
}

#[test]
fn views_match_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let store = tscope_service::index::open_store_reader(&data).unwrap();
    let q = Query::open(&store).unwrap();
    let all = store.all_trajectories().unwrap();
    assert_eq!(q.number("select count(*) from trajectories").unwrap(), all.len() as i64);
    let calls: u32 = all.iter().map(|t| t.n_tool_calls).sum();
    assert_eq!(q.number("select count(*) from tool_calls").unwrap(), calls as i64);
    let errors: u32 = all.iter().map(|t| t.n_tool_errors).sum();
    assert_eq!(q.number("select count(*) from tool_calls where is_error").unwrap(), errors as i64);
    let turns: u32 = all.iter().map(|t| t.n_turns).sum();
    assert_eq!(q.number("select count(*) from turns").unwrap(), turns as i64);
    // Every event, and turns opened by a prompt or a notification.
    let events: u32 = all.iter().map(|t| t.n_events).sum();
    assert_eq!(q.number("select count(*) from steps").unwrap(), events as i64);
    let t = q.table("select opened_by, count(*) n from turns group by 1 order by 1").unwrap();
    assert_eq!(t.columns, ["opened_by", "n"]);
    assert!(t.rows.iter().all(|r| matches!(r[0].as_deref(), Some("prompt" | "notification"))), "{:?}", t.rows);
    // The pi fork's copied entries are not its own cost.
    let own = q
        .table("select round(cost_usd - coalesce(cost_inherited_usd, 0), 6) from trajectories where harness = 'pi' order by started, native_id")
        .unwrap();
    assert_eq!(own.rows.len(), 2);
    // 05 M3-6: one glyph per step (02 §3.4), worked out by hand for basic: prompt, thinking,
    // text, read, grep, edit, failing test, read, shell, edit, passing test, text, …
    let g = q.table("select glyphs from trajectories where native_id = 'basic'").unwrap();
    assert_eq!(g.rows[0][0].as_deref(), Some("UKARSET!RXETAUREAUXXA"));
    let seq = q.tql("| where glyphs ~ /E!?T!/ | select native_id", 0).unwrap();
    let found: Vec<String> = seq.rows.into_iter().filter_map(|mut r| r.swap_remove(0)).collect();
    // basic and both pi files edit and then fail a test; messy runs no tests.
    assert!(found.contains(&"basic".to_string()) && !found.contains(&"messy".to_string()), "{found:?}");
    assert_eq!(found.len(), 3);
    // A bad statement is an error, not a panic.
    assert!(q.table("select nope from trajectories").is_err());
}

#[test]
fn an_empty_index_has_the_views() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_store(&dir.path().join("index")).unwrap();
    let q = Query::open(&store).unwrap();
    for v in ["trajectories", "steps", "tool_calls", "turns"] {
        assert_eq!(q.number(&format!("select count(*) from {v}")).unwrap(), 0, "{v}");
    }
}

/// 05 M2-10: `tscope stats` and the home page give the same week.
#[test]
fn stats_week_is_the_home_week() {
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let now = fixtures_gen::START + 3_600_000;
    let h = tscope_service::home::home(&data, now, 10, 0).unwrap();
    let store = tscope_service::index::open_store_reader(&data).unwrap();
    let q = Query::open(&store).unwrap();
    let s = tscope_service::stats::stats(&q, now).unwrap();
    assert_eq!(
        (s.week.sessions, s.week.active_ms, s.week.without_cost),
        (h.week.sessions, h.week.active_ms, h.week.without_cost)
    );
    assert!((s.week.cost_usd - h.week.cost_usd).abs() < 1e-9, "{} vs {}", s.week.cost_usd, h.week.cost_usd);
    assert!(s.week.sessions > 0 && s.week.active_ms > 0);
    insta::assert_snapshot!(tscope_service::stats::dump(&s));
}

/// 05 M2-11: the session list's filters.
#[test]
fn filters() {
    use tscope_service::filter::{Filter, Outcome, choices, matching};
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let store = tscope_service::index::open_store_reader(&data).unwrap();
    let q = Query::open(&store).unwrap();
    let c = choices(&q).unwrap();
    assert_eq!(c.projects, [("demo".to_string(), 6)]);
    let names: Vec<_> = c.harnesses.iter().map(|h| (h.1, h.2)).collect();
    assert_eq!(names, [("Claude Code", 4), ("pi", 2)]);
    let name = |p: &String| Path::new(p).file_name().unwrap().to_string_lossy().into_owned();
    let pick = |f: Filter| {
        let mut v: Vec<String> = matching(&q, &f, fixtures_gen::START + 3_600_000).unwrap().iter().map(name).collect();
        v.sort();
        v
    };
    assert_eq!(pick(Filter::everything()).len(), 6);
    let errors = pick(Filter { outcome: Outcome::Errors, ..Filter::everything() });
    // Both pi files hold the failing test of the tree.
    assert_eq!(errors.len(), 4);
    assert_eq!(errors[2..], ["basic.jsonl", "messy.jsonl"]);
    assert_eq!(
        pick(Filter { outcome: Outcome::Interrupted, harnesses: vec!["claude_code".into()], ..Filter::everything() }),
        ["messy.jsonl"]
    );
    assert_eq!(pick(Filter { harnesses: vec!["pi".into()], ..Filter::everything() }).len(), 2);
    assert!(pick(Filter { projects: vec!["nope".into()], ..Filter::everything() }).is_empty());
    // A month after the fixtures, none was active in the last 7 days; all in the last 90.
    let later = fixtures_gen::START + 30 * 86_400_000;
    assert!(matching(&q, &Filter { days: Some(7), ..Filter::everything() }, later).unwrap().is_empty());
    assert_eq!(matching(&q, &Filter { days: Some(90), ..Filter::everything() }, later).unwrap().len(), 6);
}

/// 05 M3-7, design/v4 b2-stats: the 统计 page's week is the home page's 这一周 (the working
/// time from the sessions' strips), its query picks the sessions, and its days are local days.
#[test]
fn the_stats_page_is_the_home_week() {
    use tscope_service::stats::{Span, page};
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let store = tscope_service::index::open_store_reader(&data).unwrap();
    let q = Query::open(&store).unwrap();
    // A day after the fixtures: every session is in the week. At +08:00, as the shots are.
    let now = fixtures_gen::START + 86_400_000;
    let tz = 8 * 60;
    let h = tscope_service::home::home(&data, now, 10, tz).unwrap().week;
    let p = page(&store, &q, now, Span::Week, None, tz).unwrap();
    assert_eq!((p.sessions, p.without_cost), (h.sessions, h.without_cost));
    assert_eq!((p.model_ms, p.tool_ms, p.away_ms), (h.model_ms, h.tool_ms, h.away_ms));
    assert!(p.work_ms() > 0);
    assert!((p.cost_usd - h.cost_usd).abs() < 1e-9, "{} vs {}", p.cost_usd, h.cost_usd);
    let days: Vec<(String, i64)> = p.days.iter().map(|d| (d.label.clone(), d.work_ms)).collect();
    assert_eq!(days, h.days);
    assert_eq!(p.range, h.range);
    // Every dollar is on some day and some project; every session in some project.
    let by_day: f64 = p.days.iter().map(|d| d.cost_usd).sum();
    let by_project: f64 = p.by_project.iter().map(|x| x.cost_usd).sum();
    assert!((by_day - p.cost_usd).abs() < 1e-9 && (by_project - p.cost_usd).abs() < 1e-9, "{p:?}");
    assert_eq!(p.by_project.iter().map(|x| x.sessions).sum::<usize>(), p.sessions);
    assert_eq!(p.by_project.iter().map(|x| x.fails).sum::<usize>(), p.fails);
    assert!(p.fails > 0 && p.failed_sessions > 0 && p.failed_sessions <= p.sessions);
    assert!(!p.top.is_empty() && p.top.iter().all(|r| r.has_cost));
    let [cost, work, n, fails] = p.figures();
    assert_eq!((cost.label, work.label, n.big.as_str(), fails.label), ("花费", "在干活", "6", "次检查没通过"));
    // The query picks the sessions: only pi.
    let pi = page(&store, &q, now, Span::Week, Some("| where harness == pi and started_at > -7d"), tz).unwrap();
    assert_eq!(pi.sessions, 2);
    assert!(pi.cost_usd < p.cost_usd);
    // Grouping is not a filter.
    assert!(page(&store, &q, now, Span::Week, Some("| group model | agg n = count()"), tz).is_err());
    // A month: thirty days, the last today.
    let m = page(&store, &q, now, Span::Month, None, tz).unwrap();
    assert_eq!(m.days.len(), 30);
    assert_eq!(m.days.last().unwrap().label, "今天");
}

/// 02 §3.4: in parallel calls the `!` follows the call that failed, not the last call.
#[test]
fn a_failed_parallel_call_keeps_its_mark() {
    let dir = tempfile::tempdir().unwrap();
    let home_dir = dir.path().join("home");
    let projects = home_dir.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    let mut s = fixtures_gen::Session::new("0b0e0000-0000-4000-8000-00000000000a", "/work/demo", fixtures_gen::START);
    s.prompt("look around");
    let ids = s.calls(&[
        ("Read", serde_json::json!({"file_path": "/work/demo/a.rs"})),
        ("Read", serde_json::json!({"file_path": "/work/demo/b.rs"})),
        ("Grep", serde_json::json!({"pattern": "x", "path": "/work/demo"})),
    ]);
    s.result(&ids[0], "File does not exist.", true, serde_json::Value::Null);
    s.result(&ids[1], "fn b() {}", false, serde_json::Value::Null);
    s.result(&ids[2], "a.rs", false, serde_json::Value::Null);
    s.text("a.rs is missing.");
    fs::write(projects.join("parallel.jsonl"), s.finish()).unwrap();
    let data = dir.path().join("index");
    let mut store = open_store(&data).unwrap();
    for src in sources::defaults(&home_dir) {
        index_scan(&mut store, &scan(&src), &mut |_| {}).unwrap();
    }
    drop(store);
    let store = tscope_service::index::open_store_reader(&data).unwrap();
    let q = Query::open(&store).unwrap();
    let g = q.table("select glyphs from trajectories").unwrap();
    assert_eq!(g.rows[0][0].as_deref(), Some("UR!RSA"));
}

/// 05 M5-3: 查找类似步骤 finds the same tool on the same path in other sessions.
#[test]
fn similar_steps_across_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let home_dir = dir.path().join("home");
    for p in ["-work-a", "-work-b"] {
        let projects = home_dir.join(".claude/projects").join(p);
        fs::create_dir_all(&projects).unwrap();
        fixtures_gen::write_all(&projects, &fixtures_gen::basic()).unwrap();
    }
    // A session is known by its file's name (its id): give the copy its own.
    let b = home_dir.join(".claude/projects/-work-b/basic.jsonl");
    fs::rename(&b, home_dir.join(".claude/projects/-work-b/basic-copy.jsonl")).unwrap();
    let data = dir.path().join("index");
    let mut store = open_store(&data).unwrap();
    for s in sources::defaults(&home_dir) {
        index_scan(&mut store, &scan(&s), &mut |_| {}).unwrap();
    }
    drop(store);
    let a = home_dir.join(".claude/projects/-work-a/basic.jsonl");
    let t = tscope_service::open(&a).unwrap();
    // The first edit of src/parser.rs (turn 1, step 3).
    let seq = t
        .events
        .iter()
        .find(|e| matches!(&e.kind, tscope_model::EventKind::ToolCall(c) if c.name == "Edit"))
        .unwrap()
        .seq;
    let s = tscope_service::similar::similar(&data, &t, seq, 10).unwrap();
    assert_eq!(s.what, "Edit · /work/demo/src/parser.rs");
    assert_eq!(s.total, 2, "both edits of parser.rs in the other copy");
    assert!(s.found.iter().all(|f| f.0.ends_with("-work-b/basic-copy.jsonl")));
    assert_eq!(s.found[0].2, "第 1 回合 · 第 3 步");
}

/// 05 M5-4: a reader works out the same traj_id the index stored (labels join by it).
#[test]
fn a_reader_knows_its_traj_id() {
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let store = tscope_service::index::open_store_reader(&data).unwrap();
    let q = Query::open(&store).unwrap();
    let rows = q.table("select traj_id, path, parent_traj_id is not null from trajectories").unwrap().rows;
    assert!(rows.iter().any(|r| r[2].as_deref() == Some("true")), "a subagent is among them");
    for r in rows {
        let path = r[1].clone().unwrap();
        let t = tscope_service::open(Path::new(&path)).unwrap();
        assert_eq!(tscope_service::index::traj_id_of(&t).to_string(), r[0].clone().unwrap(), "{path}");
    }
}
