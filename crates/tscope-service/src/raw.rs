//! The 原文 page (design/v4 B1): the session file line by line. Each line gets one row
//! (kind, a short summary, time, size), the whole file is drawn as a column beside them (the
//! session strip turned on its side), and the picked line's record is shown on the right.
//!
//! Records that never become events (progress, file snapshots, attachments) are lines too, so
//! the list comes from the file's own line index, not from the events. Lines are summarised
//! only when shown.

use std::collections::HashMap;
use std::io::{self, Read};
use std::path::Path;

use serde::Serialize;
use serde_json::Value;
use tscope_model::{EventKind, Millis, ToolKind, Trajectory};
use tscope_payload::record::{is_zstd, read_at, read_source};

use crate::reader::{ReaderModel, rel};

/// Where each line of a file is: (offset, length without the newline).
#[derive(Clone, Debug, Default)]
pub struct LineIndex {
    pub size: u64,
    pub lines: Vec<(u64, u32)>,
}

/// Every line of the file. Reads it once, in blocks (a compressed file is read whole).
pub fn index_lines(path: &Path) -> io::Result<LineIndex> {
    let mut lines = Vec::new();
    let mut start = 0u64;
    let mut at = 0u64;
    let mut scan = |chunk: &[u8], lines: &mut Vec<(u64, u32)>| {
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'\n' {
                let end = at + i as u64;
                lines.push((start, trim_len(end - start)));
                start = end + 1;
            }
        }
        at += chunk.len() as u64;
    };
    if is_zstd(path) {
        let whole = read_source(path)?;
        scan(&whole, &mut lines);
    } else {
        let mut f = std::fs::File::open(path)?;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            scan(&buf[..n], &mut lines);
        }
    }
    let size = at;
    if size > start {
        lines.push((start, trim_len(size - start)));
    }
    Ok(LineIndex { size, lines })
}

fn trim_len(n: u64) -> u32 {
    n.min(u32::MAX as u64) as u32
}

/// What a line is, by colour: the model's output, a tool's result, a failed one, what you
/// wrote, anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RawKind {
    Model,
    Tool,
    Fail,
    You,
    Other,
}

impl RawKind {
    pub fn label(self) -> &'static str {
        match self {
            RawKind::Model => "模型",
            RawKind::Tool => "工具结果",
            RawKind::Fail => "工具结果",
            RawKind::You => "你",
            RawKind::Other => "其他",
        }
    }
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RawRow {
    /// From 1.
    pub line: u32,
    pub kind: RawKind,
    pub label: String,
    /// "调用 Bash · cargo check -p config", "结果 · 退出码 101 · test result: FAILED".
    pub text: String,
    /// "18:08:31".
    pub clock: String,
    /// "0.7 KB".
    pub size: String,
    /// The reader's turn the line is in (a line between events goes with the one before).
    pub turn: Option<usize>,
    /// The first event on the line.
    pub seq: Option<u32>,
}

/// The events of a file by line, and the turn each line is in.
pub struct Lines {
    pub index: LineIndex,
    /// (line, seq) of every event, by line.
    events: Vec<(u32, u32)>,
    /// (first seq, turn index), by seq.
    turns: Vec<(u32, usize)>,
}

impl Lines {
    pub fn new(t: &Trajectory, m: &ReaderModel) -> io::Result<Lines> {
        let index = index_lines(Path::new(&t.path))?;
        let mut events: Vec<(u32, u32)> = t.events.iter().map(|e| (e.span.line, e.seq)).collect();
        events.sort();
        let mut turns: Vec<(u32, usize)> = m
            .turns
            .iter()
            .filter_map(|turn| {
                let first = turn.prompt_seq.into_iter().chain(turn.calls.first().map(|c| c.seq)).min()?;
                Some((first, turn.index))
            })
            .collect();
        turns.sort();
        Ok(Lines { index, events, turns })
    }

    pub fn len(&self) -> u32 {
        self.index.lines.len() as u32
    }

    pub fn is_empty(&self) -> bool {
        self.index.lines.is_empty()
    }

