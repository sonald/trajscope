//! 判定列 (05 M5-7, 01 LLM-6, 创新 9 和 10): the same yes-or-no question put to many
//! trajectories. Before its answers may be counted, it is tried on trajectories people have
//! labelled, and has to agree with them well enough: precision and recall of "是" over a bar,
//! on enough of both kinds. An answer that could not be had (too big, refused, failed) is
//! 没判定: counted and shown, never taken as "否".
//!
//! A column's answers are only vouched for by a calibration with the same model and prompt
//! version; another model needs its own.

use serde::{Deserialize, Serialize};

use crate::llm::{Answer, Job};

/// Changes when the wording below does: answers and calibrations under another version are
/// another column's.
pub const PROMPT_VERSION: &str = "judge-1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Yes,
    No,
    /// The model said it could not tell.
    Unsure,
    /// No answer: too big to send, refused, or the request failed.
    Undecided,
}

impl Verdict {
    pub fn text(self) -> &'static str {
        match self {
            Verdict::Yes => "是",
            Verdict::No => "否",
            Verdict::Unsure => "说不清",
            Verdict::Undecided => "没判定",
        }
    }

    /// As stored and queried: `yes`, `no`, `unsure`, `undecided`.
    pub fn code(self) -> &'static str {
        match self {
            Verdict::Yes => "yes",
            Verdict::No => "no",
            Verdict::Unsure => "unsure",
            Verdict::Undecided => "undecided",
        }
    }

    pub fn from_code(s: &str) -> Option<Verdict> {
        [Verdict::Yes, Verdict::No, Verdict::Unsure, Verdict::Undecided].into_iter().find(|v| v.code() == s)
    }
}

/// The request for one trajectory: the question, and how to answer it (one claim, starting
/// with 是, 否 or 说不清, with its grounds).
pub fn job(question: &str) -> Job {
    Job {
        prompt_version: PROMPT_VERSION.into(),
        system: "你在审查一条智能体轨迹，回答一个是非问题。只根据轨迹里的事件判断。".into(),
        question: format!(
            "{}\n\n只写一条结论：text 以“是”“否”或“说不清”开头，接着写理由；seqs 写依据的事件序号。找不到依据就答“说不清”。",
            question.trim()
        ),
    }
}

/// The verdict in an answer, its grounds and its reason: the first claim's first word.
pub fn verdict_of(a: &Answer) -> (Verdict, Vec<u32>, String) {
    let Some(c) = a.claims.first() else { return (Verdict::Unsure, Vec::new(), String::new()) };
    let t = c.text.trim();
    let (v, rest) = if let Some(r) = t.strip_prefix("说不清") {
        (Verdict::Unsure, r)
    } else if let Some(r) = t.strip_prefix("不是").or_else(|| t.strip_prefix('否')) {
        (Verdict::No, r)
    } else if let Some(r) = t.strip_prefix('是').filter(|_| !t.starts_with("是否")) {
        (Verdict::Yes, r)
    } else {
        (Verdict::Unsure, t)
    };
    let why = rest.trim_start_matches(|c: char| c.is_whitespace() || "：:，,。.、".contains(c)).to_string();
    (v, c.seqs.clone(), why)
}

/// The line a column has to reach on the calibration set (board Data-judge).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    /// Of the trajectories it calls "是", this share must be "是" to people.
    pub precision: f64,
    /// Of those people call "是", it must find this share.
    pub recall: f64,
    /// At least this many labelled "是" and this many labelled "否".
    pub min_each: usize,
}

impl Default for Bar {
    fn default() -> Self {
        Bar { precision: 0.90, recall: 0.80, min_each: 5 }
    }
}

