//! pi sessions: `~/.pi/agent/sessions/--<path>--/<time>_<id>.jsonl`.
//!
//! Written from pi's own docs (`docs/session-format.md`, `docs/message-types.md`) and
//! `SessionManager` in `@earendil-works/pi-coding-agent` 1.8.0; the fixtures in `fixtures/pi`
//! were written by that `SessionManager`. Not checked against a real pi session yet: there is
//! none on this machine.
//!
//! A v2/v3 file is a tree: every entry but the header has `id` and `parentId`, and going back
//! with `/tree` starts a new child of an earlier entry. pi's current position is the last entry
//! in the file; the route shown is the path from it back to the root, in file order. Entries on
//! other routes are counted (`IngestCounts::sidechain`) but not shown; each place where the
//! route left others behind gets one [`EventKind::Branch`] note, carrying the `branch_summary`
//! when pi wrote one. Their tokens and cost still count: pi counts them too.
//!
//! Mapping:
//! - `message` user: a prompt. assistant: one model call; its text, thinking and tool calls
//!   are events, `stopReason: "aborted"` adds an interrupt. toolResult: the result of its call;
//!   its own `usage` (a tool that called a model) is side usage of that call.
//!   bashExecution (`!cmd` typed by the user): a local command. system, custom, hookMessage:
//!   not shown.
//! - `compaction`: a compaction note; the entries it summarised stay shown (they are history).
//! - `model_change`, `thinking_level_change`, `label`, `session_info` (the title), `custom`,
//!   `custom_message`, `context_edit`, `usage`: not shown. `usage` and the summaries' own
//!   `usage` add to the session's tokens and cost.
//! - A v1 file (no ids) is one straight line.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tscope_model::{
    BrokenReason, Event, EventKind, Fidelity, Harness, IngestCounts, Millis, ModelCall, SideUsage, Span, ToolCall,
    ToolKind, ToolResult, Trajectory, TurnOrigin, Usage,
};

use crate::util::{cut_chars, head_lines, parse_iso_millis, replaced_counts, tail_lines};

/// Session files under a pi home (`~/.pi`), its `agent/sessions` directory, or one project
/// directory in it; sorted.
pub fn discover(root: &Path) -> Vec<PathBuf> {
    let sessions = [root.join("agent/sessions"), root.join("sessions")];
    let base = sessions.iter().find(|p| p.is_dir()).cloned().unwrap_or_else(|| root.to_path_buf());
    let mut out = Vec::new();
    let mut look = |dir: &Path| {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "jsonl") && p.is_file() {
                out.push(p);
            }
        }
    };
    look(&base);
    for e in fs::read_dir(&base).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            look(&e.path());
        }
    }
    out.sort();
    out
}

/// Whether these bytes start like a pi session: the first line is the `session` header.
pub fn sniff(bytes: &[u8]) -> bool {
    let first = bytes.split(|&b| b == b'\n').next().unwrap_or_default();
    serde_json::from_slice::<Value>(first)
        .is_ok_and(|v| v.get("type").and_then(Value::as_str) == Some("session") && v.get("id").is_some())
}

/// Whether a file is a pi session: `.jsonl` whose first line is the `session` header.
pub fn is_session(path: &Path) -> bool {
    use std::io::Read;
    if path.extension().is_none_or(|x| x != "jsonl") {
        return false;
    }
    let mut head = Vec::new();
    let read = fs::File::open(path).and_then(|f| f.take(64 * 1024).read_to_end(&mut head));
    read.is_ok() && sniff(&head)
}

pub fn read_file(path: &Path) -> io::Result<Trajectory> {
    let bytes = fs::read(path)?;
    Ok(parse(path, &bytes))
}

/// The session id in a pi file name, `<time>_<id>.jsonl`: how a fork's header names its parent.
pub fn id_from_path(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = name.strip_suffix(".jsonl").unwrap_or(name);
    stem.rsplit_once('_').map_or(stem, |(_, id)| id).to_string()
}

enum Line {
    Record(Value),
    Broken(BrokenReason),
}

