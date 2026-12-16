//! Searching every session (03 §2.2 会话页, 05 M2-6): the full-text index's hits, grouped by
//! session, each labelled with where it is in the reader ("第 3 回合 · 第 12 步") and a
//! short excerpt read back from the file around the words found.

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use serde_json::Value;
use tscope_payload::record::read_at;
use tscope_store::Store;
use tscope_store::fts::FtsHit;

use crate::home::{RecentRow, row, when_text};

/// Hits read from the index per search; a session lists its first few.
pub const MAX_HITS: usize = 2000;
pub const SHOWN_PER_SESSION: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// The file to open: the session's, or a subagent's of it.
    pub path: String,
    pub seq: u32,
    pub turn: u32,
    pub step: u32,
    /// "第 3 回合 · 第 12 步", "第 1 回合 · 你的提问", "子代理 · 第 2 回合 · 回复".
    pub label: String,
    /// One line around the words found, and where they are in it (char indices).
    pub excerpt: String,
    pub mark: Option<(usize, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionHits {
    pub session: RecentRow,
    /// In reading order; at most [`SHOWN_PER_SESSION`].
    pub hits: Vec<Hit>,
    /// Hits not shown ("还有 N 处").
    pub more: usize,
}

/// What a search found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Sessions with hits among the best [`MAX_HITS`], best first.
    pub sessions: Vec<SessionHits>,
    /// Events that matched in all (can be more than the sessions listed hold).
    pub total: usize,
}

impl Found {
    /// Whether some hits are not among the sessions listed.
    pub fn cut(&self) -> bool {
        self.total > MAX_HITS
    }
}

/// Sessions with events matching `query`, best match first. Dates are written as seen at
/// `now` (今天 11:31, 昨天, 12月9日).
pub fn search(store: &mut Store, query: &str, now: i64, tz_offset_min: i32) -> Result<Found> {
    let (found, total) = store.fts_search(query, MAX_HITS)?;
    if found.is_empty() {
        return Ok(Found::default());
    }
    let trajs = store.all_trajectories()?;
    let by_path: HashMap<&str, &tscope_store::rows::TrajRow> = trajs.iter().map(|t| (t.path.as_str(), t)).collect();
    let by_id: HashMap<u64, &tscope_store::rows::TrajRow> = trajs.iter().map(|t| (t.traj_id, t)).collect();
    // Group under the session a file belongs to (a subagent's hits under its session),
    // keeping the order of each group's best hit.
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<(FtsHit, bool)>> = HashMap::new();
    for h in found {
        let Some(t) = by_path.get(h.path.as_str()) else { continue };
        let (session, sub) = match (&t.agent_id, t.parent_traj_id.and_then(|p| by_id.get(&p))) {
            (Some(_), Some(parent)) => (parent.path.clone(), true),
            _ => (t.path.clone(), false),
        };
        let g = groups.entry(session.clone()).or_default();
        if g.is_empty() {
            order.push(session);
        }
        g.push((h, sub));
    }
    let mut out = Vec::with_capacity(order.len());
    for session in order {
        let Some(t) = by_path.get(session.as_str()) else { continue };
        let mut g = groups.remove(&session).unwrap_or_default();
        let n = g.len();
        // The best few, shown in reading order (the session's own before its subagents').
        g.truncate(SHOWN_PER_SESSION);
        g.sort_by_key(|(h, sub)| (*sub, h.path.clone(), h.seq));
        let hits = g.into_iter().map(|(h, sub)| hit(h, sub, query)).collect();
        let more = n.saturating_sub(SHOWN_PER_SESSION);
        let mut session = row((*t).clone(), tz_offset_min);
        session.when = t.ended.or(t.started).map(|ts| when_text(ts, now, tz_offset_min)).unwrap_or_default();
        out.push(SessionHits { session, hits, more });
    }
    Ok(Found { sessions: out, total })
}

fn hit(h: FtsHit, sub: bool, query: &str) -> Hit {
    let turn = if h.turn == 0 { "开始之前".to_string() } else { format!("第 {} 回合", h.turn) };
    let what = match h.kind.as_str() {
        "prompt" => "你的提问".to_string(),
        "call" => format!("第 {} 步", h.step),
        "text" => "回复".to_string(),
        "thinking" => "思考".to_string(),
        _ => "记录".to_string(),
    };
    let label = if sub { format!("子代理 · {turn} · {what}") } else { format!("{turn} · {what}") };
    let (mut excerpt, mut mark) = excerpt_of(&h, query);
    if h.kind == "prompt" {
        excerpt.insert_str(0, "你：");
        mark = mark.map(|(a, b)| (a + 2, b + 2));
    }
    Hit { path: h.path, seq: h.seq, turn: h.turn, step: h.step, label, excerpt, mark }
}

/// Chars shown before the words found, and in all.
const BEFORE: usize = 24;
const WIDTH: usize = 90;

/// The strings of the hit's record (and its result's), one line around the first place the
/// query is, or the start of the longest string when the words are found apart.
pub(crate) fn excerpt_of(h: &FtsHit, query: &str) -> (String, Option<(usize, usize)>) {
    let mut parts = Vec::new();
    let mut take = |(offset, len): (u64, u32)| {
        if let Ok(b) = read_at(Path::new(&h.path), offset, len)
            && let Ok(v) = serde_json::from_slice::<Value>(&b)
        {
            strings(&v, &mut parts);
        }
    };
    take(h.record);
    if let Some(r) = h.result {
        take(r);
    }
    let q: Vec<char> = query.trim().to_lowercase().chars().collect();
    for p in &parts {
        let chars: Vec<char> = p.chars().collect();
        let lower: Vec<char> = chars.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
        if q.is_empty() || lower.len() < q.len() {
            continue;
        }
        if let Some(at) = (0..=lower.len() - q.len()).find(|&i| lower[i..i + q.len()] == q[..]) {
            let start = at.saturating_sub(BEFORE);
            let end = (start + WIDTH).min(chars.len());
            let (text, shift) = one_line(&chars[start..end], start > 0);
            let mark = (at - start + shift, at - start + shift + q.len());
            return (text, Some(mark));
        }
    }
    let longest = parts.iter().max_by_key(|p| p.len()).cloned().unwrap_or_default();
    let chars: Vec<char> = longest.chars().collect();
    (one_line(&chars[..chars.len().min(WIDTH)], false).0, None)
}

/// Newlines and tabs as spaces, an ellipsis in front when cut there. Returns the text and
/// how far it moved the chars after the front.
fn one_line(chars: &[char], cut: bool) -> (String, usize) {
    let mut s = String::new();
    if cut {
        s.push('…');
    }
    s.extend(chars.iter().map(|&c| if c.is_whitespace() { ' ' } else { c }));
    (s, usize::from(cut))
}

/// Strings that are text: not ids, times or types.
fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) if s.len() > 2 => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => {
            for (k, x) in o {
                if !matches!(
                    k.as_str(),
                    "uuid"
                        | "parentUuid"
                        | "id"
                        | "parentId"
                        | "timestamp"
                        | "type"
                        | "sessionId"
                        | "cwd"
                        | "version"
                        | "gitBranch"
                        | "requestId"
                        | "signature"
                ) {
                    strings(x, out);
                }
            }
        }
        _ => {}
    }
}
