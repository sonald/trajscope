//! Changing a mapping while looking at what it makes (06 M6-8): the few rows a preview read,
//! the mapping (the preset that recognised them, or an empty one), and what it makes of them,
//! made again on every change. Both apps show the same lines from here. A preset that is
//! changed becomes one of yours (`我的/<dataset>`); saving puts it in the config folder, where
//! it is matched before the presets from then on.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::Value;
use tscope_adapters::hf::{Mapping, Shape};

use crate::datasets::{PREVIEW_FIELDS, Preview, presets, preview, save_mapping, sniff};

/// A field of the mapping the editor offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Steps,
    /// The column that says passed (true / 1).
    Resolved,
    Prompt,
    Task,
    Sample,
    Group,
    Step,
    Reward,
    Advantage,
    Model,
    Ending,
}

/// The editor's rows, in order, with their names on screen.
pub const FIELDS: [(Field, &str); 10] = [
    (Field::Steps, "步骤所在的列"),
    (Field::Prompt, "题面"),
    (Field::Task, "题目"),
    (Field::Sample, "样本序号"),
    (Field::Group, "组"),
    (Field::Step, "训练步"),
    (Field::Reward, "奖励"),
    (Field::Advantage, "优势"),
    (Field::Model, "模型"),
    (Field::Ending, "结束原因"),
];

