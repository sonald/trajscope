//! 05 M3-1: dataset rows imported, indexed and read like sessions. Synthetic rows only
//! (`fixtures_gen::dataset_rows`); the real samples are checked in tscope-adapters by counts.

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;
use tscope_model::{EventKind, ToolKind};
use tscope_query::Query;
use tscope_service::datasets::{import, read_rows};
use tscope_service::index::{index_scan, open_store, open_store_reader, scan};

fn jsonl(dir: &Path, name: &str, rows: &[Value]) -> std::path::PathBuf {
    let p = dir.join(format!("{name}.jsonl"));
    std::fs::write(&p, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    p
}

/// Rows as Parquet, the way a dataset ships them: nested values become struct and list
/// columns, a JSON string stays a string.
fn parquet(dir: &Path, name: &str, rows: &[Value]) -> std::path::PathBuf {
    let schema = arrow::json::reader::infer_json_schema_from_iterator(rows.iter().map(|r| Ok(r.clone()))).unwrap();
    let schema = Arc::new(schema);
    let mut dec = arrow::json::ReaderBuilder::new(schema.clone()).build_decoder().unwrap();
    dec.serialize(rows).unwrap();
    let batch = dec.flush().unwrap().unwrap();
    let p = dir.join(format!("{name}.parquet"));
    let mut w = parquet::arrow::ArrowWriter::try_new(std::fs::File::create(&p).unwrap(), schema, None).unwrap();
    w.write(&batch).unwrap();
    w.close().unwrap();
    p
}

fn index(data: &Path) {
    let mut store = open_store(data).unwrap();
    index_scan(&mut store, &scan(&tscope_service::datasets::source(data)), &mut |_| {}).unwrap();
}

#[test]
fn every_shape_imports_indexes_and_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let mut expected = 0;
    for (preset, rows) in fixtures_gen::dataset_rows() {
        let file = jsonl(dir.path(), &preset.replace('/', "_"), &rows);
        let d = import(&data, &file, None, None).unwrap();
        assert_eq!((d.preset.as_str(), d.rows), (preset, rows.len()), "picked by its columns");
        expected += d.trajectories;
    }
    assert_eq!(expected, 3 + 4 + 1 + 1 + 3);
    index(&data);
    let store = open_store_reader(&data).unwrap();
    let q = Query::open(&store).unwrap();
    assert_eq!(q.number("select count(*) from trajectories where harness = 'dataset'").unwrap(), expected as i64);
    // No reward is not a reward of 0.
    let t = q
        .table("select task_id, reward, resolved from trajectories where dataset = 'SWE-Gym/OpenHands-Sampled-Trajectories' order by task_id")
        .unwrap();
    let cells: Vec<Vec<Option<String>>> = t.rows;
    assert_eq!(
        cells,
        [
            vec![Some("demo__dur-1".into()), Some("1".into()), Some("true".into())],
            vec![Some("demo__dur-2".into()), Some("0".into()), Some("false".into())],
            vec![Some("demo__dur-3".into()), None, None],
        ]
    );
    let math = q
        .table("select sample_idx, reward from trajectories where dataset like 'open-r1%' order by sample_idx")
        .unwrap();
    assert_eq!(math.rows.iter().map(|r| r[1].clone()).collect::<Vec<_>>(), [Some("1".into()), Some("0".into()), None]);
    assert_eq!(
        q.number("select count(distinct group_id) from trajectories where dataset like 'OpenHands%'").unwrap(),
        2
    );
    // 05 M5-4: reading a sample gives the traj_id the index stored.
    for r in q.table("select traj_id, path from trajectories").unwrap().rows {
        let t = tscope_service::open(Path::new(r[1].as_deref().unwrap())).unwrap();
        assert_eq!(Some(tscope_service::index::traj_id_of(&t).to_string()), r[0]);
    }
    // They are not this machine's sessions: not on the home page, not in the session list.
    assert!(tscope_service::home::recent(&data, 100, 0).unwrap().is_empty());
    // Tool calls are counted like a session's.
    assert!(
        q.number("select count(*) from tool_calls t join trajectories using (traj_id) where harness = 'dataset'")
            .unwrap()
            > 10
    );
}