    /// The events on a line, in order.
    pub fn events_on(&self, line: u32) -> impl Iterator<Item = u32> + '_ {
        let i = self.events.partition_point(|&(l, _)| l < line);
        self.events[i..].iter().take_while(move |&&(l, _)| l == line).map(|&(_, s)| s)
    }

    /// The last event on or before a line.
    pub fn event_at_or_before(&self, line: u32) -> Option<u32> {
        let i = self.events.partition_point(|&(l, _)| l <= line);
        i.checked_sub(1).map(|i| self.events[i].1)
    }

    /// The line an event is on.
    pub fn line_of(&self, seq: u32, t: &Trajectory) -> Option<u32> {
        t.event(seq).map(|e| e.span.line)
    }

    /// The turn of an event.
    pub fn turn_of_seq(&self, seq: u32) -> Option<usize> {
        let i = self.turns.partition_point(|&(s, _)| s <= seq);
        i.checked_sub(1).map(|i| self.turns[i].1)
    }

    /// The turn a line is in.
    pub fn turn_of_line(&self, line: u32) -> Option<usize> {
        self.event_at_or_before(line).and_then(|s| self.turn_of_seq(s))
    }

    /// Rows `from..from + count` (lines from 1).
    pub fn rows(&self, t: &Trajectory, from: u32, count: u32, tz: i32) -> Vec<RawRow> {
        let last = self.len();
        (from.max(1)..=(from.max(1) + count.saturating_sub(1)).min(last)).map(|l| self.row(t, l, tz)).collect()
    }

    pub fn row(&self, t: &Trajectory, line: u32, tz: i32) -> RawRow {
        let (offset, len) = self.index.lines.get(line as usize - 1).copied().unwrap_or((0, 0));
        let seqs: Vec<u32> = self.events_on(line).collect();
        let cwd = t.cwd.as_deref();
        let (kind, text, ts) = match seqs.first().and_then(|&s| t.event(s)) {
            Some(e) => {
                let (kind, mut text) = summary(t, &e.kind, cwd);
                let results = seqs
                    .iter()
                    .filter(|&&s| matches!(t.event(s).map(|e| &e.kind), Some(EventKind::ToolResult { .. })))
                    .count();
                if results > 1 {
                    text.push_str(&format!("（共 {results} 个结果）"));
                }
                (kind, text, e.ts)
            }
            None => {
                let bytes = read_at(Path::new(&t.path), offset, len.min(256 * 1024)).unwrap_or_default();
                let (text, ts) = other_line(&bytes);
                (RawKind::Other, text, ts)
            }
        };
        let label = if matches!(kind, RawKind::Other) && text.starts_with("坏行") {
            "坏行".to_string()
        } else {
            kind.label().to_string()
        };
        RawRow {
            line,
            kind,
            label,
            text,
            clock: ts.map(|ts| crate::nav::clock_secs(ts, tz)).unwrap_or_default(),
            size: size_text(len as u64),
            turn: self.turn_of_line(line),
            seq: seqs.first().copied(),
        }
    }

    /// The whole file in `cells` pieces, top to bottom: what each piece mostly is (a failed
    /// result anywhere wins its piece) and its turn.
    pub fn column(&self, t: &Trajectory, cells: usize) -> Vec<(RawKind, Option<usize>)> {
        let n = self.len() as usize;
        if n == 0 || cells == 0 {
            return Vec::new();
        }
        // Kind of every line that has an event; the rest are Other.
        let mut kinds: HashMap<u32, RawKind> = HashMap::new();
        for &(line, seq) in &self.events {
            let Some(e) = t.event(seq) else { continue };
            let k = kind_of(t, &e.kind);
            let slot = kinds.entry(line).or_insert(k);
            if k == RawKind::Fail || *slot == RawKind::Other {
                *slot = k;
            }
        }
        let cells = cells.min(n);
        (0..cells)
            .map(|c| {
                let (a, b) = (c * n / cells + 1, ((c + 1) * n / cells).max(c * n / cells + 1));
                let mut count: [usize; 5] = [0; 5];
                for l in a..=b {
                    let k = kinds.get(&(l as u32)).copied().unwrap_or(RawKind::Other);
                    count[k as usize] += 1;
                }
                let kind = if count[RawKind::Fail as usize] > 0 {
                    RawKind::Fail
                } else {
                    [RawKind::Model, RawKind::Tool, RawKind::You, RawKind::Other]
                        .into_iter()
                        .max_by_key(|k| (count[*k as usize], *k == RawKind::You))
                        .unwrap_or(RawKind::Other)
                };
                (kind, self.turn_of_line(a as u32))
            })
            .collect()
    }
}

fn kind_of(t: &Trajectory, k: &EventKind) -> RawKind {
    match k {
        EventKind::Prompt { .. } | EventKind::Interrupt => RawKind::You,
        EventKind::AgentText { .. } | EventKind::Thinking { .. } | EventKind::ToolCall(_) => RawKind::Model,
        EventKind::ToolResult { call_seq } => match t.event(*call_seq).map(|e| &e.kind) {
            Some(EventKind::ToolCall(c)) if c.result.as_ref().is_some_and(|r| r.is_error) => RawKind::Fail,
            _ => RawKind::Tool,
        },
        EventKind::Broken { .. } => RawKind::Fail,
        _ => RawKind::Other,
    }
}

