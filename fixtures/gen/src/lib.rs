//! Deterministic synthetic Claude Code sessions (05 P0-7).
//!
//! Every test, snapshot and benchmark in the repo reads sessions made here, never a real one.
//! The same seed gives the same bytes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub mod big;

/// splitmix64: small, fast, the same everywhere.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// 0..n
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }
    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

/// Milliseconds since the epoch as `2026-12-12T10:00:00.000Z`.
pub fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let milli = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{milli:03}Z", sod / 3600, sod / 60 % 60, sod % 60)
}

/// 2026-12-12T10:00:00Z
pub const START: i64 = 1_797_069_600_000;

/// Writes one Claude Code session, record by record, in the shape the real harness writes.
#[derive(Clone, Debug)]
pub struct Session {
    pub id: String,
    pub cwd: String,
    pub now: i64,
    sidechain: bool,
    lines: Vec<String>,
    next_id: u64,
    msg: u64,
    /// Set by `half_line`: the file then ends without a newline.
    tail: Option<String>,
    /// The `uuid` of the last record written.
    last: Option<String>,
    /// Set by `chain`: each record's `parentUuid` is the one before it, as Claude Code writes.
    chained: bool,
}

impl Session {
    pub fn new(id: &str, cwd: &str, start: i64) -> Self {
        Session {
            id: id.into(),
            cwd: cwd.into(),
            now: start,
            sidechain: false,
            lines: Vec::new(),
            next_id: 0,
            msg: 0,
            tail: None,
            last: None,
            chained: false,
        }
    }

    /// A subagent file: every record carries `isSidechain`.
    pub fn subagent(id: &str, cwd: &str, start: i64) -> Self {
        let mut s = Session::new(id, cwd, start);
        s.sidechain = true;
        s
    }

    pub fn advance(&mut self, ms: i64) -> &mut Self {
        self.now += ms;
        self
    }

    /// The clock (milliseconds since the epoch) the next record is written at.
    pub fn now(&self) -> i64 {
        self.now
    }

    fn uid(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        format!("{prefix}{:06}", self.next_id)
    }

    /// From here on every record carries `parentUuid`, the record before it (off by default
    /// so that older fixtures keep their bytes).
    pub fn chain(&mut self) -> &mut Self {
        self.chained = true;
        self
    }

    fn base(&mut self, kind: &str) -> serde_json::Map<String, Value> {
        let uuid = self.uid("u");
        let parent = self.last.replace(uuid.clone());
        let mut m = serde_json::Map::new();
        m.insert("type".into(), kind.into());
        m.insert("uuid".into(), uuid.into());
        if self.chained {
            m.insert("parentUuid".into(), parent.map_or(Value::Null, Value::from));
        }
        m.insert("sessionId".into(), self.id.clone().into());
        m.insert("cwd".into(), self.cwd.clone().into());
        m.insert("gitBranch".into(), "main".into());
        m.insert("isSidechain".into(), self.sidechain.into());
        m.insert("timestamp".into(), iso(self.now).into());
        m
    }

    pub fn raw(&mut self, v: Value) -> &mut Self {
        self.lines.push(v.to_string());
        self
    }

    fn push(&mut self, m: serde_json::Map<String, Value>) {
        self.lines.push(Value::Object(m).to_string());
    }

    pub fn prompt(&mut self, text: &str) -> &mut Self {
        self.advance(1_000);
        let mut m = self.base("user");
        m.insert("message".into(), json!({"role": "user", "content": text}));
        self.push(m);
        self
    }

    /// The `uuid` of the last record written (to send a later prompt from there again).
    pub fn last_uuid(&self) -> Option<String> {
        self.last.clone()
    }

    /// A prompt sent from an earlier point (Claude Code's rewind, or editing a message and
    /// sending it again): its `parentUuid` is that record.
    pub fn prompt_from(&mut self, parent: &str, text: &str) -> &mut Self {
        self.advance(1_000);
        let mut m = self.base("user");
        m.insert("parentUuid".into(), parent.into());
        m.insert("message".into(), json!({"role": "user", "content": text}));
        self.push(m);
        self
    }

    /// A background task's notification, which Claude Code writes as a user message.
    pub fn notification(&mut self, task: &str, status: &str, summary: &str) -> &mut Self {
        self.prompt(&format!(
            "<task-notification>\n<task-id>{task}</task-id>\n<status>{status}</status>\n<summary>{summary}</summary>\n</task-notification>"
        ))
    }

    fn assistant(&mut self, content: Value) {
        let mut m = self.base("assistant");
        m.insert(
            "message".into(),
            json!({"id": format!("msg_{:05}", self.msg), "role": "assistant", "model": "claude-synthetic-1", "content": content}),
        );
        self.push(m);
    }

    fn next_message(&mut self) {
        self.msg += 1;
    }

    pub fn text(&mut self, text: &str) -> &mut Self {
        self.advance(2_000);
        self.next_message();
        self.assistant(json!([{"type": "text", "text": text}]));
        self
    }

    /// Thinking with `chars` characters of text; 0 writes only the signature, as newer models do.
    pub fn thinking(&mut self, chars: usize) -> &mut Self {
        self.advance(1_500);
        self.next_message();
        let body: String = "想".repeat(chars);
        self.assistant(json!([{"type": "thinking", "thinking": body, "signature": "c2lnbmF0dXJl"}]));
        self
    }

    /// Several tool calls from one model message (parallel calls): one record each, one message id.
    pub fn calls(&mut self, calls: &[(&str, Value)]) -> Vec<String> {
        self.advance(1_200);
        self.next_message();
        let mut ids = Vec::new();
        for (name, input) in calls {
            let id = self.uid("toolu_");
            self.assistant(json!([{"type": "tool_use", "id": id, "name": name, "input": input}]));
            ids.push(id);
        }
        ids
    }

    pub fn call(&mut self, name: &str, input: Value) -> String {
        self.calls(&[(name, input)]).remove(0)
    }