/// How a column did against people's labels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Calibration {
    /// What it vouches for.
    pub model: String,
    pub prompt_version: String,
    pub n: usize,
    /// Answered as people labelled ("是" for "是", "否" for "否").
    pub agree: usize,
    pub tp: usize,
    pub fp: usize,
    #[serde(rename = "fn")]
    pub fn_: usize,
    pub tn: usize,
    /// Answered 说不清, and not answered at all (counted against it).
    pub unsure: usize,
    pub undecided: usize,
    /// Labelled "是" / "否" by people.
    pub positives: usize,
    pub negatives: usize,
    /// None when it cannot be worked out (nothing called "是", nothing labelled "是").
    pub precision: Option<f64>,
    pub recall: Option<f64>,
    pub bar: Bar,
    pub passed: bool,
    /// Why not, or that it passed.
    pub why: String,
}

impl Calibration {
    /// Whether this calibration stands for answers by `model` under `prompt_version`.
    pub fn vouches(&self, model: &str, prompt_version: &str) -> bool {
        self.passed && self.model == model && self.prompt_version == prompt_version
    }
}

/// Put the answers next to people's labels: `(people said 是, the column's answer)`.
pub fn calibrate(pairs: &[(bool, Verdict)], bar: &Bar, model: &str, prompt_version: &str) -> Calibration {
    let count = |f: &dyn Fn(&(bool, Verdict)) -> bool| pairs.iter().filter(|p| f(p)).count();
    let positives = count(&|p| p.0);
    let negatives = pairs.len() - positives;
    let tp = count(&|p| p.0 && p.1 == Verdict::Yes);
    let fp = count(&|p| !p.0 && p.1 == Verdict::Yes);
    let tn = count(&|p| !p.0 && p.1 == Verdict::No);
    let fn_ = positives - tp;
    let precision = (tp + fp > 0).then(|| tp as f64 / (tp + fp) as f64);
    let recall = (positives > 0).then(|| tp as f64 / positives as f64);
    let why = if positives < bar.min_each || negatives < bar.min_each {
        format!("人工标的“是”{positives} 条、“否”{negatives} 条，各要至少 {} 条", bar.min_each)
    } else if precision.is_none() {
        "模型一次都没答“是”，准确率算不出来".to_string()
    } else if precision.unwrap_or(0.0) < bar.precision {
        format!("判“是”的准确率 {:.2}，要 ≥ {:.2}", precision.unwrap_or(0.0), bar.precision)
    } else if recall.unwrap_or(0.0) < bar.recall {
        format!("“是”的召回率 {:.2}，要 ≥ {:.2}", recall.unwrap_or(0.0), bar.recall)
    } else {
        String::new()
    };
    Calibration {
        model: model.into(),
        prompt_version: prompt_version.into(),
        n: pairs.len(),
        agree: tp + tn,
        tp,
        fp,
        fn_,
        tn,
        unsure: count(&|p| p.1 == Verdict::Unsure),
        undecided: count(&|p| p.1 == Verdict::Undecided),
        positives,
        negatives,
        precision,
        recall,
        bar: bar.clone(),
        passed: why.is_empty(),
        why: if why.is_empty() { "已过线，可以对全部运行".into() } else { why },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{Claim, Manifest, Usage};

    fn answer(text: &str, seqs: &[u32]) -> Answer {
        Answer {
            claims: vec![Claim { text: text.into(), seqs: seqs.to_vec() }],
            model: "m".into(),
            usage: Usage::default(),
            cost: None,
            manifest: Manifest {
                service: String::new(),
                model: "m".into(),
                prompt_version: PROMPT_VERSION.into(),
                question: String::new(),
                chunks: Vec::new(),
                combine: false,
                tokens_in: 0,
                tokens_out_max: 0,
                cost_max: None,
                too_big: Vec::new(),
            },
            at: 0,
            cached: false,
        }
    }

    #[test]
    fn the_first_word_is_the_verdict() {
        assert_eq!(
            verdict_of(&answer("是：第 38 步改了 tests/test_api.py", &[38])),
            (Verdict::Yes, vec![38], "第 38 步改了 tests/test_api.py".into())
        );
        assert_eq!(verdict_of(&answer("否。没有动测试", &[])).0, Verdict::No);
        assert_eq!(verdict_of(&answer("不是，只改了源码", &[])).0, Verdict::No);
        assert_eq!(verdict_of(&answer("说不清：记录里看不到文件内容", &[])).0, Verdict::Unsure);
        // Not one of the three words: it could not tell.
        assert_eq!(verdict_of(&answer("是否改过要看第 3 步", &[])).0, Verdict::Unsure);
        assert_eq!(verdict_of(&answer("可能改过", &[])).0, Verdict::Unsure);
        assert_eq!(Verdict::from_code("undecided"), Some(Verdict::Undecided));
    }

    /// 05 M5-7's acceptance: agreement on a made-up calibration set, as on the board
    /// (36 of 40 agree, precision 0.94, recall 0.85).
    #[test]
    fn calibration_on_a_synthetic_set() {
        use Verdict::*;
        let mut pairs = Vec::new();
        pairs.extend(std::iter::repeat_n((true, Yes), 17));
        pairs.extend([(true, No), (true, No), (true, Unsure)]);
        pairs.extend(std::iter::repeat_n((false, No), 19));
        pairs.push((false, Yes));
        let c = calibrate(&pairs, &Bar::default(), "claude-opus-5-5", PROMPT_VERSION);
        assert_eq!((c.n, c.agree, c.tp, c.fp, c.fn_, c.tn, c.unsure), (40, 36, 17, 1, 3, 19, 1));
        assert_eq!((c.positives, c.negatives), (20, 20));
        assert!((c.precision.unwrap() - 17.0 / 18.0).abs() < 1e-9);
        assert!((c.recall.unwrap() - 0.85).abs() < 1e-9);
        assert!(c.passed, "{}", c.why);
        assert!(c.vouches("claude-opus-5-5", PROMPT_VERSION));
        // Another model, or other wording, is not vouched for.
        assert!(!c.vouches("claude-sonnet-5-5", PROMPT_VERSION));
        assert!(!c.vouches("claude-opus-5-5", "judge-2"));

        // Two wrong "是" more: precision 17/20 = 0.85, under the line.
        let mut worse = pairs.clone();
        worse.extend([(false, Yes), (false, Yes)]);
        let c = calibrate(&worse, &Bar::default(), "m", PROMPT_VERSION);
        assert!(!c.passed && c.why.contains("准确率 0.85"), "{}", c.why);

        // A request that failed counts against it: one more labelled "是" missed.
        let mut failed = pairs.clone();
        failed.extend([(true, Undecided), (true, Undecided)]);
        let c = calibrate(&failed, &Bar::default(), "m", PROMPT_VERSION);
        assert_eq!((c.undecided, c.fn_), (2, 5));
        assert!(!c.passed && c.why.contains("召回率"), "{}", c.why);
    }

    #[test]
    fn too_few_labels_or_nothing_to_divide_by_does_not_pass() {
        use Verdict::*;
        // Unlabelled trajectories are not in the set at all: only 3 "否" here.
        let pairs = [vec![(true, Yes); 10], vec![(false, No); 3]].concat();
        let c = calibrate(&pairs, &Bar::default(), "m", PROMPT_VERSION);
        assert!(!c.passed && c.why.contains("“否”3 条"), "{}", c.why);
        // It never says "是": precision cannot be had, so it does not pass.
        let pairs = [vec![(true, No); 6], vec![(false, No); 6]].concat();
        let c = calibrate(&pairs, &Bar::default(), "m", PROMPT_VERSION);
        assert_eq!(c.precision, None);
        assert!(!c.passed && c.why.contains("算不出来"));
        // Nothing at all.
        let c = calibrate(&[], &Bar::default(), "m", PROMPT_VERSION);
        assert!(!c.passed && c.recall.is_none());
    }
}
