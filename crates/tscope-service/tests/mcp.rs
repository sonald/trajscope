//! 06 M6-5: `tscope mcp` answered in process. The protocol (old and new clients), every tool,
//! `label` refused unless switched on, trajectories named only by `traj_id`, hostile TQL,
//! answers capped. Synthetic sessions and rows only.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tscope_service::index::{index_scan, open_store, scan};
use tscope_service::mcp::{MAX_ANSWER, Mcp, UNTRUSTED, guide_text};
use tscope_service::sources;

fn row(task: &str, passed: bool, turns: usize, long: usize) -> Value {
    let mut traj =
        vec![json!({"role": "system", "text": "s"}), json!({"role": "user", "text": format!("Fix {task}.")})];
    for i in 0..turns {
        let text = format!("Step {i}: {}\n```\nls\n```", "x".repeat(long));
        traj.push(json!({"role": "ai", "text": text}));
        traj.push(json!({"role": "user", "text": "ok"}));
    }
    json!({"instance_id": task, "model_name": "m", "target": passed, "exit_status": "submitted",
        "generated_patch": "", "eval_logs": "", "trajectory": traj})
}

/// Two Claude Code sessions (one with a subagent) and three dataset samples, one of them long.
fn setup(dir: &Path) -> PathBuf {
    let home = dir.join("home");
    let projects = home.join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    fixtures_gen::write_all(&projects, &fixtures_gen::basic()).unwrap();
    fixtures_gen::write_all(&projects, &fixtures_gen::subagent()).unwrap();
    let data = dir.join("index");
    let mut store = open_store(&data).unwrap();
    for s in sources::defaults(&home) {
        index_scan(&mut store, &scan(&s), &mut |_| {}).unwrap();
    }
    let rows = [row("demo__a", true, 1, 10), row("demo__a", false, 2, 10), row("demo__long", false, 40, 3000)];
    let file = dir.join("rows.jsonl");
    fs::write(&file, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    tscope_service::datasets::import_with(&data, &[file], Some("nebius/SWE-agent-trajectories"), Some("demo/mcp"), &[])
        .unwrap();
    index_scan(&mut store, &scan(&tscope_service::datasets::source(&data)), &mut |_| {}).unwrap();
    drop(store);
    data
}

struct Client {
    mcp: Mcp,
    id: u64,
}

impl Client {
    fn new(data: &Path, allow_label: bool) -> Client {
        Client { mcp: Mcp::open(data, allow_label, 0).unwrap(), id: 0 }
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let r = self.mcp.handle(&json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params})).unwrap();
        assert_eq!(r["id"], self.id);
        r
    }

    /// A tool's text, and whether it is an error.
    fn call(&mut self, name: &str, args: Value) -> (String, bool) {
        let r = self.ask("tools/call", json!({"name": name, "arguments": args}));
        let res = &r["result"];
        assert!(res.is_object(), "{r}");
        (res["content"][0]["text"].as_str().unwrap().to_string(), res["isError"].as_bool().unwrap())
    }

    fn ok(&mut self, name: &str, args: Value) -> String {
        let (t, err) = self.call(name, args.clone());
        assert!(!err, "{name} {args}: {t}");
        t
    }

    fn fails(&mut self, name: &str, args: Value) -> String {
        let (t, err) = self.call(name, args.clone());
        assert!(err, "{name} {args} should fail: {t}");
        t
    }

    /// The first column of a TQL query's rows.
    fn ids(&mut self, tql: &str) -> Vec<String> {
        let t = self.ok("run_tql", json!({"query": tql, "limit": 500}));
        t.lines().skip(2).map(|l| l.split('\t').next().unwrap().to_string()).collect()
    }
}