    pub fn result(&mut self, id: &str, content: &str, is_error: bool, extra: Value) -> &mut Self {
        self.advance(800);
        let mut m = self.base("user");
        m.insert(
            "message".into(),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "is_error": is_error, "content": content}]}),
        );
        if !extra.is_null() {
            m.insert("toolUseResult".into(), extra);
        }
        self.push(m);
        self
    }

    pub fn read(&mut self, path: &str, lines: usize) -> &mut Self {
        let id = self.call("Read", json!({"file_path": format!("{}/{path}", self.cwd)}));
        let body: String = (1..=lines).map(|i| format!("{i:>6}\tline {i}\n")).collect();
        self.result(&id, &body, false, Value::Null)
    }

    pub fn grep(&mut self, pattern: &str, hits: usize) -> &mut Self {
        let id = self.call("Grep", json!({"pattern": pattern, "path": self.cwd}));
        let body: String = (0..hits).map(|i| format!("src/m{i}.rs\n")).collect();
        self.result(&id, &body, false, Value::Null)
    }

    pub fn edit(&mut self, path: &str, added: usize, removed: usize) -> &mut Self {
        let file = format!("{}/{path}", self.cwd);
        let id = self.call("Edit", json!({"file_path": file, "old_string": "old", "new_string": "new"}));
        let mut lines: Vec<String> = (0..removed).map(|i| format!("-old {i}")).collect();
        lines.extend((0..added).map(|i| format!("+new {i}")));
        let extra = json!({"filePath": file, "structuredPatch": [{"oldStart": 1, "oldLines": removed, "newStart": 1, "newLines": added, "lines": lines}]});
        self.result(&id, &format!("The file {file} has been updated."), false, extra)
    }

    /// An Edit the way Claude Code records it: `structuredPatch` with three lines of context
    /// and the file before the edit in `originalFile`. Returns the file after the edit.
    pub fn edit_text(&mut self, path: &str, original: &str, old: &str, new: &str) -> String {
        let file = format!("{}/{path}", self.cwd);
        let id =
            self.call("Edit", json!({"file_path": file, "old_string": old, "new_string": new, "replace_all": false}));
        let after = original.replacen(old, new, 1);
        let extra = json!({
            "filePath": file, "oldString": old, "newString": new, "originalFile": original,
            "structuredPatch": patch(original, &after), "userModified": false, "replaceAll": false,
        });
        self.result(&id, &format!("The file {file} has been updated successfully."), false, extra);
        after
    }

    /// A MultiEdit: several replacements in one call, one patch.
    pub fn multi_edit(&mut self, path: &str, original: &str, edits: &[(&str, &str)]) -> String {
        let file = format!("{}/{path}", self.cwd);
        let list: Vec<Value> = edits.iter().map(|(o, n)| json!({"old_string": o, "new_string": n})).collect();
        let id = self.call("MultiEdit", json!({"file_path": file, "edits": list}));
        let mut after = original.to_string();
        for (o, n) in edits {
            after = after.replacen(o, n, 1);
        }
        let extra = json!({"filePath": file, "edits": list, "originalFile": original, "structuredPatch": patch(original, &after)});
        self.result(&id, &format!("Applied {} edits to {file}", edits.len()), false, extra);
        after
    }

    /// A Write: `create` for a new file, `update` (with a patch) for one that was there.
    pub fn write_text(&mut self, path: &str, before: Option<&str>, content: &str) -> &mut Self {
        let file = format!("{}/{path}", self.cwd);
        let id = self.call("Write", json!({"file_path": file, "content": content}));
        match before {
            None => {
                let extra = json!({"type": "create", "filePath": file, "content": content, "structuredPatch": [], "originalFile": null});
                self.result(&id, &format!("File created successfully at: {file}"), false, extra)
            }
            Some(b) => {
                let extra = json!({"type": "update", "filePath": file, "content": content, "structuredPatch": patch(b, content), "originalFile": b});
                self.result(&id, &format!("The file {file} has been updated successfully."), false, extra)
            }
        }
    }

    pub fn write(&mut self, path: &str, lines: usize) -> &mut Self {
        let file = format!("{}/{path}", self.cwd);
        let content: String = (0..lines).map(|i| format!("line {i}\n")).collect();
        let id = self.call("Write", json!({"file_path": file, "content": content}));
        self.result(&id, &format!("File created successfully at: {file}"), false, Value::Null)
    }

    /// A shell command. A non-zero exit is written the way Claude Code writes it.
    pub fn bash(&mut self, command: &str, description: &str, output: &str, exit: i32) -> &mut Self {
        let id = self.call("Bash", json!({"command": command, "description": description}));
        self.advance(3_000);
        let (content, err) =
            if exit == 0 { (output.to_string(), false) } else { (format!("Exit code {exit}\n{output}"), true) };
        let extra = json!({"stdout": output, "stderr": "", "interrupted": false, "isImage": false});
        self.result(&id, &content, err, extra)
    }

    pub fn cargo_test(&mut self, passed: usize, failed: usize) -> &mut Self {
        let status = if failed == 0 { "ok" } else { "FAILED" };
        let out = format!(
            "running {n} tests\ntest result: {status}. {passed} passed; {failed} failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.42s\n",
            n = passed + failed
        );
        self.bash("cargo test", "Run tests", &out, if failed == 0 { 0 } else { 101 })
    }

    pub fn todo(&mut self, items: usize) -> &mut Self {
        let todos: Vec<Value> =
            (0..items).map(|i| json!({"content": format!("item {i}"), "status": "pending"})).collect();
        let id = self.call("TodoWrite", json!({"todos": todos}));
        self.result(&id, "Todos have been modified successfully.", false, Value::Null)
    }

    /// Start a subagent. Returns the agent id; write its file with `Session::subagent`.
    pub fn agent(&mut self, description: &str, agent_id: &str, report: &str) -> &mut Self {
        let id = self.call(
            "Agent",
            json!({"description": description, "prompt": format!("{description}, report back"), "subagent_type": "general-purpose"}),
        );
        self.advance(20_000);
        let extra = json!({"status": "completed", "agentId": agent_id, "totalDurationMs": 20_000});
        self.result(&id, report, false, extra)
    }

    /// The user pressed Esc while a call was running.
    pub fn interrupt_call(&mut self, command: &str) -> &mut Self {
        let id = self.call("Bash", json!({"command": command, "description": "Long run"}));
        self.advance(5_000);
        let extra = json!({"stdout": "", "stderr": "", "interrupted": true});
        self.result(&id, "[Request interrupted by user for tool use]", true, extra);
        let mut m = self.base("user");
        m.insert(
            "message".into(),
            json!({"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]}),
        );
        self.push(m);
        self
    }

    pub fn compact(&mut self, trigger: &str, pre_tokens: u64) -> &mut Self {
        self.advance(30_000);
        let mut m = self.base("system");
        m.insert("subtype".into(), "compact_boundary".into());
        m.insert("content".into(), "Conversation compacted".into());
        m.insert("compactMetadata".into(), json!({"trigger": trigger, "preTokens": pre_tokens}));
        self.push(m);
        let mut m = self.base("user");
        m.insert("isCompactSummary".into(), true.into());
        m.insert("message".into(), json!({"role": "user", "content": "This session is being continued from a previous conversation. Summary: synthetic."}));
        self.push(m);
        self
    }

    pub fn away(&mut self, minutes: i64, summary: &str) -> &mut Self {
        self.advance(minutes * 60_000);
        let mut m = self.base("system");
        m.insert("subtype".into(), "away_summary".into());
        m.insert("content".into(), summary.into());
        self.push(m);
        self
    }

    pub fn title(&mut self, title: &str) -> &mut Self {
        let v = json!({"type": "ai-title", "aiTitle": title, "sessionId": self.id});
        self.raw(v)
    }

    pub fn cost(&mut self, usd: f64) -> &mut Self {
        let v = json!({"type": "cost-state", "totalCostUSD": usd, "sessionId": self.id});
        self.raw(v)
    }

    /// Telemetry and bookkeeping records the reader does not show.
    pub fn meta(&mut self) -> &mut Self {
        let mut m = self.base("user");
        m.insert("isMeta".into(), true.into());
        m.insert(
            "message".into(),
            json!({"role": "user", "content": "<local-command-caveat>synthetic</local-command-caveat>"}),
        );
        self.push(m);
        let v = json!({"type": "file-history-snapshot", "messageId": "m", "snapshot": {}});
        self.raw(v)
    }

    pub fn unknown(&mut self, kind: &str) -> &mut Self {
        self.raw(json!({"type": kind, "sessionId": self.id}))
    }

    /// A line that is not JSON.
    pub fn broken(&mut self) -> &mut Self {
        self.lines.push("{this is not json".into());
        self
    }

    /// End the file in the middle of a record, as a crash or a live write leaves it.
    pub fn half_line(&mut self) -> &mut Self {
        self.tail = Some(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"unfinis"#.into());
        self
    }

    pub fn n_lines(&self) -> usize {
        self.lines.len() + usize::from(self.tail.is_some())
    }

    pub fn finish(&self) -> String {
        let mut s = String::new();
        for l in &self.lines {
            s.push_str(l);
            s.push('\n');
        }
        if let Some(t) = &self.tail {
            s.push_str(t);
        }
        s
    }
}

/// One fixture file: where it goes and what it holds.
pub struct Fixture {
    pub path: PathBuf,
    pub body: String,
}

const CWD: &str = "/work/demo";

/// Look, edit, test fails, look again (debug), edit, test passes. Three turns.
pub fn basic() -> Vec<Fixture> {
    let mut s = Session::new("0b0e0000-0000-4000-8000-000000000001", CWD, START);
    s.title("修复解析器的空行问题").prompt("解析器遇到空行会崩，修一下");
    s.thinking(0).text("先看看解析器。");
    s.read("src/parser.rs", 120).grep("fn parse_line", 3);
    s.edit("src/parser.rs", 6, 2);
    s.cargo_test(41, 2);
    s.read("src/parser.rs", 40).bash("rg -n 'trim' src/parser.rs", "Find trim calls", "12: let l = l.trim();\n", 0);
    s.edit("src/parser.rs", 3, 1);
    s.cargo_test(43, 0);
    s.text("修好了：空行现在会跳过。43 个测试都通过。");
    s.prompt("顺便把 README 里的用法更新一下");
    s.read("README.md", 60).edit("README.md", 4, 4);
    s.text("README 已更新。");
    s.prompt("提交吧");
    s.bash("git status --short", "Show status", " M src/parser.rs\n M README.md\n", 0);
    s.bash("git commit -am 'Skip blank lines'", "Commit", "[main 1a2b3c4] Skip blank lines\n", 0);
    s.text("已提交。");
    s.cost(0.4213);
    vec![Fixture { path: "basic.jsonl".into(), body: s.finish() }]
}

/// One long turn with more than 12 segments, so the reader shows rounds.
pub fn rounds() -> Vec<Fixture> {
    let mut s = Session::new("0b0e0000-0000-4000-8000-000000000002", CWD, START);
    s.title("把配置加载改成分层").prompt("把配置加载改成分层的：默认值、文件、环境变量");
    s.todo(4);
    for i in 0..7 {
        let file = format!("src/config/layer{i}.rs");
        s.read(&file, 80).grep("Config", 5);
        s.edit(&file, 10 + i, 3);
        if i % 3 == 1 {
            s.cargo_test(50 + i, 1);
            s.bash("cargo test config -- --nocapture", "Run config tests verbosely", "thread 'main' panicked\n", 101);
            s.edit(&file, 2, 2);
            s.cargo_test(51 + i, 0);
        } else {
            s.bash("cargo clippy --all-targets", "Lint", "Finished\n", 0);
        }
        s.text(&format!("第 {i} 层改好了。"));
    }
    s.text("分层配置完成。");
    vec![Fixture { path: "rounds.jsonl".into(), body: s.finish() }]
}

/// A session that starts a subagent; the subagent's own file sits next to it.
pub fn subagent() -> Vec<Fixture> {
    let id = "0b0e0000-0000-4000-8000-000000000003";
    let mut s = Session::new(id, CWD, START);
    s.title("查一下慢查询").prompt("帮我查一下为什么列表接口慢");
    s.agent("Find slow queries", "a5f3c2e1", "The list handler runs one query per row (N+1).");
    s.read("src/api/list.rs", 200).edit("src/api/list.rs", 12, 20);
    s.cargo_test(30, 0);
    s.text("改成了一次批量查询。");
    let mut a = Session::subagent(id, CWD, START + 2_000);
    a.prompt("Find slow queries, report back");
    a.grep("SELECT", 9).read("src/api/list.rs", 200).read("src/db.rs", 90);
    a.bash("rg -c 'query' src", "Count queries", "src/api/list.rs:7\n", 0);
    a.text("The list handler runs one query per row (N+1).");
    vec![
        Fixture { path: format!("{id}.jsonl").into(), body: s.finish() },
        Fixture { path: format!("{id}/subagents/agent-a5f3c2e1.jsonl").into(), body: a.finish() },
    ]
}

/// Interrupt and correction, compaction, a failed background task, parallel calls, meta and
/// unknown records, a broken line, a half line at the end.
pub fn messy() -> Vec<Fixture> {
    let mut s = Session::new("0b0e0000-0000-4000-8000-000000000004", CWD, START);
    s.title("迁移到新的日志库").prompt("把日志从 log 换成 tracing");
    s.meta();
    let ids = s.calls(&[
        ("Read", json!({"file_path": format!("{CWD}/src/main.rs")})),
        ("Read", json!({"file_path": format!("{CWD}/src/lib.rs")})),
        ("Grep", json!({"pattern": "log::", "path": CWD})),
    ]);
    for id in &ids {
        s.result(id, "…", false, Value::Null);
    }
    s.edit("src/main.rs", 8, 8);
    s.interrupt_call("cargo build --release");
    s.prompt("别跑 release，太慢了，用 debug");
    s.bash("cargo build", "Build", "Finished `dev` profile\n", 0);
    s.unknown("brand-new-record-type");
    s.broken();
    s.compact("auto", 162_000);
    s.prompt("继续，把剩下的文件也改掉");
    s.edit("src/lib.rs", 5, 5).edit("src/net.rs", 3, 3);
    s.bash(
        "cargo build",
        "Build",
        "error[E0433]: failed to resolve\nerror: could not compile `demo` (bin \"demo\") due to 2 previous errors\n",
        101,
    );
    s.read("src/net.rs", 50).edit("src/net.rs", 1, 1);
    s.bash("cargo build", "Build", "Finished `dev` profile\n", 0);
    s.away(42, "Migrating logging to tracing; build passes.");
    s.notification("bg-7", "failed", "Background test run failed: 3 tests");
    s.text("后台测试失败了，我来看看。");
    s.half_line();
    vec![Fixture { path: "messy.jsonl".into(), body: s.finish() }]
}

const FILES: [&str; 12] = [
    "src/main.rs",
    "src/lib.rs",
    "src/app.rs",
    "src/ui/view.rs",
    "src/ui/list.rs",
    "src/store.rs",
    "src/query.rs",
    "src/net.rs",
    "tests/it.rs",
    "README.md",
    "Cargo.toml",
    "docs/guide.md",
];

/// About 6000 tool calls over 60 turns, for performance checks (02 §9).
pub fn big(seed: u64) -> Vec<Fixture> {
    big_with(seed, 6000, "big.jsonl")
}

pub fn big_with(seed: u64, steps: usize, name: &str) -> Vec<Fixture> {
    let mut r = Rng::new(seed);
    let mut s = Session::new("0b0e0000-0000-4000-8000-0000000000b1", CWD, START);
    s.title("大会话（合成）");
    let turns = (steps / 100).max(1);
    let per_turn = steps / turns;
    let mut made = 0usize;
    for t in 0..turns {
        s.prompt(&format!("第 {t} 个任务：{}", r.pick(&["加功能", "修 bug", "重构", "补测试", "写文档"])));
        if r.chance(30) {
            s.thinking(r.below(400) as usize);
        }
        let target = if t + 1 == turns { steps - made } else { per_turn };
        let mut k = 0;
        while k < target {
            let file = *r.pick(&FILES);
            match r.below(10) {
                0..=3 => {
                    s.read(file, 20 + r.below(200) as usize);
                }
                4 => {
                    s.grep(r.pick(&["fn new", "TODO", "impl", "unwrap"]), r.below(12) as usize);
                }
                5..=6 => {
                    s.edit(file, r.below(30) as usize, r.below(20) as usize);
                }
                7 => {
                    let fail = r.below(4) as usize;
                    s.cargo_test(40 + r.below(40) as usize, if r.chance(30) { fail + 1 } else { 0 });
                }
                8 => {
                    s.bash("git diff --stat", "Show diff", " 3 files changed\n", 0);
                }
                _ => {
                    s.text(&format!("进度：第 {k} 步。"));
                    continue;
                }
            }
            k += 1;
        }
        made += target;
        s.text("这一步做完了。");
        if r.chance(10) {
            s.away(20 + r.below(60) as i64, "Synthetic away summary.");
        }
    }
    vec![Fixture { path: name.into(), body: s.finish() }]
}

/// One turn with `steps` tool calls: the worst case for the conversation pane (05 M1-8).
pub fn long_turn(seed: u64, steps: usize) -> Vec<Fixture> {
    let mut r = Rng::new(seed);
    let mut s = Session::new("0b0e0000-0000-4000-8000-0000000000b2", CWD, START);
    s.title("一个很长的回合（合成）").prompt("把整个项目从同步改成异步");
    let mut k = 0;
    while k < steps {
        let file = *r.pick(&FILES);
        match r.below(8) {
            0..=2 => {
                s.read(file, 20 + r.below(200) as usize);
            }
            3 => {
                s.grep(r.pick(&["async fn", "block_on", "spawn"]), r.below(12) as usize);
            }
            4..=5 => {
                s.edit(file, r.below(30) as usize, r.below(20) as usize);
            }
            _ => {
                s.cargo_test(40 + r.below(40) as usize, if r.chance(30) { 1 + r.below(3) as usize } else { 0 });
            }
        }
        k += 1;
        if r.chance(5) {
            s.text("继续。");
        }
    }
    s.text("全部改完了。");
    vec![Fixture { path: "long-turn.jsonl".into(), body: s.finish() }]
}

/// All fixtures for `fixtures/claude_code/`.
/// The hunks between two texts, as Claude Code writes `structuredPatch`: the changed lines
/// (one region: from the first to the last line that differ) with three lines of context.
pub fn patch(before: &str, after: &str) -> Value {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    if head == a.len() && head == b.len() {
        return json!([]);
    }
    let from = head.saturating_sub(3);
    let a_to = (a.len() - tail + 3).min(a.len());
    let b_to = (b.len() - tail + 3).min(b.len());
    let mut lines: Vec<String> = a[from..head].iter().map(|l| format!(" {l}")).collect();
    lines.extend(a[head..a.len() - tail].iter().map(|l| format!("-{l}")));
    lines.extend(b[head..b.len() - tail].iter().map(|l| format!("+{l}")));
    lines.extend(a[a.len() - tail..a_to].iter().map(|l| format!(" {l}")));
    json!([{"oldStart": from + 1, "oldLines": a_to - from, "newStart": from + 1, "newLines": b_to - from, "lines": lines}])
}

const CONFIG_RS: &str = "use std::time::Duration;\n\npub struct Config {\n    pub retries: u32,\n}\n\nimpl Config {\n    pub fn timeout(&self) -> Duration {\n        Duration::from_secs(30)\n    }\n}\n";
const MAIN_RS: &str = "mod config;\n\nfn main() {\n    let cfg = config::Config { retries: 3 };\n    run(&cfg);\n}\n\nfn run(cfg: &config::Config) {\n    println!(\"retries {}\", cfg.retries);\n}\n";

/// Edits with real patches: an edit later undone, a MultiEdit, a file created then rewritten,
/// and a subagent that edits a file of its own.
pub fn changes() -> Vec<Fixture> {
    let id = "0b0e0000-0000-4000-8000-000000000006";
    let mut s = Session::new(id, CWD, START);
    s.title("超时改成可配置").prompt("把超时改成可配置的");
    s.read("src/config.rs", 11);
    let config = s.edit_text(
        "src/config.rs",
        CONFIG_RS,
        "    pub retries: u32,\n",
        "    pub retries: u32,\n    pub timeout_secs: u64,\n",
    );
    let config2 =
        s.edit_text("src/config.rs", &config, "Duration::from_secs(30)", "Duration::from_secs(self.timeout_secs)");
    s.multi_edit(
        "src/main.rs",
        MAIN_RS,
        &[
            ("retries: 3 }", "retries: 3, timeout_secs: 30 }"),
            (
                "println!(\"retries {}\", cfg.retries);",
                "println!(\"retries {} timeout {:?}\", cfg.retries, cfg.timeout());",
            ),
        ],
    );
    s.write_text(
        "tests/timeout.rs",
        None,
        "#[test]\nfn default_timeout() {\n    assert_eq!(demo::timeout(), 30);\n}\n",
    );
    s.cargo_test(12, 0);
    s.text("超时现在从配置里读。");
    s.prompt("算了，config.rs 改回去，测试文件重写一下");
    let back =
        s.edit_text("src/config.rs", &config2, "Duration::from_secs(self.timeout_secs)", "Duration::from_secs(30)");
    s.edit_text(
        "src/config.rs",
        &back,
        "    pub retries: u32,\n    pub timeout_secs: u64,\n",
        "    pub retries: u32,\n",
    );
    s.write_text(
        "tests/timeout.rs",
        Some("#[test]\nfn default_timeout() {\n    assert_eq!(demo::timeout(), 30);\n}\n"),
        "#[test]\nfn default_timeout() {\n    assert_eq!(demo::timeout().as_secs(), 30);\n}\n",
    );
    s.agent("Add a changelog entry", "c4a9e2b7", "Added the entry to CHANGELOG.md.");
    s.text("config.rs 改回去了，测试重写了。");
    let mut a = Session::subagent(id, CWD, START + 60_000);
    a.prompt("Add a changelog entry, report back");
    a.edit_text(
        "CHANGELOG.md",
        "# Changes\n\n## 0.2\n- faster start\n",
        "## 0.2\n",
        "## 0.3\n- timeout is configurable\n\n## 0.2\n",
    );
    a.text("Added the entry to CHANGELOG.md.");
    vec![
        Fixture { path: format!("{id}.jsonl").into(), body: s.finish() },
        Fixture { path: format!("{id}/subagents/agent-c4a9e2b7.jsonl").into(), body: a.finish() },
    ]
}

/// The session in the design/v4 mocks (design/gen/v4/data.py), for the session strip: four
/// turns over an hour, a round per look-edit-check, three checks that fail, a subagent, 35
/// minutes away, then a correction. Not in `all`: the strip's tests and screenshots only.
pub fn strip() -> Vec<Fixture> {
    let id = "0b0e0000-0000-4000-8000-000000000020";
    let mut s = Session::new(id, "/work/shop-api", START);
    s.title("把配置加载改成分层的").prompt("看一下 config 模块现在是怎么加载配置的");
    s.thinking(0).advance(20_000).text("先看看 config 模块。");
    s.read("src/config/mod.rs", 120).advance(15_000).read("src/main.rs", 60).grep("Config::load", 4);
    s.advance(40_000).text("现在是一次性读 config.toml 再整体覆盖。");
    s.advance(60_000);
    s.prompt("把配置加载改成分层的：默认值 < 配置文件 < 环境变量。测试要全过。");
    // A command that runs `ms`, written the way Claude Code writes a non-zero exit.
    fn run(s: &mut Session, command: &str, description: &str, out: &str, exit: i32, ms: i64) {
        let id = s.call("Bash", json!({"command": command, "description": description}));
        s.advance(ms);
        let content = if exit == 0 { out.to_string() } else { format!("Exit code {exit}\n{out}") };
        let extra = json!({"stdout": out, "stderr": "", "interrupted": false, "isImage": false});
        s.result(&id, &content, exit != 0, extra);
    }
    fn tests(names: &[(&str, bool)], extra: usize) -> String {
        let n = names.len() + extra;
        let failed: Vec<&str> = names.iter().filter(|t| !t.1).map(|t| t.0).collect();
        let mut out = String::from(
            "   Compiling shop-config v0.4.0 (/work/shop-api/crates/config)\n    Finished `test` profile [unoptimized + debuginfo] target(s) in 9.81s\n     Running unittests src/lib.rs (target/debug/deps/shop_config-3f9c)\n\n",
        );
        out += &format!("running {n} tests\n");
        for (t, ok) in names {
            out += &format!("test {t} ... {}\n", if *ok { "ok" } else { "FAILED" });
        }
        if !failed.is_empty() {
            out += "\nfailures:\n";
            for t in &failed {
                out += &format!(
                    "\n---- {t} stdout ----\nthread '{t}' panicked at src/config/layers.rs:88:9:\nassertion `left == right` failed\n  left: 3000\n right: 8080\n"
                );
            }
        }
        out += &format!(
            "\ntest result: {}. {} passed; {} failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s\n",
            if failed.is_empty() { "ok" } else { "FAILED" },
            n - failed.len(),
            failed.len()
        );
        out
    }
    let five = [
        ("layers::tests::defaults_only", true),
        ("layers::tests::env_overrides_file", true),
        ("layers::tests::empty_env_is_ignored", true),
        ("layers::tests::file_overrides_default", true),
        ("layers::tests::unknown_key_is_error", true),
    ];
    let with = |bad: &[usize]| -> Vec<(&str, bool)> {
        five.iter().enumerate().map(|(i, t)| (t.0, !bad.contains(&i))).collect()
    };
    let mod_rs: String = ["use std::{env, fs, path::Path};", "", "use serde::Deserialize;", "", "mod layers;", ""]
        .iter()
        .map(|l| l.to_string())
        .chain(["#[derive(Debug, Default, Deserialize)]".to_string(), "pub struct Config {".to_string()])
        .chain((0..41).map(|i| format!("    pub field_{i}: Option<String>,")))
        .chain(["}".to_string(), "".to_string()])
        .chain(
            [
                "pub fn load(path: &Path) -> Result<Config> {",
                "    let text = fs::read_to_string(path)?;",
                "    let mut cfg: Config = toml::from_str(&text)?;",
                "    cfg.validate()?;",
                "    Ok(cfg)",
                "}",
            ]
            .iter()
            .map(|l| l.to_string()),
        )
        .map(|l| l + "\n")
        .collect();
    // layers.rs as it is written, and each later change to it (design/v4 B1: the 改动 page
    // reads the file back from the records, so the changes chain).
    let layers_v1: String = [
        "//! Config in three layers: defaults, then the file, then the environment.",
        "",
        "use std::collections::HashMap;",
        "use std::path::Path;",
        "",
        "use super::{Config, Error, Result};",
        "",
        "/// The largest port number accepted.",
        "pub const MAX_PORT: u32 = 65535;",
        "",
        "/// Where a value came from, for `config --explain`.",
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]",
        "pub enum Source {",
        "    Default,",
        "    File,",
        "    Env,",
        "}",
        "",
        "#[derive(Clone, Debug, Default)]",
        "pub struct Explained {",
        "    pub values: HashMap<String, Source>,",
        "}",
        "",
        "pub fn defaults() -> Config {",
        "    Config {",
    ]
    .iter()
    .map(|l| l.to_string())
    .chain((0..41).map(|i| format!("        field_{i}: None,")))
    .chain(
        [
            "    }",
            "}",
            "",
            "pub fn apply_file(cfg: &mut Config, path: &Path) -> Result<()> {",
            "    let _ = (cfg, path);",
            "    Ok(())",
            "}",
            "",
            "pub fn apply_env(cfg: &mut Config, vars: impl Iterator<Item = (String, String)>) -> Result<()> {",
            "    for (key, value) in vars {",
            "        match key.as_str() {",
            "            \"APP_PORT\" => cfg.field_0 = Some(value),",
            "            \"APP_DB_URL\" => cfg.field_1 = Some(value),",
            "            \"APP_LOG_LEVEL\" => cfg.field_2 = Some(value),",
            "            _ => {}",
            "        }",
            "    }",
            "    Ok(())",
            "}",
            "",
            "#[cfg(test)]",
            "mod tests {",
            "    use super::*;",
            "",
            "    #[test]",
            "    fn defaults_only() {",
            "        let cfg = defaults();",
            "        assert!(cfg.field_0.is_none());",
            "    }",
            "",
            "    #[test]",
            "    fn env_overrides_file() {",
            "        let mut cfg = defaults();",
            "        apply_env(&mut cfg, [(\"APP_PORT\".into(), \"9000\".into())].into_iter()).unwrap();",
            "        assert_eq!(cfg.field_0.as_deref(), Some(\"9000\"));",
            "    }",
            "",
            "    #[test]",
            "    fn empty_env_is_ignored() {",
            "        let mut cfg = defaults();",
            "        apply_env(&mut cfg, std::iter::empty()).unwrap();",
            "        assert!(cfg.field_0.is_none());",
            "    }",
            "",
            "    #[test]",
            "    fn file_overrides_default() {",
            "        let mut cfg = defaults();",
            "        apply_file(&mut cfg, Path::new(\"tests/data/port.toml\")).unwrap();",
            "        assert_eq!(cfg.field_0.as_deref(), Some(\"8080\"));",
            "    }",
            "}",
        ]
        .iter()
        .map(|l| l.to_string()),
    )
    .map(|l| l + "\n")
    .collect();
    // 1: a look around.
    s.advance(25_000).text("先看现在的加载路径。");
    s.read("src/config/mod.rs", 98).read("src/config/defaults.rs", 40).read("config.toml", 30);
    s.grep("APP_", 6).advance(20_000).read("src/main.rs", 60).advance(15_000);
    // 2: the layers, and a test that fails.
    s.advance(20_000).text("现在是一次性读 config.toml 再整体覆盖。我先把三层拆开：默认值、文件、环境变量。");
    s.read("src/config/mod.rs", 98)
        .advance(10_000)
        .write_text("src/config/layers.rs", None, &layers_v1)
        .advance(12_000);
    s.edit("src/main.rs", 3, 5).advance(8_000);
    let mod_v2 = s.edit_text(
        "src/config/mod.rs",
        &mod_rs,
        "    let text = fs::read_to_string(path)?;\n    let mut cfg: Config = toml::from_str(&text)?;\n",
        "    let mut cfg = layers::defaults();\n    layers::apply_env(&mut cfg, env::vars())?;\n",
    );
    s.advance(5_000);
    run(
        &mut s,
        "cargo build",
        "Build",
        "   Compiling shop-config v0.4.0\n    Finished `dev` profile in 14.2s\n",
        0,
        16_000,
    );
    s.advance(6_000);
    run(&mut s, "cargo test -p config", "Run tests", &tests(&with(&[3]), 9), 101, 14_000);
    s.read("tests/config.rs", 60);
    // 3: a subagent finds where the variables are read.
    s.advance(25_000)
        .text("有一项失败：file_overrides_default 期望 port=8080，拿到 3000。文件层没合进来。先找全读环境变量的地方。");
    let sub_at = s.now();
    s.agent("Find env var reads", "c9d8e7f6", "6 places read APP_ variables: src/main.rs, src/config/mod.rs, …");
    s.advance(10_000);
    let layers_v2 = s.edit_text(
        "src/config/layers.rs",
        &layers_v1,
        "    let _ = (cfg, path);\n    Ok(())\n",
        "    let text = std::fs::read_to_string(path)?;\n    let file: toml::Table = toml::from_str(&text)?;\n    for (key, value) in file {\n        if let Some(v) = value.as_str() {\n            set(cfg, &key, v.to_string());\n        }\n    }\n    Ok(())\n",
    );
    s.edit("src/main.rs", 2, 2).advance(15_000);
    // 4: two fail.
    s.advance(15_000).text("把文件层接到默认值之后。");
    let layers_v3 = s.edit_text(
        "src/config/layers.rs",
        &layers_v2,
        "            \"APP_PORT\" => cfg.field_0 = Some(value),\n            \"APP_DB_URL\" => cfg.field_1 = Some(value),\n            \"APP_LOG_LEVEL\" => cfg.field_2 = Some(value),\n            _ => {}\n",
        "            k if k.starts_with(\"APP_\") => set(cfg, &k[4..].to_lowercase(), value),\n            _ => {}\n        }\n    }\n    Ok(())\n}\n\n/// One value by its key, from any layer.\nfn set(cfg: &mut Config, key: &str, value: String) {\n    match key {\n        \"port\" => cfg.field_0 = Some(value),\n        \"db_url\" => cfg.field_1 = Some(value),\n        \"log_level\" => cfg.field_2 = Some(value),\n        _ => {}\n",
    );
    s.advance(8_000);
    run(&mut s, "cargo test -p config", "Run tests", &tests(&with(&[1, 3]), 9), 101, 22_000);
    // 5: the tests do not build.
    s.advance(20_000).text("测试里的期望值也要跟着改。");
    s.edit("tests/config.rs", 6, 6).advance(8_000);
    run(
        &mut s,
        "cargo test -p config",
        "Run tests",
        "   Compiling shop-config v0.4.0\nerror[E0308]: mismatched types\n  --> tests/config.rs:41:22\nerror: could not compile `shop-config` (test \"config\") due to 1 previous error\n",
        101,
        30_000,
    );
    // 6–8: green.
    s.advance(20_000).text("类型写错了，改回 u16。");
    let layers_v4 = s.edit_text(
        "src/config/layers.rs",
        &layers_v3,
        "pub const MAX_PORT: u32 = 65535;\n",
        "pub const MAX_PORT: u16 = 65535;\n",
    );
    s.advance(6_000);
    run(&mut s, "cargo test -p config", "Run tests", &tests(&with(&[]), 9), 0, 40_000);
    s.advance(15_000).text("再跑一遍 clippy。");
    s.edit_text(
        "src/config/layers.rs",
        &layers_v4,
        "        if let Some(v) = value.as_str() {\n",
        "        if let Some(v) = value.as_str().map(str::to_string) {\n",
    );
    s.edit_text("src/config/mod.rs", &mod_v2, "use std::{env, fs, path::Path};\n", "use std::{env, path::Path};\n");
    s.advance(5_000);
    run(&mut s, "cargo clippy -p config", "Lint", "    Finished `dev` profile in 3.1s\n", 0, 55_000);
    s.advance(10_000);
    run(&mut s, "cargo test --all", "Run all tests", &tests(&with(&[]), 47), 0, 40_000);
    s.advance(10_000).text("改好了：新增 layers.rs，三层按 默认值 → 文件 → 环境变量 合并；52 项测试全过。");
    // Away for 35 minutes, then a correction.
    s.advance(35 * 60_000);
    s.prompt("不对，环境变量前缀是 SHOP_，不是 APP_");
    s.advance(15_000).agent("Find env var reads", "b7c1d2e3", "6 places read APP_ variables.");
    s.advance(20_000).edit("src/config/env.rs", 6, 6).edit("src/main.rs", 2, 2);
    s.advance(10_000).cargo_test(14, 0);
    s.text("前缀改好了，测试通过。");
    s.advance(90_000);
    s.prompt("README 里的配置说明也更新一下");
    s.advance(60_000).read("README.md", 80);
    s.advance(90_000).edit("README.md", 14, 3);
    s.advance(30_000).text("README 已更新。");
    s.cost(1.84);
    // The subagent of turn 3 (design/v4 B1 states: 在子代理里面), inside its call's 20 s.
    let mut a = Session::subagent(id, "/work/shop-api", sub_at + 500);
    a.prompt("找出所有读环境变量的地方，列出文件和行号");
    a.advance(1_500).grep("env::var", 6).read("src/env.rs", 40).read("src/main.rs", 60);
    a.read("src/config/mod.rs", 57).grep("APP_", 6).read("tests/config.rs", 60);
    a.bash("rg -n 'env::var' src", "List env reads", "src/env.rs:12\nsrc/main.rs:8\n", 0);
    a.text("6 places read APP_ variables: src/main.rs, src/config/mod.rs, …");
    vec![
        Fixture { path: "strip.jsonl".into(), body: s.finish() },
        Fixture { path: "strip/subagents/agent-c9d8e7f6.jsonl".into(), body: a.finish() },
    ]
}

/// The other sessions of the design/v4 B1 states board: one that went back and sent a prompt
/// again (回头重来), and one with a single turn.
pub fn strip_states() -> Vec<Fixture> {
    // 回头重来: turns 2 and 3 are left; turn 4 is sent again from where turn 2 was.
    let mut s = Session::new("0b0e0000-0000-4000-8000-000000000021", "/work/shop-api", START - 4 * 3_600_000);
    s.chain();
    s.title("给订单列表加分页").prompt("给订单列表加分页");
    s.advance(20_000).text("先看列表接口。");
    s.read("src/api/orders.rs", 140).advance(15_000).read("src/db/orders.rs", 90);
    s.advance(30_000).text("现在一次取全部订单。可以用 offset 或游标分页，你想要哪种？");
    let from = s.last_uuid().unwrap();
    s.advance(40_000).prompt("用 offset 分页就行");
    s.advance(20_000).edit("src/api/orders.rs", 18, 4).edit("src/db/orders.rs", 12, 3);
    s.advance(30_000).cargo_test(21, 2).advance(20_000).text("有两项失败：并发插入时翻页会重复。");
    s.advance(60_000).prompt("还是不行，测试一直挂");
    s.advance(30_000).edit("src/db/orders.rs", 6, 6).cargo_test(22, 1);
    s.advance(40_000).edit("src/db/orders.rs", 4, 2).cargo_test(22, 1);
    s.advance(20_000).text("offset 在并发写入时总会漏或重复，换游标更稳。");
    s.advance(90_000).prompt_from(&from, "换成游标分页，按 created_at 排");
    s.advance(25_000).edit("src/api/orders.rs", 22, 4).edit("src/db/orders.rs", 30, 3);
    s.advance(20_000).cargo_test(24, 0).advance(15_000).text("改成按 (created_at, id) 的游标，测试全过。");
    s.advance(60_000).prompt("把 README 的接口说明也更新一下");
    s.advance(30_000).read("README.md", 80).edit("README.md", 12, 4).text("README 已更新。");
    let rewind = s.finish();

    // One turn, many rounds: the strip is that turn across the row.
    let mut c =
        Session::new("0b0e0000-0000-4000-8000-000000000022", "/work/shop-api", START - 8 * 3_600_000 - 1_800_000);
    c.title("把 CI 里的 clippy 警告全修掉").prompt("把 CI 里的 clippy 警告全修掉");
    c.advance(10_000).bash(
        "cargo clippy --all-targets -- -D warnings",
        "Run clippy",
        "error: 14 warnings emitted\n",
        101,
    );
    for (i, f) in ["src/api.rs", "src/db.rs", "src/config.rs", "src/main.rs", "src/cli.rs", "src/log.rs", "src/util.rs"]
        .iter()
        .enumerate()
    {
        c.advance(15_000).text(&format!("修 {f} 里的警告。"));
        c.read(f, 80).advance(20_000).edit(f, 3 + i, 3 + i);
        let left = if i == 2 || i == 5 { 1 } else { 0 };
        let exit = if left > 0 { 101 } else { 0 };
        c.advance(10_000).bash(
            "cargo clippy --all-targets -- -D warnings",
            "Run clippy",
            if left > 0 { "error: 1 warning emitted\n" } else { "Finished `dev` profile\n" },
            exit,
        );
    }
    c.advance(10_000).text("clippy 现在没有警告了。");
    vec![
        Fixture { path: "rewind.jsonl".into(), body: rewind },
        Fixture { path: "single.jsonl".into(), body: c.finish() },
    ]
}

pub fn all(seed: u64) -> Vec<Fixture> {
    let mut v = basic();
    v.extend(rounds());
    v.extend(subagent());
    v.extend(messy());
    v.extend(changes());
    v.extend(big(seed));
    v
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Write fixtures under `dir` and return `SHA256SUMS` text.
pub fn write_all(dir: &Path, fixtures: &[Fixture]) -> io::Result<String> {
    let mut sums = String::new();
    for f in fixtures {
        let p = dir.join(&f.path);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&p, &f.body)?;
        sums.push_str(&format!("{}  {}\n", sha256_hex(f.body.as_bytes()), f.path.display()));
    }
    Ok(sums)
}

/// Synthetic dataset rows in the shapes of the presets (05 M3-1), for tests and screenshots:
/// (preset, rows). Made up; only the column names follow the real datasets.
pub fn dataset_rows() -> Vec<(&'static str, Vec<Value>)> {
    let msg = |role: &str, content: &str| json!({"role": role, "content": content});
    let call = |id: &str, name: &str, args: Value| json!({"role": "assistant", "content": "", "tool_calls": [{"id": id, "type": "function", "function": {"name": name, "arguments": args.to_string()}}]});
    let out = |id: &str, text: &str| json!({"role": "tool", "tool_call_id": id, "content": text});
    // OpenHands-style runs: resolved, not resolved, not evaluated.
    let swe_gym = |task: &str, resolved: Value| {
        json!({"instance_id": task, "run_id": "run-1", "resolved": resolved,
            "messages": [
                msg("system", "You are a coding agent."),
                msg("user", &format!("Fix issue {task}: durations with hours are rejected.")),
                call("c1", "str_replace_editor", json!({"command": "view", "path": "/repo/src/dur.rs"})),
                out("c1", "fn parse_dur(s: &str) -> Option<u64> {\n    s.strip_suffix('m')?.parse().ok()\n}"),
                call("c2", "str_replace_editor", json!({"command": "str_replace", "path": "/repo/src/dur.rs",
                    "old_str": "s.strip_suffix('m')?.parse().ok()", "new_str": "split_units(s)"})),
                out("c2", "The file /repo/src/dur.rs has been edited."),
                call("c3", "execute_bash", json!({"command": "cargo test dur"})),
                out("c3", "test dur::hours ... ok\n[Command finished with exit code 0]"),
                msg("assistant", "Durations with hours parse now."),
            ],
            "tools": [], "test_result": {"git_patch": "--- a/src/dur.rs\n+++ b/src/dur.rs\n", "test_output": "1 passed", "report": {}}})
    };
    // CodeScout-style rollouts: two tasks, two rollouts each, rewards in parts.
    let rollout = |task: &str, n: i64, f: f64, m: f64, e: f64| {
        let part = |t: &str| json!([{"type": "text", "text": t}]);
        json!({"instance_id": task, "step": 1, "rollout_number": n,
            "reward_dict": {"multilevel_localization_f1_reward": (f + m + e) / 3.0, "file_reward": f, "module_reward": m, "entity_reward": e, "multiturn_reward": 0.0},
            "chat_messages": {"messages": [
                {"role": "system", "content": part("Find where the bug is.")},
                {"role": "user", "content": part(&format!("Task {task}: the list endpoint is slow."))},
                {"role": "assistant", "content": null, "tool_calls": [{"id": "t1", "type": "function", "function": {"name": "terminal", "arguments": "{\"command\": \"rg -n 'fn list' src\"}"}}]},
                {"role": "tool", "tool_call_id": "t1", "content": part("src/api/list.rs:12: fn list(")},
                {"role": "assistant", "content": null, "tool_calls": [{"id": "t2", "type": "function", "function": {"name": "localization_finish", "arguments": "{\"files\": [\"src/api/list.rs\"]}"}}]},
                {"role": "tool", "tool_call_id": "t2", "content": part("recorded")},
            ], "tools": []}})
    };
    // A SWE-rebench-style row: the event list in a JSON string.
    let events = json!({"events": [
        {"seq": 0, "type": "prompt", "messages": [{"role": "user", "content": "Make the importer resumable.", "status": "ok"}]},
        {"seq": 1, "type": "assistant_message", "content": "Looking at the importer."},
        {"seq": 2, "type": "tool_call", "tool": "Bash", "tool_call_id": "b1", "input": {"command": "cargo test import", "description": "Run import tests"}},
        {"seq": 3, "type": "tool_result", "tool_call_id": "b1", "status": "error", "content": "1 failed"},
        {"seq": 4, "type": "tool_call", "tool": "Edit", "tool_call_id": "b2", "input": {"file_path": "/repo/src/import.rs", "old_string": "a", "new_string": "b"}},
        {"seq": 5, "type": "tool_result", "tool_call_id": "b2", "status": "success", "content": "ok"},
        {"seq": 6, "type": "final_message", "content": "The importer resumes from its checkpoint."},
    ]});
    let rebench = json!({"trajectory_id": "tr-1", "instance_id": "demo__importer-7", "scaffold": "claude-code", "model": "model-a",
        "resolved": 1, "exit_status": "submitted", "model_patch": "--- a\n+++ b\n", "trajectory": events.to_string()});
    // SWE-agent-style: actions in the text, outputs as the next user message.
    let sweagent = json!({"instance_id": "demo__cli-3", "model_name": "model-b", "target": false, "exit_status": "submitted (exit_cost)",
    "generated_patch": "", "eval_logs": "FAILED",
    "trajectory": [
        {"role": "system", "text": "You are an autonomous programmer."},
        {"role": "user", "text": "The --verbose flag is ignored."},
        {"role": "ai", "text": "Let me find the flag.\n```\ngrep -rn verbose src\n```"},
        {"role": "user", "text": "src/cli.rs:40: verbose: bool,"},
        {"role": "ai", "text": "I think that is it.\n```\nsubmit\n```"},
    ]});
    // OpenR1-style: one problem, three answers: right, wrong, not checked.
    let math = json!({"uuid": "p-1", "problem": "What is 6 × 7?", "generations": ["42", "48", "forty-two"],
        "correctness_math_verify": [true, false, null]});
    vec![
        (
            "SWE-Gym/OpenHands-Sampled-Trajectories",
            vec![
                swe_gym("demo__dur-1", json!(true)),
                swe_gym("demo__dur-2", json!(false)),
                swe_gym("demo__dur-3", Value::Null),
            ],
        ),
        (
            "OpenHands/CodeScout_Training_Rollouts",
            vec![
                rollout("demo__list-1", 0, 1.0, 1.0, 1.0),
                rollout("demo__list-1", 1, 1.0, 0.5, 0.0),
                rollout("demo__list-2", 0, 0.0, 0.0, 0.0),
                rollout("demo__list-2", 1, 0.0, 0.0, 0.0),
            ],
        ),
        ("nebius/SWE-rebench-leaderboard-trajectories", vec![rebench]),
        ("nebius/SWE-agent-trajectories", vec![sweagent]),
        ("open-r1/OpenR1-Math-220k", vec![math]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(iso(START), "2026-12-12T10:00:00.000Z");
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(951_782_400_123), "2000-02-29T00:00:00.123Z");
    }

    #[test]
    fn same_seed_same_bytes() {
        let a = all(1);
        let b = all(1);
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.body, y.body);
        }
        assert_ne!(big(1)[0].body, big(2)[0].body);
    }

    #[test]
    fn big_has_6000_calls() {
        let body = &big(1)[0].body;
        assert_eq!(body.matches(r#""type":"tool_use""#).count(), 6000);
    }
}
