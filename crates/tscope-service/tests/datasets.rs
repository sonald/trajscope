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
