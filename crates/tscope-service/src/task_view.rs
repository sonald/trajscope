//! 题目表 (design/v4 b3-tasks): one dataset's tasks. Four figures (samples passed, tasks, steps
//! per sample, judge columns), the tasks by kind as a bar that is also the tabs, and a row per
//! task — its samples as bars as long as their steps, how many passed, the average steps, the
//! answers of the judge columns run on every sample, how they ended. Beside it the chosen task:
//! its text, its samples one step a cell, where they part and what each did there. Worked out
//! once here, words included, so both front ends show the same.
//!
//! The rows are [`crate::tasks::tasks`] (its tab, its counts, the export); the samples are
//! [`crate::dataset_view::samples`]; where samples part is [`crate::group`].

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::Result;
use serde::Serialize;
use tscope_query::Query;

use crate::dataset_view::{KindCount, Sample, kind_code, percent};
use crate::stats::Figure;
use crate::tasks::{TaskTable, Verdict};

/// A sample as a bar: as long as its steps, coloured by its result.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Bar {
    pub steps: u32,
    /// pass, fail, infra, none (not evaluated).
    pub kind: &'static str,
}

/// A task in the table.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub task: String,
    /// Its place in the dataset (第 n 题), from 1.
    pub n: usize,
    /// The task's first words: its text up to the first "：" or "。".
    pub title: String,
    pub kind: &'static str,
    pub bars: Vec<Bar>,
    /// "2 / 4" (of its samples), "没评测", "环境问题"; the average reward "0.56" when the dataset
    /// has rewards and no pass line.
    pub passed: String,
    /// Samples that did not pass (shown as "✗ 2"); 0 for none.
    pub failed: usize,
    /// "15 步".
    pub steps: String,
    /// Per judge column of [`Page::judges`], per sample: yes, no, or not answered.
    pub judged: Vec<Vec<Option<bool>>>,
    /// "提交", "上下文用尽 2 · 提交 1 · 步数用尽 1".
    pub ending: String,
    /// Its first sample, to open.
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tab {
    pub name: &'static str,
    pub kind: &'static str,
    pub n: usize,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Page {
    pub dataset: String,
    /// "nebius/SWE-agent-trajectories 的格式 · 12月3日导入".
    pub meta: String,
    pub figures: [Figure; 4],
    /// The tasks by kind, for the bar.
    pub kinds: Vec<KindCount>,
    pub tabs: Vec<Tab>,
    /// The most samples a task has (how many bars a row has room for).
    pub per_task: usize,
    /// Some sample has steps (else the bars carry the result only, and 平均 is "—").
    pub stepped: bool,
    /// "4 条采样 · 长度是步数".
    pub samples_head: String,
    /// "通过", or "平均奖励".
    pub passed_head: String,
    /// The judge columns run on all its samples (only they have a column).
    pub judges: Vec<String>,
    pub rows: Vec<Row>,
    /// What the table says when the tab has no task: "“全对”里没有题", and why under it
    /// ("117 道题都至少有一条评测过的采样"; design/v4 b3-states 空的时候).
    pub empty: String,
    pub empty_why: String,
}

impl Page {
    /// The task ids of the rows, in order.
    pub fn ids(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.task.clone()).collect()
    }
}

/// The chosen task beside the table.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Preview {
    pub task: String,
    /// "第 37 题 · 4 条采样，通过 2 条".
    pub head: String,
    pub prompt: String,
    /// "前 3 步都一样，从第 4 步开始走岔"; empty for one sample.
    pub split: String,
    /// Steps every sample shares from the start (drawn lighter); the line stands after them.
    pub same: usize,
    pub samples: Vec<PreviewSample>,
    /// "第 4 步各自做了什么"; empty when they never part.
    pub at_title: String,
    /// Per sample: ("采样 1", what it did there).
    pub at: Vec<(String, String)>,
    /// "看这道题的 4 条采样".
    pub open: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PreviewSample {
    pub label: String,
    /// "通过", "没通过", "未评测", "环境问题", "改判为通过".
    pub result: String,
    pub passed: Option<bool>,
    /// One character a step: `.` a tool call, `x` one that failed, `~` one whose output says it
    /// failed (按输出认出来的, [`crate::group::cell`]).
    pub cells: String,
    /// Its reward, "0.75"; empty when it has none.
    pub reward: String,
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The task's first words: up to the first "：", "。" or "；" of its first line.
pub fn title_of(prompt: &str) -> String {
    let line = prompt.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let cut = line.find(['：', '。', '；']).map_or(line, |i| &line[..i]);
    cut.trim_end_matches('…').trim().to_string()
}

/// 一, 两, 三 … for a few; digits after.
fn few(n: usize) -> String {
    const W: [&str; 10] = ["零", "一", "两", "三", "四", "五", "六", "七", "八", "九"];
    W.get(n).map_or(n.to_string(), |w| w.to_string())
}

fn outcome_kind(s: &Sample) -> &'static str {
    match s.outcome.as_deref() {
        Some("pass") => "pass",
        Some("fail") => "fail",
        Some("infra") => "infra",
        _ => "none",
    }
}