#[test]
fn the_protocol_for_old_and_new_clients() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let mut c = Client::new(&data, false);

    // initialize: the client's version when we have it, else our latest.
    let r = c.ask(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}),
    );
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r["result"]["serverInfo"]["name"], "tscope");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    assert!(r["result"]["instructions"].as_str().unwrap().contains("不可信"));
    let r = c.ask("initialize", json!({"protocolVersion": "1999-01-01", "capabilities": {}}));
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
    // Notifications and responses get no answer.
    assert!(c.mcp.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    assert!(c.mcp.handle(&json!({"jsonrpc": "2.0", "id": 99, "result": {}})).is_none());
    assert_eq!(c.ask("ping", json!({}))["result"], json!({}));

    // Read-only by default: no label tool.
    let names: Vec<String> = c.ask("tools/list", json!({}))["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, ["guide", "run_tql", "search_trajectories", "get_trajectory", "get_step", "compare"]);
    for t in c.ask("tools/list", json!({}))["result"]["tools"].as_array().unwrap() {
        assert_eq!(t["inputSchema"]["type"], "object", "{t}");
        assert_eq!(t["annotations"]["readOnlyHint"], true, "{t}");
    }

    // Protocol errors.
    assert_eq!(c.ask("resources/list", json!({}))["error"]["code"], -32601);
    assert_eq!(c.ask("tools/call", json!({"name": "run_sql", "arguments": {}}))["error"]["code"], -32602);
    assert_eq!(c.ask("tools/call", json!({"name": "run_tql", "arguments": "x"}))["error"]["code"], -32602);
    assert_eq!(c.mcp.handle(&json!([1, 2])).unwrap()["error"]["code"], -32600);

    // 2026-07-28: no initialize, the version on every request.
    let meta = |v: &str| json!({"io.modelcontextprotocol/protocolVersion": v, "io.modelcontextprotocol/clientCapabilities": {}});
    let r = c.ask("server/discover", json!({"_meta": meta("2026-07-28")}));
    assert_eq!(r["result"]["resultType"], "complete");
    assert_eq!(r["result"]["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(r["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "tscope");
    let r = c.ask(
        "tools/call",
        json!({"name": "run_tql", "arguments": {"query": "| agg n = count()"}, "_meta": meta("2026-07-28")}),
    );
    assert_eq!(r["result"]["resultType"], "complete");
    assert_eq!(r["result"]["isError"], false);
    let r = c.ask("tools/list", json!({"_meta": meta("1900-01-01")}));
    assert_eq!(r["error"]["code"], -32022);
    assert_eq!(r["error"]["data"]["requested"], "1900-01-01");

    // Line by line: only replies go out, one per line.
    let input = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}}}).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        "not json".to_string(),
        String::new(),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "get_trajectory", "arguments": {"traj_id": "1"}}}).to_string(),
    ]
    .join("\n");
    let mut out = Vec::new();
    tscope_service::mcp::serve(&mut c.mcp, input.as_bytes(), &mut out).unwrap();
    let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[1]["error"]["code"], -32700);
    assert_eq!(lines[2]["result"]["isError"], true);
}

#[test]
fn queries_are_tql_only_and_sealed() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let mut c = Client::new(&data, false);

    let t = c.ok("run_tql", json!({"query": "| group harness | agg n = count() | sort harness"}));
    assert!(t.starts_with("共 2 行\nharness\tn\n"), "{t}");
    assert!(t.contains("dataset\t3"), "{t}");
    let t = c.ok(
        "run_tql",
        json!({"query": "outcomes | where outcome in [pass, fail] | group outcome | agg n = count() | sort outcome"}),
    );
    assert!(t.contains("fail\t2\npass\t1"), "{t}");
    // Capped: the count of all, the rows asked for.
    let t = c.ok("run_tql", json!({"query": "steps | select traj_id, seq", "limit": 3}));
    assert!(t.starts_with("前 3 行，共 "), "{t}");
    assert_eq!(t.lines().count(), 5);

    // Not SQL, no file functions, nothing written; quotes stay inside their string.
    let secret = dir.path().join("secret.txt");
    fs::write(&secret, "TOP SECRET").unwrap();
    let out = dir.path().join("out.csv");
    for q in [
        "select 1".to_string(),
        format!("| where read_text(\"{}\") ~ \"TOP\"", secret.display()),
        format!("| derive x = read_csv(\"{}\")", secret.display()),
        "| where title == \"x' or 1=1; copy (select 1) to 'out.csv' --\" | select traj_id".to_string(),
        "| where title == \"a\\\" or 1=1 --\"".to_string(),
        "trajectories; drop table steps".to_string(),
        "| select \"traj_id\"\"; drop table steps; --\"".to_string(),
    ] {
        let (t, err) = c.call("run_tql", json!({"query": q}));
        assert!(err || t.starts_with("共 0 行"), "{q}: {t}");
        assert!(!t.contains("TOP SECRET"), "{q}: {t}");
    }
    assert!(!out.exists() && !data.join("out.csv").exists());
    assert!(!Path::new("out.csv").exists());
    // Still all there.
    assert_eq!(c.ids("| select traj_id").len(), 6, "{:?}", c.ids("| select traj_id"));
    let t = c.fails("run_tql", json!({"query": "| where nosuch > 1"}));
    assert!(t.contains("没有 nosuch 这一列"), "{t}");
    c.fails("run_tql", json!({}));
    c.fails("run_tql", json!({"query": "| take 1", "limit": -1}));
}