#[test]
fn a_dataset_trajectory_reads_like_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let (preset, rows) = fixtures_gen::dataset_rows().remove(0);
    let d = import(&data, &jsonl(dir.path(), "swe", &rows), Some(preset), Some("demo/swe")).unwrap();
    assert_eq!(d.name, "demo/swe");
    let file = d.dir.join("rows/00000000.jsonl");
    assert!(tscope_service::is_dataset_file(&file));
    let t = tscope_service::open(&file).unwrap();
    let calls: Vec<(u32, ToolKind)> = t
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolCall(c) => Some((e.seq, c.kind)),
            _ => None,
        })
        .collect();
    assert_eq!(calls.iter().map(|c| c.1).collect::<Vec<_>>(), [ToolKind::Read, ToolKind::Edit, ToolKind::Shell]);
    // The detail reads the call and its output back from the file.
    let det = tscope_service::detail::step_detail(&t, calls[2].0, 0).unwrap();
    assert_eq!(det.command.as_deref(), Some("cargo test dur"));
    assert!(det.input.contains("cargo test dur"));
    assert!(det.output_text.contains("exit code 0"));
    assert_eq!(det.exit_code, Some(0));
    // The 改动 page reads the editor's replacement back.
    let m0 = tscope_service::build(&t, &tscope_service::Rules::builtin(), &Default::default());
    let ch = tscope_service::changes::changes(&m0, &t);
    assert_eq!((ch.files.len(), ch.unread), (1, 0));
    assert_eq!((ch.added, ch.removed), (1, 1));
    // The reader dumps it like any session.
    let m = tscope_service::build(&t, &tscope_service::Rules::builtin(), &Default::default());
    insta::assert_snapshot!(tscope_service::dump::dump(
        &m,
        tscope_service::dump::DumpOpts { expand_all: true, turn: None }
    ));
    // Full-text search finds the command, in this dataset trajectory.
    index(&data);
    let mut store = open_store_reader(&data).unwrap();
    let found = tscope_service::find::search(&mut store, "split_units", 0, 0).unwrap();
    assert_eq!(found.sessions.len(), 3, "all three runs made the same edit");
}

#[test]
fn parquet_rows_with_nested_and_json_string_columns() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let all = fixtures_gen::dataset_rows();
    for (preset, rows) in all.into_iter().filter(|(p, _)| p.starts_with("OpenHands") || p.contains("rebench")) {
        let file = parquet(dir.path(), &preset.replace('/', "_"), &rows);
        let back = read_rows(&file).unwrap();
        assert_eq!(back.len(), rows.len());
        let d = import(&data, &file, None, None).unwrap();
        assert_eq!(d.preset, preset);
        for row in std::fs::read_dir(d.dir.join("rows")).unwrap().flatten() {
            let t = tscope_service::open(&row.path()).unwrap();
            assert!(t.counts.conserved());
            let e = t.eval.as_ref().unwrap();
            assert!(e.reward.is_some(), "{preset}: reward read from parquet");
            assert!(t.events.iter().any(|e| matches!(e.kind, EventKind::ToolCall(_))), "{preset}: steps read");
        }
    }
}

/// 05 M3-3: the task table's numbers against ones worked out by hand from the synthetic rows.
#[test]
fn task_table_matches_a_hand_count() {
    use tscope_service::tasks::{Verdict, tasks};
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let all = fixtures_gen::dataset_rows();
    for (preset, rows) in &all {
        import(&data, &jsonl(dir.path(), &preset.replace('/', "_"), rows), None, Some(preset)).unwrap();
    }
    index(&data);
    let store = open_store_reader(&data).unwrap();
    let q = Query::open(&store).unwrap();

    // CodeScout: the pass line is 3. demo__list-1: rewards 3.0 and 1.5 → 1 of 2, mixed;
    // demo__list-2: 0 and 0 → none of 2, all failed. Each sample made 2 calls.
    let t = tasks(&q, "OpenHands/CodeScout_Training_Rollouts", Verdict::All).unwrap();
    assert_eq!((t.tasks, t.trajectories, t.per_task), (2, 4, Some(2)));
    let rows: Vec<(&str, usize, usize, Verdict, f64)> =
        t.rows.iter().map(|r| (r.task_id.as_str(), r.passed, r.evaluated, r.verdict, r.avg_steps)).collect();
    assert_eq!(rows, [("demo__list-1", 1, 2, Verdict::Mixed, 2.0), ("demo__list-2", 0, 2, Verdict::AllFailed, 2.0)]);
    assert_eq!(t.counts, [2, 1, 0, 1, 0, 0]);

    // SWE-Gym: resolved, not resolved, no verdict — one task each.
    let t = tasks(&q, "SWE-Gym/OpenHands-Sampled-Trajectories", Verdict::All).unwrap();
    assert_eq!(t.counts, [3, 0, 1, 1, 1, 0]);
    let texts: Vec<String> = t.rows.iter().map(|r| r.passed_text()).collect();
    assert_eq!(texts, ["1 / 1", "0 / 1", "未评测"]);
    let only = tasks(&q, "SWE-Gym/OpenHands-Sampled-Trajectories", Verdict::NotEvaluated).unwrap();
    assert_eq!(only.rows.iter().map(|r| r.task_id.as_str()).collect::<Vec<_>>(), ["demo__dur-3"]);

    // OpenR1: one problem, three answers: right, wrong, not checked → 1 of 2 evaluated.
    let t = tasks(&q, "open-r1/OpenR1-Math-220k", Verdict::All).unwrap();
    assert_eq!((t.rows[0].samples, t.rows[0].evaluated, t.rows[0].passed), (3, 2, 1));
    // SWE-agent: the run ended on its cost limit.
    let t = tasks(&q, "nebius/SWE-agent-trajectories", Verdict::All).unwrap();
    assert_eq!(t.rows[0].ending_text(), "花费用尽");
    assert_eq!(tscope_service::tasks::datasets(&q).unwrap().len(), 5);
}