/// How the samples ended: the name alone when they all ended the same, else each with its
/// count, the most first (ties in the order they came).
fn endings_text(samples: &[Sample], changed: usize) -> String {
    let mut by: Vec<(String, usize)> = Vec::new();
    for e in samples.iter().filter_map(|s| s.ending.clone()) {
        match by.iter_mut().find(|x| x.0 == e) {
            Some(x) => x.1 += 1,
            None => by.push((e, 1)),
        }
    }
    by.sort_by_key(|a| std::cmp::Reverse(a.1));
    let mut parts: Vec<String> = Vec::new();
    if changed > 0 {
        parts.push(format!("改判 {changed}"));
    }
    match by.as_slice() {
        [] => {}
        [(e, _)] => parts.push(e.clone()),
        many => parts.extend(many.iter().map(|(e, n)| format!("{e} {n}"))),
    }
    parts.join(" · ")
}

/// Whether the dataset's result is a reward with no pass line (then 通过 is the average reward).
fn reward_only(m: Option<&tscope_adapters::hf::Mapping>) -> bool {
    m.is_some_and(|m| m.fields.resolved.is_none() && m.fields.reward.is_some() && m.fields.pass_at.is_none())
}

/// A judge column: its name, whether it ran on every sample, its vouched answers by trajectory.
pub(crate) type Column = (String, bool, HashMap<u64, bool>);

/// The judge columns on these samples, and how many there are in all (tried or run).
pub(crate) fn judge_columns(data: &Path, samples: &[Sample]) -> (Vec<Column>, usize) {
    let on = crate::dataset_view::judges_on(data, samples);
    let vouched = tscope_store::judges::Judges::read(data).and_then(|j| j.vouched()).unwrap_or_default();
    let cols = on
        .iter()
        .map(|(j, answered)| {
            let line = crate::dataset_view::judge_line(j, *answered, samples.len());
            let answers: HashMap<u64, bool> = vouched
                .iter()
                .filter(|v| v.judge == j.name && (v.verdict == "yes" || v.verdict == "no"))
                .map(|v| (v.traj, v.verdict == "yes"))
                .collect();
            (j.name.clone(), line.run.starts_with("已对"), answers)
        })
        .collect();
    (cols, on.len())
}

