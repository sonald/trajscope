//! M2-1 acceptance: after any append, half line, truncation, rotation, replacement or removal,
//! the stored rows equal a fresh read of the file's complete lines, and the catalog names
//! only segments that exist.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use tscope_adapters::claude_code;
use tscope_store::{Change, Doc, Locked, StepRow, Store, TrajRow, rows};

fn doc(path: &Path, bytes: &[u8]) -> Doc {
    let traj = claude_code::parse(path, bytes, false);
    // The store does not care how turns are numbered; the service passes the reader's.
    let numbering = (0..traj.events.len() as u32).map(|s| (s / 3, s % 3)).collect();
    let native_id = path.file_stem().unwrap().to_string_lossy().into_owned();
    Doc { traj, native_id, parent_native_id: None, agent_id: None, numbering }
}

fn sync(store: &mut Store, path: &Path) -> Change {
    store.sync(path, "claude_code", |b| vec![doc(path, b)]).unwrap()
}

/// What a fresh read of the file's complete lines gives.
fn expected(path: &Path) -> (Vec<StepRow>, Vec<TrajRow>) {
    let bytes = fs::read(path).unwrap();
    let done = &bytes[..bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1)];
    let d = doc(path, done);
    (rows::step_rows(&d), vec![rows::traj_row(&d)])
}

fn consistent(store: &Store, path: &Path) {
    let (steps, trajs) = expected(path);
    assert_eq!(store.steps(path).unwrap(), steps, "steps of {}", path.display());
    assert_eq!(store.trajectories(path).unwrap(), trajs);
    for p in store.segment_paths("steps").unwrap().iter().chain(&store.segment_paths("traj").unwrap()) {
        assert!(p.is_file(), "catalog names a missing segment {}", p.display());
    }
    // Every generation directory on disk is a live one.
    let live: Vec<_> =
        store.segment_paths("steps").unwrap().iter().map(|p| p.parent().unwrap().to_path_buf()).collect();
    let mut on_disk = Vec::new();
    for s in dirs(&store.root().join("segments")) {
        for f in dirs(&s) {
            on_disk.extend(dirs(&f));
        }
    }
    on_disk.sort();
    let mut live = live;
    live.sort();
    assert_eq!(on_disk, live);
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
}

#[test]
fn ids_are_stable() {
    // 02 §3.2: stable across ingests and Rust versions (sha256, not the std hasher).
    assert_eq!(tscope_store::traj_id("claude_code", "s1"), tscope_store::traj_id("claude_code", "s1"));
    assert_ne!(tscope_store::traj_id("claude_code", "s1"), tscope_store::traj_id("codex", "s1"));
    assert!(tscope_store::traj_id("claude_code", "s1") < 1 << 63);
}
