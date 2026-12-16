//! 05 M3-6: TQL compiles to SQL (snapshots), and gives the same rows as SQL written by hand,
//! on a small synthetic index written straight as segments.

use tscope_query::{Query, tql};
use tscope_store::{StepRow, TrajRow, write_segment};

const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;

#[allow(clippy::too_many_arguments)]
fn traj(
    id: u64,
    harness: &str,
    days_ago: i64,
    model: &str,
    cost: Option<f64>,
    calls: u32,
    errors: u32,
    glyphs: &str,
) -> TrajRow {
    TrajRow {
        traj_id: id,
        native_id: format!("t{id}"),
        harness: harness.into(),
        path: format!("/x/t{id}.jsonl"),
        model: Some(model.into()),
        started: Some(NOW - days_ago * DAY),
        n_tool_calls: calls,
        n_tool_errors: errors,
        cost_usd: cost,
        glyphs: glyphs.into(),
        ..Default::default()
    }
}

fn call(traj_id: u64, seq: u32, tool: &str, err: bool) -> [StepRow; 2] {
    [
        StepRow { traj_id, seq, kind: "tool_call".into(), tool_name: Some(tool.into()), ..Default::default() },
        StepRow {
            traj_id,
            seq: seq + 1,
            kind: "tool_result".into(),
            pair_seq: Some(seq),
            is_error: Some(err),
            ..Default::default()
        },
    ]
}

fn query(dir: &std::path::Path) -> Query {
    let trajs = vec![
        traj(1, "claude_code", 1, "opus", Some(1.0), 4, 2, "URE!E!E!T"),
        traj(2, "claude_code", 3, "opus", Some(3.0), 2, 0, "URET"),
        traj(3, "codex", 2, "gpt", None, 3, 1, "UXE!T"),
        traj(4, "codex", 20, "gpt", Some(0.5), 1, 0, "UX"),
        traj(5, "pi", 1, "sonnet", Some(2.0), 0, 0, "UA"),
        traj(6, "claude_code", 40, "opus", Some(4.0), 2, 1, "UIX!"),
    ];
    let mut steps = Vec::new();
    steps.extend(call(1, 1, "Bash", true));
    steps.extend(call(1, 3, "Edit", true));
    steps.extend(call(2, 1, "Edit", false));
    steps.extend(call(3, 1, "exec", true));
    steps.extend(call(6, 1, "Bash", false));
    let (t, s) = (dir.join("traj.parquet"), dir.join("steps.parquet"));
    write_segment(&t, &TrajRow::to_batch(&trajs)).unwrap();
    write_segment(&s, &StepRow::to_batch(&steps)).unwrap();
    Query::over(&[t], &[s]).unwrap()
}

/// (TQL, the same by hand in SQL)
const CASES: [(&str, &str); 9] = [
    (
        "trajectories | where harness in [claude_code, codex] and started_at > -7d | select traj_id",
        "select traj_id from trajectories where harness in ('claude_code', 'codex') and started > 1800000000000 - 7*86400000 order by traj_id",
    ),
    (
        "| where glyphs ~ /E!(E!){2,}/ | select traj_id",
        "select traj_id from trajectories where regexp_matches(glyphs, 'E!(E!){2,}')",
    ),
    (
        "| where steps.any(tool == \"Bash\" and is_error) | select traj_id",
        "select distinct traj_id from tool_calls where tool_name = 'Bash' and is_error",
    ),
    (
        "| where steps.all(not is_error) and n_steps > 0 | select traj_id",
        "select traj_id from trajectories t where n_tool_calls > 0 and not exists (select 1 from tool_calls s where s.traj_id = t.traj_id and is_error) order by traj_id",
    ),
    (
        "| derive per_call = cost / n_steps | where per_call > 0.6 | select traj_id",
        "select traj_id from trajectories where cost_usd / nullif(n_tool_calls, 0) > 0.6 order by traj_id",
    ),
    (
        "| group model | agg n = count(), failed = mean(n_tool_errors > 0), cost = sum(cost_usd) | sort -n, model",
        "select model, count(*) n, avg(cast(n_tool_errors > 0 as double)) failed, sum(cost_usd) cost from trajectories group by model order by n desc, model",
    ),
    (
        "| agg p90 = quantile(cost_usd, 0.9), m = median(n_tool_calls)",
        "select quantile_cont(cost_usd, 0.9) p90, median(n_tool_calls) m from trajectories",
    ),
    (
        "| sort -cost | take 2 | select traj_id",
        "select traj_id from trajectories order by cost_usd desc nulls last limit 2",
    ),
    (
        "tool_calls | where tool ~ \"bash\" | group traj_id | agg n = count() | sort traj_id",
        "select traj_id, count(*) n from tool_calls where lower(tool_name) like '%bash%' group by traj_id order by traj_id",
    ),
];

