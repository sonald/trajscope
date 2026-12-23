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

use tscope_store::rows::StepRow;

use crate::home::{HomeRow, session_row};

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
    /// What it is, in the reader's words: 测试, 命令, 读, 改, 搜索, 子代理 … for a tool call;
    /// 你 (a prompt), 回复, 思考.
    pub tag: &'static str,
    /// The excerpt is a command or a file's text (drawn monospaced).
    pub code: bool,
    /// How the call went: "✗ 1 项失败", "✗ 退出码 2", "通过" (a check), "被中断".
    pub outcome: Option<String>,
    pub failed: bool,
    /// Where it is on the session's small strip (working time, ms); None inside a subagent.
    pub at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionHits {
    pub session: HomeRow,
    /// In reading order; at most [`SHOWN_PER_SESSION`].
    pub hits: Vec<Hit>,
    /// Hits not shown ("还有 N 处").
    pub more: usize,
    /// Where every hit of the session is on its small strip (also the ones not listed).
    pub ticks: Vec<i64>,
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
    // Each file's step rows, read once: what a call was and how it went, where it is.
    let mut steps: HashMap<String, Vec<StepRow>> = HashMap::new();
    let mut out = Vec::with_capacity(order.len());
    for session in order {
        let Some(t) = by_path.get(session.as_str()) else { continue };
        let g = groups.remove(&session).unwrap_or_default();
        let n = g.len();
        let own = steps.entry(session.clone()).or_insert_with(|| store.steps(Path::new(&session)).unwrap_or_default());
        let at = tscope_store::track::positions(own, t.traj_id);
        let mut ticks: Vec<i64> =
            g.iter().filter(|(_, sub)| !sub).filter_map(|(h, _)| at.get(&h.seq).copied()).collect();
        ticks.sort_unstable();
        ticks.dedup();
        // The best few, the ones that failed first, shown in reading order (the session's own
        // before its subagents').
        let failed: Vec<bool> = g
            .iter()
            .map(|(h, _)| {
                let rows =
                    steps.entry(h.path.clone()).or_insert_with(|| store.steps(Path::new(&h.path)).unwrap_or_default());
                h.kind == "call" && rows.iter().any(|r| r.pair_seq == Some(h.seq) && went_wrong(r))
            })
            .collect();
        let mut keyed: Vec<(bool, (FtsHit, bool))> = failed.into_iter().zip(g).collect();
        keyed.sort_by_key(|(f, _)| !*f);
        let mut g: Vec<(FtsHit, bool)> = keyed.into_iter().map(|(_, x)| x).collect();
        g.truncate(SHOWN_PER_SESSION);
        g.sort_by_key(|(h, sub)| (*sub, h.path.clone(), h.seq));
        let mut hits = Vec::with_capacity(g.len());
        for (h, sub) in g {
            let rows =
                steps.entry(h.path.clone()).or_insert_with(|| store.steps(Path::new(&h.path)).unwrap_or_default());
            let pos = if sub { None } else { at.get(&h.seq).copied() };
            hits.push(hit(h, sub, query, rows, pos));
        }
        let more = n.saturating_sub(SHOWN_PER_SESSION);
        let session = session_row(store, t, now, tz_offset_min);
        out.push(SessionHits { session, hits, more, ticks });
    }
    Ok(Found { sessions: out, total })
}

