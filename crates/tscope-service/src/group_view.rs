//! 一道题的采样 and 两条对比 (design/v4 b3-group, b3-compare) as both apps draw them: every
//! word and number worked out here, so the desktop and the terminal say the same.
//!
//! The group page: the task, its samples one step a cell with a line where they part, how many
//! steps, how each ended, the judge column's answer (or the reward and its parts), what each did
//! in the three steps after they part, and beside it the chosen sample's every step. The pair
//! page: two samples' steps lined up on the commands they share ([`crate::compare`]), the shared
//! first steps folded, a sentence on where they differ (their step counts and the files their
//! edits changed).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;
use tscope_query::Query;

use crate::compare::{Compare, Mark, Row};
use crate::group::{Group, StepLine};

/// One sample on the group page.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GroupSample {
    /// "采样 4".
    pub label: String,
    pub passed: Option<bool>,
    /// "通过", "没通过", "未评测", "环境问题", "改判为通过".
    pub result: String,
    /// One character a step: `.` a tool call, `x` one that failed.
    pub cells: String,
    /// "16 步".
    pub steps: String,
    /// "提交", "上下文用尽".
    pub ending: String,
    /// The judge column's answer on it: "是", "否", or empty.
    pub judged: String,
    /// Its reward ("3", "0.75"); empty when the page shows none.
    pub reward: String,
    /// Each part of its reward, 0–1 (as the page's `parts`).
    pub parts: Vec<f64>,
    /// What it did in the three steps from where the samples part.
    pub after: Vec<StepLine>,
    /// Beside its label on the right: "16 步 · 提交".
    pub head: String,
    /// Every step.
    pub lines: Vec<StepLine>,
    /// The sample `c` puts beside it ([`compare_with`]), and the words for it: "和采样 1 对比".
    pub vs: Option<usize>,
    pub vs_text: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GroupPage {
    pub dataset: String,
    pub task: String,
    /// The task id, or for a task keyed by its prompt's hash its first words.
    pub title: String,
    /// "swe-mini 题目表".
    pub back: String,
    /// "第 37 / 117 题".
    pub place: String,
    pub prompt: String,
    /// "4 条采样，通过 2 条".
    pub count: String,
    /// "前 3 步都一样，从第 4 步开始走岔".
    pub split: String,
    /// Steps all share from the start; where they part (from 1).
    pub same: usize,
    pub split_at: Option<usize>,
    /// The most steps any sample took, and the step numbers written over the cells.
    pub longest: usize,
    pub ticks: Vec<usize>,
    /// The judge column whose answers show ("改对文件了吗"); empty for none.
    pub judge: String,
    /// "奖励 = 文件 + 模块 + 实体，3 分算通过"; empty when the page shows no reward.
    pub reward_head: String,
    /// The reward's parts, by name ("文件", "模块", "实体").
    pub parts: Vec<String>,
    /// "走岔之后：第 4–6 步各自做了什么"; empty when they do not part.
    pub after_title: String,
    /// "走岔之后：第 4 步各自做了什么", for a page too narrow for three steps a card.
    pub after_first: String,
    /// Said in a sample's card when it stopped before they part.
    pub after_none: String,
    pub samples: Vec<GroupSample>,
}

/// The sample `c` puts beside sample `i` (design/v4 B3 decision 2): one that passed beside one
/// that did not, and the other way round; where all passed or none did, the one with the fewest
/// steps.
pub fn compare_with(g: &Group, i: usize) -> Option<usize> {
    let me = g.samples.get(i)?;
    let others = || g.samples.iter().enumerate().filter(move |(j, _)| *j != i);
    let opposite = match me.passed {
        Some(p) => others().find(|(_, s)| s.passed == Some(!p)).map(|(j, _)| j),
        None => None,
    };
    opposite.or_else(|| others().min_by_key(|(j, s)| (s.steps, *j)).map(|(j, _)| j))
}

/// "1–3", "1".
fn span(k: usize) -> String {
    if k == 1 { "1".into() } else { format!("1–{k}") }
}

/// The task's id, or its prompt's first words (40 characters at most) when the id is only the
/// prompt's hash ("prompt:2303f3fa…", rows with no task id of their own).
fn task_title(g: &Group) -> String {
    if !g.task_id.starts_with("prompt:") || g.prompt.trim().is_empty() {
        return g.task_id.clone();
    }
    let t = crate::task_view::title_of(&g.prompt);
    match t.char_indices().nth(40) {
        Some((i, _)) => format!("{}…", &t[..i]),
        None => t,
    }
}

