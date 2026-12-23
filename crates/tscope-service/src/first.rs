//! 第一次打开 (design/v4 b2-first, b3-states): each folder sessions are read from, as both
//! apps show it, and the terminal's 添加目录 box (no file picker there: a path, Tab completes).

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::index::SourceState;

/// How many months of bars at most (the desktop's axis is as long).
pub const MONTHS: i64 = 36;

/// One folder on the page.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    /// "Claude Code", or "我加的目录".
    pub name: String,
    /// "~/.claude/projects"
    pub path: String,
    /// "209", "…" while it is looked for, "" when it is not there.
    pub count: String,
    /// "个会话 · 2025-04 起", "正在查找…".
    pub sub: String,
    /// Not there, or nothing in it: the row says so instead of counting.
    pub missing: bool,
    /// "不用 Codex 就不管它", for a missing folder.
    pub missing_note: String,
    /// The index bar, 0–1.
    pub fill: f32,
    /// "建索引 180 / 210", "已建好", "" (missing or still looked for).
    pub index: String,
    /// Sessions by month (year × 12 + month from 0), oldest first.
    pub months: Vec<(i64, usize)>,
}

pub fn line(s: &SourceState, home: Option<&Path>) -> Line {
    let label = crate::sources::label(s.source.harness);
    let missing = s.scanned && (!s.exists || s.sessions == 0);
    let since = s.months.first().map(|m| format!(" · {}-{:02} 起", m.0.div_euclid(12), m.0.rem_euclid(12) + 1));
    let (count, sub) = match (s.scanned, missing) {
        (false, _) => ("…".to_string(), "正在查找…".to_string()),
        (true, true) => (String::new(), String::new()),
        (true, false) => (s.sessions.to_string(), format!("个会话{}", since.unwrap_or_default())),
    };
    let (fill, index) = if !s.scanned || missing {
        (0.0, String::new())
    } else if s.finished {
        (1.0, "已建好".to_string())
    } else {
        let pct = if s.total == 0 { 0.0 } else { s.done as f32 / s.total as f32 };
        (pct, format!("建索引 {} / {}", s.done, s.total))
    };
    Line {
        name: if s.source.added { "我加的目录".into() } else { label.into() },
        path: s.source.shown_path(home),
        count,
        sub,
        missing,
        missing_note: if s.source.added {
            "这个目录不在了".into()
        } else {
            format!("不用 {label} 就不管它")
        },
        fill,
        index,
        months: s.months.clone(),
    }
}

/// The month axis every folder's bars stand on: (oldest, months), at most [`MONTHS`] and at
/// most `fit`, ending this month (`now`).
pub fn axis(lines: &[Line], now: i64, fit: i64) -> (i64, i64) {
    let oldest = lines.iter().filter_map(|l| l.months.first().map(|m| m.0)).min().unwrap_or(now);
    let oldest = oldest.max(now - MONTHS + 1).max(now - fit.max(1) + 1);
    (oldest, (now - oldest + 1).max(1))
}

/// "~/…" read as the home folder.
pub fn expand(text: &str, home: Option<&Path>) -> PathBuf {
    let t = text.trim();
    match (t.strip_prefix('~'), home) {
        (Some(rest), Some(h)) if rest.is_empty() || rest.starts_with('/') => h.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(t),
    }
}

/// Tab in the 添加目录 box: the folders under what is typed that start with its last part,
/// completed as far as they agree (a lone one gets its `/`). Hidden folders only when the
/// part starts with a dot. The text as it was when nothing matches.
pub fn complete(text: &str, home: Option<&Path>) -> String {
    let (dir_part, stem) = match text.rfind('/') {
        Some(i) => (&text[..=i], &text[i + 1..]),
        None if text == "~" => return "~/".into(),
        None => ("", text),
    };
    let dir = if dir_part.is_empty() { PathBuf::from(".") } else { expand(dir_part, home) };
    let Ok(read) = std::fs::read_dir(&dir) else { return text.to_string() };
    let mut names: Vec<String> = read
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) || e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(stem) && (stem.starts_with('.') || !n.starts_with('.')))
        .collect();
    names.sort();
    match names.as_slice() {
        [] => text.to_string(),
        [one] => format!("{dir_part}{one}/"),
        many => {
            let first = &many[0];
            let mut n = first.len();
            for other in &many[1..] {
                n = n.min(first.bytes().zip(other.bytes()).take_while(|(a, b)| a == b).count());
            }
            while !first.is_char_boundary(n) {
                n -= 1;
            }
            format!("{dir_part}{}", &first[..n])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_completes_folders_as_far_as_they_agree() {
        let d = tempfile::tempdir().unwrap();
        for n in ["backup/codex-sessions", "backup/codex-old", "backup/notes", "backup/.hidden"] {
            std::fs::create_dir_all(d.path().join(n)).unwrap();
        }
        std::fs::write(d.path().join("backup/codex-file"), "").unwrap();
        let home = Some(d.path());
        assert_eq!(complete("~", home), "~/");
        assert_eq!(complete("~/ba", home), "~/backup/");
        assert_eq!(complete("~/backup/co", home), "~/backup/codex-");
        assert_eq!(complete("~/backup/codex-s", home), "~/backup/codex-sessions/");
        assert_eq!(complete("~/backup/.h", home), "~/backup/.hidden/");
        assert_eq!(complete("~/backup/zz", home), "~/backup/zz");
        assert_eq!(expand("~/backup", home), d.path().join("backup"));
        assert_eq!(expand("/tmp/x", home), PathBuf::from("/tmp/x"));
    }

    #[test]
    fn the_axis_ends_this_month_and_drops_the_oldest_first() {
        let l = |m: i64| Line {
            name: String::new(),
            path: String::new(),
            count: String::new(),
            sub: String::new(),
            missing: false,
            missing_note: String::new(),
            fill: 0.0,
            index: String::new(),
            months: vec![(m, 1)],
        };
        let now = 2026 * 12 + 11;
        assert_eq!(axis(&[l(now - 20), l(now - 3)], now, 100), (now - 20, 21));
        assert_eq!(axis(&[l(now - 20)], now, 12), (now - 11, 12));
        assert_eq!(axis(&[l(now - 80)], now, 100), (now - MONTHS + 1, MONTHS));
        assert_eq!(axis(&[], now, 100), (now, 1));
    }
}
