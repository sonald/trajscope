//! 06 M6-10: a file no adapter knows, read as its records so the reader can show each one as a
//! tree, marked 未识别 (01 ING-6, RDR-9).
//!
//! JSON values one after another (JSON Lines, or values simply concatenated) are a record each;
//! a file that is one JSON array is a record per item; one JSON object is one record. Each record
//! becomes an [`EventKind::Unknown`] event over its bytes, so the 原文 page draws its tree; what
//! does not parse from some point on is one [`EventKind::Broken`] event. A time it carries
//! (`timestamp`, `ts`, `time`, `created_at`: ISO text, or seconds or milliseconds) is kept, so
//! the 时间线 page has something to show.

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use serde::de::IgnoredAny;
use serde_json::Value;
use tscope_model::{BrokenReason, Event, EventKind, Fidelity, Harness, IngestCounts, Millis, Span, Trajectory, Usage};

/// Read at most this much of a file.
pub const MAX_BYTES: u64 = 64 << 20;

/// Read the file (its first [`MAX_BYTES`]).
pub fn read_file(path: &Path) -> io::Result<Trajectory> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(MAX_BYTES).read_to_end(&mut bytes)?;
    Ok(parse(path, &bytes))
}

/// What a record is called in the reader: its `type` (or `kind`, `role`, `event`), else its first
/// keys, else what sort of value it is.
pub fn record_name(v: &Value) -> String {
    if let Some(o) = v.as_object() {
        for k in ["type", "kind", "role", "event"] {
            if let Some(s) = o.get(k).and_then(Value::as_str) {
                return format!("{k}: {}", cut(s, 40));
            }
        }
        let keys: Vec<&str> = o.keys().map(String::as_str).take(3).collect();
        return match o.len() {
            0 => "空对象".into(),
            n if n > 3 => format!("{{{}，……共 {n} 个键}}", keys.join("、")),
            _ => format!("{{{}}}", keys.join("、")),
        };
    }
    match v {
        Value::Array(a) => format!("数组（{} 项）", a.len()),
        Value::String(_) => "字符串".into(),
        Value::Number(_) => "数".into(),
        Value::Bool(_) => "真假值".into(),
        _ => "null".into(),
    }
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n).collect::<String>() + "…" }
}

/// A time the record carries.
fn time_of(v: &Value) -> Option<Millis> {
    let o = v.as_object()?;
    ["timestamp", "ts", "time", "created_at", "createdAt"].iter().find_map(|k| match o.get(*k)? {
        Value::String(s) => crate::parse_iso_millis(s),
        Value::Number(n) => {
            let x = n.as_f64()?;
            // Seconds until the year 5138; milliseconds after.
            Some(if x < 1e11 { (x * 1000.0) as Millis } else { x as Millis })
        }
        _ => None,
    })
}

/// Where each item of the JSON array starting at `bytes[0]` is: (start, end). None when it is
/// not one well-formed array.
fn array_items(bytes: &[u8]) -> Option<Vec<(usize, usize)>> {
    let (mut depth, mut in_str, mut esc) = (0usize, false, false);
    let mut items = Vec::new();
    let mut start: Option<usize> = None;
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            match (esc, b) {
                (true, _) => esc = false,
                (false, b'\\') => esc = true,
                (false, b'"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => {
                in_str = true;
                if depth == 1 && start.is_none() {
                    start = Some(i);
                }
            }
            b'[' | b'{' => {
                if depth == 1 && start.is_none() {
                    start = Some(i);
                }
                depth += 1;
            }
            b']' | b'}' => {
                if depth == 0 {
                    return None;
                }
                if depth == 1 {
                    // The array closes.
                    if let Some(s) = start.take() {
                        items.push((s, trim_end(bytes, s, i)));
                    }
                    return Some(items);
                }
                depth -= 1;
            }
            b',' if depth == 1 => {
                let s = start.take()?;
                items.push((s, trim_end(bytes, s, i)));
            }
            c if depth == 1 && start.is_none() && !c.is_ascii_whitespace() => start = Some(i),
            _ => {}
        }
    }
    None
}

fn trim_end(bytes: &[u8], s: usize, e: usize) -> usize {
    let mut e = e;
    while e > s && bytes[e - 1].is_ascii_whitespace() {
        e -= 1;
    }
    e
}

