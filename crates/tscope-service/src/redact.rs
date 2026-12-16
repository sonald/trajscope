//! Redacting a whole JSONL file (05 M6-1): `tscope redact`. Each line that is JSON is gone over
//! as JSON text (keys too), so that only the strings found change: key order, spacing and line
//! endings stay as they were, and the file reads the same. A line that is not JSON is gone over
//! as text. One [`Redactor`] for the file, so the preview and the written file agree.

use std::path::Path;

use anyhow::{Context, Result};
use tscope_analysis::redact::{Change, NOT_COVERED, Redactor, VERSION, shown_field};

/// The file, redacted, and what was changed.
pub fn file(path: &Path, skip: &[String]) -> Result<(String, Vec<Change>)> {
    let bytes = std::fs::read(path).with_context(|| format!("读不了 {}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut r = Redactor::new(skip.iter().cloned());
    for (i, line) in text.lines().enumerate() {
        r.learn(line, &format!("第 {} 行", i + 1));
    }
    let mut out = String::with_capacity(text.len());
    for (i, piece) in text.split_inclusive('\n').enumerate() {
        let body = piece.trim_end_matches(['\n', '\r']);
        let at = format!("第 {} 行", i + 1);
        let done = match body.trim().is_empty() {
            true => None,
            false => r.json_text(body, &at),
        };
        out.push_str(&done.unwrap_or_else(|| r.text(body, &at)));
        out.push_str(&piece[body.len()..]);
    }
    Ok((out, r.changes()))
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
