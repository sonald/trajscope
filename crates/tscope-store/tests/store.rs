//! M2-1 acceptance: after any append, half line, truncation, rotation, replacement or removal,
//! the stored rows equal a fresh read of the file's complete lines, and the catalog names
//! only segments that exist.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use tscope_adapters::claude_code::{Resume, parse_from};
use tscope_model::Trajectory;
use tscope_store::{Change, Doc, Input, Locked, Parsed, StepRow, Store, TrajRow, rows};

fn doc(path: &Path, traj: Trajectory) -> Doc {
    // The store does not care how turns are numbered (the service passes the reader's), only
    // that a part can be numbered on its own: these numbers depend on `seq` alone.
    let numbering = traj.events.iter().map(|e| (e.seq / 3, e.seq % 3)).collect();
    let native_id = path.file_stem().unwrap().to_string_lossy().into_owned();
    Doc { traj, native_id, parent_native_id: None, agent_id: None, numbering }
}

fn parse(path: &Path, input: Input<'_>) -> Parsed {
    let (traj, resume) = match input {
        Input::Whole(b) => parse_from(path, b, false, None),
        Input::Tail { bytes, resume } => {
            let r: Resume = serde_json::from_str(resume).unwrap();
            parse_from(path, bytes, false, Some(&r))
        }
    };
    Parsed { docs: vec![doc(path, traj)], resume: Some(serde_json::to_string(&resume).unwrap()) }
}

fn sync(store: &mut Store, path: &Path) -> Change {
    store.sync(path, "claude_code", |i| Ok(parse(path, i))).unwrap()
}

/// What a fresh read of the file's complete lines gives.
fn expected(path: &Path) -> (Vec<StepRow>, Vec<TrajRow>) {
    let bytes = fs::read(path).unwrap();
    let done = &bytes[..bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1)];
    let d = doc(path, parse_from(path, done, false, None).0);
    let steps = rows::step_rows(&d);
    // The small strip from all the file's steps, appended parts and all.
    let mut t = rows::traj_row(&d);
    t.track = Some(tscope_store::track::of(&steps, t.traj_id).encode());
    (steps, vec![t])
}

fn consistent(store: &Store, path: &Path) {
    let (steps, trajs) = expected(path);
    let got = store.steps(path).unwrap();
    if got != steps {
        let i = got.iter().zip(&steps).position(|(a, b)| a != b).unwrap_or(got.len().min(steps.len()));
        panic!(
            "steps of {} differ at row {i} (stored {}, fresh {}):\n{:?}\n{:?}",
            path.display(),
            got.len(),
            steps.len(),
            got.get(i),
            steps.get(i)
        );
    }
    assert_eq!(store.trajectories(path).unwrap(), trajs);
    for p in store.segment_paths("steps").unwrap().iter().chain(&store.segment_paths("traj").unwrap()) {
        assert!(p.is_file(), "catalog names a missing segment {}", p.display());
    }
    // Every generation directory on disk is a live one.
    let mut live: Vec<_> =
        store.segment_paths("steps").unwrap().iter().map(|p| p.parent().unwrap().to_path_buf()).collect();
    let mut on_disk = Vec::new();
    for s in dirs(&store.root().join("segments")) {
        for f in dirs(&s) {
            on_disk.extend(dirs(&f));
        }
    }
    on_disk.sort();
    live.sort();
    live.dedup();
    assert_eq!(on_disk, live);
    // And every file in them is a live segment: no leftover parts or replaced traj files.
    let mut files: Vec<_> = on_disk.iter().flat_map(|d| fs::read_dir(d).unwrap().flatten().map(|e| e.path())).collect();
    let mut segs = store.segment_paths("steps").unwrap();
    segs.extend(store.segment_paths("traj").unwrap());
    files.sort();
    segs.sort();
    assert_eq!(files, segs);
}

fn dirs(p: &Path) -> Vec<std::path::PathBuf> {
    fs::read_dir(p).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

const USER: &str =
    r#"{"type":"user","sessionId":"s1","timestamp":"2026-01-01T00:00:00Z","message":{"content":"run the tests"}}"#;

fn call(i: u32) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:{i:02}Z","message":{{"id":"m{i}","model":"x-1","usage":{{"input_tokens":{i},"output_tokens":2}},"content":[{{"type":"tool_use","id":"t{i}","name":"Bash","input":{{"command":"cargo test"}}}}]}}}}"#
    )
}

fn result(i: u32, error: bool) -> String {
    format!(
        r#"{{"type":"user","timestamp":"2026-01-01T00:01:{i:02}Z","message":{{"content":[{{"type":"tool_result","tool_use_id":"t{i}","is_error":{error},"content":"Exit code 1\nfailed"}}]}}}}"#
    )
}