pub fn parse(path: &Path, bytes: &[u8]) -> Trajectory {
    let mut t = Trajectory {
        id: path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string(),
        harness: Harness::Other,
        path: path.display().to_string(),
        title: path.file_name().map(|n| n.to_string_lossy().into_owned()),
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
    // Line numbers by offset.
    let newlines: Vec<usize> = bytes.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i).collect();
    let line_of = |off: usize| newlines.partition_point(|&n| n < off) as u32 + 1;
    let mut records: Vec<(usize, usize)> = Vec::new();
    let mut broken_at = None;
    let mut it = serde_json::Deserializer::from_slice(bytes).into_iter::<IgnoredAny>();
    loop {
        let before = it.byte_offset();
        match it.next() {
            None => break,
            Some(Ok(_)) => {
                let end = it.byte_offset();
                let start = before + bytes[before..end].iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
                records.push((start, end));
            }
            Some(Err(_)) => {
                let start = before + bytes[before..].iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
                broken_at = Some(start);
                break;
            }
        }
    }
    // One array: a record per item.
    if records.len() == 1 && bytes[records[0].0] == b'[' {
        let (s, e) = records[0];
        if let Some(items) = array_items(&bytes[s..e]) {
            records = items.into_iter().map(|(a, b)| (s + a, s + b)).collect();
        }
    }
    for (s, e) in records {
        t.counts.lines += 1;
        t.counts.records += 1;
        t.counts.unknown += 1;
        t.fidelity.unknown_records += 1;
        let v: Value = serde_json::from_slice(&bytes[s..e]).unwrap_or(Value::Null);
        let ts = time_of(&v);
        if let Some(ts) = ts {
            t.started = Some(t.started.map_or(ts, |x| x.min(ts)));
            t.ended = Some(t.ended.map_or(ts, |x| x.max(ts)));
        }
        let seq = t.events.len() as u32;
        let span = Span { line: line_of(s), offset: s as u64, len: (e - s) as u32 };
        t.events.push(Event {
            seq,
            ts,
            span,
            kind: EventKind::Unknown { record_type: record_name(&v) },
            call_group: None,
        });
    }
    if let Some(s) = broken_at.filter(|&s| s < bytes.len()) {
        t.counts.lines += 1;
        t.counts.broken += 1;
        t.fidelity.broken_lines += 1;
        let seq = t.events.len() as u32;
        let len = (bytes.len() - s).min(u32::MAX as usize) as u32;
        let span = Span { line: line_of(s), offset: s as u64, len };
        t.events.push(Event {
            seq,
            ts: None,
            span,
            kind: EventKind::Broken { reason: BrokenReason::InvalidJson },
            call_group: None,
        });
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(t: &Trajectory) -> Vec<String> {
        t.events
            .iter()
            .map(|e| match &e.kind {
                EventKind::Unknown { record_type } => format!("{}@{}", record_type, e.span.line),
                EventKind::Broken { .. } => format!("坏@{}", e.span.line),
                _ => "?".into(),
            })
            .collect()
    }

    #[test]
    fn lines_arrays_objects_and_what_does_not_parse() {
        let p = Path::new("x.json");
        let jsonl = b"{\"type\":\"a\",\"ts\":1700000000}\n\n{\"b\":1,\"c\":2}\n[1,2]\n";
        let t = parse(p, jsonl);
        assert_eq!(kinds(&t), ["type: a@1", "{b、c}@3", "数组（2 项）@4"]);
        assert_eq!(t.started, Some(1_700_000_000_000));
        let arr = b"[\n  {\"role\": \"user\", \"x\": \"a,]\\\"\"},\n  {\"k\": [1, {\"z\": 2}]},\n  3\n]\n";
        let t = parse(p, arr);
        assert_eq!(kinds(&t), ["role: user@2", "{k}@3", "数@4"]);
        let e = &t.events[1].span;
        assert_eq!(&arr[e.offset as usize..(e.offset + e.len as u64) as usize], b"{\"k\": [1, {\"z\": 2}]}");
        let obj = b"{\n \"schema_version\": \"X\",\n \"steps\": [] \n}";
        assert_eq!(kinds(&parse(p, obj)), ["{schema_version、steps}@1"]);
        let bad = b"{\"type\":\"a\"}\nnot json at all\n{\"type\":\"b\"}\n";
        let t = parse(p, bad);
        assert_eq!(kinds(&t), ["type: a@1", "坏@2"]);
        assert_eq!((t.counts.records, t.counts.broken), (1, 1));
        assert!(parse(p, b"").events.is_empty());
    }
}