/// The shapes, in the order a press goes through them, with their names on screen.
pub const SHAPES: [(Shape, &str); 6] = [
    (Shape::OpenaiMessages, "OpenAI 消息列表"),
    (Shape::PromptCompletion, "题面加回答"),
    (Shape::TextActions, "一问一答交替"),
    (Shape::Events, "事件列表"),
    (Shape::MultiSample, "一行多个回答"),
    (Shape::Episodes, "verifiers episode"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct MapEdit {
    pub dataset: String,
    pub rows: Vec<Value>,
    pub columns: Vec<String>,
    pub mapping: Mapping,
    /// A preset recognised the rows and nothing was changed.
    pub preset: Option<String>,
    pub preview: Preview,
    /// Where it was saved, once it is.
    pub saved: Option<PathBuf>,
    /// Something was changed (else the mapping is the one found or guessed).
    pub changed: bool,
}

impl MapEdit {
    /// The rows of `dataset` with the preset (yours or one that ships) that recognises them,
    /// else an empty mapping whose steps are the first column holding a list.
    pub fn new(dataset: &str, rows: Vec<Value>, columns: Vec<String>, config: Option<&Path>) -> MapEdit {
        let found = rows.first().and_then(|r| sniff(&presets(config), r));
        let preset = found.as_ref().map(|m| m.name.clone());
        let mapping = found.unwrap_or_else(|| {
            let mut m = Mapping { name: own_name(dataset), ..Default::default() };
            m.steps.column = rows
                .first()
                .and_then(|r| r.as_object())
                .and_then(|o| o.iter().find(|(_, v)| v.is_array()).map(|(k, _)| k.clone()))
                .unwrap_or_else(|| "messages".into());
            m
        });
        let preview = preview(&rows, &mapping);
        MapEdit { dataset: dataset.to_string(), rows, columns, mapping, preset, preview, saved: None, changed: false }
    }

    /// The rows of an imported dataset with the mapping it was imported with (改映射 on the
    /// 数据集 page); `preset` when that mapping is a preset, unchanged.
    pub fn with(dataset: &str, rows: Vec<Value>, columns: Vec<String>, mapping: Mapping, preset: bool) -> MapEdit {
        let preview = preview(&rows, &mapping);
        let preset = preset.then(|| mapping.name.clone());
        MapEdit { dataset: dataset.to_string(), rows, columns, mapping, preset, preview, saved: None, changed: false }
    }

    pub fn get(&self, f: Field) -> String {
        let x = &self.mapping.fields;
        let v = match f {
            Field::Steps => return self.mapping.steps.column.clone(),
            Field::Resolved => &x.resolved,
            Field::Prompt => &self.mapping.steps.prompt,
            Field::Task => &x.task_id,
            Field::Sample => &x.sample,
            Field::Group => &x.group,
            Field::Step => &x.train_step,
            Field::Reward => &x.reward,
            Field::Advantage => &x.advantage,
            Field::Model => &x.model,
            Field::Ending => &x.exit_status,
        };
        v.clone().unwrap_or_default()
    }

    /// Change a field (empty: not mapped) and make the preview again.
    pub fn set(&mut self, f: Field, text: &str) {
        if self.get(f) == text.trim() {
            return;
        }
        self.own();
        let v = Some(text.trim().to_string()).filter(|t| !t.is_empty());
        let x = &mut self.mapping.fields;
        match f {
            Field::Steps => self.mapping.steps.column = v.unwrap_or_default(),
            Field::Resolved => x.resolved = v,
            Field::Prompt => self.mapping.steps.prompt = v,
            Field::Task => x.task_id = v,
            Field::Sample => x.sample = v,
            Field::Group => x.group = v,
            Field::Step => x.train_step = v,
            Field::Reward => x.reward = v,
            Field::Advantage => x.advantage = v,
            Field::Model => x.model = v,
            Field::Ending => x.exit_status = v,
        }
        self.redo();
    }

    pub fn shape_name(&self) -> &'static str {
        SHAPES.iter().find(|(s, _)| *s == self.mapping.steps.shape).map_or("", |(_, n)| n)
    }

    /// The next shape of the steps.
    pub fn next_shape(&mut self) {
        let at = SHAPES.iter().position(|(s, _)| *s == self.mapping.steps.shape).unwrap_or(0);
        self.own();
        self.mapping.steps.shape = SHAPES[(at + 1) % SHAPES.len()].0;
        self.redo();
    }

    /// 按输出认报错 on or off (text actions).
    pub fn toggle_guess(&mut self) {
        self.own();
        self.mapping.steps.guess_errors = !self.mapping.steps.guess_errors;
        self.redo();
    }

    /// Save it as one of yours.
    pub fn save(&mut self, config: &Path) -> Result<PathBuf> {
        let path = save_mapping(config, &self.mapping)?;
        self.mapping = crate::datasets::read_mapping(&path)?;
        self.saved = Some(path.clone());
        Ok(path)
    }

    /// What it is: a preset, one of yours, or nothing yet.
    pub fn status(&self) -> String {
        match (&self.preset, &self.saved) {
            (Some(p), _) => format!("认作 {p}"),
            (None, Some(_)) => format!("用你的映射 {}", self.mapping.name),
            (None, None) if self.preview.found.iter().any(|(k, n)| *k == "events" && *n > 0) => {
                format!("你改的映射 {}，还没存", self.mapping.name)
            }
            (None, None) => "认不出这是哪种数据集：改一下映射".into(),
        }
    }

    /// `5 行 → 5 条轨迹 · 题目 5/5 · 奖励 4/5 · 步骤 5/5`: the fields every preview names, and
    /// the others that something was found for.
    pub fn found_line(&self) -> String {
        let n = self.preview.trajectories.len();
        let mut parts = vec![format!("{} 行 → {n} 条轨迹", self.preview.rows)];
        for ((key, label), (_, k)) in PREVIEW_FIELDS.iter().zip(&self.preview.found) {
            if matches!(*key, "task_id" | "reward" | "events") || *k > 0 {
                parts.push(format!("{label} {k}/{n}"));
            }
        }
        parts.join(" · ")
    }

    /// One line for each of the first `k` trajectories.
    pub fn sample_lines(&self, k: usize) -> Vec<String> {
        self.preview
            .trajectories
            .iter()
            .take(k)
            .map(|t| {
                let mut parts = vec![format!("题目 {}", t.task.as_deref().unwrap_or("—"))];
                if let Some(g) = &t.group {
                    parts.push(format!("组 {g}"));
                }
                parts.push(format!("奖励 {}", t.reward.map_or("—".into(), |r| format!("{r}"))));
                parts.push(format!("{} 步", t.events));
                if !t.first.is_empty() {
                    parts.push(t.first.chars().take(40).collect());
                }
                parts.join(" · ")
            })
            .collect()
    }

    /// The mapping to import with: None when a preset recognised the rows unchanged (the
    /// import finds it again).
    pub fn to_import(&self) -> Option<Mapping> {
        self.preset.is_none().then(|| self.mapping.clone())
    }

    fn own(&mut self) {
        self.changed = true;
        if self.preset.take().is_some() || self.saved.take().is_some() {
            self.mapping.name = own_name(&self.dataset);
            self.mapping.sniff.clear();
        }
    }

    fn redo(&mut self) {
        self.preview = preview(&self.rows, &self.mapping);
    }
}

/// A row of the 改映射 dialog (design/v4 b3-dialog-data).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// A column (Enter: the next one that fits; `e`: write it).
    Field(Field),
    /// The steps' shape (Enter: the next shape).
    Shape,
    /// Where a text action's command is: only ``` blocks are read now.
    Command,
    /// Text actions: whether a step whose output says it failed counts as an error (12-24 1C;
    /// Enter turns it on and off).
    Errors,
    /// The rows not shown yet (Enter shows them).
    More,
}

