//! Data for the step detail pane (Read-step) and the 原文 page (Read-raw), read on demand
//! from the source file (05 M1-5).

use std::io;
use std::path::Path;

use serde_json::Value;
use tscope_model::{EventKind, Harness, Span, Trajectory};
use tscope_payload::record::{RawNode, read_at, record_tree, status_label};

/// Output longer than this is shown as head and tail only (03 §5.3).
pub const OUTPUT_HEAD_LINES: usize = 40;
pub const OUTPUT_TAIL_LINES: usize = 20;
/// "展开" shows this many more of the folded lines each time; outputs reach megabytes.
pub const OUTPUT_MORE_LINES: usize = 2000;

#[derive(Clone, Debug)]
pub struct StepDetail {
    pub name: String,
    pub command: Option<String>,
    /// The call's input as pretty JSON; a string input (a Codex exec script) as the text itself.
    pub input: String,
    pub input_is_string: bool,
    /// Head and tail of the output, and how many lines were left out between them.
    pub output_head: String,
    pub output_tail: String,
    pub output_hidden_lines: usize,
    pub output_bytes: usize,
    pub is_error: bool,
    pub exit_code: Option<i32>,
    pub call: Span,
    pub result: Option<Span>,
    /// The whole decoded output.
    pub output_text: String,
    /// Whether the result's `content` is one string (a scalar: its decoded value can be copied).
    pub output_is_string: bool,
    /// The call's `input` and the result's `content` exactly as written in the file (原始写法).
    pub input_literal: String,
    pub output_literal: String,
    /// The two lines themselves.
    pub call_line: String,
    pub result_line: Option<String>,
    /// 解析后 (01 RDR-6, 03 §8 C1): the input with each string that holds JSON parsed in its
    /// place, down to [`NESTED_DEPTH`] levels; None when no string in it holds JSON.
    pub input_parsed: Option<String>,
    /// The output likewise, when its text is JSON (or holds JSON strings).
    pub output_parsed: Option<String>,
}

/// How many levels of JSON inside JSON strings 解析后 opens (01 RDR-6).
pub const NESTED_DEPTH: usize = 5;

/// `v` with every string that holds a JSON object or array parsed in its place, down to
/// `depth` levels; true when anything was.
fn open_nested(v: &Value, depth: usize) -> (Value, bool) {
    match v {
        Value::String(s) if depth > 0 => {
            let t = s.trim_start();
            if (t.starts_with('{') || t.starts_with('['))
                && let Ok(inner) = serde_json::from_str::<Value>(s)
                && (inner.is_object() || inner.is_array())
            {
                return (open_nested(&inner, depth - 1).0, true);
            }
            (v.clone(), false)
        }
        Value::Array(xs) => {
            let mut any = false;
            let out = xs
                .iter()
                .map(|x| {
                    let (y, c) = open_nested(x, depth);
                    any |= c;
                    y
                })
                .collect();
            (Value::Array(out), any)
        }
        Value::Object(m) => {
            let mut any = false;
            let out = m
                .iter()
                .map(|(k, x)| {
                    let (y, c) = open_nested(x, depth);
                    any |= c;
                    (k.clone(), y)
                })
                .collect();
            (Value::Object(out), any)
        }
        _ => (v.clone(), false),
    }
}

/// 解析后 for a field: None when nothing in it is JSON written as a string.
pub fn parsed(v: &Value) -> Option<String> {
    let (out, changed) = open_nested(v, NESTED_DEPTH);
    changed.then(|| serde_json::to_string_pretty(&out).unwrap_or_default())
}

/// One entry of the 复制 menu (03 §8 C2): what it copies and the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyItem {
    pub label: String,
    pub text: String,
}

/// What can be copied from a step (design/v4 B1 复制): the command (or the input), the output,
/// both, the step's two lines as written in the file, and where they are (`path:line`). Text is
/// decoded; the JSON is the file's own bytes.
pub fn copy_items(d: &StepDetail, path: &str) -> Vec<CopyItem> {
    let mut out = Vec::new();
    let mut add = |label: String, text: String| {
        if !text.trim().is_empty() {
            out.push(CopyItem { label, text });
        }
    };
    let (what, first) = match &d.command {
        Some(c) => ("命令", c.clone()),
        None => ("输入", d.input.clone()),
    };
    add(what.to_string(), first.clone());
    let lines = d.output_text.lines().count();
    add(format!("输出（{lines} 行）"), d.output_text.clone());
    if !d.output_text.trim().is_empty() {
        add(format!("{what}和输出"), format!("{first}\n\n{}", d.output_text));
    }
    let mut json = d.call_line.clone();
    if let Some(r) = &d.result_line {
        json.push('\n');
        json.push_str(r);
    }
    add("这一步的 JSON".into(), json);
    let file = std::path::Path::new(path).file_name().map_or(path.into(), |f| f.to_string_lossy().into_owned());
    add(format!("原文位置 {file}:{}", d.call.line), format!("{path}:{}", d.call.line));
    out
}