/// 05 M3-4: a task's samples side by side, and where they part. The real CodeScout task in
/// `design/samples/hf` (4 rollouts) is checked against a count made by hand (a separate script
/// over the raw rows: 16, 6, 5, 6 steps by rollout number; the first commands already differ).
#[test]
fn a_group_and_where_it_parts() {
    use tscope_service::group::{group_at, group_of};
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let real = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../design/samples/hf/OpenHands__CodeScout_Training_Rollouts.one-task.json");
    let d = import(&data, &real, None, Some("codescout-one")).unwrap();
    index(&data);
    let task = {
        let store = open_store_reader(&data).unwrap();
        let q = Query::open(&store).unwrap();
        q.table("select distinct task_id from trajectories where dataset = 'codescout-one'").unwrap().rows[0][0]
            .clone()
            .unwrap()
    };
    let g = group_at(&data, "codescout-one", &task).unwrap();
    assert_eq!(d.trajectories, 4);
    assert_eq!(g.samples.iter().map(|s| s.steps).collect::<Vec<_>>(), [16, 6, 5, 6]);
    assert_eq!(
        g.samples.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(),
        ["采样 1", "采样 2", "采样 3", "采样 4"]
    );
    assert_eq!((g.same, g.split_at), (0, Some(1)));
    assert!(g.samples.iter().all(|s| s.passed == Some(false) && s.reward.is_some()));
    // Every sample with steps has one where they part.
    assert!(g.samples.iter().any(|s| s.at_split.is_some()));
    assert!(g.summary().ends_with("第 1 步就不一样"), "{}", g.summary());

    // Synthetic: three SWE-agent samples share two actions, then part.
    let act = |cmds: &[&str], ok: bool| {
        let mut traj = vec![
            serde_json::json!({"role": "system", "text": "s"}),
            serde_json::json!({"role": "user", "text": "Fix the flag."}),
        ];
        for c in cmds {
            traj.push(serde_json::json!({"role": "ai", "text": format!("Next.\n```\n{c}\n```")}));
            traj.push(serde_json::json!({"role": "user", "text": "ok"}));
        }
        serde_json::json!({"instance_id": "demo__flag", "model_name": "m", "target": ok, "exit_status": "submitted",
            "generated_patch": "", "eval_logs": "", "trajectory": traj})
    };
    let rows = [
        act(&["grep -rn verbose src", "open src/cli.rs", "edit 40:40", "submit"], true),
        act(&["grep -rn verbose src", "open src/cli.rs", "python reproduce.py", "submit"], false),
        act(&["grep -rn  verbose src", "open src/cli.rs", "edit 41:41"], false),
    ];
    let d = import(&data, &jsonl(dir.path(), "flag", &rows), None, Some("flag")).unwrap();
    let files: Vec<_> = (0..3).map(|i| d.dir.join(format!("rows/{i:08}.jsonl"))).collect();
    let g = group_of("flag", "demo__flag", &files, None).unwrap();
    assert_eq!((g.same, g.split_at), (2, Some(3)), "spaces inside a command do not make it differ");
    let at: Vec<String> = g.samples.iter().map(|s| s.at_split.clone().unwrap()).collect();
    assert_eq!(at, ["edit 40:40", "python reproduce.py", "edit 41:41"]);
    assert_eq!(g.summary(), "3 条采样，通过 1 条 · 前 2 步都一样，从第 3 步开始走岔");
    assert_eq!(g.prompt, "Fix the flag.");
    // Two identical samples never part.
    let (_, rows) = fixtures_gen::dataset_rows().remove(1);
    let d = import(&data, &jsonl(dir.path(), "cs", &rows[..2]), None, Some("cs")).unwrap();
    let files: Vec<_> = (0..2).map(|i| d.dir.join(format!("rows/{i:08}.jsonl"))).collect();
    let g = group_of("cs", "demo__list-1", &files, None).unwrap();
    assert_eq!(g.split_at, None);
    assert!(g.summary().ends_with("每一步都一样"));
}

