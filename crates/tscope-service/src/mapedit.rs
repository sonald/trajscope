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
    (Shape::TextActions, "动作写在文字里"),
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
        MapEdit { dataset: dataset.to_string(), rows, columns, mapping, preset, preview, saved: None }
    }

    /// The rows of an imported dataset with the mapping it was imported with (改映射 on the
    /// 数据集 page); `preset` when that mapping is a preset, unchanged.
    pub fn with(dataset: &str, rows: Vec<Value>, columns: Vec<String>, mapping: Mapping, preset: bool) -> MapEdit {
        let preview = preview(&rows, &mapping);
        let preset = preset.then(|| mapping.name.clone());
        MapEdit { dataset: dataset.to_string(), rows, columns, mapping, preset, preview, saved: None }
    }

    pub fn get(&self, f: Field) -> String {
        let x = &self.mapping.fields;
        let v = match f {
            Field::Steps => return self.mapping.steps.column.clone(),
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
        if self.preset.take().is_some() || self.saved.take().is_some() {
            self.mapping.name = own_name(&self.dataset);
            self.mapping.sniff.clear();
        }
    }

    fn redo(&mut self) {
        self.preview = preview(&self.rows, &self.mapping);
    }
}

fn own_name(dataset: &str) -> String {
    format!("我的/{dataset}")
}