/// A reward's parts in the order they are said ("文件 + 模块 + 实体"), others after by name.
fn in_order(parts: &[(String, f64)]) -> Vec<(String, f64)> {
    const ORDER: [&str; 5] = ["文件", "模块", "实体", "格式", "正确"];
    let mut v = parts.to_vec();
    v.sort_by_key(|(k, _)| {
        let w = crate::dataset_view::part_word(k);
        (ORDER.iter().position(|o| *o == w).unwrap_or(ORDER.len()), w)
    });
    v
}

/// The group page of `task` in `dataset`, from the index at `data`.
pub fn group_page(data: &Path, dataset: &str, task: &str, config: Option<&Path>) -> Result<(Group, GroupPage)> {
    let store = crate::index::open_store_reader(data)?;
    let q = Query::open(&store)?;
    let all = crate::dataset_view::samples(&q, Some(dataset))?;
    let mine: Vec<&crate::dataset_view::Sample> = all.iter().filter(|s| s.task == task).collect();
    anyhow::ensure!(!mine.is_empty(), "{dataset} 里没有 {task} 这道题");
    let files: Vec<PathBuf> = mine.iter().map(|s| PathBuf::from(&s.path)).collect();
    let g = crate::group::group_of(dataset, task, &files, crate::outcome::labels_at(data).as_ref())
        .with_context(|| format!("读不了 {task} 的采样"))?;
    let tasks = crate::dataset_view::by_task(all.clone());
    let place = tasks.iter().position(|t| t.task == task).map_or(0, |i| i + 1);
    // The first judge column run on every sample: its answers, by file.
    let (cols, _) = crate::task_view::judge_columns(data, &all);
    let ids: HashMap<&str, u64> = mine.iter().map(|s| (s.path.as_str(), s.traj_id)).collect();
    let judge = cols.iter().find(|c| c.1);
    let listed = crate::datasets::listed(data).into_iter().find(|l| l.name == dataset);
    let mapping = listed.as_ref().and_then(|l| crate::dataset_view::mapping_used(data, l, config));
    // A reward column where the dataset's rewards say more than passed or not: on any of its
    // tasks, so a task whose samples all got 0 still shows them.
    let rewarded = all.iter().any(|s| s.reward.is_some_and(|r| r != 0.0 && r != 1.0))
        || g.samples.iter().any(|s| {
            !s.reward_parts.is_empty()
                || s.reward.is_some_and(|r| r != 0.0 && r != 1.0)
                || (s.reward.is_some() && s.passed.is_none())
        });
    let mut page = page_of(&g, place, tasks.len());
    if let Some((name, _, answers)) = judge {
        page.judge = name.clone();
        for (s, x) in page.samples.iter_mut().zip(&g.samples) {
            let id = ids.get(x.path.to_string_lossy().as_ref());
            s.judged =
                id.and_then(|id| answers.get(id)).map_or(String::new(), |a| (if *a { "是" } else { "否" }).into());
        }
    }
    if rewarded {
        page.reward_head = crate::dataset_view::result_text(mapping.as_ref(), &all);
        page.parts = g
            .samples
            .iter()
            .find(|s| !s.reward_parts.is_empty())
            .map(|s| in_order(&s.reward_parts).iter().map(|(k, _)| crate::dataset_view::part_word(k)).collect())
            .unwrap_or_default();
        for (s, x) in page.samples.iter_mut().zip(&g.samples) {
            s.reward = x.reward.map_or(String::new(), |r| {
                if x.reward_parts.is_empty() { format!("{r:.2}") } else { crate::dataset_view::number_text(r) }
            });
            s.parts = in_order(&x.reward_parts).iter().map(|(_, v)| v.clamp(0.0, 1.0)).collect();
        }
        // No pass line (0–1, more than 0 passes): the mean says how near the task came.
        let got: Vec<f64> = g.samples.iter().filter_map(|s| s.reward).collect();
        if page.parts.is_empty() && !got.is_empty() {
            page.count = format!("{}，平均奖励 {:.2}", page.count, got.iter().sum::<f64>() / got.len() as f64);
        }
    }
    Ok((g, page))
}