#[test]
fn tql_gives_the_rows_sql_gives() {
    let dir = tempfile::tempdir().unwrap();
    let q = query(dir.path());
    for (tql, sql) in CASES {
        let mut a = q.tql(tql, NOW).unwrap().rows;
        let mut b = q.table(sql).unwrap().rows;
        // Without a sort in the query the order is DuckDB's; compare as sets then.
        if !tql.contains("sort") {
            a.sort();
            b.sort();
        }
        assert_eq!(a, b, "{tql}");
        assert!(!a.is_empty(), "a case that finds nothing proves little: {tql}");
    }
}

#[test]
fn compiled_sql() {
    let out: String = CASES.iter().map(|(t, _)| format!("{t}\n  {}\n\n", tql::compile(t, NOW).unwrap())).collect();
    insta::assert_snapshot!(out);
}

#[test]
fn mistakes_say_what_is_wrong() {
    let err = |s: &str| format!("{:#}", tql::compile(s, NOW).unwrap_err());
    assert!(err("| where nope > 1").contains("没有 nope 这一列"));
    assert!(err("| frobnicate").contains("没有 frobnicate 这一步"));
    assert!(err("| group model | sort model").contains("group 后面要接 agg"));
    assert!(err("| where glyphs ~ /E!").contains("正则没有结束"));
    assert!(err("hello").contains("TQL 要从"));
}

#[test]
fn a_result_is_read_a_window_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let q = query(dir.path());
    let h = q.run(&tql::compile("| sort traj_id | select traj_id", NOW).unwrap()).unwrap();
    assert_eq!((h.rows, h.columns.clone()), (6, vec!["traj_id".to_string()]));
    let w = q.window(&h, 2, 3).unwrap();
    assert_eq!(w.rows.iter().map(|r| r[0].clone().unwrap()).collect::<Vec<_>>(), ["3", "4", "5"]);
    q.drop_result(h).unwrap();
}

/// 05 M5-4, 01 L-4: labels are data a query can use.
#[test]
fn labels_are_queried() {
    let dir = tempfile::tempdir().unwrap();
    let q = query(dir.path());
    // No labels yet: the view is there and empty.
    assert!(q.tql("| where labels.any(code == fail) | select traj_id", NOW).unwrap().rows.is_empty());
    // Joined by traj_id: a label made where the file had another path still counts.
    let l = tscope_store::labels::Labels::open(dir.path()).unwrap();
    l.toggle(1, "/elsewhere/t1.jsonl", Some(3), "fail", 1).unwrap();
    l.toggle(3, "/x/t3.jsonl", None, "fail", 2).unwrap();
    l.toggle(3, "/x/t3.jsonl", Some(1), "first_fail", 3).unwrap();
    l.toggle(2, "/x/t2.jsonl", None, "pass", 4).unwrap();
    q.load_labels(dir.path()).unwrap();
    let ids =
        |t: &str| -> Vec<String> { q.tql(t, NOW).unwrap().rows.into_iter().map(|r| r[0].clone().unwrap()).collect() };
    assert_eq!(ids("| where labels.any(code == fail) | sort traj_id | select traj_id"), ["1", "3"]);
    assert_eq!(ids("| where labels.any(code == fail and seq == null) | select traj_id"), ["3"]);
    assert_eq!(ids("| where labels.count() == 0 | sort traj_id | select traj_id"), ["4", "5", "6"]);
    assert_eq!(ids("labels | group code | agg n = count() | sort code | select code"), ["fail", "first_fail", "pass"]);
}

