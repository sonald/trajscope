//! 05 M6-2: exporting a query's result. What is written reads back as the query's rows and
//! columns (Parquet by a DuckDB of its own); trajectories keep their events; STS files pass the
//! structural check; nothing found by redaction is left; nothing is written where it must not
//! be. Synthetic sessions only.

use std::fs;
use std::path::{Path, PathBuf};

use fixtures_gen::{START, Session};
use tscope_query::Query;
use tscope_service::export::{
    Format, Options, check_out, check_sts, describe, export, paths_of, read_back, sidecar, sts_lines,
};
use tscope_service::index::{index_scan, open_store, open_store_reader, scan};
use tscope_service::sources;

fn token() -> String {
    format!("{}{}", "ghp_", "aB3dE5gH7jK9mN2pQ4sT6vW8yZ0cF1hLqq")
}

/// One session that has a secret, an e-mail address and a user name in its paths.
fn secretive() -> String {
    let mut s = Session::new("0b0e0000-0000-4000-8000-0000000000ee", "/home/alice/proj", START);
    s.chain().title("推送 alice 的分支").prompt(&format!("用 {} 推送，有问题发 dave.k@corp-mail.co.uk", token()));
    s.thinking(40).text("先看看。");
    s.read("src/a.rs", 30).edit("src/a.rs", 3, 1);
    s.bash("git push", "Push", "Everything up-to-date\n", 0);
    s.compact("auto", 120_000).prompt("继续").cargo_test(3, 1).away(30, "离开");
    s.unknown("weird").text("好了");
    s.finish()
}

fn indexed(dir: &Path) -> PathBuf {
    let home = dir.join("home");
    let projects = home.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    for f in [fixtures_gen::basic(), fixtures_gen::subagent(), fixtures_gen::messy(), fixtures_gen::changes()] {
        fixtures_gen::write_all(&projects, &f).unwrap();
    }
    let p2 = home.join(".claude/projects/-home-alice-proj");
    fs::create_dir_all(&p2).unwrap();
    fs::write(p2.join("0b0e0000-0000-4000-8000-0000000000ee.jsonl"), secretive()).unwrap();
    let data = dir.join("index");
    let mut store = open_store(&data).unwrap();
    for s in sources::defaults(&home) {
        index_scan(&mut store, &scan(&s), &mut |_| {}).unwrap();
    }
    data
}

fn query(data: &Path) -> Query {
    Query::open(&open_store_reader(data).unwrap()).unwrap()
}

fn sql(src: &str) -> String {
    tscope_query::tql::compile(src, START).unwrap()
}

fn redacted() -> Options {
    Options { redact: true, skip: vec![], tz_offset_min: 0, labels: None }
}

#[test]
fn tables_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let q = query(&data);
    let s = sql("| select traj_id, path, cwd, title, harness, n_tool_calls, cost_usd");
    let want = q.table(&s).unwrap();
    for (f, name) in [(Format::Parquet, "t.parquet"), (Format::Csv, "t.csv")] {
        let out = dir.path().join(name);
        let o = export(&q, &s, f, Some(&out), &redacted()).unwrap();
        assert_eq!(o.rows, want.rows.len());
        assert_eq!(o.columns, want.columns);
        assert_eq!(read_back(&out, f).unwrap(), (want.rows.len(), want.columns.clone()));
        assert!(o.checked.contains("和查询结果相同"), "{}", o.checked);
        let bytes = fs::read(&out).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("alice"), "{name}");
        // Next to it: the rules version and counts, never ids or any part of the values.
        let side = fs::read_to_string(sidecar(&out)).unwrap();
        assert!(side.starts_with("rules_version\t1\n"), "{side}");
        assert!(side.contains("home_user\t1\t"), "{side}");
        for c in &o.changes {
            assert!(!side.contains(&c.id) && !side.contains(&c.masked), "{side}");
        }
        assert!(describe(&o, f, true).contains("规则第 1 版"));
    }
    // Typed columns stay typed in Parquet: a DuckDB of its own sums the cost.
    let db = tscope_query::duckdb::Connection::open_in_memory().unwrap();
    let p = dir.path().join("t.parquet").display().to_string();
    let n: i64 = db.query_row(&format!("SELECT sum(n_tool_calls) FROM read_parquet('{p}')"), [], |r| r.get(0)).unwrap();
    let m: i64 = q.number(&format!("SELECT sum(n_tool_calls) FROM ({s})")).unwrap();
    assert_eq!(n, m);
    // Not redacted: the paths are as they were.
    let out = dir.path().join("raw.csv");
    let o = export(&q, &s, Format::Csv, Some(&out), &Options::default()).unwrap();
    assert!(o.changes.is_empty() && !sidecar(&out).exists());
    assert!(fs::read_to_string(&out).unwrap().contains("alice"));
}