/// The page of a group read already (`place` of `total` tasks); no judge or reward yet.
pub fn page_of(g: &Group, place: usize, total: usize) -> GroupPage {
    let longest = g.samples.iter().map(|s| s.steps).max().unwrap_or(0);
    // Answers in one piece (no tool calls on any sample): no steps to count.
    let stepped = longest > 0;
    let ticks = if stepped { std::iter::once(1).chain((5..=longest).step_by(5)).collect() } else { Vec::new() };
    let after = |s: &crate::group::Sample| match g.split_at {
        Some(k) => s.lines.iter().skip(k - 1).take(3).cloned().collect(),
        None => Vec::new(),
    };
    let samples = g
        .samples
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let vs = compare_with(g, i);
            GroupSample {
                label: s.label.clone(),
                passed: s.passed,
                result: match s.passed {
                    Some(false) if !s.result.starts_with("改判") => "没通过".into(),
                    _ => s.result.clone(),
                },
                cells: s.errors.iter().map(|e| if *e { 'x' } else { '.' }).collect(),
                steps: if stepped { format!("{} 步", s.steps) } else { "—".into() },
                ending: s.ending.clone(),
                judged: String::new(),
                reward: String::new(),
                parts: Vec::new(),
                after: after(s),
                head: [
                    if stepped { format!("{} 步", s.steps) } else { "一整段回答，没有分步".into() },
                    s.ending.clone(),
                ]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
                lines: s.lines.clone(),
                vs,
                vs_text: vs.map_or(String::new(), |j| format!("和{} 对比", g.samples[j].label)),
                path: s.path.to_string_lossy().into_owned(),
            }
        })
        .collect();
    GroupPage {
        dataset: g.dataset.clone(),
        task: g.task_id.clone(),
        title: task_title(g),
        back: format!("{} 题目表", g.dataset),
        place: if place > 0 { format!("第 {place} / {total} 题") } else { String::new() },
        prompt: g.prompt.clone(),
        count: g.count_text(),
        split: g.split_text(),
        same: if g.samples.len() > 1 { g.same } else { 0 },
        split_at: g.split_at,
        longest,
        ticks,
        judge: String::new(),
        reward_head: String::new(),
        parts: Vec::new(),
        after_title: g.split_at.map_or(String::new(), |k| match (k + 2).min(longest) {
            end if end > k => format!("走岔之后：第 {k}–{end} 步各自做了什么"),
            _ => format!("走岔之后：第 {k} 步各自做了什么"),
        }),
        after_first: g.split_at.map_or(String::new(), |k| format!("走岔之后：第 {k} 步各自做了什么")),
        after_none: "（这一步它没有）".into(),
        samples,
    }
}

/// One of the two on the pair page.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PairSide {
    /// Its place in the group.
    pub i: usize,
    pub label: String,
    pub passed: Option<bool>,
    pub result: String,
    pub cells: String,
    /// "16 步 · 提交".
    pub steps: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PairPage {
    /// "jinja__loop-depth-1147 的 4 条采样".
    pub back: String,
    /// "采样 4 和采样 1".
    pub title: String,
    /// "前 3 步一样；之后采样 4 走了 13 步、改的是 compiler.py，采样 1 走了 5 步、改的是 runtime.py".
    pub said: String,
    pub left: PairSide,
    pub right: PairSide,
    /// The steps both took first, the same way (drawn lighter, folded into one line).
    pub same: usize,
    /// "1–3" and their commands, "grep … · open … · python reproduce.py"; empty when none.
    pub folded_span: String,
    pub folded: String,
    /// The rest, a row each: a step of both (`=` / `≠`) or of one (`‹` / `›`).
    pub rows: Vec<Row>,
    /// "12 步一样，…" (the counts over every row).
    pub summary: String,
}

impl PairPage {
    /// Where the cursor starts: the first row the left one did (b3-compare.png), else the first.
    pub fn start(&self) -> usize {
        self.rows.iter().position(|r| r.left.is_some()).unwrap_or(0)
    }

    /// Where row `i` opens: the sample's file and the step's seq (the left's, else the right's).
    pub fn open_at(&self, i: usize) -> Option<(PathBuf, u32)> {
        let r = self.rows.get(i)?;
        match (&r.left, &r.right) {
            (Some(l), _) => Some((PathBuf::from(&self.left.path), l.seq)),
            (None, Some(r)) => Some((PathBuf::from(&self.right.path), r.seq)),
            _ => None,
        }
    }
}