/// 05 M3-5: one sample in the reader: the card on top, `hf:` locators, and `[` / `]` to the
/// task's other samples.
#[test]
fn reading_a_sample() {
    use tscope_service::nav::ReaderNav;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let (preset, rows) = fixtures_gen::dataset_rows().remove(1);
    import(&data, &jsonl(dir.path(), "cs", &rows), None, Some(preset)).unwrap();
    let file = tscope_service::datasets::locate(&data, &format!("hf:{preset}#1")).unwrap();
    assert!(file.ends_with("rows/00000001.jsonl"));
    assert_eq!(tscope_service::datasets::locate(&data, &format!("hf:{preset}#99")), None);
    assert_eq!(tscope_service::datasets::locate(&data, "nope"), None);

    let sib = tscope_service::sample::siblings(&file);
    assert_eq!(sib.len(), 2, "two rollouts of demo__list-1");
    let t = tscope_service::open(&file).unwrap();
    let card = tscope_service::sample::card(&t, &sib, &tscope_service::outcome::of(&t, None)).unwrap();
    let m = tscope_service::build(&t, &tscope_service::Rules::builtin(), &Default::default());
    insta::assert_snapshot!(
        "tscope_read_hf",
        tscope_service::sample::dump(&card)
            + &tscope_service::dump::dump(&m, tscope_service::dump::DumpOpts { expand_all: true, turn: None })
    );
    assert_eq!(card.passed, Some(false));

    // [ and ] go round the group; the page stays.
    let mut n = ReaderNav::new(t, false, 0);
    assert_eq!(n.siblings.len(), 2);
    n.show_page(tscope_service::nav::Page::Overview);
    assert!(n.key("]"));
    assert!(n.traj.path.ends_with("00000000.jsonl"), "{}", n.traj.path);
    assert_eq!(n.card().unwrap().passed, Some(true));
    assert_eq!(n.page, tscope_service::nav::Page::Overview);
    assert!(n.key("["));
    assert!(n.traj.path.ends_with("00000001.jsonl"));
    // On the 原文 page too (its own [ ] would go by turn): the hint says so.
    n.show_page(tscope_service::nav::Page::Raw);
    assert!(n.foot().iter().any(|h| h.1 == "换这道题的另一条采样"));
    assert!(n.key("]"));
    assert!(n.traj.path.ends_with("00000000.jsonl"));
    assert_eq!(n.page, tscope_service::nav::Page::Raw);
}

/// A dataset is one index entry: importing it again with fewer rows drops the gone rows'
/// trajectories and full-text documents; deleting it drops all of them.
#[test]
fn reimport_and_delete_keep_the_index_clean() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let (preset, rows) = fixtures_gen::dataset_rows().remove(0);
    import(&data, &jsonl(dir.path(), "swe", &rows), Some(preset), Some("demo/swe")).unwrap();
    index(&data);
    let hits = |data: &Path| {
        let mut store = open_store_reader(data).unwrap();
        tscope_service::find::search(&mut store, "split_units", 0, 0).unwrap().sessions.len()
    };
    let count = |data: &Path| {
        let store = open_store_reader(data).unwrap();
        Query::open(&store).unwrap().number("select count(*) from trajectories where harness = 'dataset'").unwrap()
    };
    assert_eq!((count(&data), hits(&data)), (3, 3));
    // Again with one row.
    import(&data, &jsonl(dir.path(), "swe1", &rows[..1]), Some(preset), Some("demo/swe")).unwrap();
    index(&data);
    assert_eq!((count(&data), hits(&data)), (1, 1));
    // Deleted.
    std::fs::remove_dir_all(tscope_service::datasets::root(&data).join(tscope_service::datasets::slug("demo/swe")))
        .unwrap();
    index(&data);
    assert_eq!((count(&data), hits(&data)), (0, 0));
}

/// SWE-agent rows whose steps are (command, what came back); `target` passed or not.
fn swe_row(task: &str, target: bool, steps: &[(&str, &str)]) -> Value {
    let mut traj = vec![
        serde_json::json!({"role": "system", "text": "s"}),
        serde_json::json!({"role": "user", "text": format!("Fix {task}.")}),
    ];
    for (c, out) in steps {
        traj.push(serde_json::json!({"role": "ai", "text": format!("Next.\n```\n{c}\n```")}));
        traj.push(serde_json::json!({"role": "user", "text": out}));
    }
    serde_json::json!({"instance_id": task, "model_name": "m", "target": target, "exit_status": "submitted",
        "generated_patch": "", "eval_logs": "", "trajectory": traj})
}