#[test]
fn reading_searching_and_comparing_by_traj_id() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let mut c = Client::new(&data, false);
    let basic = c.ids("| where title ~ \"空行\" | select traj_id")[0].clone();

    // Search, then read around the hit.
    let t = c.ok("search_trajectories", json!({"query": "PARSE_LINE"}));
    assert!(t.contains(UNTRUSTED), "{t}");
    let hit = t.lines().find(|l| l.starts_with("traj ")).unwrap();
    assert!(hit.starts_with(&format!("traj {basic}  #")), "{hit}");
    assert!(hit.contains("[1.2] 调用：") && hit.to_lowercase().contains("parse_line"), "{hit}");
    let seq: u32 = hit.split('#').nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
    // Within a set chosen by TQL.
    let t = c.ok(
        "search_trajectories",
        json!({"query": "PARSE_LINE", "within": "| where harness == \"dataset\" | select traj_id"}),
    );
    assert!(t.contains("限定在 within 选出的 3 条轨迹里，其中 0 处"), "{t}");
    let t = c.fails("search_trajectories", json!({"query": "x", "within": "| select title"}));
    assert!(t.contains("traj_id"), "{t}");

    let t = c.ok("get_trajectory", json!({"traj_id": basic}));
    assert!(t.starts_with(&format!("轨迹 {basic} · claude_code")), "{t}");
    assert!(t.contains("标题：修复解析器的空行问题"), "{t}");
    assert!(t.contains(&format!("#{seq} [1.2] 调用 Grep：")), "{t}");
    assert!(t.contains("提问："), "{t}");
    // Actions only: no replies.
    let a = c.ok("get_trajectory", json!({"traj_id": basic, "actions_only": true}));
    assert!(!a.contains("回复：") && a.contains("调用 Grep"), "{a}");
    // A page.
    let p = c.ok("get_trajectory", json!({"traj_id": basic, "start": seq, "end": seq}));
    assert!(p.contains(&format!("这一页 {seq}–{seq}")), "{p}");
    assert_eq!(p.lines().filter(|l| l.starts_with('#')).count(), 1, "{p}");

    // The step in full; its result's seq leads back to the call.
    let s = c.ok("get_step", json!({"traj_id": basic, "seq": seq}));
    assert!(s.contains(&format!("#{seq} [1.2] 调用 Grep")) && s.contains("输入：") && s.contains("输出："), "{s}");
    let s2 = c.ok("get_step", json!({"traj_id": basic, "seq": seq + 1}));
    assert!(s2.contains(&format!("是 #{seq} 的结果")), "{s2}");
    c.fails("get_step", json!({"traj_id": basic, "seq": 99999}));

    // A subagent: its own trajectory, named in its session's head.
    let sub = c.ids("| where agent_id != null | select traj_id")[0].clone();
    let parent = c.ids(&format!("| where traj_id == {sub} | select parent_traj_id"))[0].clone();
    let t = c.ok("get_trajectory", json!({"traj_id": parent}));
    assert!(t.contains(&format!("子代理 1 个：{sub}")), "{t}");
    let t = c.ok("get_trajectory", json!({"traj_id": sub}));
    assert!(t.contains(&format!("是 traj {parent} 的子代理")), "{t}");

    // Only ids from the index: never a path.
    for bad in [
        json!("/etc/passwd"),
        json!("../index/catalog.db"),
        json!(""),
        json!("12a"),
        json!(-1),
        json!(1.5),
        json!(null),
    ] {
        let t = c.fails("get_trajectory", json!({"traj_id": bad}));
        assert!(t.contains("traj_id"), "{t}");
    }
    let t = c.fails("get_trajectory", json!({"traj_id": "123"}));
    assert!(t.contains("索引里没有 traj_id 123"), "{t}");

    // Two samples of a task side by side.
    let ids = c.ids("| where task_id == \"demo__a\" | sort path | select traj_id");
    let t = c.ok("compare", json!({"left": ids[0], "right": ids[1]}));
    assert!(t.starts_with(&format!("左 traj {}，右 traj {}", ids[0], ids[1])), "{t}");
    assert!(t.contains("步一样"), "{t}");
}