fn figures(
    samples: &[Sample],
    tasks: usize,
    per_task: Option<usize>,
    judges: &[Column],
    all_judges: usize,
) -> [Figure; 4] {
    let passed = samples.iter().filter(|s| s.outcome.as_deref() == Some("pass")).count();
    let evaluated = samples.iter().filter(|s| matches!(s.outcome.as_deref(), Some("pass" | "fail"))).count();
    let avg = |o: Option<&str>| {
        let v: Vec<u32> = samples
            .iter()
            .filter(|s| o.is_none_or(|o| s.outcome.as_deref() == Some(o)))
            .filter(|s| o.is_some() || matches!(s.outcome.as_deref(), Some("pass" | "fail")))
            .map(|s| s.steps)
            .collect();
        (!v.is_empty()).then(|| (v.iter().sum::<u32>() as f64 / v.len() as f64).round() as u32)
    };
    let stepped = samples.iter().any(|s| s.steps > 0);
    let steps = if stepped {
        let parts: Vec<String> = [("通过的", avg(Some("pass"))), ("没通过的", avg(Some("fail")))]
            .into_iter()
            .filter_map(|(w, a)| a.map(|a| format!("{w} {a} 步")))
            .collect();
        let all: Vec<u32> = samples.iter().map(|s| s.steps).collect();
        let mean = (all.iter().sum::<u32>() as f64 / all.len().max(1) as f64).round() as u32;
        Figure { big: format!("{mean} 步"), label: "平均每条", sub: parts.join(" · ") }
    } else {
        Figure { big: "—".into(), label: "平均每条", sub: "采样是一整段回答，没有分步".into() }
    };
    let run: Vec<&str> = judges.iter().filter(|j| j.1).map(|j| j.0.as_str()).collect();
    let tried = all_judges - run.len();
    let mut jsub: Vec<String> = Vec::new();
    if !run.is_empty() {
        jsub.push(format!("{}跑完了，在表里", run.join("、")));
    }
    if tried > 0 {
        jsub.push(format!("{}列只试跑过", few(tried)));
    }
    if all_judges == 0 {
        jsub.push("还没有".into());
    }
    [
        Figure {
            big: percent(passed, evaluated),
            label: "采样通过",
            sub: format!("{passed} / {evaluated} 条评测过的"),
        },
        Figure {
            big: tasks.to_string(),
            label: "道题",
            sub: match per_task {
                Some(k) => format!("{} 条采样 · 每题 {k} 条", samples.len()),
                None => format!("{} 条采样", samples.len()),
            },
        },
        steps,
        Figure { big: format!("{all_judges} 列"), label: "判定列", sub: jsub.join(" · ") },
    ]
}

/// Samples per task when (almost) every task has as many (one with fewer is still "每题 4 条").
fn common_size(tasks: &[crate::dataset_view::TaskSamples]) -> Option<usize> {
    let mut per: BTreeMap<usize, usize> = BTreeMap::new();
    for t in tasks {
        *per.entry(t.samples.len()).or_default() += 1;
    }
    per.iter().max_by_key(|(k, n)| (**n, **k)).filter(|(_, n)| **n * 10 >= tasks.len() * 9).map(|(k, _)| *k)
}