pub fn parse(path: &Path, bytes: &[u8]) -> Trajectory {
    let mut lines: Vec<(Span, bool, Line)> = Vec::new();
    let (mut offset, mut line_no) = (0usize, 0u32);
    while offset < bytes.len() {
        line_no += 1;
        let (end, has_newline) = match bytes[offset..].iter().position(|&c| c == b'\n') {
            Some(i) => (offset + i, true),
            None => (bytes.len(), false),
        };
        let line = &bytes[offset..end];
        let len = line.iter().rposition(|c| !c.is_ascii_whitespace()).map_or(0, |i| i + 1);
        if len > 0 {
            let span = Span { line: line_no, offset: offset as u64, len: len as u32 };
            let parsed = if std::str::from_utf8(&line[..len]).is_err() {
                Line::Broken(BrokenReason::InvalidUtf8)
            } else {
                match serde_json::from_slice(&line[..len]) {
                    Ok(v @ Value::Object(_)) => Line::Record(v),
                    _ => Line::Broken(if has_newline { BrokenReason::InvalidJson } else { BrokenReason::Unfinished }),
                }
            };
            lines.push((span, has_newline, parsed));
        }
        offset = end + 1;
    }

    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let mut b = Builder::new(path, id_from_path(name));
    let route = Route::of(&lines);
    for (i, (span, _, line)) in lines.iter().enumerate() {
        b.t.counts.lines += 1;
        let r = match line {
            Line::Broken(reason) => {
                b.t.counts.broken += 1;
                b.t.fidelity.broken_lines += 1;
                b.push(None, *span, EventKind::Broken { reason: *reason });
                continue;
            }
            Line::Record(r) => r,
        };
        b.t.counts.records += 1;
        b.spend(r);
        if !route.shown(i) {
            b.t.counts.sidechain += 1;
            continue;
        }
        let ts = r.get("timestamp").and_then(Value::as_str).and_then(parse_iso_millis);
        let left = route.left_before(i);
        let is_summary = r.get("type").and_then(Value::as_str) == Some("branch_summary");
        if left > 0 && !is_summary {
            b.push(ts, *span, EventKind::Branch { summary: None, left });
        }
        let before = b.t.events.len();
        match b.record(r, ts, *span, left) {
            Counted::Unknown => b.t.counts.unknown += 1,
            Counted::Shown if b.t.events.len() > before => b.t.counts.shown += 1,
            Counted::Shown | Counted::Meta => b.t.counts.meta += 1,
        }
    }
    b.t
}

/// Which lines are on the route shown, and how many records each point of it left behind.
struct Route {
    /// `None`: every line is shown (a v1 file, or no ids at all).
    shown: Option<HashSet<usize>>,
    /// Line index of a shown entry → records on other routes that start right before it.
    left: HashMap<usize, u32>,
}

impl Route {
    fn of(lines: &[(Span, bool, Line)]) -> Self {
        let record = |i: usize| match &lines[i].2 {
            Line::Record(r) => Some(r),
            Line::Broken(_) => None,
        };
        let str_of = |r: &Value, k: &str| r.get(k).and_then(Value::as_str).map(str::to_string);
        let version = (0..lines.len())
            .filter_map(record)
            .find(|r| str_of(r, "type").as_deref() == Some("session"))
            .and_then(|h| h.get("version").and_then(Value::as_u64))
            .unwrap_or(1);
        // Entries with an id: id → line, and line → parent id.
        let mut by_id: HashMap<String, usize> = HashMap::new();
        let mut parent: HashMap<usize, Option<String>> = HashMap::new();
        let mut leaf = None;
        for i in 0..lines.len() {
            let Some(r) = record(i) else { continue };
            if str_of(r, "type").as_deref() == Some("session") {
                continue;
            }
            if let Some(id) = str_of(r, "id") {
                by_id.insert(id, i);
                parent.insert(i, str_of(r, "parentId"));
                leaf = Some(i);
            }
        }
        if version < 2 || leaf.is_none() {
            return Route { shown: None, left: HashMap::new() };
        }
        let up = |i: usize| parent.get(&i).cloned().flatten().and_then(|p| by_id.get(&p).copied());
        let mut on: HashSet<usize> = HashSet::new();
        let mut at = leaf;
        while let Some(i) = at {
            if !on.insert(i) {
                break; // a loop: stop rather than spin
            }
            at = up(i);
        }
        // Each entry off the route belongs to the point where its branch left the route: the
        // first ancestor on the route (none: another root). The note goes on the route's next
        // entry after that point.
        let mut next_on: HashMap<Option<usize>, usize> = HashMap::new();
        for &i in &on {
            let from = up(i);
            next_on.entry(from).and_modify(|n| *n = (*n).min(i)).or_insert(i);
        }
        let mut left: HashMap<usize, u32> = HashMap::new();
        for &i in parent.keys() {
            if on.contains(&i) {
                continue;
            }
            let mut a = up(i);
            let mut seen = 0;
            while let Some(x) = a
                && !on.contains(&x)
                && seen < parent.len()
            {
                a = up(x);
                seen += 1;
            }
            let from = a.filter(|x| on.contains(x));
            if let Some(&n) = next_on.get(&from) {
                *left.entry(n).or_default() += 1;
            }
        }
        // Entries without an id (none in files pi writes) and the header are shown.
        let shown = (0..lines.len()).filter(|i| on.contains(i) || !parent.contains_key(i)).collect();
        Route { shown: Some(shown), left }
    }

