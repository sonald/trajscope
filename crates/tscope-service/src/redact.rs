//! Redacting a whole JSONL file (05 M6-1): `tscope redact`. Each line that is JSON is gone over
//! as JSON text (keys too), so that only the strings found change: key order, spacing and line
//! endings stay as they were, and the file reads the same. A line that is not JSON is gone over
//! as text. One [`Redactor`] for the file, so the preview and the written file agree.

use std::path::Path;

use anyhow::{Context, Result};
use tscope_analysis::redact::{Change, NOT_COVERED, Redactor, VERSION, shown_field};

/// The file, redacted, and what was changed. A line that is not UTF-8 is written back as it
/// was (an adapter reads it as a broken line either way); `left` counts them.
pub fn file(path: &Path, skip: &[String]) -> Result<Redacted> {
    let bytes = std::fs::read(path).with_context(|| format!("读不了 {}", path.display()))?;
    let mut r = Redactor::new(skip.iter().cloned());
    let pieces: Vec<&[u8]> = bytes.split_inclusive(|b| *b == b'\n').collect();
    let body = |piece: &[u8]| -> usize {
        let mut n = piece.len();
        while n > 0 && matches!(piece[n - 1], b'\n' | b'\r') {
            n -= 1;
        }
        n
    };
    for (i, piece) in pieces.iter().enumerate() {
        if let Ok(line) = std::str::from_utf8(&piece[..body(piece)]) {
            r.learn(line, &format!("第 {} 行", i + 1));
        }
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut left = 0;
    for (i, piece) in pieces.iter().enumerate() {
        let n = body(piece);
        let Ok(line) = std::str::from_utf8(&piece[..n]) else {
            left += 1;
            out.extend_from_slice(piece);
            continue;
        };
        let at = format!("第 {} 行", i + 1);
        let done = match line.trim().is_empty() {
            true => None,
            false => r.json_text(line, &at),
        };
        out.extend_from_slice(done.unwrap_or_else(|| r.text(line, &at)).as_bytes());
        out.extend_from_slice(&piece[n..]);
    }
    Ok(Redacted { bytes: out, changes: r.changes(), left })
}

/// What [`file`] gives back.
pub struct Redacted {
    pub bytes: Vec<u8>,
    pub changes: Vec<Change>,
    /// Lines that are not UTF-8, written back as they were (not gone over).
    pub left: usize,
}

/// The preview: one line per value found, never the value itself.
pub fn dump(changes: &[Change]) -> String {
    let mut s = format!("脱敏规则第 {VERSION} 版：找到 {} 处要改的\n", changes.len());
    for c in changes {
        s += &format!(
            "{}  {}·{}  {}  → {}  {} 次，{}{}{}\n",
            c.id,
            c.kind.text(),
            c.name,
            c.masked,
            c.placeholder,
            c.count,
            c.first_at,
            c.field.as_deref().map(|f| format!("（{}）", shown_field(f))).unwrap_or_default(),
            if c.skipped { "  跳过" } else { "" }
        );
    }
    s += NOT_COVERED;
    s += "\n要跳过某一处，把它开头的编号传给 --skip。\n";
    s
}

/// Only how many per rule, and under which keys: for checking the rules on real data.
pub fn counts(changes: &[Change]) -> String {
    use std::collections::BTreeMap;
    let mut by: BTreeMap<(&str, String), (usize, usize)> = BTreeMap::new();
    for c in changes {
        let e = by.entry((c.rule, c.field.as_deref().map_or("-", shown_field).to_string())).or_default();
        e.0 += 1;
        e.1 += c.count;
    }
    by.iter().map(|((r, f), (n, k))| format!("{r}\t{f}\t不同的值 {n}\t出现 {k}\n")).collect()
}
