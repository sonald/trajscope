//! 05 M2-5: the folders found at first open, folders you add, and the index job's progress.
//! A synthetic home: Claude Code sessions (one with a subagent), pi sessions, no Codex.

use std::fs;
use std::path::Path;

use tscope_model::Harness;
use tscope_service::index::{index_scan, open_store, scan};
use tscope_service::sources::{self, Source};

fn home_with_sessions(home: &Path) {
    let projects = home.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    fixtures_gen::write_all(&projects, &fixtures_gen::basic()).unwrap();
    fixtures_gen::write_all(&projects, &fixtures_gen::subagent()).unwrap();
    let pi = home.join(".pi/agent/sessions/--work-demo--");
    fs::create_dir_all(&pi).unwrap();
    let pi_fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi");
    for f in ["tree.jsonl", "fork.jsonl"] {
        fs::copy(pi_fixtures.join(f), pi.join(format!("2026-03-01T10-00-00-000Z_{f}"))).unwrap();
    }
}

#[test]
fn first_open_finds_and_indexes_every_source() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    home_with_sessions(&home);
    let srcs = sources::defaults(&home);
    let scans: Vec<_> = srcs.iter().map(scan).collect();
    let found: Vec<(Harness, bool, usize, usize)> =
        scans.iter().map(|s| (s.source.harness, s.exists, s.sessions, s.files.len())).collect();
    // basic + the subagent fixture's session (and its subagent file); no Codex folder.
    assert_eq!(found, [(Harness::ClaudeCode, true, 2, 3), (Harness::Codex, false, 0, 0), (Harness::Pi, true, 2, 2)]);
    assert!(scans[0].bytes > 0);
    assert_eq!(scans[0].source.shown_path(Some(&home)), "~/.claude/projects");

    let mut store = open_store(&dir.path().join("index")).unwrap();
    for s in &scans {
        let mut seen = Vec::new();
        let r = index_scan(&mut store, s, &mut |done| seen.push(done)).unwrap();
        // One step per file, in order, ending at the total.
        assert_eq!(seen, (1..=s.files.len()).collect::<Vec<_>>());
        assert_eq!((r.files, r.new, r.failed), (s.files.len(), s.files.len(), 0));
    }
    assert_eq!(store.files().unwrap().len(), 5);
    // Run again: nothing to read.
    for s in &scans {
        let r = index_scan(&mut store, s, &mut |_| {}).unwrap();
        assert_eq!(r.unchanged, s.files.len());
    }
}

#[test]
fn deleting_the_index_keeps_added_folders() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let config = dir.path().join("config");
    // A folder of pi sessions somewhere else, and a stray .jsonl that is no session.
    let extra = dir.path().join("elsewhere");
    fs::create_dir_all(&extra).unwrap();
    let pi_fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pi");
    fs::copy(pi_fixtures.join("tree.jsonl"), extra.join("2026-03-01T10-00-00-000Z_a.jsonl")).unwrap();
    fs::write(extra.join("notes.jsonl"), "{\"a\":1}\n").unwrap();
    let added = sources::add(&config, &extra).unwrap();
    assert_eq!(added.harness, Harness::Pi);
    assert_eq!(scan(&added).files.len(), 1, "the stray file is not a session");
    // Added twice: remembered once.
    sources::add(&config, &extra).unwrap();
    let all = sources::load(&home, &config);
    assert_eq!(all.len(), 4);
    assert_eq!(all[3], Source { harness: Harness::Pi, root: fs::canonicalize(&extra).unwrap(), added: true });

    // A Claude Code project folder added directly; stray files skipped there too.
    let proj = dir.path().join("proj");
    fs::create_dir_all(&proj).unwrap();
    fixtures_gen::write_all(&proj, &fixtures_gen::basic()).unwrap();
    fs::write(proj.join("other.jsonl"), "{\"type\":\"user\"}\n").unwrap();
    let c = sources::add(&config, &proj).unwrap();
    assert_eq!((c.harness, scan(&c).files.len()), (Harness::ClaudeCode, 1));

    // Nothing recognisable: refused, and not remembered.
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    assert!(sources::add(&config, &empty).is_err());
    assert_eq!(sources::load(&home, &config).len(), 5);

    // The index is somewhere else entirely; removing it does not touch the config.
    let index = dir.path().join("index");
    drop(open_store(&index).unwrap());
    fs::remove_dir_all(&index).unwrap();
    assert_eq!(sources::load(&home, &config).len(), 5);
}

#[test]
fn the_job_runs_on_its_own_thread_and_takes_more_sources() {
    use tscope_service::index::Job;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    home_with_sessions(&home);
    let index = dir.path().join("index");
    let st = Job::start(index.clone(), sources::defaults(&home), None).wait();
    assert!(st.finished && st.error.is_none());
    let rows: Vec<(bool, usize, usize, bool)> =
        st.sources.iter().map(|s| (s.exists, s.done, s.total, s.finished)).collect();
    assert_eq!(rows, [(true, 3, 3, true), (false, 0, 0, true), (true, 2, 2, true)]);

    // A folder added after it finished starts it again, for that folder.
    let extra = dir.path().join("proj");
    fs::create_dir_all(&extra).unwrap();
    fixtures_gen::write_all(&extra, &fixtures_gen::rounds()).unwrap();
    let mut job = Job::start(index.clone(), sources::defaults(&home), None);
    while !job.state().finished {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    job.add(sources::add(&dir.path().join("config"), &extra).unwrap());
    let st = job.wait();
    assert!(st.finished);
    assert_eq!(st.sources.len(), 4);
    assert_eq!((st.sources[3].done, st.sources[3].total), (1, 1));
    // The second run found the first three unchanged; all six files are in the index.
    assert_eq!(tscope_service::index::open_store_reader(&index).unwrap().files().unwrap().len(), 6);

    // Run again later: a session started since is found.
    let mut job = Job::start(index.clone(), sources::defaults(&home), None);
    while !job.state().finished {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    fixtures_gen::write_all(&home.join(".claude/projects/-work-demo"), &fixtures_gen::messy()).unwrap();
    assert!(job.again());
    let st = job.wait();
    assert_eq!((st.sources[0].done, st.sources[0].total), (4, 4));
    assert_eq!(tscope_service::index::open_store_reader(&index).unwrap().files().unwrap().len(), 6 + 1);
}

#[test]
fn a_held_job_stops_part_way() {
    use tscope_service::index::Job;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    home_with_sessions(&home);
    let job = Job::start(dir.path().join("index"), sources::defaults(&home), Some(2));
    let start = std::time::Instant::now();
    while job.state().sources[0].done < 2 && start.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    std::thread::sleep(std::time::Duration::from_millis(50));
    let st = job.state();
    assert!(!st.finished);
    assert_eq!((st.sources[0].done, st.sources[0].total), (2, 3));
    assert!(st.sources.iter().all(|s| s.scanned), "every row has its total before reading starts");
}
