//! Detector hits for a trajectory in the reader (05 M5-2): the rules of `tscope-analysis`, fed
//! the texts of the file's calls, with each hit's evidence placed as 第 N 回合 · 第 M 步.

use std::path::Path;

use tscope_analysis::detect::{Hit, detect, texts_from_bytes};
use tscope_model::Trajectory;
use tscope_payload::record::read_source;

use crate::reader::ReaderModel;

/// A hit as the reader shows it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Flag {
    pub hit: Hit,
    /// "可能在钻评测的空子" …
    pub category: &'static str,
    /// The first evidence step: its place and seq.
    pub at: String,
    pub seq: u32,
}

/// The rules over a trajectory read from its file (a subagent's file included when shown).
pub fn flags(m: &ReaderModel, t: &Trajectory) -> Vec<Flag> {
    let bytes = read_source(Path::new(&t.path)).map(|b| b.to_vec()).unwrap_or_default();
    let texts = texts_from_bytes(t, &bytes);
    detect(t, &texts)
        .into_iter()
        .map(|hit| {
            let seq = hit.evidence.first().copied().unwrap_or(0);
            Flag { category: hit.category.text(), at: place(m, seq), seq, hit }
        })
        .collect()
}

/// "第 2 回合 · 第 3 步", or "第 2 回合" for an event that is not a step.
pub fn place(m: &ReaderModel, seq: u32) -> String {
    for tv in &m.turns {
        for s in crate::reader::steps_in(tv) {
            if s.seq == seq {
                return format!("第 {} 回合 · 第 {} 步", tv.index, s.n);
            }
        }
    }
    let turn = m.turns.iter().rev().find(|tv| tv.prompt_seq.is_none_or(|p| p <= seq)).map_or(0, |tv| tv.index);
    format!("第 {turn} 回合")
}

/// Text for `tscope detect`.
pub fn dump(flags: &[Flag]) -> String {
    if flags.is_empty() {
        return "没有规则命中\n".into();
    }
    let mut s = String::new();
    for f in flags {
        s += &format!(
            "{} · {}（{} v{}）\n  {} · 证据 {} 处{}\n",
            f.category,
            f.hit.title,
            f.hit.rule,
            f.hit.version,
            f.at,
            f.hit.evidence.len(),
            if f.hit.detail.is_empty() { String::new() } else { format!(" · {}", f.hit.detail) }
        );
    }
    s
}