#[test]
fn long_trajectories_come_in_pages_and_long_fields_are_cut() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let mut c = Client::new(&data, false);
    let long = c.ids("| where task_id == \"demo__long\" | select traj_id")[0].clone();

    let t = c.ok("get_trajectory", json!({"traj_id": long, "max_field": 5000}));
    assert!(t.len() <= MAX_ANSWER, "{}", t.len());
    let next = t.lines().last().unwrap();
    assert!(next.starts_with("……还有，接着读：start="), "{next}");
    let start: u64 = next.rsplit('=').next().unwrap().parse().unwrap();
    let t2 = c.ok("get_trajectory", json!({"traj_id": long, "start": start, "max_field": 5000}));
    assert!(t2.contains(&format!("这一页 {start}–")), "{}", &t2[..300]);
    // The default keeps each field short: head and tail.
    let t = c.ok("get_trajectory", json!({"traj_id": long}));
    assert!(t.contains("chars cut]"), "{}", &t[..2000]);
    assert!(!t.contains("……还有"), "40 turns at 600 chars fit");
    let reply = c.ids(&format!("steps | where traj_id == {long} and kind == \"agent_text\" | select seq"))[0].clone();
    let s = c.ok("get_step", json!({"traj_id": long, "seq": reply.parse::<u64>().unwrap(), "max_chars": 100}));
    assert!(s.contains("chars cut]") && s.contains("Step 0:"), "{s}");
}

#[test]
fn labels_only_when_switched_on() {
    let dir = tempfile::tempdir().unwrap();
    let data = setup(dir.path());
    let id = {
        let mut c = Client::new(&data, false);
        let id = c.ids("| where task_id == \"demo__a\" and resolved == true | select traj_id")[0].clone();
        let t = c.fails("label", json!({"traj_id": id, "code": "fail", "note": "x"}));
        assert!(t.contains("--allow-label"), "{t}");
        assert!(!tscope_store::labels::Labels::exists(&data));
        id
    };

    let mut c = Client::new(&data, true);
    let names: Vec<Value> = c.ask("tools/list", json!({}))["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].clone())
        .collect();
    assert!(names.contains(&json!("label")));
    let t = c.fails("label", json!({"traj_id": id, "code": "wow"}));
    assert!(t.contains("标注表里没有 wow"), "{t}");
    let t = c.fails("label", json!({"traj_id": id, "code": "fail"}));
    assert!(t.contains("理由"), "{t}");
    c.fails("label", json!({"traj_id": id, "seq": 9999, "code": "first_fail"}));
    let t = c.ok("label", json!({"traj_id": id, "code": "fail", "note": "the test was skipped"}));
    assert!(t.contains("改判"), "{t}");
    // Again: still there (not toggled off).
    let t = c.ok("label", json!({"traj_id": id, "code": "fail", "note": "the test was skipped"}));
    assert!(t.contains("已经有 fail"), "{t}");
    // The outcome follows, with the reason.
    let t = c.ok("run_tql", json!({"query": format!("outcomes | where traj_id == {id} | select raw_outcome, outcome, outcome_by, overridden, reason")}));
    assert!(t.contains("pass\tfail\thuman\ttrue\tthe test was skipped"), "{t}");
    let t = c.ok("get_trajectory", json!({"traj_id": id}));
    assert!(t.contains("结果：人工改判"), "{t}");
    // A step label, seen on the step.
    c.ok("label", json!({"traj_id": id, "seq": 2, "code": "first_fail", "note": "wrong file"}));
    let s = c.ok("get_step", json!({"traj_id": id, "seq": 2}));
    assert!(s.contains("这一步的标注：") && s.contains("first_fail"), "{s}");
}

#[test]
fn the_guide_names_every_column() {
    let g = guide_text();
    assert!(g.contains("不可信") && g.contains("没有脱敏"));
    for s in tscope_query::tql::SOURCES {
        let line = g.lines().find(|l| l.starts_with(&format!("- `{s}`："))).unwrap_or_else(|| panic!("{s}"));
        for col in tscope_query::tql::columns(s) {
            assert!(line.contains(&col), "{s}.{col}");
        }
    }
    // Every TQL example in the guide compiles.
    let block = g.split("```").nth(1).unwrap();
    let mut q = String::new();
    for l in block.lines().map(|l| l.split('#').next().unwrap().trim_end()).filter(|l| !l.trim().is_empty()) {
        if l.trim_start().starts_with('|') && !q.is_empty() && l.starts_with(' ') {
            q += l;
            continue;
        }
        if !q.is_empty() {
            tscope_query::tql::compile(&q, 0).unwrap_or_else(|e| panic!("{q}: {e}"));
        }
        q = l.to_string();
    }
    tscope_query::tql::compile(&q, 0).unwrap();
}