#[test]
fn dry_run_lists_what_the_export_changes() {
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let q = query(&data);
    let s = sql("| where cwd ~ \"proj\" | select path");
    let dry = export(&q, &s, Format::Tsm, None, &redacted()).unwrap();
    assert!(dry.written.is_none() && dry.rows == 1);
    let text = describe(&dry, Format::Tsm, true);
    assert!(text.contains("还没写") && text.contains("不会找出") && !text.contains("alice"), "{text}");
    assert!(!text.contains(&token()));
    let out = dir.path().join("t.jsonl");
    let o = export(&q, &s, Format::Tsm, Some(&out), &redacted()).unwrap();
    let strip = |c: &[tscope_analysis::redact::Change]| {
        c.iter().map(|c| (c.id.clone(), c.placeholder.clone(), c.count)).collect::<Vec<_>>()
    };
    assert_eq!(strip(&dry.changes), strip(&o.changes));
    let body = fs::read_to_string(&out).unwrap();
    assert!(!body.contains("alice") && !body.contains(&token()) && !body.contains("dave.k"));
    for c in &o.changes {
        assert!(body.contains(&c.placeholder), "{c:?}");
    }
    // Skipping one leaves that value, and only it.
    let id = o.changes.iter().find(|c| c.rule == "github_token").unwrap().id.clone();
    let out2 = dir.path().join("t2.jsonl");
    export(&q, &s, Format::Tsm, Some(&out2), &Options { redact: true, skip: vec![id], tz_offset_min: 0, labels: None })
        .unwrap();
    let body2 = fs::read_to_string(&out2).unwrap();
    assert!(body2.contains(&token()) && !body2.contains("alice"));
}

#[test]
fn tsm_keeps_every_event() {
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let q = query(&data);
    let s = sql("| select traj_id");
    let paths = paths_of(&q, &s).unwrap();
    assert_eq!(paths.len(), q.number("select count(*) from trajectories").unwrap() as usize);
    let out = dir.path().join("all.jsonl");
    let o = export(&q, &s, Format::Tsm, Some(&out), &redacted()).unwrap();
    assert_eq!(o.rows, paths.len());
    let body = fs::read_to_string(&out).unwrap();
    for (line, p) in body.lines().zip(&paths) {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let t = tscope_service::open(p).unwrap();
        let seqs: Vec<u64> = v["events"].as_array().unwrap().iter().map(|e| e["seq"].as_u64().unwrap()).collect();
        assert_eq!(seqs, t.events.iter().map(|e| e.seq as u64).collect::<Vec<_>>());
        assert_eq!(v["tsm"], 1);
        assert!(!line.contains("\"span\""));
        // A tool call carries its whole input and output.
        for e in v["events"].as_array().unwrap() {
            if e["kind"]["type"] == "tool_call" && e["kind"]["result"].is_object() {
                assert!(e["kind"]["input"].is_object() && e["kind"]["output"].is_string(), "{e}");
            }
        }
    }
}

#[test]
fn sts_files_pass_the_check() {
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let q = query(&data);
    let s = sql("| select path");
    let out = dir.path().join("sts");
    let o = export(&q, &s, Format::Sts, Some(&out), &redacted()).unwrap();
    let files: Vec<_> = fs::read_dir(&out).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(files.len(), o.rows);
    assert!(o.checked.contains("都合 STS 的结构"), "{}", o.checked);
    // Named by trajectory id, never by title.
    for f in &files {
        let stem = f.file_stem().unwrap().to_string_lossy().to_string();
        assert!(stem.chars().all(|c| c.is_ascii_digit()), "{stem}");
        let text = fs::read_to_string(f).unwrap();
        let n = check_sts(&text).unwrap();
        assert!(n.messages > 0);
        assert!(!text.contains("alice") && !text.contains(&token()));
    }
    // What STS has no place for is counted.
    for k in ["上下文压缩", "离开摘要", "未识别的记录"] {
        assert!(o.dropped.contains_key(k), "{:?}", o.dropped);
    }
    assert!(describe(&o, Format::Sts, true).contains("没导出的"));
}

#[test]
fn sts_messages() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("s.jsonl");
    let mut s = Session::new("0b0e0000-0000-4000-8000-0000000000aa", "/w", START);
    s.prompt("跑一下");
    s.calls(&[("Read", serde_json::json!({"file_path": "/w/a"})), ("Read", serde_json::json!({"file_path": "/w/b"}))]);
    s.text("好");
    fs::write(&p, s.finish()).unwrap();
    let t = tscope_service::open(&p).unwrap();
    let mut dropped = Default::default();
    let lines = sts_lines(&t, None, "x", &mut dropped, &Default::default()).unwrap();
    let text = lines.join("\n");
    let n = check_sts(&text).unwrap();
    assert_eq!(n.calls, 2);
    let msgs: Vec<serde_json::Value> = lines[1..].iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(msgs[0]["message"]["role"], "user");
    // Two calls of one model call: one assistant message.
    let a = &msgs[1]["message"];
    assert_eq!(a["role"], "assistant");
    assert_eq!(a["toolCalls"].as_array().map(Vec::len), Some(2));
    let args: serde_json::Value =
        serde_json::from_str(a["toolCalls"][0]["function"]["arguments"].as_str().unwrap()).unwrap();
    assert_eq!(args["file_path"], "/w/a");
    assert!(a["timestamp"].is_i64());
}