    fn shown(&self, i: usize) -> bool {
        self.shown.as_ref().is_none_or(|s| s.contains(&i))
    }

    fn left_before(&self, i: usize) -> u32 {
        self.left.get(&i).copied().unwrap_or(0)
    }
}

enum Counted {
    Shown,
    Meta,
    Unknown,
}

struct Builder {
    t: Trajectory,
    /// A fork's header time: entries written before it were copied from the parent.
    forked_at: Option<Millis>,
    /// Tool calls waiting for their result: call id → seq.
    calls: HashMap<String, u32>,
}

impl Builder {
    fn new(path: &Path, id: String) -> Self {
        Builder {
            t: Trajectory {
                id,
                harness: Harness::Pi,
                path: path.display().to_string(),
                title: None,
                parent_id: None,
                cwd: None,
                git_branch: None,
                model: None,
                started: None,
                ended: None,
                cost_usd: None,
                cost_inherited_usd: None,
                eval: None,
                usage: Usage::default(),
                model_calls: Vec::new(),
                events: Vec::new(),
                subagents: Vec::new(),
                fidelity: Fidelity::default(),
                counts: IngestCounts::default(),
                first_seq: 0,
                first_group: 0,
                continues_call: false,
                earlier_calls: Vec::new(),
            },
            calls: HashMap::new(),
            forked_at: None,
        }
    }

    fn push(&mut self, ts: Option<Millis>, span: Span, kind: EventKind) -> u32 {
        self.push_in(ts, span, kind, None)
    }

    fn push_in(&mut self, ts: Option<Millis>, span: Span, kind: EventKind, call_group: Option<u32>) -> u32 {
        let seq = self.t.events.len() as u32;
        if let Some(ts) = ts {
            self.t.started = Some(self.t.started.map_or(ts, |s| s.min(ts)));
            self.t.ended = Some(self.t.ended.map_or(ts, |e| e.max(ts)));
        }
        self.t.events.push(Event { seq, ts, span, kind, call_group });
        seq
    }

    /// Tokens and cost pi counts for the session, on any route: model answers, summaries,
    /// `usage` entries and tools that called a model.
    fn spend(&mut self, r: &Value) {
        let ts = r.get("timestamp").and_then(Value::as_str).and_then(parse_iso_millis);
        let copied = self.forked_at.zip(ts).is_some_and(|(f, t)| t < f);
        let main = match r.get("type").and_then(Value::as_str) {
            Some("message") => {
                let m = r.get("message").unwrap_or(&Value::Null);
                match m.get("role").and_then(Value::as_str) {
                    Some("assistant") => m.get("usage"),
                    Some("toolResult") => {
                        // Not the session's main usage; only its cost.
                        self.add_cost(m.get("usage"), copied);
                        None
                    }
                    _ => None,
                }
            }
            Some("compaction" | "branch_summary" | "usage") => r.get("usage"),
            _ => None,
        };
        if let Some(u) = main {
            self.t.usage.add(&usage(u));
            self.add_cost(Some(u), copied);
        }
    }

    fn add_cost(&mut self, u: Option<&Value>, copied: bool) {
        if let Some(c) = u.and_then(|u| u.pointer("/cost/total")).and_then(Value::as_f64) {
            self.t.cost_usd = Some(self.t.cost_usd.unwrap_or(0.0) + c);
            if copied {
                self.t.cost_inherited_usd = Some(self.t.cost_inherited_usd.unwrap_or(0.0) + c);
            }
        }
    }