/// The dialog's rows, in order, with their names.
pub const ITEMS: [(Item, &str); 9] = [
    (Item::Field(Field::Task), "题目"),
    (Item::Field(Field::Steps), "轨迹"),
    (Item::Shape, "一步的样子"),
    (Item::Command, "命令在"),
    (Item::Errors, "按输出认报错"),
    (Item::Field(Field::Resolved), "结果"),
    (Item::Field(Field::Reward), "奖励"),
    (Item::Field(Field::Ending), "结束方式"),
    (Item::Field(Field::Group), "分组"),
];

/// The rows under 更多: shown once asked for, or when they are set.
pub const MORE: [(Field, &str); 5] = [
    (Field::Sample, "样本序号"),
    (Field::Step, "训练步"),
    (Field::Prompt, "题面"),
    (Field::Advantage, "优势"),
    (Field::Model, "模型"),
];

/// One of the first rows as read: its task, its steps, passed or not, in a line.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ReadLine {
    pub task: String,
    pub steps: usize,
    pub passed: Option<bool>,
    /// "23 步 · 通过 · 提交", "31 步 · ✗ 没通过 · 上下文用尽".
    pub text: String,
}

/// 第 1 行这样读出来: the first trajectory, every step in a line.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct FirstRead {
    pub task: String,
    /// "7 步 · 通过 · 提交".
    pub head: String,
    pub steps: Vec<crate::group::StepLine>,
}