#[test]
fn the_check_finds_bad_files() {
    let head = r#"{"type":"session","harness":"x","id":"1"}"#;
    let ok = format!(
        "{head}\n{}\n{}",
        r#"{"type":"message","message":{"role":"assistant","content":"","toolCalls":[{"id":"a","function":{"name":"R","arguments":"{}"}}]}}"#,
        r#"{"type":"message","message":{"role":"tool","content":"x","toolCallId":"a"}}"#
    );
    assert!(check_sts(&ok).is_ok());
    assert!(check_sts(&ok.replace("\"toolCallId\":\"a\"", "\"toolCallId\":\"b\"")).is_err());
    assert!(check_sts(&ok.replace("\"arguments\":\"{}\"", "\"arguments\":\"{\"")).is_err());
    assert!(check_sts(&ok.replace("\"arguments\":\"{}\"", "\"arguments\":{}")).is_err());
    assert!(check_sts(&ok.replace("\"role\":\"tool\"", "\"role\":\"robot\"")).is_err());
    assert!(check_sts(&ok.replace("\"harness\":\"x\",", "")).is_err());
}

#[test]
fn where_not_to_write() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("index");
    let claude = dir.path().join(".claude/projects");
    fs::create_dir_all(&claude).unwrap();
    fs::create_dir_all(&data).unwrap();
    let protected = vec![data.clone(), dir.path().join(".claude")];
    assert!(check_out(&claude.join("x.csv"), &protected).is_err());
    assert!(check_out(&data.join("x.csv"), &protected).is_err());
    assert!(check_out(&dir.path().join("nope/x.csv"), &protected).is_err());
    let there = dir.path().join("there.csv");
    fs::write(&there, "a").unwrap();
    assert!(check_out(&there, &protected).is_err());
    assert!(check_out(&dir.path().join("new.csv"), &protected).is_ok());
    // A query without paths cannot be written as trajectories.
    let data = indexed(dir.path());
    let q = query(&data);
    let e = export(&q, &sql("| group harness | agg n = count()"), Format::Sts, None, &redacted()).unwrap_err();
    assert!(e.to_string().contains("path 或 traj_id"), "{e}");
    // Nothing left behind under a temporary name.
    let o = export(&q, &sql("| select path"), Format::Csv, Some(&dir.path().join("ok.csv")), &redacted()).unwrap();
    assert!(o.written.is_some());
    let parts = fs::read_dir(dir.path())
        .unwrap()
        .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".part"));
    assert_eq!(parts.count(), 0);
}

/// Run what the sheet hands out, as the apps do on their threads.
fn run_work(s: &mut tscope_service::export::Sheet) {
    while let Some(w) = s.take_work() {
        s.work_done(w.run());
    }
}

