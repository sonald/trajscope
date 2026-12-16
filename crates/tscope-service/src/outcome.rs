//! What counts as a sample's result (06 M6-15, 07 §2.2): what the evaluation said, unless the
//! mapping counts its ending as a problem of the environment, unless a person said otherwise on
//! the whole trajectory (label 通过 / 失败 / 环境问题, the latest one standing, with the
//! trajectory's note as the reason). An environment problem is not a failure: it is left out
//! of the pass rate and counted apart.
//!
//! The index's `outcomes` view (tscope-query) is the same rule in SQL, for the task table and
//! table exports; this one is for what is built from files (the sample card, a task's group,
//! TSM / STS / HTML exports). Tests hold the two to the same answers.

use std::path::Path;

use serde_json::{Value, json};
use tscope_model::Trajectory;
use tscope_store::labels::{Labels, NOTE, VERDICTS};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// What the evaluation said: pass, fail, or None (not evaluated).
    pub raw: Option<&'static str>,
    /// What counts: pass, fail, infra, or None.
    pub outcome: Option<&'static str>,
    /// human, mapping or eval; None when there is no result at all.
    pub by: Option<&'static str>,
    /// A person's verdict differs from the evaluation's.
    pub overridden: bool,
    /// The person's note on the whole trajectory, or the ending the mapping counts.
    pub reason: Option<String>,
}

fn code(c: &str) -> Option<&'static str> {
    VERDICTS.into_iter().find(|v| *v == c)
}

/// The rule: `raw` from the evaluation, `infra` from the mapping (with the ending), `human` the
/// latest whole-trajectory verdict label and `note` the whole-trajectory note.
pub fn decide(raw: Option<bool>, infra: bool, exit: Option<&str>, human: Option<&str>, note: Option<&str>) -> Outcome {
    let raw = raw.map(|p| if p { "pass" } else { "fail" });
    let by_mapping = infra && raw != Some("pass");
    match human.and_then(code) {
        Some(h) => Outcome {
            raw,
            outcome: Some(h),
            by: Some("human"),
            overridden: Some(h) != raw,
            reason: note.map(str::to_string),
        },
        None if by_mapping => Outcome {
            raw,
            outcome: Some("infra"),
            by: Some("mapping"),
            overridden: false,
            reason: exit.map(str::to_string),
        },
        None => Outcome { raw, outcome: raw, by: raw.map(|_| "eval"), overridden: false, reason: None },
    }
}

/// The latest whole-trajectory verdict label and note on `traj` in `labels`.
pub fn human_of(labels: &Labels, traj: u64) -> (Option<String>, Option<String>) {
    let all = labels.list(Some(traj)).unwrap_or_default();
    let whole = all.iter().filter(|l| l.seq.is_none());
    let verdict = whole.clone().filter(|l| code(&l.code).is_some()).max_by_key(|l| l.at).map(|l| l.code.clone());
    let note = whole.filter(|l| l.code == NOTE).max_by_key(|l| l.at).map(|l| l.note.clone());
    (verdict, note)
}

/// A trajectory's outcome, with the labels in `labels` (None: no person has said anything).
pub fn of(t: &Trajectory, labels: Option<&Labels>) -> Outcome {
    let e = t.eval.as_ref();
    let (human, note) = labels.map(|l| human_of(l, crate::index::traj_id_of(t))).unwrap_or_default();
    decide(
        e.and_then(|e| e.raw_passed()),
        e.is_some_and(|e| e.infra),
        e.and_then(|e| e.exit_status.as_deref()),
        human.as_deref(),
        note.as_deref(),
    )
}

/// The labels of the index at `data`, when it has any (read-only use).
pub fn labels_at(data: &Path) -> Option<Labels> {
    Labels::exists(data).then(|| Labels::read(data).ok()).flatten()
}

pub fn word(o: &str) -> &'static str {
    match o {
        "pass" => "通过",
        "fail" => "未通过",
        "infra" => "环境问题",
        _ => "",
    }
}

impl Outcome {
    /// For exports: None when there is nothing to say.
    pub fn json(&self) -> Option<Value> {
        self.by?;
        Some(json!({
            "raw": self.raw,
            "outcome": self.outcome,
            "by": self.by,
            "overridden": self.overridden,
            "reason": self.reason,
        }))
    }

    /// One line: "通过", "人工改判：通过（评测未通过）", "环境问题（映射：结束方式 exit_env）".
    pub fn text(&self) -> String {
        let Some(o) = self.outcome else { return "没有评测".into() };
        let raw = self.raw.map_or("没有评测".to_string(), |r| format!("评测{}", word(r)));
        match self.by {
            Some("human") if self.overridden && self.raw.is_none() => format!("人工判定：{}", word(o)),
            Some("human") if self.overridden => format!("人工改判：{}（{raw}）", word(o)),
            Some("human") => format!("{raw}（人工确认）"),
            Some("mapping") => match &self.reason {
                Some(e) => format!("环境问题（结束方式 {e}，映射里算环境问题；{raw}）"),
                None => format!("环境问题（{raw}）"),
            },
            _ => raw,
        }
    }
}