/// 05 M5-3, design/v4 b3-compare: two samples lined up on the commands they share — `=` the
/// same result, `≠` (Changed) another result, a step only one took on its own row.
#[test]
fn two_samples_compared() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let rows = [
        swe_row(
            "t",
            true,
            &[
                ("ls", "a b"),
                ("grep x src", "src/x.py:1"),
                ("edit a.py 1:2", ""),
                ("pytest", "1 failed"),
                ("submit", ""),
            ],
        ),
        swe_row(
            "t",
            true,
            &[
                ("ls", "a b"),
                ("cat setup.py", "[x]"),
                ("grep x src", "src/x.py:1"),
                ("edit b.py 3:4", ""),
                ("pytest", "5 passed"),
                ("submit", ""),
            ],
        ),
    ];
    let d = import(&data, &jsonl(dir.path(), "c", &rows), None, Some("c")).unwrap();
    let c =
        tscope_service::compare::compare_files(&d.dir.join("rows/00000000.jsonl"), &d.dir.join("rows/00000001.jsonl"))
            .unwrap();
    use tscope_service::compare::Mark::*;
    let marks: Vec<_> = c.rows.iter().map(|r| r.mark).collect();
    // ls; cat (right only); grep; the two edits apart (the right's first); pytest with another
    // result; submit.
    assert_eq!(marks, [Same, OnlyRight, Same, OnlyRight, OnlyLeft, Changed, Same]);
    assert_eq!(c.summary(), "3 步一样，1 步结果不同，左边多 1 步，右边多 2 步");
    let pytest = &c.rows[5];
    assert_eq!(pytest.left.as_ref().map(|s| (s.step, s.result.as_str(), s.failed)), Some((4, "1 failed", true)));
    assert_eq!(pytest.right.as_ref().map(|s| (s.step, s.result.as_str(), s.failed)), Some((5, "5 passed", false)));
}