fn append(path: &Path, s: &str) {
    OpenOptions::new().append(true).create(true).open(path).unwrap().write_all(s.as_bytes()).unwrap();
}

#[test]
fn segments_follow_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    let path = src.join("s1.jsonl");
    let mut store = Store::open_writer(&dir.path().join("index")).unwrap();

    fs::write(&path, format!("{USER}\n{}\n", call(1))).unwrap();
    assert_eq!(sync(&mut store, &path), Change::New);
    consistent(&store, &path);
    assert_eq!(sync(&mut store, &path), Change::Unchanged);

    // Append: the result of call 1 arrives; its row carries the status, the call row is as it was.
    append(&path, &format!("{}\n", result(1, true)));
    assert_eq!(sync(&mut store, &path), Change::Appended);
    consistent(&store, &path);
    let steps = store.steps(&path).unwrap();
    let res = steps.iter().find(|r| r.kind == "tool_result").unwrap();
    assert_eq!((res.pair_seq, res.is_error, res.exit_code, res.dur_ms), (Some(1), Some(true), Some(1), Some(60_000)));
    assert_eq!(steps[1].tok_in, Some(1));

    // A half-written line is not indexed until its newline arrives.
    let next = call(2);
    let (a, b) = next.split_at(40);
    append(&path, a);
    assert_eq!(sync(&mut store, &path), Change::Unchanged);
    consistent(&store, &path);
    assert!(store.steps(&path).unwrap().iter().all(|r| r.kind != "broken"));
    append(&path, &format!("{b}\n"));
    assert_eq!(sync(&mut store, &path), Change::Appended);
    consistent(&store, &path);
    assert_eq!(store.steps(&path).unwrap().iter().filter(|r| r.kind == "tool_call").count(), 2);

    // Truncated (rewound to the first two lines).
    fs::write(&path, format!("{USER}\n{}\n", call(1))).unwrap();
    assert_eq!(sync(&mut store, &path), Change::Truncated);
    consistent(&store, &path);

    // Same inode, same length, different bytes before the checkpoint.
    let f = fs::read_to_string(&path).unwrap().replace("run the tests", "run the bench");
    OpenOptions::new().write(true).open(&path).unwrap().write_all(f.as_bytes()).unwrap();
    // A coarse mtime can make the stat look unchanged; make sure it differs.
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    fs::File::options().write(true).open(&path).unwrap().set_modified(later).unwrap();
    assert_eq!(sync(&mut store, &path), Change::Replaced);
    consistent(&store, &path);

    // Rotation: a new file takes the path.
    let tmp = src.join("s1.jsonl.new");
    fs::write(&tmp, format!("{USER}\n{}\n{}\n{}\n", call(3), result(3, false), call(4))).unwrap();
    fs::rename(&tmp, &path).unwrap();
    assert_eq!(sync(&mut store, &path), Change::Rotated);
    consistent(&store, &path);

    // A second file, then the first one goes away.
    let other = src.join("s2.jsonl");
    fs::write(&other, format!("{USER}\n")).unwrap();
    assert_eq!(sync(&mut store, &other), Change::New);
    fs::remove_file(&path).unwrap();
    assert_eq!(sync(&mut store, &path), Change::Removed);
    assert!(store.steps(&path).unwrap().is_empty());
    consistent(&store, &other);
    assert_eq!(store.files().unwrap().len(), 1);
    let c: i64 = store.catalog().query_row("SELECT count(*) FROM trajectories", [], |r| r.get(0)).unwrap();
    assert_eq!(c, 1);
}

#[test]
fn prune_drops_files_no_longer_found() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open_writer(&dir.path().join("index")).unwrap();
    let a = dir.path().join("a.jsonl");
    let b = dir.path().join("b.jsonl");
    fs::write(&a, format!("{USER}\n")).unwrap();
    fs::write(&b, format!("{USER}\n")).unwrap();
    sync(&mut store, &a);
    sync(&mut store, &b);
    let keep = [a.clone()].into_iter().collect();
    assert_eq!(store.prune("claude_code", &keep).unwrap(), 1);
    assert_eq!(store.files().unwrap().iter().map(|f| f.path.clone()).collect::<Vec<_>>(), [a.display().to_string()]);
    consistent(&store, &a);
}