/// The task table of `name` under `tab`, from an open query.
pub fn page_of(
    q: &Query,
    data: &Path,
    name: &str,
    tab: Verdict,
    config: Option<&Path>,
    now: i64,
    tz: i32,
) -> Result<(Page, TaskTable)> {
    let table = crate::tasks::tasks(q, name, tab)?;
    let all = crate::dataset_view::samples(q, Some(name))?;
    let tasks = crate::dataset_view::by_task(all.clone());
    let place: HashMap<&str, usize> = tasks.iter().enumerate().map(|(i, t)| (t.task.as_str(), i + 1)).collect();
    let by: HashMap<&str, &crate::dataset_view::TaskSamples> = tasks.iter().map(|t| (t.task.as_str(), t)).collect();
    let prompts = q.table(&format!(
        "SELECT coalesce(task_id, native_id), min(first_prompt) FROM trajectories
         WHERE harness = 'dataset' AND dataset = {} GROUP BY 1",
        quote(name)
    ))?;
    let prompts: BTreeMap<String, String> = prompts
        .rows
        .into_iter()
        .map(|r| (r[0].clone().unwrap_or_default(), r[1].clone().unwrap_or_default()))
        .collect();
    let listed = crate::datasets::listed(data).into_iter().find(|l| l.name == name);
    let mapping = listed.as_ref().and_then(|l| crate::dataset_view::mapping_used(data, l, config));
    let rewards = reward_only(mapping.as_ref());
    let (cols, all_judges) = judge_columns(data, &all);
    let run: Vec<&Column> = cols.iter().filter(|c| c.1).collect();
    let per_task = tasks.iter().map(|t| t.samples.len()).max().unwrap_or(0);
    let stepped = all.iter().any(|s| s.steps > 0);

    let rows = table
        .rows
        .iter()
        .map(|r| {
            let mine: &[Sample] = by.get(r.task_id.as_str()).map_or(&[], |t| t.samples.as_slice());
            let failed = mine.iter().filter(|s| s.outcome.as_deref() == Some("fail")).count();
            let passed = if rewards {
                let v: Vec<f64> = mine.iter().filter_map(|s| s.reward).collect();
                if v.is_empty() { "没评测".into() } else { format!("{:.2}", v.iter().sum::<f64>() / v.len() as f64) }
            } else {
                match r.verdict {
                    Verdict::NotEvaluated => "没评测".into(),
                    Verdict::Infra => "环境问题".into(),
                    _ => format!("{} / {}", r.passed, mine.len().max(r.samples)),
                }
            };
            Row {
                task: r.task_id.clone(),
                n: place.get(r.task_id.as_str()).copied().unwrap_or(0),
                title: prompts.get(&r.task_id).map(|p| title_of(p)).unwrap_or_default(),
                kind: kind_code(r.verdict),
                bars: mine.iter().map(|s| Bar { steps: s.steps, kind: outcome_kind(s) }).collect(),
                passed,
                failed: if rewards { 0 } else { failed },
                steps: if stepped { format!("{:.0} 步", r.avg_steps) } else { "—".into() },
                judged: run.iter().map(|c| mine.iter().map(|s| c.2.get(&s.traj_id).copied()).collect()).collect(),
                ending: endings_text(mine, r.changed),
                path: r.first_path.clone(),
            }
        })
        .collect();

    let mut meta = vec![listed.as_ref().map_or(String::new(), |l| format!("{} 的格式", l.preset))];
    if let Some(at) = crate::dataset_view::imported_at(data, name) {
        meta.push(format!("{}导入", crate::dataset_view::day_text(at, now, tz)));
    }
    if rewards {
        meta.push("奖励大于 0 算通过".into());
    }
    meta.retain(|m| !m.is_empty());
    let tabs =
        table.tabs().into_iter().map(|(v, n)| Tab { name: v.text(), kind: kind_code(v), n, on: v == tab }).collect();
    let page = Page {
        dataset: name.to_string(),
        meta: meta.join(" · "),
        figures: figures(&all, tasks.len(), common_size(&tasks), &cols, all_judges),
        kinds: crate::dataset_view::kind_counts(&tasks),
        tabs,
        per_task,
        stepped,
        samples_head: if stepped {
            format!("{per_task} 条采样 · 长度是步数")
        } else {
            format!("{per_task} 条采样")
        },
        passed_head: if rewards { "平均奖励".into() } else { "通过".into() },
        judges: run.iter().map(|c| c.0.clone()).collect(),
        rows,
        empty: format!("“{}”里没有题", tab.text()),
        empty_why: empty_why(tab, tasks.len()),
    };
    Ok((page, table))
}

/// Why a tab has no task, out of `n` tasks.
fn empty_why(tab: Verdict, n: usize) -> String {
    match tab {
        _ if n == 0 => "这个数据集里还没有题".into(),
        Verdict::All => String::new(),
        Verdict::NotEvaluated => format!("{} 道题都至少有一条评测过的采样", crate::reader::group_digits(n as u64)),
        Verdict::Mixed => format!("{} 道题里没有一道的采样有对有错", crate::reader::group_digits(n as u64)),
        Verdict::AllPassed => format!("{} 道题里没有一道的采样全都通过", crate::reader::group_digits(n as u64)),
        Verdict::AllFailed => format!("{} 道题里没有一道的采样全都没通过", crate::reader::group_digits(n as u64)),
        Verdict::Infra => "没有因为环境出问题而没评分的题".into(),
    }
}

/// The task table of `name` under `tab`, from the index at `data` (read-only).
pub fn page(
    data: &Path,
    name: &str,
    tab: Verdict,
    config: Option<&Path>,
    now: i64,
    tz: i32,
) -> Result<(Page, TaskTable)> {
    let store = crate::index::open_store_reader(data)?;
    page_of(&Query::open(&store)?, data, name, tab, config, now, tz)
}

/// The task `task` (第 `n` 题) of `dataset` beside the table: reads its samples' files.
pub fn preview(data: &Path, dataset: &str, task: &str, n: usize) -> Result<Preview> {
    let g = crate::group::group_at(data, dataset, task)?;
    Ok(preview_of(&g, n))
}

