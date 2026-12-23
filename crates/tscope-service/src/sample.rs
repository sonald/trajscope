//! Reading one dataset sample (05 M3-5, board Data-rollout): the same reader, with a card on
//! top that says how the sample was scored, and its group's other samples a key away.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tscope_model::{Eval, Trajectory};

use crate::tasks::ending;

/// The first record of a dataset file (its `trajectory` header), read without the rest.
fn header(path: &Path) -> Option<Value> {
    use std::io::BufRead;
    let mut first = String::new();
    std::io::BufReader::new(fs::File::open(path).ok()?).read_line(&mut first).ok()?;
    serde_json::from_str(&first).ok()
}

/// The samples of the same task in the same dataset as `path` (itself included), in sample
/// order; empty for a file that is not a dataset sample.
pub fn siblings(path: &Path) -> Vec<PathBuf> {
    let Some(me) = header(path) else { return Vec::new() };
    // The import wrote each task's samples down (`tasks.json` beside `rows/`).
    if let (Some(task), Some(rows)) = (me.get("task_id").and_then(Value::as_str), path.parent()) {
        let index = rows.parent().map(|d| d.join("tasks.json"));
        if let Some(v) = index.and_then(|i| fs::read(i).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            let files: Vec<PathBuf> = v
                .get(task)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|f| rows.join(f))
                .collect();
            if !files.is_empty() {
                return files;
            }
        }
    }
    let key = |h: &Value| {
        (
            h.get("dataset").and_then(Value::as_str).map(str::to_string),
            h.get("task_id").and_then(Value::as_str).map(str::to_string),
        )
    };
    let mine = key(&me);
    if mine.1.is_none() {
        return vec![path.to_path_buf()];
    }
    let Some(dir) = path.parent() else { return Vec::new() };
    let mut out: Vec<(Option<u64>, PathBuf)> = fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
                .filter_map(|p| {
                    header(&p).filter(|h| key(h) == mine).map(|h| (h.get("sample").and_then(Value::as_u64), p))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out.into_iter().map(|(_, p)| p).collect()
}

/// What the card on top of a sample says.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// "题目 demo__x · 采样 3 / 4".
    pub head: String,
    /// Passed, did not, or neither (not evaluated, or the environment's problem): what counts
    /// (06 M6-15), a person's 改判 included.
    pub passed: Option<bool>,
    /// "评测未通过" / "评测通过" / "没有评测" / "人工改判：通过（评测未通过）" / "环境问题（…）".
    pub verdict: String,
    /// "奖励 0.79（file 0.5、module 0.29、entity 0）。结束方式：花费用尽。补丁改了 2 个文件，+12 −3。"
    pub detail: String,
    /// Which of the task's samples this is, from 1, and how many there are (more than one).
    pub sample: Option<(usize, usize)>,
}

fn short(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn passed(e: &Eval) -> Option<bool> {
    e.raw_passed()
}

/// The patch the sample submitted, from its `evaluation` record: (files, added, removed).
fn patch_of(path: &Path) -> Option<(usize, usize, usize)> {
    let text = fs::read_to_string(path).ok()?;
    let rec: Value = text.lines().rev().find_map(|l| {
        serde_json::from_str::<Value>(l).ok().filter(|v| v.get("type").and_then(Value::as_str) == Some("evaluation"))
    })?;
    let patch = rec.get("patch").and_then(Value::as_str).filter(|p| !p.trim().is_empty())?;
    let files = patch.lines().filter(|l| l.starts_with("+++ ")).count();
    let added = patch.lines().filter(|l| l.starts_with('+') && !l.starts_with("+++")).count();
    let removed = patch.lines().filter(|l| l.starts_with('-') && !l.starts_with("---")).count();
    Some((files, added, removed))
}

/// The card for a dataset sample, with what counts as its result; None for a session.
pub fn card(t: &Trajectory, siblings: &[PathBuf], o: &crate::outcome::Outcome) -> Option<Card> {
    let e = t.eval.as_ref()?;
    let mut head = match &e.task_id {
        Some(task) => format!("题目 {task}"),
        None => format!("第 {} 行", e.row + 1),
    };
    let mut sample = None;
    if siblings.len() > 1 {
        let me = siblings.iter().position(|p| p == Path::new(&t.path)).map_or(0, |i| i + 1);
        head += &format!(" · 采样 {me} / {}", siblings.len());
        sample = Some((me, siblings.len()));
    }
    let passed = match o.outcome {
        Some("pass") => Some(true),
        Some("fail") => Some(false),
        _ => None,
    };
    let verdict = o.text();
    let mut parts = Vec::new();
    match e.reward {
        Some(r) if e.reward_parts.is_empty() => parts.push(format!("奖励 {}", short(r))),
        Some(r) => {
            let each: Vec<String> = e
                .reward_parts
                .iter()
                .map(|(k, v)| format!("{} {}", k.trim_end_matches("_reward"), short(*v)))
                .collect();
            parts.push(format!("奖励 {}（{}）", short(r), each.join("、")));
        }
        None => parts.push("没有奖励".into()),
    }
    if let Some(p) = e.pass_at {
        parts.push(format!("通过线 {}", short(p)));
    }
    let mut detail = parts.join("，") + "。";
    if let Some(s) = &e.exit_status {
        detail += &format!("结束方式：{}。", ending(s));
    }
    if let Some((files, a, r)) = patch_of(Path::new(&t.path)) {
        detail += &format!("补丁改了 {files} 个文件，+{a} −{r}。");
    }
    if let (Some("human"), Some(why)) = (o.by, o.reason.as_deref().filter(|w| !w.trim().is_empty())) {
        detail += &format!("理由：{}", why.trim());
    }
    Some(Card { head, passed, verdict, detail, sample })
}

/// The card as text (`tscope read` of a sample).
pub fn dump(c: &Card) -> String {
    format!("{}\n{}：{}\n", c.head, c.verdict, c.detail)
}
