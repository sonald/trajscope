//! Searching one session (03 §2.2 "在这条会话里搜索"): prompts, what the agent wrote, thinking,
//! commands, file names, tool input and the whole tool output. Outputs are not in the model
//! (only a head and tail are), so the first search reads them back from the file once.
//! Searching across sessions is M2's index, not this.

use std::path::Path;

use serde_json::Value;
use tscope_model::{EventKind, Trajectory};
use tscope_payload::record::read_at;

/// Searchable text of each event, lowercased, by event seq.
pub struct Corpus {
    entries: Vec<(u32, String)>,
}

impl Corpus {
    pub fn build(t: &Trajectory) -> Corpus {
        let path = Path::new(&t.path);
        let mut entries = Vec::new();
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
                    if let Ok(bytes) = read_at(path, e.span.offset, e.span.len)
                        && let Ok(v) = serde_json::from_slice::<Value>(&bytes)
                        && let Some(input) = block(&v, "id", &c.id).and_then(|b| b.get("input"))
                    {
                        strings(input, &mut parts);
                    }
                    if let Some(r) = &c.result
                        && let Ok(bytes) = read_at(path, r.span.offset, r.span.len)
                        && let Ok(v) = serde_json::from_slice::<Value>(&bytes)
                        && let Some(content) = block(&v, "tool_use_id", &c.id).and_then(|b| b.get("content"))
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
                entries.push((e.seq, text.to_lowercase()));
            }
        }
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

/// The content block of a record with `key == id` (`tool_use` by `id`, `tool_result` by
/// `tool_use_id`).
fn block<'a>(v: &'a Value, key: &str, id: &str) -> Option<&'a Value> {
    v.pointer("/message/content")?.as_array()?.iter().find(|b| b.get(key).and_then(Value::as_str) == Some(id))
}

fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}
