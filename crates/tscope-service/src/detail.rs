//! Data for the step detail pane (Read-step) and the 原文 page (Read-raw), read on demand
//! from the source file (05 M1-5).

use std::io;
use std::path::Path;

use serde_json::Value;
use tscope_model::{EventKind, Span, Trajectory};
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
    /// The call's input as pretty JSON.
    pub input: String,
    /// Head and tail of the output, and how many lines were left out between them.
    pub output_head: String,
    pub output_tail: String,
    pub output_hidden_lines: usize,
    pub output_bytes: usize,
    pub is_error: bool,
    pub exit_code: Option<i32>,
    pub call: Span,
    pub result: Option<Span>,
}

/// Read the call and its result back from the file. `more` folded lines are shown after the
/// head (0 for the default head and tail).
pub fn step_detail(t: &Trajectory, seq: u32, more: usize) -> io::Result<StepDetail> {
    let path = Path::new(&t.path);
    let ev = t.events.get(seq as usize).ok_or_else(|| io::Error::other("no such event"))?;
    let EventKind::ToolCall(call) = &ev.kind else { return Err(io::Error::other("not a tool call")) };
    let record: Value =
        serde_json::from_slice(&read_at(path, ev.span.offset, ev.span.len)?).map_err(io::Error::other)?;
    let input = record
        .pointer("/message/content")
        .and_then(Value::as_array)
        .and_then(|blocks| blocks.iter().find(|b| b.get("id").and_then(Value::as_str) == Some(call.id.as_str())))
        .and_then(|b| b.get("input"))
        .map(|v| serde_json::to_string_pretty(v).unwrap_or_default())
        .unwrap_or_default();
    let mut d = StepDetail {
        name: call.name.clone(),
        command: call.command.clone(),
        input,
        output_head: String::new(),
        output_tail: String::new(),
        output_hidden_lines: 0,
        output_bytes: 0,
        is_error: false,
        exit_code: None,
        call: ev.span,
        result: None,
    };
    if let Some(r) = &call.result {
        d.result = Some(r.span);
        d.is_error = r.is_error;
        d.exit_code = r.exit_code;
        let rec: Value =
            serde_json::from_slice(&read_at(path, r.span.offset, r.span.len)?).map_err(io::Error::other)?;
        let text = rec
            .pointer("/message/content")
            .and_then(Value::as_array)
            .and_then(|blocks| {
                blocks.iter().find(|b| b.get("tool_use_id").and_then(Value::as_str) == Some(call.id.as_str()))
            })
            .and_then(|b| b.get("content"))
            .map(|c| match c {
                Value::String(s) => s.clone(),
                Value::Array(parts) => {
                    parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
                }
                _ => String::new(),
            })
            .unwrap_or_default();
        d.output_bytes = text.len();
        let lines: Vec<&str> = text.lines().collect();
        let head = OUTPUT_HEAD_LINES + more;
        if lines.len() > head + OUTPUT_TAIL_LINES {
            d.output_head = lines[..head].join("\n");
            d.output_tail = lines[lines.len() - OUTPUT_TAIL_LINES..].join("\n");
            d.output_hidden_lines = lines.len() - head - OUTPUT_TAIL_LINES;
        } else {
            d.output_head = text;
        }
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
    Ok(RawView { path: t.path.clone(), span: ev.span, status, rows, cut, focus, source })
}

fn parent_row(rows: &[RawNode], i: usize) -> usize {
    let want = rows[i].pointer.rsplit_once('/').map_or("", |(p, _)| p);
    rows.iter().position(|r| r.pointer == want).unwrap_or(i)
}