    fn record(&mut self, r: &Value, ts: Option<Millis>, span: Span, left: u32) -> Counted {
        let ty = r.get("type").and_then(Value::as_str).unwrap_or("");
        let s = |k: &str| r.get(k).and_then(Value::as_str).map(str::to_string);
        match ty {
            "session" => {
                if let Some(id) = s("id") {
                    self.t.id = id;
                }
                self.t.cwd = s("cwd");
                self.t.parent_id = s("parentSession").map(|p| id_from_path(&p));
                self.forked_at = ts.filter(|_| self.t.parent_id.is_some());
                if let Some(ts) = ts {
                    self.t.started = Some(self.t.started.map_or(ts, |s| s.min(ts)));
                }
                Counted::Meta
            }
            "message" => self.message(r.get("message").unwrap_or(&Value::Null), ts, span),
            "compaction" => {
                let trigger =
                    r.get("fromHook").and_then(Value::as_bool).filter(|&h| h).map(|_| "extension".to_string());
                let pre_tokens = r.get("tokensBefore").and_then(Value::as_u64);
                self.push(ts, span, EventKind::Compaction { trigger, pre_tokens });
                Counted::Shown
            }
            "branch_summary" => {
                self.push(ts, span, EventKind::Branch { summary: s("summary"), left });
                Counted::Shown
            }
            "session_info" => {
                if let Some(name) = s("name").filter(|n| !n.trim().is_empty()) {
                    self.t.title = Some(name);
                }
                Counted::Meta
            }
            "model_change"
            | "thinking_level_change"
            | "label"
            | "custom"
            | "custom_message"
            | "context_edit"
            | "usage" => Counted::Meta,
            other => {
                self.t.fidelity.unknown_records += 1;
                self.push(ts, span, EventKind::Unknown { record_type: other.to_string() });
                Counted::Unknown
            }
        }
    }

    fn message(&mut self, m: &Value, ts: Option<Millis>, span: Span) -> Counted {
        let role = m.get("role").and_then(Value::as_str).unwrap_or("");
        match role {
            "user" => {
                let text = content_text(m.get("content"));
                self.push(ts, span, EventKind::Prompt { origin: TurnOrigin::Human, text });
                Counted::Shown
            }
            "assistant" => self.assistant(m, ts, span),
            "toolResult" => {
                let id = m.get("toolCallId").and_then(Value::as_str).unwrap_or_default();
                let Some(call_seq) = self.calls.remove(id) else { return Counted::Meta };
                let text = content_text(m.get("content"));
                let result = ToolResult {
                    ts,
                    span,
                    is_error: m.get("isError").and_then(Value::as_bool).unwrap_or(false),
                    guessed: false,
                    exit_code: None,
                    interrupted: false,
                    len: text.len() as u32,
                    head: head_lines(&text, 6, 600),
                    tail: if text.lines().count() > 6 { tail_lines(&text, 6, 600) } else { String::new() },
                    agent_id: None,
                };
                let call = &mut self.t.events[call_seq as usize];
                let group = call.call_group;
                if let EventKind::ToolCall(c) = &mut call.kind {
                    c.result = Some(result);
                }
                if let (Some(g), Some(u)) = (group, m.get("usage")) {
                    self.t.model_calls[g as usize].side.push(SideUsage {
                        kind: "tool".into(),
                        model: None,
                        usage: usage(u),
                    });
                }
                self.push(ts, span, EventKind::ToolResult { call_seq });
                Counted::Shown
            }
            "bashExecution" => {
                let command = m.get("command").and_then(Value::as_str).unwrap_or_default();
                let output = m.get("output").and_then(Value::as_str).unwrap_or_default();
                let text = if output.is_empty() { format!("!{command}") } else { format!("!{command}\n{output}") };
                self.push(ts, span, EventKind::LocalCommand { text });
                Counted::Shown
            }
            "system" | "custom" | "hookMessage" | "branchSummary" | "compactionSummary" => Counted::Meta,
            other => {
                self.t.fidelity.unknown_records += 1;
                self.push(ts, span, EventKind::Unknown { record_type: format!("message/{other}") });
                Counted::Unknown
            }
        }
    }

