//! Searching one session (03 §2.2 "在这条会话里搜索"): prompts, what the agent wrote, thinking,
//! commands, file names, tool input and the whole tool output. Outputs are not in the model
//! (only a head and tail are), so the first search reads them back from the file once.
//! Across sessions the same texts go to the full-text index ([`fts_docs`]).

use std::path::Path;

use serde_json::Value;
use tscope_model::{EventKind, Trajectory};
use tscope_payload::record::read_source;
use tscope_store::fts::FtsDoc;

use crate::detail::{input_pointer, output_pointer};

/// Searchable text of each event, lowercased, by event seq.
pub struct Corpus {
    entries: Vec<(u32, String)>,
}

/// What kind of text an event holds, as the full-text index names it.
pub fn text_kind(k: &EventKind) -> &'static str {
    match k {
        EventKind::Prompt { .. } => "prompt",
        EventKind::AgentText { .. } => "text",
        EventKind::Thinking { .. } => "thinking",
        EventKind::ToolCall(_) => "call",
        _ => "note",
    }
}

/// The searchable text of each event that has any, in original case: prompts, what the agent
/// wrote, thinking, notes, and for a tool call its name, command, path, pattern, every string
/// of its input and its whole output. `source` is the file's bytes (decompressed), where the
/// inputs and outputs are read back from.
pub fn event_texts(t: &Trajectory, source: &[u8]) -> Vec<(u32, String)> {
    let at = |offset: u64, len: u32| source.get(offset as usize..offset as usize + len as usize);
    let mut out = Vec::new();
    for e in &t.events {
        let text = match &e.kind {
            EventKind::Prompt { text, .. }
            | EventKind::AgentText { text }
            | EventKind::Thinking { text, .. }
            | EventKind::Away { text }
            | EventKind::Branch { summary: Some(text), .. }
            | EventKind::LocalCommand { text } => text.clone(),
            EventKind::ToolCall(c) => {
                let mut parts = vec![c.name.clone()];
                parts.extend(c.command.clone());
                parts.extend(c.description.clone());
                parts.extend(c.path.clone());
                parts.extend(c.pattern.clone());
                // The input's strings (an edit's old and new text, say), then the output.
                if let Some(bytes) = at(e.span.offset, e.span.len)
                    && let Ok(v) = serde_json::from_slice::<Value>(bytes)
                    && let Some(input) = input_pointer(t, &v, &c.id).and_then(|p| v.pointer(&p))
                {
                    strings(input, &mut parts);
                }
                if let Some(r) = &c.result
                    && let Some(bytes) = at(r.span.offset, r.span.len)
                    && let Ok(v) = serde_json::from_slice::<Value>(bytes)
                    && let Some(content) = output_pointer(t, &v, &c.id).and_then(|p| v.pointer(&p))
                {
                    // A string, or text parts; not the parts' "type" fields.
                    match content {
                        Value::Array(items) => parts.extend(
                            items.iter().filter_map(|p| p.get("text").and_then(Value::as_str).map(str::to_string)),
                        ),
                        other => strings(other, &mut parts),
                    }
                }
                parts.join("\n")
            }
            _ => continue,
        };
        if !text.is_empty() {
            out.push((e.seq, text));
        }
    }
    out
}

/// The full-text documents of a trajectory read whole, numbered as the reader numbers it.
pub fn fts_docs(t: &Trajectory, numbering: &[(u32, u32)], source: &[u8]) -> Vec<FtsDoc> {
    let texts = event_texts(t, source);
    let mut out = Vec::with_capacity(texts.len());
    // Texts come in event order: walk both together.
    let mut i = 0;
    for (seq, text) in texts {
        while i < t.events.len() && t.events[i].seq != seq {
            i += 1;
        }
        let Some(e) = t.events.get(i) else { break };
        let (turn, step) = numbering.get(i).copied().unwrap_or((0, 0));
        let result = match &e.kind {
            EventKind::ToolCall(c) => c.result.as_ref().map(|r| (r.span.offset, r.span.len)),
            _ => None,
        };
        out.push(FtsDoc {
            seq,
            turn,
            step,
            kind: text_kind(&e.kind),
            text,
            record: (e.span.offset, e.span.len),
            result,
        });
    }
    out
}

impl Corpus {
    pub fn build(t: &Trajectory) -> Corpus {
        let source = read_source(Path::new(&t.path)).unwrap_or_default();
        let entries = event_texts(t, &source).into_iter().map(|(seq, text)| (seq, text.to_lowercase())).collect();
        Corpus { entries }
    }

    /// Events whose text contains the query, ignoring case, in order.
    pub fn find(&self, query: &str) -> Vec<u32> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.entries.iter().filter(|(_, t)| t.contains(&q)).map(|(seq, _)| *seq).collect()
    }
}

fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}