/// "compiler.py", "a.py、b.py", "没改文件".
fn files_text(files: &[String]) -> String {
    match files.len() {
        0 => "没改文件".into(),
        1..=3 => format!("改的是 {}", files.join("、")),
        n => format!("改的是 {} 等 {n} 个文件", files[..2].join("、")),
    }
}

/// Samples `left` and `right` of `g` side by side.
pub fn pair_page(g: &Group, left: usize, right: usize) -> Result<PairPage> {
    let (a, b) = (g.samples.get(left).context("没有这条采样")?, g.samples.get(right).context("没有这条采样")?);
    let c = crate::compare::compare_files(&a.path, &b.path)?;
    Ok(pair_of(g, left, right, &c))
}

pub fn pair_of(g: &Group, left: usize, right: usize, c: &Compare) -> PairPage {
    let (a, b) = (&g.samples[left], &g.samples[right]);
    let same = c.rows.iter().take_while(|r| r.mark == Mark::Same).count();
    let side = |i: usize, s: &crate::group::Sample| PairSide {
        i,
        label: s.label.clone(),
        passed: s.passed,
        result: match s.passed {
            Some(false) if !s.result.starts_with("改判") => "没通过".into(),
            _ => s.result.clone(),
        },
        cells: s.errors.iter().map(|e| if *e { 'x' } else { '.' }).collect(),
        steps: [format!("{} 步", s.steps), s.ending.clone()]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        path: s.path.to_string_lossy().into_owned(),
    };
    let each = |s: &crate::group::Sample| {
        format!("{} 走了 {} 步、{}", s.label, s.steps.saturating_sub(same), files_text(&s.edited))
    };
    let said = if c.rows.is_empty() {
        "两条都是一整段回答，没有分步可以对齐".to_string()
    } else if same == c.rows.len() {
        "每一步都一样".to_string()
    } else if same == 0 {
        format!("第 1 步就不一样；{}，{}", each(a), each(b))
    } else {
        format!("前 {same} 步一样；之后{}，{}", each(a), each(b))
    };
    let folded =
        c.rows[..same].iter().filter_map(|r| r.left.as_ref().map(|s| s.title.clone())).collect::<Vec<_>>().join(" · ");
    PairPage {
        back: format!("{} 的 {} 条采样", task_title(g), g.samples.len()),
        title: format!("{} 和{}", a.label, b.label),
        said,
        left: side(left, a),
        right: side(right, b),
        same,
        folded_span: if same > 0 { span(same) } else { String::new() },
        folded,
        rows: c.rows[same..].to_vec(),
        summary: c.summary(),
    }
}

/// The next sample to put on the right (`x`): after `right`, round, never the left.
pub fn next_right(g: &Group, left: usize, right: usize) -> Option<usize> {
    let n = g.samples.len();
    (1..n).map(|k| (right + k) % n).find(|j| *j != left)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(task: &str, prompt: &str) -> Group {
        Group {
            dataset: "d".into(),
            task_id: task.into(),
            prompt: prompt.into(),
            samples: Vec::new(),
            same: 0,
            split_at: None,
        }
    }

    #[test]
    fn a_task_keyed_by_its_prompt_is_titled_by_its_first_words() {
        assert_eq!(task_title(&group("jinja__loop-depth-1147", "嵌套循环里")), "jinja__loop-depth-1147");
        assert_eq!(task_title(&group("prompt:2303f3fa", "修好它：外层 for")), "修好它");
        let long = "Problem 3: read n numbers and print the length of the longest run";
        assert_eq!(task_title(&group("prompt:2303f3fa", long)), "Problem 3: read n numbers and print the …");
        assert_eq!(task_title(&group("prompt:2303f3fa", "  ")), "prompt:2303f3fa");
    }

    #[test]
    fn reward_parts_in_the_order_they_are_said() {
        let parts = [("entity_reward".to_string(), 0.0), ("file_reward".into(), 1.0), ("module_reward".into(), 0.5)];
        let names: Vec<String> = in_order(&parts).iter().map(|(k, _)| crate::dataset_view::part_word(k)).collect();
        assert_eq!(names, ["文件", "模块", "实体"]);
        assert_eq!(in_order(&parts)[0].1, 1.0);
    }
}