/// design/v4 b3-group, b3-compare: the group page of a task (where they part, what each did
/// after, every step's result, whom `c` puts beside each) and the pair page (the shared steps
/// folded, a sentence from the edits); `x` and `←` `→` in the shell.
#[test]
fn the_group_and_pair_pages() {
    use tscope_service::group_view::{compare_with, group_page, next_right, pair_page};
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let head = [
        ("grep -rn depth src", "src/a.py:3"),
        ("python reproduce.py", "Traceback (most recent call last):\nAssertionError: 1 != 2"),
    ];
    let with = |rest: &[(&'static str, &'static str)]| head.iter().chain(rest).copied().collect::<Vec<_>>();
    let rows = [
        swe_row(
            "demo__a-1",
            false,
            &with(&[
                ("find . -name x", "3 个文件"),
                ("edit src/compiler.py 1:2", ""),
                ("pytest tests -q", "1 failed, 9 passed"),
                ("submit", ""),
            ]),
        ),
        swe_row(
            "demo__a-1",
            true,
            &with(&[("edit src/runtime.py 4:5", "改好了"), ("pytest tests -q", "10 passed"), ("submit", "")]),
        ),
        swe_row(
            "demo__a-1",
            false,
            &with(&[
                ("edit src/runtime.py 9:9", ""),
                ("pytest tests -q", "2 failed, 8 passed"),
                ("git diff", "+1 -1"),
                ("submit", ""),
            ]),
        ),
        swe_row("demo__b-2", true, &[("ls", "x"), ("submit", "")]),
        swe_row("demo__b-2", true, &[("ls", "x"), ("cat x", "y"), ("submit", "")]),
    ];
    import(&data, &jsonl(dir.path(), "g", &rows), None, Some("g")).unwrap();
    index(&data);
    let (g, page) = group_page(&data, "g", "demo__a-1", None).unwrap();
    assert_eq!(page.place, "第 1 / 2 题");
    assert_eq!((page.count.as_str(), page.split.as_str()), ("3 条采样，通过 1 条", "前 2 步都一样，从第 3 步开始走岔"));
    assert_eq!(page.after_title, "走岔之后：第 3–5 步各自做了什么");
    assert_eq!(page.after_first, "走岔之后：第 3 步各自做了什么");
    assert_eq!(page.ticks, [1, 5]);
    let s0 = &page.samples[0];
    // SWE-agent records no errors: the two are read off the output, `~` (12-24 1C).
    assert_eq!((s0.result.as_str(), s0.cells.as_str(), s0.steps.as_str()), ("没通过", ".~..~.", "6 步"));
    // The reader's strip of the sample (one step a cell) draws them apart too: hatched.
    {
        use tscope_service::strip::Kind;
        let path = page.samples[0].path.clone();
        let n =
            tscope_service::nav::ReaderNav::new(tscope_service::open(std::path::Path::new(&path)).unwrap(), false, 0);
        let st = tscope_service::strip::build(&n.model, &n.traj);
        assert!(!st.timed);
        let kinds: Vec<Kind> = st.turns.iter().flat_map(|t| &t.rounds).flat_map(|r| &r.parts).map(|p| p.kind).collect();
        assert_eq!(kinds.iter().filter(|k| **k == Kind::Guess).count(), 2, "{kinds:?}");
        assert!(!kinds.contains(&Kind::Fail));
        let c = st.layout_in(200.0, 0, &tscope_service::strip::CELLS).cells();
        assert!(c.runs.iter().any(|r| r.kind == Some(Kind::Guess)));
        // The ✗ of a round that failed sits on a hatched cell, as on a red one.
        assert!(!c.fails.is_empty());
        for x in &c.fails {
            assert!(c.runs.iter().any(|r| r.x0 <= *x && *x < r.x1 && r.kind == Some(Kind::Guess)), "{c:?}");
        }
    }
    let results: Vec<_> = s0.lines.iter().map(|l| (l.result.as_str(), l.failed)).collect();
    assert_eq!(
        results,
        [
            ("src/a.py:3", false),
            ("AssertionError: 1 != 2", true),
            ("3 个文件", false),
            ("", false),
            ("1 failed, 9 passed", true),
            ("", false)
        ]
    );
    assert_eq!(
        s0.after.iter().map(|l| l.command.as_str()).collect::<Vec<_>>(),
        ["find . -name x", "edit src/compiler.py 1:2", "pytest tests -q"]
    );
    // c: a failing one beside the one that passed; the one that passed beside the first failing.
    assert_eq!((compare_with(&g, 0), compare_with(&g, 1), compare_with(&g, 2)), (Some(1), Some(0), Some(1)));
    assert_eq!(page.samples[2].vs_text, "和采样 2 对比");
    assert_eq!(next_right(&g, 0, 1), Some(2));
    assert_eq!(next_right(&g, 0, 2), Some(1));

    let pair = pair_page(&g, 0, 1).unwrap();
    assert_eq!(pair.title, "采样 1 和采样 2");
    assert_eq!(pair.said, "前 2 步一样；之后采样 1 走了 4 步、改的是 compiler.py，采样 2 走了 3 步、改的是 runtime.py");
    assert_eq!((pair.same, pair.folded_span.as_str()), (2, "1–2"));
    assert_eq!(pair.folded, "grep -rn depth src · python reproduce.py");
    use tscope_service::compare::Mark::*;
    assert_eq!(pair.rows.iter().map(|r| r.mark).collect::<Vec<_>>(), [OnlyRight, OnlyLeft, OnlyLeft, Changed, Same]);
    // Enter on a row: the left's step, else the right's.
    assert_eq!(pair.open_at(0).map(|(p, _)| p), Some(std::path::PathBuf::from(&pair.right.path)));
    assert_eq!(pair.open_at(1).map(|(p, _)| p), Some(std::path::PathBuf::from(&pair.left.path)));
    // The cursor starts on the first row the left one did (the › row before it is the right's).
    assert_eq!(pair.start(), 1);

    // All passed: the one with the fewest steps.
    let (g2, _) = group_page(&data, "g", "demo__b-2", None).unwrap();
    assert_eq!((compare_with(&g2, 0), compare_with(&g2, 1)), (Some(1), Some(0)));

    // The shell: the table, the group, c, x, back on the left one; → the next task, Esc the table on it.
    let mut sh = tscope_service::shell::Shell::new(&data, 0);
    for k in ["d", "enter", "enter", "j", "j", "c"] {
        sh.key(k);
    }
    assert_eq!(sh.vm()["screen"], "compare");
    assert_eq!(sh.vm()["page"]["title"], "采样 3 和采样 2");
    assert_eq!(
        sh.vm()["cursor"].as_u64(),
        sh.vm()["page"]["rows"].as_array().unwrap().iter().position(|r| !r["left"].is_null()).map(|i| i as u64)
    );
    sh.key("x");
    assert_eq!(sh.vm()["page"]["title"], "采样 3 和采样 1");
    sh.key("escape");
    assert_eq!((sh.vm()["screen"].as_str(), sh.vm()["cursor"].as_u64()), (Some("group"), Some(2)));
    sh.key("right");
    assert_eq!(sh.vm()["page"]["task"], "demo__b-2");
    sh.key("escape");
    assert_eq!((sh.vm()["screen"].as_str(), sh.vm()["cursor"].as_u64()), (Some("tasks"), Some(1)));
}

