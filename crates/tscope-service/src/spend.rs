//! 这个月花在模型上 (设置 › 模型, design/v4 b3-settings): one line per question, summary,
//! judged trajectory or written query actually sent (a cached answer costs nothing and is not
//! written), in `<index>/spend.jsonl`. Nothing of what was sent is kept here: the feature, the
//! tokens the service counted and what they cost at the prices set for the model.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    /// 问这条会话.
    Ask,
    /// 回合摘要.
    Summaries,
    /// 判定列 (one line per trajectory judged).
    Judge,
    /// 用一句话问.
    Tql,
}

/// The features in the order the page lists them, with their names.
pub const FEATURES: [(Feature, &str); 4] = [
    (Feature::Ask, "问这条会话"),
    (Feature::Summaries, "回合摘要"),
    (Feature::Judge, "判定列"),
    (Feature::Tql, "用一句话问"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Line {
    at: i64,
    feature: Feature,
    input: u64,
    output: u64,
    /// None: no price is set for the model.
    #[serde(default)]
    usd: Option<f64>,
}

pub fn path(data: &Path) -> PathBuf {
    data.join("spend.jsonl")
}

/// Write one line (best effort: a send that went through is not failed over its bookkeeping).
pub fn record(data: &Path, feature: Feature, input: u64, output: u64, usd: Option<f64>, at: i64) {
    let line = Line { at, feature, input, output, usd };
    let Ok(text) = serde_json::to_string(&line) else { return };
    let _ = std::fs::create_dir_all(data);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path(data)) {
        let _ = writeln!(f, "{text}");
    }
}

/// The month as the settings page shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Month {
    /// "$6.36".
    pub usd_text: String,
    /// "3.1 M token".
    pub tokens_text: String,
    /// Every feature, in [`FEATURES`] order, even when unused.
    pub lines: Vec<FeatureLine>,
    /// Anything was sent this month.
    pub any: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FeatureLine {
    pub name: String,
    pub count: usize,
    pub usd: f64,
    /// "23 次 · $1.12", "3 次 · 价格未知", "0 次".
    pub text: String,
}

/// What was spent in the calendar month of `now` (in the time zone `tz_offset_min`).
pub fn month(data: &Path, now: i64, tz_offset_min: i32) -> Month {
    let (y, m, _) = crate::home::civil(now, tz_offset_min);
    let text = std::fs::read_to_string(path(data)).unwrap_or_default();
    let lines: Vec<Line> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Line>(l).ok())
        .filter(|l| {
            let (ly, lm, _) = crate::home::civil(l.at, tz_offset_min);
            (ly, lm) == (y, m)
        })
        .collect();
    // (An empty sum of floats is -0.0.)
    let usd: f64 = lines.iter().filter_map(|l| l.usd).sum::<f64>() + 0.0;
    let tokens: u64 = lines.iter().map(|l| l.input + l.output).sum();
    let per = FEATURES
        .iter()
        .map(|(f, name)| {
            let mine: Vec<&Line> = lines.iter().filter(|l| l.feature == *f).collect();
            let usd: f64 = mine.iter().filter_map(|l| l.usd).sum::<f64>() + 0.0;
            let priced = mine.iter().any(|l| l.usd.is_some());
            let text = match (mine.len(), priced) {
                (0, _) => "0 次".to_string(),
                (n, true) => format!("{n} 次 · ${usd:.2}"),
                (n, false) => format!("{n} 次 · 价格未知"),
            };
            FeatureLine { name: name.to_string(), count: mine.len(), usd, text }
        })
        .collect();
    Month { usd_text: format!("${usd:.2}"), tokens_text: tokens_text(tokens), lines: per, any: !lines.is_empty() }
}

/// "3.1 M token", "48 K token", "900 token".
pub fn tokens_text(n: u64) -> String {
    if n >= 100_000 {
        format!("{:.1} M token", n as f64 / 1e6)
    } else if n >= 1_000 {
        format!("{} K token", (n as f64 / 1e3).round() as u64)
    } else {
        format!("{n} token")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_adds_up_by_feature() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        // 2026-12-12 21:45 at +08:00, and a line from November that does not count.
        let now = 1_765_547_100_000 + 365 * 86_400_000;
        record(d, Feature::Judge, 10_000, 500, Some(0.04), now - 3_600_000);
        record(d, Feature::Judge, 20_000, 500, Some(0.07), now - 7_200_000);
        record(d, Feature::Ask, 3_000, 900, Some(0.03), now - 60_000);
        record(d, Feature::Tql, 800, 100, None, now - 60_000);
        record(d, Feature::Ask, 1_000_000, 0, Some(9.0), now - 40 * 86_400_000);
        let m = month(d, now, 8 * 60);
        assert!(m.any);
        assert_eq!(m.usd_text, "$0.14");
        assert_eq!(m.tokens_text, "36 K token");
        let texts: Vec<&str> = m.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["1 次 · $0.03", "0 次", "2 次 · $0.11", "1 次 · 价格未知"]);
        assert_eq!(tokens_text(3_100_000), "3.1 M token");
        // Nothing yet: every feature still listed.
        let empty = month(&d.join("none"), now, 0);
        assert!(!empty.any && empty.lines.len() == 4 && empty.usd_text == "$0.00");
    }
}