#[test]
fn one_writer_at_a_time_and_crash_leftovers_go() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("index");
    let path = dir.path().join("s1.jsonl");
    fs::write(&path, format!("{USER}\n{}\n", call(1))).unwrap();
    {
        let mut w = Store::open_writer(&root).unwrap();
        sync(&mut w, &path);
        let second = Store::open_writer(&root);
        assert!(second.err().unwrap().downcast_ref::<Locked>().is_some());
        // Readers open beside the writer and see what it committed.
        let r = Store::open_reader(&root).unwrap();
        assert_eq!(r.steps(&path).unwrap(), expected(&path).0);
        // A crash between writing a generation and committing it leaves a directory the
        // catalog does not name.
        let file_dir = w.segment_paths("steps").unwrap()[0].parent().unwrap().parent().unwrap().to_path_buf();
        fs::create_dir_all(file_dir.join("g99")).unwrap();
        fs::write(file_dir.join("g99/steps.parquet.tmp"), b"half").unwrap();
        fs::create_dir_all(root.join("segments/claude_code/77/g1")).unwrap();
    }
    // The lock went with the writer; the next writer cleans up.
    let w = Store::open_writer(&root).unwrap();
    consistent(&w, &path);
    assert!(!root.join("segments/claude_code/77").exists());
}

#[test]
fn a_store_of_another_version_is_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("index");
    let path = dir.path().join("s1.jsonl");
    fs::write(&path, format!("{USER}\n")).unwrap();
    {
        let mut w = Store::open_writer(&root).unwrap();
        sync(&mut w, &path);
        w.catalog().execute("UPDATE meta SET value = '0' WHERE key = 'schema'", []).unwrap();
    }
    assert!(Store::open_reader(&root).is_err());
    let mut w = Store::open_writer(&root).unwrap();
    assert!(w.files().unwrap().is_empty());
    assert_eq!(sync(&mut w, &path), Change::New);
    consistent(&w, &path);
    drop(w);
    // Rows from another parser version are not kept either: an unchanged file is never
    // read again, so a parser change would otherwise never reach it.
    let mut w = Store::open_writer_for(&root, 3).unwrap();
    assert!(w.files().unwrap().is_empty());
    assert_eq!(sync(&mut w, &path), Change::New);
    drop(w);
    assert!(Store::open_reader(&root).is_err());
    assert!(Store::open_reader_for(&root, 3).is_ok());
    let w = Store::open_writer_for(&root, 3).unwrap();
    assert_eq!(w.files().unwrap().len(), 1, "the same version keeps the index");
}

#[test]
fn ids_are_stable() {
    // 02 §3.2: stable across ingests and Rust versions (sha256, not the std hasher).
    assert_eq!(tscope_store::traj_id("claude_code", "s1"), tscope_store::traj_id("claude_code", "s1"));
    assert_ne!(tscope_store::traj_id("claude_code", "s1"), tscope_store::traj_id("codex", "s1"));
    assert!(tscope_store::traj_id("claude_code", "s1") < 1 << 63);
}

/// A followed file grows a record at a time, past the point where parts are merged; a
/// response's records and a call's result land in different parts.
#[test]
fn appends_are_parts_and_parts_merge() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s1.jsonl");
    let mut store = Store::open_writer(&dir.path().join("index")).unwrap();
    fs::write(&path, format!("{USER}\n")).unwrap();
    assert_eq!(sync(&mut store, &path), Change::New);
    let u = r#""usage":{"input_tokens":3,"output_tokens":4}"#;
    let mut records = Vec::new();
    for i in 1..=12u32 {
        records.push(format!(
            r#"{{"type":"assistant","message":{{"id":"m{i}",{u},"content":[{{"type":"text","text":"look"}}]}}}}"#
        ));
        records.push(call(i).replace(
            &format!(r#""id":"m{i}","model":"x-1","usage":{{"input_tokens":{i},"output_tokens":2}}"#),
            &format!(r#""id":"m{i}",{u}"#),
        ));
        records.push(result(i, i % 4 == 0));
    }
    let mut generations = std::collections::BTreeSet::new();
    for r in &records {
        append(&dir.path().join("s1.jsonl"), &format!("{r}\n"));
        assert_eq!(sync(&mut store, &path), Change::Appended);
        consistent(&store, &path);
        generations.insert(store.files().unwrap()[0].generation);
    }
    assert!(generations.len() >= 3, "parts were merged into new generations: {generations:?}");
    let t = &store.trajectories(&path).unwrap()[0];
    assert_eq!((t.n_model_calls, t.tok_in, t.n_tool_errors, t.n_tool_calls), (12, 36, 3, 12));
    // An append, then the file is cut back: read again from the start.
    fs::write(&path, format!("{USER}\n{}\n", records[0])).unwrap();
    assert_eq!(sync(&mut store, &path), Change::Truncated);
    consistent(&store, &path);
}