/// v4 5a: the 数据集 page's cards and page against the synthetic rows' hand count, and
/// removing one: the index forgets it, the file it came from stays.
#[test]
fn the_datasets_page_and_removing_one() {
    use tscope_service::dataset_view::{cards, page, remove_question};
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let all = fixtures_gen::dataset_rows();
    let mut files = Vec::new();
    for (preset, rows) in &all {
        let f = jsonl(dir.path(), &preset.replace('/', "_"), rows);
        import(&data, &f, None, Some(preset)).unwrap();
        files.push(f);
    }
    index(&data);
    let now = 1_797_000_000_000;
    let c = cards(&data, None, now, 8 * 3600).unwrap();
    assert_eq!(c.len(), all.len());
    // CodeScout: 2 tasks × 2 rollouts, 1 of 4 passed; one task mixed, one all failed.
    let cs = c.iter().find(|c| c.name == "OpenHands/CodeScout_Training_Rollouts").unwrap();
    assert_eq!((cs.tasks, cs.samples, cs.passed, cs.evaluated, cs.rate.as_str()), (2, 4, 1, 4, "25%"));
    let kinds: Vec<(&str, usize)> = cs.kinds.iter().map(|k| (k.kind, k.n)).collect();
    assert_eq!(kinds, [("mixed", 1), ("passed", 0), ("failed", 1), ("unevaluated", 0), ("infra", 0)]);
    assert!(cs.sub.starts_with("2 道题 × 2 条采样"), "{}", cs.sub);
    // SWE-Gym: one task each passed, failed, not evaluated.
    let p = page(&data, "SWE-Gym/OpenHands-Sampled-Trajectories", None, None, now, 8 * 3600).unwrap();
    let kinds: Vec<usize> = p.card.kinds.iter().map(|k| k.n).collect();
    assert_eq!(kinds, [0, 1, 1, 1, 0]);
    assert_eq!(p.card.rate, "50%");
    assert!(p.meta.starts_with("SWE-Gym/OpenHands-Sampled-Trajectories 的格式 · 本机文件 "), "{}", p.meta);
    assert!(p.format.iter().any(|f| f.what == "题目"), "{:?}", p.format);
    assert_eq!(p.repos.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["demo"]);
    assert!(page(&data, "nope", None, None, now, 0).is_err());

    // The mapping each was read with is kept beside it (for 认出来的格式 and 改映射).
    let m = tscope_service::datasets::mapping_in(&data, "OpenHands/CodeScout_Training_Rollouts").unwrap();
    assert_eq!(m.name, "OpenHands/CodeScout_Training_Rollouts");
    let (src, _) =
        tscope_service::dataset_view::mapping_for(&data, "OpenHands/CodeScout_Training_Rollouts", None).unwrap();
    assert_eq!(src, [files[1].clone()]);

    // Removing: asked first, then only the index's copy goes.
    let q = remove_question(&data, "OpenHands/CodeScout_Training_Rollouts", None, "Delete");
    assert!(q.starts_with("再按一次 Delete 移除 OpenHands/CodeScout_Training_Rollouts（只删索引里的，"), "{q}");
    let before = std::fs::read(&files[1]).unwrap();
    tscope_service::datasets::remove(&data, "OpenHands/CodeScout_Training_Rollouts").unwrap();
    assert_eq!(std::fs::read(&files[1]).unwrap(), before, "the file it came from is untouched");
    let store = open_store_reader(&data).unwrap();
    let q = Query::open(&store).unwrap();
    assert_eq!(
        q.number("select count(*) from trajectories where dataset = 'OpenHands/CodeScout_Training_Rollouts'").unwrap(),
        0
    );
    drop(q);
    drop(store);
    assert_eq!(cards(&data, None, now, 0).unwrap().len(), all.len() - 1);
    assert!(tscope_service::datasets::remove(&data, "OpenHands/CodeScout_Training_Rollouts").is_err());
}