    fn assistant(&mut self, m: &Value, ts: Option<Millis>, span: Span) -> Counted {
        let model = m.get("model").and_then(Value::as_str).map(str::to_string);
        if let Some(model) = &model {
            self.t.model.get_or_insert_with(|| model.clone());
        }
        let g = self.t.model_calls.len() as u32;
        let mut events = 0;
        for block in m.get("content").and_then(Value::as_array).into_iter().flatten() {
            let kind = match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    let text = block.get("text").and_then(Value::as_str).unwrap_or_default();
                    if text.trim().is_empty() {
                        continue;
                    }
                    EventKind::AgentText { text: text.to_string() }
                }
                Some("thinking") => {
                    let text = block.get("thinking").and_then(Value::as_str).unwrap_or_default().to_string();
                    let signature_len =
                        block.get("thinkingSignature").and_then(Value::as_str).map_or(0, |s| s.len() as u32);
                    if text.trim().is_empty() {
                        self.t.fidelity.thinking_without_text += 1;
                    }
                    EventKind::Thinking { text, signature_len }
                }
                Some("toolCall") => EventKind::ToolCall(tool_call(block)),
                _ => continue,
            };
            let id = match &kind {
                EventKind::ToolCall(c) => Some(c.id.clone()),
                _ => None,
            };
            let seq = self.push_in(ts, span, kind, Some(g));
            if let Some(id) = id {
                self.calls.insert(id, seq);
            }
            events += 1;
        }
        if events > 0 {
            self.t.model_calls.push(ModelCall {
                message_id: m.get("responseId").and_then(Value::as_str).map(str::to_string),
                model,
                records: 1,
                usage: m.get("usage").map(usage).unwrap_or_default(),
                side: Vec::new(),
            });
        }
        if m.get("stopReason").and_then(Value::as_str) == Some("aborted") {
            self.push(ts, span, EventKind::Interrupt);
        }
        Counted::Shown
    }
}

fn usage(u: &Value) -> Usage {
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    // pi already reports input without the cached part, for every provider.
    Usage { input: n("input"), output: n("output"), cache_read: n("cacheRead"), cache_write: n("cacheWrite") }
}

/// A string, or text blocks joined; images are named, not shown.
fn content_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|b| match b.get("type").and_then(Value::as_str) {
                Some("text") => b.get("text").and_then(Value::as_str).map(str::to_string),
                Some("image") => Some("[图片]".to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn tool_kind(name: &str) -> ToolKind {
    match name {
        "read" => ToolKind::Read,
        "grep" | "find" | "ls" => ToolKind::Search,
        "edit" => ToolKind::Edit,
        "write" => ToolKind::Write,
        "bash" => ToolKind::Shell,
        _ => ToolKind::Other,
    }
}

/// pi's built-in tools: `read {path}`, `bash {command}`, `edit {path, oldText, newText}` (or
/// `edits: [{oldText, newText}]`), `write {path, content}`, `grep`/`find`/`ls {pattern, path}`.
fn tool_call(block: &Value) -> ToolCall {
    let name = block.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let args = block.get("arguments").cloned().unwrap_or(Value::Null);
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_string);
    let lines = |t: &str| if t.is_empty() { 0 } else { t.lines().count() as u32 };
    let kind = tool_kind(&name);
    let (lines_added, lines_removed) = match name.as_str() {
        "edit" => {
            let pairs: Vec<(String, String)> = match args.get("edits").and_then(Value::as_array) {
                Some(edits) => edits
                    .iter()
                    .map(|e| {
                        let g = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                        (g("oldText"), g("newText"))
                    })
                    .collect(),
                None => s("oldText").zip(s("newText")).into_iter().collect(),
            };
            if pairs.is_empty() {
                (None, None)
            } else {
                let (a, r) = pairs.iter().fold((0, 0), |(a, r), (o, n)| {
                    let (x, y) = replaced_counts(o, n);
                    (a + x, r + y)
                });
                (Some(a), Some(r))
            }
        }
        "write" => (s("content").map(|t| lines(&t)), Some(0)),
        _ => (None, None),
    };
    ToolCall {
        id: block.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),
        kind,
        command: s("command"),
        description: s("description").map(|d| cut_chars(&d, 200)),
        path: s("path").or_else(|| s("file_path")),
        pattern: s("pattern"),
        lines_added,
        lines_removed,
        more_files: Vec::new(),
        result: None,
        name,
    }
}