pub fn preview_of(g: &crate::group::Group, n: usize) -> Preview {
    let k = g.samples.len();
    // A reward only where it says more than passed or not (0 and 1 beside 没通过 and 通过 do not).
    let rewards = g.samples.iter().any(|s| {
        !s.reward_parts.is_empty()
            || s.reward.is_some_and(|r| r != 0.0 && r != 1.0)
            || (s.reward.is_some() && s.passed.is_none())
    });
    Preview {
        task: g.task_id.clone(),
        head: if n > 0 { format!("第 {n} 题 · {}", g.count_text()) } else { g.count_text() },
        prompt: g.prompt.clone(),
        split: g.split_text(),
        same: if k > 1 { g.same } else { 0 },
        samples: g
            .samples
            .iter()
            .map(|s| PreviewSample {
                label: s.label.clone(),
                result: match s.passed {
                    Some(false) if !s.result.starts_with("改判") => "没通过".into(),
                    _ => s.result.clone(),
                },
                passed: s.passed,
                cells: s.cells.clone(),
                reward: s.reward.filter(|_| rewards).map_or(String::new(), |r| format!("{r:.2}")),
            })
            .collect(),
        at_title: g.split_at.map_or(String::new(), |at| format!("第 {at} 步各自做了什么")),
        at: match g.split_at {
            Some(_) => g
                .samples
                .iter()
                .map(|s| (s.label.clone(), s.at_split.clone().unwrap_or_else(|| "（这一步它没有）".into())))
                .collect(),
            None => Vec::new(),
        },
        open: format!("看这道题的 {k} 条采样"),
    }
}

/// The page as text (`tscope dataset tasks` and tests).
pub fn dump(p: &Page) -> String {
    let mut s = format!("{}  {}\n", p.dataset, p.meta);
    for f in &p.figures {
        s += &format!("{} {}（{}）\n", f.big, f.label, f.sub);
    }
    let tabs: Vec<String> = p
        .tabs
        .iter()
        .map(|t| if t.on { format!("[{} {}]", t.name, t.n) } else { format!("{} {}", t.name, t.n) })
        .collect();
    s += &tabs.join("  ");
    s.push('\n');
    if p.rows.is_empty() {
        s += &p.empty;
        s.push('\n');
    }
    for r in &p.rows {
        let bars: Vec<String> = r.bars.iter().map(|b| format!("{}{}", b.kind, b.steps)).collect();
        s += &format!("{}. {}  {}  [{}]  {}", r.n, r.task, r.title, bars.join(" "), r.passed);
        if r.failed > 0 {
            s += &format!(" ✗{}", r.failed);
        }
        s += &format!("  {}  {}", r.steps, r.ending);
        for (name, answers) in p.judges.iter().zip(&r.judged) {
            let a: String = answers
                .iter()
                .map(|a| match a {
                    Some(true) => '是',
                    Some(false) => '否',
                    None => '·',
                })
                .collect();
            s += &format!("  {name} {a}");
        }
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_the_first_words() {
        assert_eq!(title_of("嵌套循环里 loop.depth 少算了一层：外层 for 里调用宏"), "嵌套循环里 loop.depth 少算了一层");
        assert_eq!(title_of("\n--verbose 在子命令里不生效\n更多"), "--verbose 在子命令里不生效");
        assert_eq!(title_of("Problem 1: read n numbers and print…"), "Problem 1: read n numbers and print");
        assert_eq!(few(2), "两");
        assert_eq!(few(12), "12");
    }

    fn s(outcome: Option<&str>, ending: &str) -> Sample {
        Sample {
            dataset: "d".into(),
            task: "t".into(),
            traj_id: 0,
            path: String::new(),
            row: 0,
            sample: 0,
            steps: 3,
            outcome: outcome.map(str::to_string),
            ending: Some(ending.into()),
            reward: None,
            train_step: None,
            glyphs: String::new(),
        }
    }

    #[test]
    fn endings_alone_or_counted() {
        assert_eq!(endings_text(&[s(Some("pass"), "提交"), s(Some("pass"), "提交")], 0), "提交");
        let mixed = [s(None, "提交"), s(None, "上下文用尽"), s(None, "上下文用尽"), s(None, "步数用尽")];
        assert_eq!(endings_text(&mixed, 0), "上下文用尽 2 · 提交 1 · 步数用尽 1");
        assert_eq!(endings_text(&mixed[..1], 1), "改判 1 · 提交");
    }
}
