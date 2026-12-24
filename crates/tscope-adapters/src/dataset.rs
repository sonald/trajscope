//! Dataset trajectories (05 M3-1), read from the normalised file `hf` writes for each one: one
//! JSON object per line, so every event has a span in a local file and the reader's detail,
//! 原文 page and search read it back like any session.
//!
//! ```text
//! {"type":"trajectory","version":1,"id":…,"dataset":…,"row":0,"sample":null,"task_id":…,
//!  "group":…,"train_step":…,"model":…,"reward":1.0,"reward_parts":{…},"pass_at":1.0,
//!  "resolved":true,"exit_status":…,"infra":true,"title":…}
//! {"type":"system","text":…}
//! {"type":"user","text":…}
//! {"type":"assistant","text":…}
//! {"type":"thinking","text":…}
//! {"type":"tool_call","id":…,"name":…,"input":{…}}
//! {"type":"tool_result","id":…,"output":…,"is_error":false}
//! {"type":"evaluation","patch":…,"log":…}
//! ```
//!
//! A tool's kind comes from its name and input: shell tools (`bash`, `execute_bash`,
//! `terminal`, a text action's `command`), OpenHands' `str_replace_editor` by its `command`
//! (`view` reads, `create` writes, `str_replace` / `insert` / `undo_edit` edit).

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use tscope_model::{
    BrokenReason, Eval, Event, EventKind, Fidelity, Harness, IngestCounts, Span, ToolCall, ToolKind, ToolResult,
    Trajectory, TurnOrigin, Usage,
};

use crate::util::{cut_chars, head_lines, replaced_counts, tail_lines};

/// "Exit code 1", "[Command finished with exit code 1]", "exit_code=1".
static EXIT_CODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)exit[ _]code[ =:]*(-?\d+)").expect("a valid pattern"));

pub fn read_file(path: &Path) -> std::io::Result<Trajectory> {
    Ok(parse(path, &std::fs::read(path)?))
}

/// Whether the bytes start like a normalised dataset file.
pub fn sniff(head: &[u8]) -> bool {
    let first = head.split(|b| *b == b'\n').next().unwrap_or_default();
    serde_json::from_slice::<Value>(first)
        .ok()
        .is_some_and(|v| v.get("type").and_then(Value::as_str) == Some("trajectory") && v.get("dataset").is_some())
}

pub fn parse(path: &Path, bytes: &[u8]) -> Trajectory {
    let mut t = Trajectory {
        id: path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string(),
        harness: Harness::Dataset,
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
    };
    let mut calls: HashMap<String, u32> = HashMap::new();
    let (mut offset, mut line_no) = (0usize, 0u32);
    while offset < bytes.len() {
        line_no += 1;
        let end = bytes[offset..].iter().position(|&c| c == b'\n').map_or(bytes.len(), |i| offset + i);
        let line = &bytes[offset..end];
        let len = line.iter().rposition(|c| !c.is_ascii_whitespace()).map_or(0, |i| i + 1);
        let span = Span { line: line_no, offset: offset as u64, len: len as u32 };
        offset = end + 1;
        if len == 0 {
            continue;
        }
        t.counts.lines += 1;
        let Ok(r @ Value::Object(_)) = serde_json::from_slice::<Value>(&line[..len]) else {
            t.counts.broken += 1;
            t.fidelity.broken_lines += 1;
            push(&mut t, span, EventKind::Broken { reason: BrokenReason::InvalidJson });
            continue;
        };
        t.counts.records += 1;
        let s = |k: &str| r.get(k).and_then(Value::as_str).map(str::to_string);
        let text = s("text").unwrap_or_default();
        match r.get("type").and_then(Value::as_str).unwrap_or_default() {
            "trajectory" => {
                t.counts.meta += 1;
                if let Some(id) = s("id") {
                    t.id = id;
                }
                t.model = s("model");
                t.title = s("title");
                t.eval = Some(eval_of(&r));
            }
            "system" | "evaluation" => {
                t.counts.meta += 1;
            }
            "user" => {
                t.counts.shown += 1;
                push(&mut t, span, EventKind::Prompt { origin: TurnOrigin::Human, text });
            }
            "assistant" => {
                t.counts.shown += 1;
                push(&mut t, span, EventKind::AgentText { text });
            }
            "thinking" => {
                t.counts.shown += 1;
                push(&mut t, span, EventKind::Thinking { text, signature_len: 0 });
            }
            "tool_call" => {
                t.counts.shown += 1;
                let id = s("id").unwrap_or_else(|| format!("call{line_no}"));
                let call = tool_call(&id, &s("name").unwrap_or_default(), r.get("input").unwrap_or(&Value::Null));
                let seq = push(&mut t, span, EventKind::ToolCall(call));
                calls.insert(id, seq);
            }
            "tool_result" => {
                let Some(call_seq) = s("id").and_then(|id| calls.remove(&id)) else {
                    // An output without its call: show it as text rather than lose it.
                    t.counts.shown += 1;
                    push(&mut t, span, EventKind::AgentText { text: s("output").unwrap_or_default() });
                    continue;
                };
                t.counts.shown += 1;
                let output = s("output").unwrap_or_default();
                let result = ToolResult {
                    ts: None,
                    span,
                    is_error: r.get("is_error").and_then(Value::as_bool).unwrap_or(false),
                    guessed: r.get("guessed").and_then(Value::as_bool).unwrap_or(false),
                    exit_code: EXIT_CODE.captures(&output).and_then(|c| c[1].parse().ok()),
                    interrupted: false,
                    len: output.len() as u32,
                    head: head_lines(&output, 6, 600),
                    tail: if output.lines().count() > 6 { tail_lines(&output, 6, 600) } else { String::new() },
                    agent_id: None,
                };
                if let Some(Event { kind: EventKind::ToolCall(c), .. }) = t.events.get_mut(call_seq as usize) {
                    c.result = Some(result);
                }
                push(&mut t, span, EventKind::ToolResult { call_seq });
            }
            other => {
                t.counts.unknown += 1;
                t.fidelity.unknown_records += 1;
                push(&mut t, span, EventKind::Unknown { record_type: other.to_string() });
            }
        }
    }
    if t.title.is_none() {
        t.title = t.events.iter().find_map(|e| match &e.kind {
            EventKind::Prompt { text, .. } => Some(cut_chars(text.lines().next().unwrap_or_default(), 80)),
            _ => None,
        });
    }
    t
}