impl MapEdit {
    /// The dialog's rows: [`ITEMS`] (命令在 only for text actions), then the [`MORE`] rows that
    /// are set, or all of them with `more`; else 更多 last.
    pub fn items(&self, more: bool) -> Vec<(Item, &'static str)> {
        let mut out: Vec<(Item, &'static str)> = ITEMS
            .iter()
            .filter(|(i, _)| {
                !matches!(i, Item::Command | Item::Errors) || self.mapping.steps.shape == Shape::TextActions
            })
            .copied()
            .collect();
        let shown: Vec<(Item, &'static str)> =
            MORE.iter().filter(|(f, _)| more || !self.get(*f).is_empty()).map(|(f, n)| (Item::Field(*f), *n)).collect();
        let all = shown.len() == MORE.len();
        out.extend(shown);
        if !all {
            out.push((Item::More, "更多"));
        }
        out
    }

    /// What a row shows: its value and a few words after it.
    pub fn item_text(&self, item: Item) -> (String, String) {
        let f = &self.mapping.fields;
        match item {
            Item::Field(field) => {
                let v = self.get(field);
                let note = match field {
                    _ if v.is_empty() => String::new(),
                    Field::Resolved => "true 算通过".into(),
                    Field::Reward if f.resolved.is_some() => String::new(),
                    Field::Reward => match f.pass_at {
                        Some(p) => format!("≥ {p} 算通过"),
                        None => "大于 0 算通过".into(),
                    },
                    Field::Group => "同一题的几条放一起".into(),
                    Field::Steps => "每一项是一步".into(),
                    _ => String::new(),
                };
                (if v.is_empty() { "（没有）".into() } else { v }, note)
            }
            Item::Shape => (self.shape_name().into(), shape_hint(&self.mapping).into()),
            Item::Command => ("``` 代码块里".into(), "现在只认这一种".into()),
            Item::Errors if self.mapping.steps.guess_errors => (
                "认".into(),
                "输出里有 Traceback、XxxError:、command not found、pytest 的 failed 就算报错，画成浅红斜纹".into(),
            ),
            Item::Errors => ("不认".into(), "这类数据没有出错标记，不画报错".into()),
            Item::More => (
                MORE.iter().filter(|(f, _)| self.get(*f).is_empty()).map(|(_, n)| *n).collect::<Vec<_>>().join("、"),
                String::new(),
            ),
        }
    }

    /// The columns `field` can take, in the first row's order: lists for the steps; for the
    /// others what holds a value, and one level into an object (`meta.score`).
    pub fn candidates(&self, field: Field) -> Vec<String> {
        let Some(row) = self.rows.first().and_then(Value::as_object) else { return Vec::new() };
        let scalar = |v: &Value| v.is_string() || v.is_number() || v.is_boolean();
        let mut out = Vec::new();
        for k in &self.columns {
            let Some(v) = row.get(k) else { continue };
            if field == Field::Steps {
                if v.is_array() {
                    out.push(k.clone());
                }
            } else if scalar(v) {
                out.push(k.clone());
            } else if let Some(o) = v.as_object() {
                out.extend(o.iter().filter(|(_, x)| scalar(x)).map(|(k2, _)| format!("{k}.{k2}")));
            }
        }
        out
    }

    /// The next column `field` can take (after the last, none).
    pub fn cycle(&mut self, field: Field) {
        let c = self.candidates(field);
        let now = self.get(field);
        let next = match c.iter().position(|x| *x == now) {
            Some(i) if i + 1 < c.len() => c[i + 1].clone(),
            Some(_) => String::new(),
            None => c.first().cloned().unwrap_or_default(),
        };
        self.set(field, &next);
    }

    /// 认出来的格式 of the rows read: what each part is read from.
    pub fn format_rows(&self) -> Vec<crate::dataset_view::FormatRow> {
        let mut statuses: Vec<(String, usize)> = Vec::new();
        for t in &self.preview.trajectories {
            if let Some(e) = &t.ending {
                match statuses.iter_mut().find(|(s, _)| s == e) {
                    Some(x) => x.1 += 1,
                    None => statuses.push((e.clone(), 1)),
                }
            }
        }
        statuses.sort_by_key(|s| std::cmp::Reverse(s.1));
        crate::dataset_view::format_rows(&self.mapping, &[], &statuses)
    }

    /// The dialog's heading over [`MapEdit::format_rows`], and the line under it.
    pub fn title(&self) -> (String, String) {
        let any = self.preview.found.iter().any(|(k, n)| *k == "events" && *n > 0);
        match (&self.preset, &self.saved) {
            (Some(p), _) => (format!("认出来了：{p} 的格式"), "按列名认的；不对就改映射".into()),
            (None, Some(_)) => (format!("用你的映射 {}", self.mapping.name), "存在配置目录里".into()),
            (None, None) if any && self.changed => ("用你改的映射".into(), "还没存：改映射里存成你的".into()),
            (None, None) => ("认不出这是哪种数据集".into(), "下面是按第一个列表猜的：改映射".into()),
        }
    }

    /// The first `k` trajectories, a line each.
    pub fn read_lines(&self, k: usize) -> Vec<ReadLine> {
        self.preview
            .trajectories
            .iter()
            .take(k)
            .map(|t| ReadLine {
                task: t.task.clone().or_else(|| t.group.clone()).unwrap_or_else(|| format!("第 {} 行", t.row + 1)),
                steps: t.calls,
                passed: t.passed,
                text: read_text(t.calls, t.passed, t.ending.as_deref()),
            })
            .collect()
    }

    /// The first trajectory read with the mapping as it is now, every step.
    pub fn first_read(&self) -> Option<FirstRead> {
        let row = self.rows.first()?;
        let n = tscope_adapters::hf::convert(row, &self.mapping, &self.dataset, 0).into_iter().next()?;
        let t = tscope_adapters::dataset::parse(Path::new("preview.jsonl"), n.to_jsonl().as_bytes());
        let item = self.preview.trajectories.first()?;
        let steps = crate::group::step_lines(&t);
        Some(FirstRead {
            task: item.task.clone().or_else(|| item.group.clone()).unwrap_or_else(|| "第 1 行".into()),
            head: read_text(steps.len(), item.passed, item.ending.as_deref()),
            steps,
        })
    }
}

/// "23 步 · 通过 · 提交".
fn read_text(steps: usize, passed: Option<bool>, ending: Option<&str>) -> String {
    let mut parts = vec![format!("{steps} 步")];
    parts.push(
        match passed {
            Some(true) => "通过",
            Some(false) => "✗ 没通过",
            None => "没评测",
        }
        .into(),
    );
    if let Some(e) = ending {
        parts.push(crate::tasks::ending(e));
    }
    parts.join(" · ")
}

/// What the shape means, in a few words.
fn shape_hint(m: &Mapping) -> &'static str {
    match m.steps.shape {
        Shape::TextActions => "ai 说的是命令，user 说的是结果",
        Shape::OpenaiMessages => "assistant 调工具是命令，tool 回的是结果",
        Shape::Events => "每一项是一个事件",
        Shape::MultiSample => "一行里每个回答是一条采样",
        Shape::PromptCompletion => "整段回答算一份",
        Shape::Episodes => "一个回合一份",
    }
}

fn own_name(dataset: &str) -> String {
    format!("我的/{dataset}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 按输出认报错 (12-24 1C): a row only for text actions; Enter turns it off, the mapping
    /// becomes one of yours, and the first row reads with no failure.
    #[test]
    fn reading_failures_off_the_output_is_a_row_that_turns_off() {
        let row = json!({"instance_id": "a__b-1", "target": false, "exit_status": "submitted", "generated_patch": "",
        "trajectory": [
            {"role": "system", "text": "s"},
            {"role": "user", "text": "Fix it."},
            {"role": "ai", "text": "Run it.\n```\npython reproduce.py\n```"},
            {"role": "user", "text": "Traceback (most recent call last):\nAssertionError: 2 != 1"},
        ]});
        let columns: Vec<String> = row.as_object().unwrap().keys().cloned().collect();
        let mut e = MapEdit::new("nebius/SWE-agent-trajectories", vec![row], columns, None);
        assert_eq!(e.mapping.steps.shape, Shape::TextActions);
        let items = e.items(false);
        assert!(items.iter().any(|(i, n)| *i == Item::Errors && *n == "按输出认报错"));
        assert_eq!(e.item_text(Item::Errors).0, "认");
        assert!(e.first_read().unwrap().steps[0].failed);
        e.toggle_guess();
        assert_eq!(e.item_text(Item::Errors).0, "不认");
        assert!(!e.first_read().unwrap().steps[0].failed);
        assert!(e.mapping.name.starts_with("我的/"));
        // Not a row for the other shapes.
        e.next_shape();
        assert!(!e.items(false).iter().any(|(i, _)| *i == Item::Errors));
    }
}