/// design/v4 5b: the 题目表 as shown — tasks in the order their rows came, each sample a bar as
/// long as its steps, passed of its samples, how they ended; the chosen task one step a cell,
/// a traceback in a step's output marks it failed, where they part and what each did there.
#[test]
fn the_task_page_and_its_preview() {
    use tscope_service::task_view::{page, preview};
    use tscope_service::tasks::Verdict;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let act = |task: &str, steps: &[(&str, &str)], ok: Option<bool>, exit: &str| {
        let mut traj = vec![
            serde_json::json!({"role": "system", "text": "s"}),
            serde_json::json!({"role": "user", "text": "参数 --verbose 不生效：子命令里读不到。\nmore"}),
        ];
        for (c, out) in steps {
            traj.push(serde_json::json!({"role": "ai", "text": format!("Next.\n```\n{c}\n```")}));
            traj.push(serde_json::json!({"role": "user", "text": out}));
        }
        serde_json::json!({"instance_id": task, "model_name": "m", "target": ok, "exit_status": exit,
            "generated_patch": "", "eval_logs": "", "trajectory": traj})
    };
    let tb = "Traceback (most recent call last):\n  File \"r.py\", line 1\nAssertionError";
    let rows = [
        act("zz__later", &[("ls", "a")], Some(true), "submitted"),
        act(
            "aa__flag",
            &[("grep -rn verbose src", "x"), ("python r.py", tb), ("edit 40:40", "ok")],
            Some(true),
            "submitted",
        ),
        act(
            "aa__flag",
            &[("grep -rn verbose src", "x"), ("python r.py", tb), ("pytest -q", "1 failed")],
            Some(false),
            "exit_context",
        ),
        act("aa__flag", &[("grep -rn verbose src", "x"), ("python r.py", tb)], None, "submitted"),
    ];
    import(&data, &jsonl(dir.path(), "flag", &rows), None, Some("flag")).unwrap();
    index(&data);
    let (p, t) = page(&data, "flag", Verdict::All, None, 0, 0).unwrap();
    // The rows' order: where each task's first row is (not by name).
    assert_eq!(p.ids(), ["zz__later", "aa__flag"]);
    assert_eq!(t.rows.iter().map(|r| r.task_id.as_str()).collect::<Vec<_>>(), ["zz__later", "aa__flag"]);
    let r = &p.rows[1];
    assert_eq!((r.n, r.title.as_str()), (2, "参数 --verbose 不生效"));
    let bars: Vec<(u32, &str)> = r.bars.iter().map(|b| (b.steps, b.kind)).collect();
    assert_eq!(bars, [(3, "pass"), (3, "fail"), (2, "none")]);
    assert_eq!((r.passed.as_str(), r.failed, r.steps.as_str()), ("1 / 3", 1, "3 步"));
    assert_eq!(r.ending, "提交 2 · 上下文用尽 1");
    assert_eq!(p.figures[0].big, "67%");
    assert_eq!(p.figures[1].sub, "4 条采样");
    assert!(p.stepped && p.judges.is_empty() && p.passed_head == "通过");
    let tabs: Vec<(&str, usize, bool)> = p.tabs.iter().map(|t| (t.name, t.n, t.on)).collect();
    assert_eq!(tabs[..3], [("全部", 2, true), ("有对有错", 1, false), ("全对", 1, false)]);
    // An empty tab says so.
    let (none, _) = page(&data, "flag", Verdict::NotEvaluated, None, 0, 0).unwrap();
    assert!(none.rows.is_empty());
    assert_eq!(none.empty, "“未评测”里没有题");
    assert!(none.empty_why.ends_with("道题都至少有一条评测过的采样"), "{}", none.empty_why);

    let v = preview(&data, "flag", "aa__flag", r.n).unwrap();
    assert_eq!(v.head, "第 2 题 · 3 条采样，通过 1 条，1 条未评测");
    assert_eq!(v.split, "前 2 步都一样，从第 3 步开始走岔");
    assert_eq!(v.same, 2);
    let cells: Vec<&str> = v.samples.iter().map(|s| s.cells.as_str()).collect();
    // pytest's "1 failed" counts as a step that failed (v4 5c), read off the output (12-24 1C).
    assert_eq!(cells, [".~.", ".~~", ".~"]);
    assert_eq!(v.samples[1].result, "没通过");
    assert!(v.samples.iter().all(|s| s.reward.is_empty()), "0 and 1 beside the verdict say nothing more");
    assert_eq!(v.at_title, "第 3 步各自做了什么");
    let at: Vec<&str> = v.at.iter().map(|(_, w)| w.as_str()).collect();
    assert_eq!(at, ["edit 40:40", "pytest -q", "（这一步它没有）"]);
    assert_eq!(v.open, "看这道题的 3 条采样");
}