fn first_line(s: &str, max: usize) -> String {
    let l = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if l.chars().count() > max { format!("{}…", l.chars().take(max).collect::<String>()) } else { l.to_string() }
}

/// An event's kind and one line about it.
fn summary(t: &Trajectory, k: &EventKind, cwd: Option<&str>) -> (RawKind, String) {
    let kind = kind_of(t, k);
    let text = match k {
        EventKind::Prompt { text, .. } => format!("说 · {}", first_line(text, 60)),
        EventKind::Interrupt => "中断".to_string(),
        EventKind::AgentText { text } => format!("文字 · {}", first_line(text, 60)),
        EventKind::Thinking { text, .. } if text.trim().is_empty() => "思考 · 只有签名".to_string(),
        EventKind::Thinking { text, .. } => format!("思考 · {} 字", text.chars().count()),
        EventKind::ToolCall(c) => {
            let what = c
                .command
                .as_deref()
                .map(|s| first_line(s, 60))
                .or_else(|| c.path.as_deref().map(|p| rel(p, cwd)))
                .or_else(|| c.pattern.clone())
                .or_else(|| c.description.clone())
                .unwrap_or_default();
            if what.is_empty() { format!("调用 {}", c.name) } else { format!("调用 {} · {what}", c.name) }
        }
        EventKind::ToolResult { call_seq } => match t.event(*call_seq).map(|e| &e.kind) {
            Some(EventKind::ToolCall(c)) => format!("结果 · {}", result_text(c)),
            _ => "结果".to_string(),
        },
        EventKind::Compaction { .. } => "压缩上下文".to_string(),
        EventKind::Away { .. } => "离开时的摘要".to_string(),
        EventKind::Branch { .. } => "回到前面重来".to_string(),
        EventKind::LocalCommand { text } => format!("命令 · {}", first_line(text, 60)),
        EventKind::Meta { record_type } => record_type.clone(),
        EventKind::Unknown { record_type } => format!("未识别的记录 · {record_type}"),
        EventKind::Broken { reason } => format!("坏行 · {reason:?}"),
    };
    (kind, text)
}

/// "退出码 101 · test result: FAILED", "64 行", "已修改", "Finished dev profile in 7.9s".
fn result_text(c: &tscope_model::ToolCall) -> String {
    let Some(r) = &c.result else { return "没有结果".to_string() };
    let body = format!("{}\n{}", r.head, r.tail);
    let last = body.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with("Exit code")).unwrap_or("");
    let key = body
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("test result:") || l.starts_with("error") || l.contains("FAILED"))
        .unwrap_or(last);
    let cut = |s: &str| first_line(s, 50);
    if r.interrupted {
        return "被中断".to_string();
    }
    if r.is_error {
        return match r.exit_code {
            Some(code) if !key.is_empty() => format!("退出码 {code} · {}", cut(key)),
            Some(code) => format!("退出码 {code}"),
            None if !key.is_empty() => format!("出错 · {}", cut(key)),
            None => "出错".to_string(),
        };
    }
    match c.kind {
        ToolKind::Read => format!("{} 行", body.lines().count().max(1)),
        ToolKind::Edit => "已修改".to_string(),
        ToolKind::Write => "已写入".to_string(),
        _ if !last.is_empty() => cut(last),
        _ => "没有输出".to_string(),
    }
}

/// A line no event came from: its record type, said plainly, and its time.
fn other_line(bytes: &[u8]) -> (String, Option<Millis>) {
    let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
        return ("坏行 · 不是完整的 JSON".to_string(), None);
    };
    let s = |p: &str| v.pointer(p).and_then(Value::as_str);
    let ts = s("/timestamp").and_then(tscope_adapters::parse_iso_millis);
    let text = match s("/type").unwrap_or("") {
        "progress" => format!("进度 · {}", s("/data/type").unwrap_or("")),
        "file-history-snapshot" => "附件 · 文件快照".to_string(),
        "attachment" => format!("附件 · {}", s("/attachment/type").unwrap_or("")),
        "system" => format!("系统 · {}", s("/subtype").unwrap_or("")),
        "summary" => "摘要".to_string(),
        "user" | "assistant" if v.get("isSidechain").and_then(Value::as_bool) == Some(true) => {
            "旁支（子代理的记录）".to_string()
        }
        "" => "没有 type 的记录".to_string(),
        other => other.to_string(),
    };
    (text, ts)
}

/// "0.7 KB", "1.8 MB", "312 B".
pub fn size_text(n: u64) -> String {
    match n {
        0..1000 => format!("{n} B"),
        1000..1_000_000 => format!("{:.1} KB", n as f64 / 1024.0),
        _ => format!("{:.1} MB", n as f64 / (1024.0 * 1024.0)),
    }
}