/// The value at `pointer` in `line`, as written.
fn literal(line: &[u8], pointer: &str) -> String {
    tscope_payload::record::locate(line, pointer)
        .map(|(a, b)| String::from_utf8_lossy(&line[a..b]).into_owned())
        .unwrap_or_default()
}

/// Where a call's input sits in its record: Claude Code and pi keep it in the tool block with
/// the call's id (`input`, `arguments`); a Codex call is the record's payload (`input` for a
/// custom tool, `arguments` for a function), and a command Codex ran by itself is an
/// `item_completed` record holding both command and output.
pub(crate) fn input_pointer(t: &Trajectory, record: &Value, id: &str) -> Option<String> {
    match t.harness {
        Harness::Codex => {
            if record.pointer("/payload/item").is_some() {
                return Some("/payload/item/command".into());
            }
            ["/payload/input", "/payload/arguments"]
                .into_iter()
                .find(|p| record.pointer(p).is_some())
                .map(str::to_string)
        }
        // A dataset file's call is a record of its own.
        Harness::Dataset => Some("/input".into()),
        _ => {
            let key = if t.harness == Harness::Pi { "arguments" } else { "input" };
            let blocks = record.pointer("/message/content").and_then(Value::as_array)?;
            let i = blocks.iter().position(|b| b.get("id").and_then(Value::as_str) == Some(id))?;
            Some(format!("/message/content/{i}/{key}"))
        }
    }
}

/// Where the call's output sits in its result record.
pub(crate) fn output_pointer(t: &Trajectory, record: &Value, id: &str) -> Option<String> {
    match t.harness {
        Harness::Codex => ["/payload/item/aggregated_output", "/payload/output"]
            .into_iter()
            .find(|p| record.pointer(p).is_some())
            .map(str::to_string),
        Harness::Pi => Some("/message/content".into()),
        Harness::Dataset => Some("/output".into()),
        _ => {
            let blocks = record.pointer("/message/content").and_then(Value::as_array)?;
            let i = blocks.iter().position(|b| b.get("tool_use_id").and_then(Value::as_str) == Some(id))?;
            Some(format!("/message/content/{i}/content"))
        }
    }
}

/// Read the call and its result back from the file. `more` folded lines are shown after the
/// head (0 for the default head and tail).
pub fn step_detail(t: &Trajectory, seq: u32, more: usize) -> io::Result<StepDetail> {
    let path = Path::new(&t.path);
    let ev = t.event(seq).ok_or_else(|| io::Error::other("no such event"))?;
    let EventKind::ToolCall(call) = &ev.kind else { return Err(io::Error::other("not a tool call")) };
    let call_bytes = read_at(path, ev.span.offset, ev.span.len)?;
    let record: Value = serde_json::from_slice(&call_bytes).map_err(io::Error::other)?;
    let at = input_pointer(t, &record, &call.id);
    let value = at.as_deref().and_then(|p| record.pointer(p));
    let input_is_string = matches!(value, Some(Value::String(_)));
    let input = match value {
        Some(Value::String(s)) => s.clone(),
        Some(v) => serde_json::to_string_pretty(v).unwrap_or_default(),
        None => String::new(),
    };
    let input_literal = at.map(|p| literal(&call_bytes, &p)).unwrap_or_default();
    let input_parsed = value.and_then(parsed);
    let mut d = StepDetail {
        name: call.name.clone(),
        command: call.command.clone(),
        input,
        input_is_string,
        output_head: String::new(),
        output_tail: String::new(),
        output_hidden_lines: 0,
        output_bytes: 0,
        is_error: false,
        exit_code: None,
        call: ev.span,
        result: None,
        output_text: String::new(),
        output_is_string: false,
        input_literal,
        output_literal: String::new(),
        call_line: String::from_utf8_lossy(&call_bytes).into_owned(),
        result_line: None,
        input_parsed,
        output_parsed: None,
    };
    if let Some(r) = &call.result {
        d.result = Some(r.span);
        d.is_error = r.is_error;
        d.exit_code = r.exit_code;
        let bytes = read_at(path, r.span.offset, r.span.len)?;
        let rec: Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        let at = output_pointer(t, &rec, &call.id);
        let content = at.as_deref().and_then(|p| rec.pointer(p));
        d.output_is_string = matches!(content, Some(Value::String(_)));
        let text = content
            .map(|c| match c {
                Value::String(s) => s.clone(),
                Value::Array(parts) => {
                    parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
                }
                _ => String::new(),
            })
            .unwrap_or_default();
        d.output_literal = at.map(|p| literal(&bytes, &p)).unwrap_or_default();
        // The output's text as one JSON string (what a tool printed), or JSON strings in it.
        d.output_parsed = parsed(&Value::String(text.clone())).or_else(|| content.and_then(parsed));
        d.result_line = Some(String::from_utf8_lossy(&bytes).into_owned());
        d.output_bytes = text.len();
        let lines: Vec<&str> = text.lines().collect();
        let head = OUTPUT_HEAD_LINES + more;
        if lines.len() > head + OUTPUT_TAIL_LINES {
            d.output_head = lines[..head].join("\n");
            d.output_tail = lines[lines.len() - OUTPUT_TAIL_LINES..].join("\n");
            d.output_hidden_lines = lines.len() - head - OUTPUT_TAIL_LINES;
        } else {
            d.output_head = text.clone();
        }
        d.output_text = text;
    }
    Ok(d)
}