/// 05 M5-7: a judge column is in queries only once a calibration with its model and prompt
/// version has passed; 没判定 never is.
#[test]
fn only_a_passed_judge_column_can_be_queried() {
    use tscope_store::judges::{Calibrated, Judge, Judges, Verdict};
    let dir = tempfile::tempdir().unwrap();
    let q = query(dir.path());
    let ids = |q: &tscope_query::Query, t: &str| -> Vec<String> {
        q.tql(t, NOW).unwrap().rows.into_iter().map(|r| r[0].clone().unwrap()).collect()
    };
    assert!(ids(&q, "judged | select traj_id").is_empty());
    let j = Judges::open(dir.path()).unwrap();
    j.add(&Judge {
        name: "leak".into(),
        question: "?".into(),
        yes_code: "a".into(),
        no_code: "b".into(),
        at: 1,
        calibration: None,
    })
    .unwrap();
    for (t, verdict, model) in [(1, "yes", "m"), (2, "no", "m"), (3, "undecided", "m"), (4, "yes", "other")] {
        j.put(&Verdict {
            judge: "leak".into(),
            traj: t,
            path: String::new(),
            verdict: verdict.into(),
            seqs: vec![1],
            why: String::new(),
            model: model.into(),
            prompt_version: "judge-1".into(),
            cost: None,
            at: 1,
        })
        .unwrap();
    }
    j.snapshot().unwrap();
    let cal =
        |passed| Calibrated { model: "m".into(), prompt_version: "judge-1".into(), passed, detail: "{}".into(), at: 2 };
    // Answers but no calibration, then a failed one: the column is not there.
    q.load_judged(dir.path()).unwrap();
    assert!(ids(&q, "| where judged.any(judge == leak) | select traj_id").is_empty());
    j.set_calibration("leak", &cal(false)).unwrap();
    q.load_judged(dir.path()).unwrap();
    assert!(ids(&q, "judged | select traj_id").is_empty());
    // Passed for model m: its answers, without 没判定 and without the other model's.
    j.set_calibration("leak", &cal(true)).unwrap();
    q.load_judged(dir.path()).unwrap();
    assert_eq!(ids(&q, "| where judged.any(judge == leak and verdict == yes) | select traj_id"), ["1"]);
    assert_eq!(ids(&q, "judged | sort traj_id | select traj_id"), ["1", "2"]);
    assert_eq!(
        ids(&q, "| where judged.count(judge == leak) == 0 | sort traj_id | select traj_id"),
        ["3", "4", "5", "6"]
    );
}

/// 06 M6-5: sealed, the views still work; other files, writing files and changing the
/// settings back do not.
#[test]
fn a_sealed_query_reads_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let open = query(dir.path());
    let (t, s) = (dir.path().join("traj.parquet"), dir.path().join("steps.parquet"));
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.txt");
    std::fs::write(&secret, "not for you").unwrap();
    let lit = |p: &std::path::Path| format!("'{}'", p.display());
    assert!(open.table(&format!("select * from read_text({})", lit(&secret))).is_ok());
    let q = Query::over_sealed(&[t], &[s], dir.path()).unwrap();
    assert_eq!(q.tql("| agg n = count()", NOW).unwrap().rows, vec![vec![Some("6".to_string())]]);
    assert_eq!(q.tql("tool_calls | agg n = count()", NOW).unwrap().rows, vec![vec![Some("5".to_string())]]);
    q.table("select count(*) from outcomes").unwrap();
    for sql in [
        format!("select * from read_text({})", lit(&secret)),
        format!("copy (select 1) to {}", lit(&outside.path().join("out.csv"))),
        format!("copy (select 1) to {}", lit(&dir.path().join("out.csv"))),
        format!("select * from read_parquet({})", lit(&dir.path().join("traj.parquet"))),
        "set enable_external_access = true".to_string(),
        "set allowed_directories = ['/']".to_string(),
        "select * from read_csv('https://example.com/x.csv')".to_string(),
    ] {
        assert!(q.table(&sql).is_err(), "{sql}");
    }
    assert!(!outside.path().join("out.csv").exists());
    assert!(!dir.path().join("out.csv").exists());
}

#[test]
fn a_long_query_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let q = query(dir.path());
    let t = std::time::Instant::now();
    let e = q
        .table_within(
            "select count(*) from range(1000000000) a, range(1000000) b",
            std::time::Duration::from_millis(300),
        )
        .unwrap_err();
    assert!(e.to_string().contains("停下了"), "{e}");
    assert!(t.elapsed() < std::time::Duration::from_secs(5));
    // The connection still works afterwards.
    assert_eq!(q.table_within("select 1", std::time::Duration::from_secs(5)).unwrap().rows.len(), 1);
}