/// 05 M6-2: the sheet both apps show. It counts what redaction changes (per format) before
/// anything is written; nothing is written before Enter; Tab changes the format; a write ends
/// in the file and its summary; Esc closes; a result without paths cannot be written as
/// trajectories; work for a sheet closed before is not this one's.
#[test]
fn the_sheet() {
    use tscope_service::export::{Sheet, SheetStage};
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let to = dir.path().join("exports");
    fs::create_dir(&to).unwrap();
    let q = query(&data);
    let paths: Vec<String> = q
        .table("select path from trajectories order by path")
        .unwrap()
        .rows
        .into_iter()
        .filter_map(|r| r[0].clone())
        .collect();
    let mut s = Sheet::for_sessions(&data, &to, &paths, "", START, 480).unwrap();
    assert_eq!(s.trajectories, paths.len());
    assert_eq!(s.format, Format::Tsm);
    let vm = s.vm();
    assert!(vm.to.contains("trajscope-20261212-") && vm.to.ends_with(".jsonl"), "{}", vm.to);
    assert!(vm.redaction.contains("不会找出"));
    assert!(vm.changes.starts_with("正在数"), "{}", vm.changes);
    assert!(s.busy());
    // The count: a dry run, nothing written.
    let w = s.take_work().unwrap();
    assert!(s.take_work().is_none());
    s.work_done(w.run());
    let counted = s.vm().changes;
    assert!(counted.starts_with("会换掉") && counted.contains("路径里的用户名"), "{counted}");
    assert!(!counted.contains("alice"));
    assert!(!s.busy());
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0);
    s.key("tab");
    assert_eq!(s.format, Format::Sts);
    s.key("shift+tab");
    assert!(s.take_work().is_some(), "STS is counted");
    assert_eq!(s.vm().changes, counted, "TSM's count is kept");
    s.key("shift+tab");
    assert_eq!(s.format, Format::Csv);
    run_work(&mut s);
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0, "nothing before Enter");
    assert!(s.key("enter"));
    assert_eq!(s.stage, SheetStage::Writing);
    assert!(s.key("escape"), "a write going on keeps the sheet");
    run_work(&mut s);
    assert_eq!(s.stage, SheetStage::Done, "{}", s.result);
    assert!(s.result.contains("读回") && !s.result.contains("alice"), "{}", s.result);
    let names: Vec<String> =
        fs::read_dir(&to).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(!s.key("enter"), "Enter closes it now");
    // The next one gets a name of its own; what the first one's work brings back is not its.
    let mut s2 = Sheet::for_sessions(&data, &to, &paths, "", START, 480).unwrap();
    s2.key("shift+tab");
    assert!(s2.out().to_string_lossy().ends_with("-2.csv"), "{}", s2.out().display());
    let mut s1 = Sheet::for_sessions(&data, &to, &paths[..1], "", START, 480).unwrap();
    let stale = s1.take_work().unwrap().run();
    s2.work_done(stale);
    assert!(s2.vm().changes.starts_with("正在数"));
    assert!(!s2.key("escape"));
    // A query without paths: only tables.
    let mut s3 = Sheet::new(&data, &to, "x".into(), sql("| group harness | agg n = count()"), START, 0).unwrap();
    assert_eq!((s3.trajectories, s3.format), (0, Format::Parquet));
    s3.key("tab");
    s3.key("tab");
    assert!(s3.vm().changes.is_empty());
    s3.key("enter");
    assert_eq!(s3.stage, SheetStage::Plan);
    assert!(s3.result.contains("只能导成 Parquet 或 CSV"));
    assert!(Sheet::for_sessions(&data, &to, &[], "", START, 0).is_err());
}

/// 06 M6-3: the reader's sheet exports the one trajectory it shows, from its file (no query):
/// HTML first, then TSM and STS; the page is checked, redacted, and has its summary.
#[test]
fn the_readers_sheet() {
    use tscope_service::export::{Sheet, SheetStage, export_files};
    let dir = tempfile::tempdir().unwrap();
    let data = indexed(dir.path());
    let to = dir.path().join("exports");
    fs::create_dir(&to).unwrap();
    let file = dir.path().join("home/.claude/projects/-home-alice-proj/0b0e0000-0000-4000-8000-0000000000ee.jsonl");
    let mut s = Sheet::for_reader(&data, &to, &file, START, 480);
    assert_eq!((s.format, s.trajectories), (Format::Html, 1));
    let vm = s.vm();
    let names: Vec<&str> = vm.formats.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, ["HTML", "TSM JSONL", "STS-Format"]);
    assert!(vm.to.ends_with(".html") && !vm.what.contains("alice"), "{} {}", vm.to, vm.what);
    run_work(&mut s);
    let counted = s.vm().changes;
    assert!(counted.contains("路径里的用户名") && counted.contains("邮箱"), "{counted}");
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0);
    s.key("tab");
    assert_eq!(s.format, Format::Tsm);
    s.key("shift+tab");
    let target = s.out();
    s.key("enter");
    run_work(&mut s);
    assert_eq!(s.stage, SheetStage::Done, "{}", s.result);
    let page = fs::read_to_string(&target).unwrap();
    assert_eq!(tscope_service::html::unsafe_part(&page), None);
    for leak in ["alice", &token(), "dave.k@corp-mail.co.uk"] {
        assert!(!page.contains(leak), "{leak}");
    }
    assert_eq!(fs::read_dir(&to).unwrap().count(), 2, "the page and its summary");

    // HTML takes one trajectory; a table format takes a query.
    let two = [file.clone(), file.clone()];
    let opts = Options { redact: true, ..Default::default() };
    let e = export_files(&two, Format::Html, None, &opts).unwrap_err();
    assert!(e.to_string().contains("一次只导出一条"), "{e}");
    assert!(export_files(&two[..1], Format::Csv, None, &opts).is_err());
    // Through a query too, when it picks exactly one.
    let q = query(&data);
    let out = dir.path().join("one.html");
    let o = export(&q, &sql("| where cwd ~ \"proj\" | select path"), Format::Html, Some(&out), &opts).unwrap();
    assert!(describe(&o, Format::Html, true).contains("没有脚本"));
    assert!(sidecar(&out).exists());
    assert!(export(&q, &sql("| select path"), Format::Html, None, &opts).is_err());
}