fn push(t: &mut Trajectory, span: Span, kind: EventKind) -> u32 {
    let seq = t.events.len() as u32;
    t.events.push(Event { seq, ts: None, span, kind, call_group: None });
    seq
}

fn eval_of(r: &Value) -> Eval {
    let s = |k: &str| r.get(k).and_then(Value::as_str).map(str::to_string);
    let mut parts: Vec<(String, f64)> = r
        .get("reward_parts")
        .and_then(Value::as_object)
        .map(|o| o.iter().filter_map(|(k, v)| v.as_f64().map(|x| (k.clone(), x))).collect())
        .unwrap_or_default();
    parts.sort_by(|a, b| a.0.cmp(&b.0));
    Eval {
        dataset: s("dataset").unwrap_or_default(),
        row: r.get("row").and_then(Value::as_u64).unwrap_or(0),
        sample: r.get("sample").and_then(Value::as_u64).map(|n| n as u32),
        task_id: s("task_id"),
        group: s("group"),
        train_step: r.get("train_step").and_then(Value::as_i64),
        reward: r.get("reward").and_then(Value::as_f64),
        reward_parts: parts,
        pass_at: r.get("pass_at").and_then(Value::as_f64),
        resolved: r.get("resolved").and_then(Value::as_bool),
        exit_status: s("exit_status"),
        infra: r.get("infra").and_then(Value::as_bool).unwrap_or(false),
        advantage: r.get("advantage").and_then(Value::as_f64),
        group_derived: r.get("group_derived").and_then(Value::as_bool).unwrap_or(false),
    }
}

/// A call's kind, command, path and line counts from its tool name and input.
pub fn tool_call(id: &str, name: &str, input: &Value) -> ToolCall {
    let s = |k: &str| input.get(k).and_then(Value::as_str).map(str::to_string);
    let lower = name.to_ascii_lowercase();
    let mut c = ToolCall {
        id: id.to_string(),
        name: name.to_string(),
        kind: ToolKind::Other,
        command: None,
        description: s("description").or_else(|| s("thought")).map(|d| cut_chars(&d, 200)),
        path: s("path").or_else(|| s("file_path")),
        pattern: s("pattern").or_else(|| s("query")),
        lines_added: None,
        lines_removed: None,
        more_files: Vec::new(),
        result: None,
    };
    let shell = s("command").or_else(|| s("cmd")).or_else(|| s("keystrokes"));
    if lower.contains("str_replace") || lower.contains("editor") {
        match s("command").as_deref() {
            Some("view") => c.kind = ToolKind::Read,
            Some("create") => {
                c.kind = ToolKind::Write;
                let text = s("file_text").unwrap_or_default();
                c.lines_added = Some(text.lines().count() as u32);
                c.lines_removed = Some(0);
            }
            Some("str_replace") => {
                c.kind = ToolKind::Edit;
                let (a, r) = replaced_counts(&s("old_str").unwrap_or_default(), &s("new_str").unwrap_or_default());
                (c.lines_added, c.lines_removed) = (Some(a), Some(r));
            }
            Some("insert") => {
                c.kind = ToolKind::Edit;
                c.lines_added = Some(s("new_str").unwrap_or_default().lines().count() as u32);
                c.lines_removed = Some(0);
            }
            Some(_) => c.kind = ToolKind::Edit,
            None => {}
        }
    } else if matches!(lower.as_str(), "bash" | "execute_bash" | "terminal" | "shell" | "command" | "run" | "exec")
        || (shell.is_some() && (lower.contains("bash") || lower.contains("shell") || lower.contains("terminal")))
    {
        c.kind = ToolKind::Shell;
        c.command = shell;
    } else if lower.contains("read") || lower == "view" || lower == "cat" {
        c.kind = ToolKind::Read;
    } else if lower.contains("grep") || lower.contains("search") || lower.contains("find") || lower == "ls" {
        c.kind = ToolKind::Search;
    } else if lower.contains("write") || lower.contains("create") {
        c.kind = ToolKind::Write;
    } else if lower.contains("edit") || lower.contains("replace") {
        c.kind = ToolKind::Edit;
    }
    c
}