fn hit(h: FtsHit, sub: bool, query: &str, rows: &[StepRow], at: Option<i64>) -> Hit {
    let turn = if h.turn == 0 { "开始之前".to_string() } else { format!("第 {} 回合", h.turn) };
    let what = match h.kind.as_str() {
        "prompt" => "你的提问".to_string(),
        "call" => format!("第 {} 步", h.step),
        "text" => "回复".to_string(),
        "thinking" => "思考".to_string(),
        _ => "记录".to_string(),
    };
    let label = if sub { format!("子代理 · {turn} · {what}") } else { format!("{turn} · {what}") };
    let (excerpt, mark) = excerpt_of(&h, query);
    let call = rows.iter().find(|r| r.seq == h.seq && r.kind == "tool_call");
    let result = call.and_then(|c| rows.iter().find(|r| r.pair_seq == Some(c.seq)));
    let tag = match h.kind.as_str() {
        "prompt" => "你",
        "text" => "回复",
        "thinking" => "思考",
        "call" => call.map_or("其他", tag_of),
        _ => "记录",
    };
    let code = matches!(tag, "测试" | "命令" | "读" | "改" | "搜索");
    let (outcome, failed) = match (call, result) {
        (_, Some(r)) if r.interrupted == Some(true) => (Some("被中断".to_string()), true),
        (_, Some(r)) if went_wrong(r) => {
            // The words of the output say how many failed.
            let text = h.result.map(|r| record_strings(&h.path, r).join("\n")).unwrap_or_default();
            (Some(crate::reader::failure_label(&text, r.exit_code)), true)
        }
        (Some(c), Some(_)) if c.is_test == Some(true) => (Some("通过".to_string()), false),
        _ => (None, false),
    };
    Hit { path: h.path, seq: h.seq, turn: h.turn, step: h.step, label, excerpt, mark, tag, code, outcome, failed, at }
}

/// A result that says its call failed.
fn went_wrong(r: &StepRow) -> bool {
    r.is_error == Some(true) || r.exit_code.is_some_and(|c| c != 0)
}

/// A call's tag from what the index knows of it (the reader's words; a lint or build command
/// is 命令 here).
fn tag_of(c: &StepRow) -> &'static str {
    if c.is_test == Some(true) {
        return "测试";
    }
    match c.tool_cat.as_deref() {
        Some("shell") => "命令",
        Some("read") => "读",
        Some("search") => "搜索",
        Some("edit" | "write") => "改",
        Some("web") => "网页",
        Some("subagent") => "子代理",
        Some("bookkeeping") => "记账",
        _ => "其他",
    }
}

/// The text strings of one record of a file.
fn record_strings(path: &str, (offset, len): (u64, u32)) -> Vec<String> {
    let mut parts = Vec::new();
    if let Ok(b) = read_at(Path::new(path), offset, len)
        && let Ok(v) = serde_json::from_slice::<Value>(&b)
    {
        strings(&v, &mut parts);
    }
    parts
}

/// Chars shown before the words found, and in all.
const BEFORE: usize = 24;
const WIDTH: usize = 90;

/// The strings of the hit's record (and its result's), one line around the first place the
/// query is, or the start of the longest string when the words are found apart.
pub(crate) fn excerpt_of(h: &FtsHit, query: &str) -> (String, Option<(usize, usize)>) {
    let mut parts = record_strings(&h.path, h.record);
    if let Some(r) = h.result {
        parts.extend(record_strings(&h.path, r));
    }
    // A Codex script's commands on their own, so the excerpt shows the command, not the call.
    let cmds: Vec<String> = parts.iter().flat_map(|p| script_commands(p)).collect();
    parts.extend(cmds);
    let q: Vec<char> = query.trim().to_lowercase().chars().collect();
    // The shortest text the words are in: a command itself rather than the script around it.
    let mut by_len: Vec<&String> = parts.iter().collect();
    by_len.sort_by_key(|p| p.chars().count());
    for p in by_len {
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

/// The commands in a script that calls `exec_command({cmd: '…'})`.
fn script_commands(text: &str) -> Vec<String> {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    if !text.contains("exec_command") {
        return Vec::new();
    }
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r#"exec_command\(\s*\{\s*"?cmd"?\s*:\s*(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)"|`([^`]*)`)"#,
        )
        .expect("command pattern")
    });
    re.captures_iter(text)
        .filter_map(|c| c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3)))
        .map(|m| m.as_str().to_string())
        .collect()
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

#[cfg(test)]
mod tests {
    use super::script_commands;

    #[test]
    fn a_scripts_commands_are_its_excerpt() {
        let script = "const r = await tools.exec_command({cmd: 'cargo test -p orders'});\nawait tools.exec_command({ \"cmd\": \"git diff\" })";
        assert_eq!(script_commands(script), ["cargo test -p orders", "git diff"]);
        assert!(script_commands("cargo test").is_empty());
    }
}