#[derive(Clone, Debug)]
pub struct RawView {
    pub path: String,
    pub span: Span,
    pub status: &'static str,
    pub rows: Vec<RawNode>,
    pub cut: bool,
    /// The row this event points at inside the record (a tool_use block, say).
    pub focus: Option<usize>,
    /// The line itself, up to 64 KiB.
    pub source: String,
    /// Per row: its value as the tree shows it (`"user"`, `{2}`, `23 行，2.1 KB`), and
    /// whether it says something went wrong (`is_error: true`).
    pub values: Vec<(String, bool)>,
}

/// A tree row's value as the 原文 page shows it: strings quoted, a long text by its size.
fn value_text(bytes: &[u8], r: &tscope_payload::record::RawNode) -> (String, bool) {
    let raw = bytes.get(r.start..r.end).unwrap_or_default();
    let text = match r.kind {
        "string" if raw.len() > 160 => {
            let lines = raw.windows(2).filter(|w| w == b"\\n").count() + 1;
            let size = crate::raw::size_text(raw.len() as u64);
            if lines > 1 { format!("{lines} 行，{size}") } else { size }
        }
        "string" => format!("\"{}\"", r.preview),
        _ => r.preview.clone(),
    };
    let key = r.label.as_str();
    let bad = match r.kind {
        "bool" => {
            r.preview == "true" && matches!(key, "is_error" | "isError" | "isApiErrorMessage" | "interrupted" | "error")
        }
        "string" | "object" => matches!(key, "error" | "stderr") && !raw.is_empty() && raw != b"\"\"" && raw != b"{}",
        _ => false,
    };
    (text, bad)
}

pub const RAW_MAX_ROWS: usize = 2000;

/// The 原文 page for one event.
pub fn raw_view(t: &Trajectory, seq: u32) -> io::Result<RawView> {
    let ev = t.events.get(seq as usize).ok_or_else(|| io::Error::other("no such event"))?;
    let bytes = read_at(Path::new(&t.path), ev.span.offset, ev.span.len)?;
    let status = status_label(&bytes);
    let (rows, cut) = record_tree(&bytes, RAW_MAX_ROWS, 120).unwrap_or_default();
    let focus = match &ev.kind {
        EventKind::ToolCall(call) => {
            rows.iter().position(|r| r.pointer.ends_with("/id") && r.preview == call.id).map(|i| parent_row(&rows, i))
        }
        _ => None,
    };
    let source = String::from_utf8_lossy(&bytes[..bytes.len().min(64 * 1024)]).into_owned();
    let values = rows.iter().map(|r| value_text(&bytes, r)).collect();
    Ok(RawView { path: t.path.clone(), span: ev.span, status, rows, cut, focus, source, values })
}

/// The 原文 page for one line of the file (design/v4 B1: any line, events or not).
pub fn raw_line_view(path: &str, span: Span) -> io::Result<RawView> {
    let bytes = read_at(Path::new(path), span.offset, span.len)?;
    let status = status_label(&bytes);
    let (rows, cut) = record_tree(&bytes, RAW_MAX_ROWS, 120).unwrap_or_default();
    let source = String::from_utf8_lossy(&bytes[..bytes.len().min(64 * 1024)]).into_owned();
    let values = rows.iter().map(|r| value_text(&bytes, r)).collect();
    Ok(RawView { path: path.to_string(), span, status, rows, cut, focus: None, source, values })
}

fn parent_row(rows: &[RawNode], i: usize) -> usize {
    let want = rows[i].pointer.rsplit_once('/').map_or("", |(p, _)| p);
    rows.iter().position(|r| r.pointer == want).unwrap_or(i)
}
