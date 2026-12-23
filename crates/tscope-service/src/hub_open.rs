//! 打开 HuggingFace 数据集 for the terminal (06 M6-8; the desktop has its own dialog with the
//! same steps and words): type `org/name`; Enter lists its files and reads its first rows with
//! Range requests (nothing downloaded); the box says what they are recognised as and what the
//! mapping makes of them; `m` changes the mapping one field at a time, the preview made again
//! on every change, `w` saves it as yours; Enter downloads, imports with it and indexes.
//! The network work runs on a thread ([`Work::run`]); the box only holds what came back.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use serde_json::{Value, json};

use crate::mapedit::{FIELDS, MapEdit};
use crate::remote::{Hub, PEEK_CAP, PEEK_ROWS, size_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Typing,
    Listing,
    Listed,
    /// 改映射: a row of the mapping is chosen (0 the steps' shape, then [`FIELDS`]).
    Mapping,
    Getting,
    Failed,
}

pub struct HubOpen {
    pub stage: Stage,
    pub name: String,
    files: usize,
    bytes: u64,
    missing: u64,
    pub edit: Option<MapEdit>,
    pub note: Option<String>,
    /// The chosen row in 改映射.
    pub cursor: usize,
    /// The row's text being typed, when it is.
    pub typing: Option<String>,
    progress: Arc<Mutex<(String, u64, u64)>>,
    work: Option<Work>,
    /// The job whose answer this box waits for.
    job: Option<u64>,
    data: PathBuf,
    config: Option<PathBuf>,
    endpoint: Option<String>,
    /// 改映射 for a dataset already imported (the 数据集 page's `m`): its files on this
    /// computer, read again with the changed mapping instead of downloading.
    pub local: Option<Vec<PathBuf>>,
}

/// What the box asks to run on a thread.
pub enum Work {
    List {
        job: u64,
        hub: Hub,
        name: String,
        data: PathBuf,
        config: Option<PathBuf>,
    },
    /// A dropped file or folder of dataset rows (06 M6-10): imported with the preset that
    /// recognised it, under `name`, and indexed.
    Import {
        job: u64,
        files: Vec<PathBuf>,
        mapping: Box<tscope_adapters::hf::Mapping>,
        name: String,
        data: PathBuf,
    },
    /// A dropped folder of sessions: remembered as a folder to look in, and indexed.
    Folder {
        job: u64,
        dir: PathBuf,
        harness: tscope_model::Harness,
        data: PathBuf,
        config: PathBuf,
    },
    Get {
        job: u64,
        hub: Hub,
        name: String,
        data: PathBuf,
        mapping: Option<Box<tscope_adapters::hf::Mapping>>,
        progress: Arc<Mutex<(String, u64, u64)>>,
    },
}

/// Files, bytes, bytes still to download, and the first rows (or why not).
pub type Listing = (usize, u64, u64, Result<Box<MapEdit>, String>);

/// What came back, for which job and dataset: a box only takes the answer to the job it asked
/// for last, so a late answer to an earlier name never lands on the one typed since.
pub struct HubDone {
    pub job: u64,
    pub name: String,
    pub what: Done,
}

pub enum Done {
    /// Files, bytes, bytes still to download, and the first rows (or why not).
    Listed(Result<Listing>),
    /// Downloaded (or a dropped file read), imported and indexed.
    Got(Result<()>),
    /// A dropped folder of sessions added and indexed: how many sessions it has.
    Added(Result<usize>),
}

/// Jobs are numbered across boxes, so closing one and opening another can't reuse a number.
static JOBS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn next_job() -> u64 {
    JOBS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Work {
    pub fn job(&self) -> u64 {
        match self {
            Work::List { job, .. } | Work::Import { job, .. } | Work::Folder { job, .. } | Work::Get { job, .. } => {
                *job
            }
        }
    }

    pub fn run(self) -> HubDone {
        match self {
            Work::List { job, hub, name, data, config } => {
                let what = Done::Listed((|| {
                    let peek = hub
                        .peek(&name, "main", PEEK_ROWS, PEEK_CAP)
                        .map(|p| Box::new(MapEdit::new(&name, p.rows, p.columns, config.as_deref())))
                        .map_err(|e| format!("看不了前几行：{e:#}"));
                    let m = hub.manifest(&name, "main")?;
                    let d = crate::remote::dir(&data, &name);
                    let missing = m
                        .files
                        .iter()
                        .map(|f| {
                            f.size.saturating_sub(std::fs::metadata(d.join(&f.path)).map_or(0, |x| x.len()).min(f.size))
                        })
                        .sum();
                    Ok((m.files.len(), m.bytes(), missing, peek))
                })());
                HubDone { job, name, what }
            }
            Work::Import { job, files, mapping, name, data } => {
                let what = Done::Got((|| {
                    crate::datasets::import_mapped(&data, &files, Some(*mapping), Some(&name), &[])?;
                    let mut store = crate::index::open_store(&data)?;
                    crate::index::index_scan(
                        &mut store,
                        &crate::index::scan(&crate::datasets::source(&data)),
                        &mut |_| {},
                    )?;
                    Ok(())
                })());
                HubDone { job, name, what }
            }
            Work::Folder { job, dir, harness, data, config } => {
                let name = dir.display().to_string();
                let what = Done::Added((|| {
                    let source = crate::sources::add_as(&config, &dir, harness)?;
                    let scan = crate::index::scan(&source);
                    let n = source.files().len();
                    let mut store = crate::index::open_store(&data)?;
                    crate::index::index_scan(&mut store, &scan, &mut |_| {})?;
                    Ok(n)
                })());
                HubDone { job, name, what }
            }
            Work::Get { job, hub, name, data, mapping, progress } => {
                let what = Done::Got((|| {
                    crate::remote::get(
                        &data,
                        &hub,
                        &name,
                        "main",
                        mapping.map(|m| *m),
                        &mut |_, _| true,
                        &mut |f, have, size| {
                            if let Ok(mut p) = progress.lock() {
                                *p = (f.to_string(), have, size);
                            }
                        },
                    )?;
                    let mut store = crate::index::open_store(&data)?;
                    crate::index::index_scan(
                        &mut store,
                        &crate::index::scan(&crate::datasets::source(&data)),
                        &mut |_| {},
                    )?;
                    Ok(())
                })());
                HubDone { job, name, what }
            }
        }
    }
}

impl HubOpen {
    pub fn new(data: PathBuf, config: Option<PathBuf>, endpoint: Option<String>) -> HubOpen {
        HubOpen {
            stage: Stage::Typing,
            name: String::new(),
            files: 0,
            bytes: 0,
            missing: 0,
            edit: None,
            note: None,
            cursor: 0,
            typing: None,
            progress: Default::default(),
            work: None,
            job: None,
            data,
            config,
            endpoint,
            local: None,
        }
    }

    /// 改映射 for the imported dataset `name` (from `files`, with `mapping`): the box opens on
    /// the mapping; Enter imports the files again with it.
    pub fn local(
        data: PathBuf,
        config: Option<PathBuf>,
        name: &str,
        files: Vec<PathBuf>,
        mapping: tscope_adapters::hf::Mapping,
    ) -> HubOpen {
        let mut h = HubOpen::new(data, config.clone(), None);
        h.name = name.to_string();
        h.files = files.len();
        h.bytes = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
        let mut rows = Vec::new();
        if let Some(f) = files.first() {
            let _ = crate::datasets::for_each_row(f, &mut |r| {
                rows.push(r);
                if rows.len() >= PEEK_ROWS { anyhow::bail!("enough") } else { Ok(()) }
            });
        }
        let columns = rows.first().and_then(Value::as_object).map(|o| o.keys().cloned().collect()).unwrap_or_default();
        let preset = crate::datasets::presets(config.as_deref()).iter().any(|p| p.name == mapping.name);
        h.edit = Some(MapEdit::with(name, rows, columns, mapping, preset));
        h.local = Some(files);
        h.stage = Stage::Mapping;
        h
    }

    fn hub(&self) -> Hub {
        match &self.endpoint {
            Some(e) => Hub::new(e, std::env::var("HF_TOKEN").ok()),
            None => Hub::from_env(),
        }
    }

    pub fn take_work(&mut self) -> Option<Work> {
        self.work.take()
    }

    pub fn text(&mut self, t: &str) {
        match (self.stage, &mut self.typing) {
            (Stage::Typing | Stage::Failed, _) => {
                self.name.push_str(t);
                self.stage = Stage::Typing;
            }
            (Stage::Mapping, Some(s)) => s.push_str(t),
            _ => {}
        }
    }

    /// A key. `close` is set when the box should go.
    pub fn key(&mut self, k: &str) -> KeyOut {
        match self.stage {
            Stage::Typing | Stage::Failed => match k {
                "escape" => return KeyOut::Close,
                "backspace" => {
                    self.name.pop();
                    self.stage = Stage::Typing;
                }
                "enter" => self.list(),
                _ => return KeyOut::Unused,
            },
            Stage::Listing | Stage::Getting => match k {
                "escape" => return KeyOut::Close,
                _ => return KeyOut::Unused,
            },
            Stage::Listed => match k {
                "escape" => return KeyOut::Close,
                "enter" => self.get(),
                "m" if self.edit.is_some() => {
                    self.stage = Stage::Mapping;
                    self.cursor = 0;
                }
                "backspace" if self.local.is_none() => {
                    self.stage = Stage::Typing;
                    self.name.pop();
                }
                _ => return KeyOut::Unused,
            },
            Stage::Mapping => return self.mapping_key(k),
        }
        KeyOut::Used
    }

    fn mapping_key(&mut self, k: &str) -> KeyOut {
        let Some(e) = &mut self.edit else { return KeyOut::Unused };
        if let Some(t) = &mut self.typing {
            match k {
                "escape" => self.typing = None,
                "backspace" => {
                    t.pop();
                }
                "enter" => {
                    let t = self.typing.take().unwrap_or_default();
                    e.set(FIELDS[self.cursor - 1].0, &t);
                    self.note = None;
                }
                _ => return KeyOut::Unused,
            }
            return KeyOut::Used;
        }
        match k {
            "escape" => self.stage = Stage::Listed,
            "j" | "down" => self.cursor = (self.cursor + 1).min(FIELDS.len()),
            "k" | "up" => self.cursor = self.cursor.saturating_sub(1),
            "enter" if self.cursor == 0 => {
                e.next_shape();
            }
            "enter" => self.typing = Some(e.get(FIELDS[self.cursor - 1].0)),
            "w" => {
                self.note = Some(match &self.config {
                    Some(c) => match e.save(c) {
                        Ok(p) => format!("存好了：{}", p.display()),
                        Err(err) => format!("{err:#}"),
                    },
                    None => "没有配置目录，存不了".into(),
                })
            }
            _ => return KeyOut::Unused,
        }
        KeyOut::Used
    }

    fn list(&mut self) {
        let name = self.name.trim().to_string();
        if !name.contains('/') {
            self.stage = Stage::Failed;
            self.note = Some("写成 组织/名字".into());
            return;
        }
        self.stage = Stage::Listing;
        self.edit = None;
        self.note = None;
        let job = next_job();
        self.job = Some(job);
        self.work =
            Some(Work::List { job, hub: self.hub(), name, data: self.data.clone(), config: self.config.clone() });
    }

    fn get(&mut self) {
        if let (Some(files), Some(e)) = (&self.local, &self.edit) {
            self.stage = Stage::Getting;
            let job = next_job();
            self.job = Some(job);
            self.work = Some(Work::Import {
                job,
                files: files.clone(),
                mapping: Box::new(e.mapping.clone()),
                name: self.name.clone(),
                data: self.data.clone(),
            });
            return;
        }
        self.stage = Stage::Getting;
        *self.progress.lock().expect("not poisoned") = Default::default();
        let job = next_job();
        self.job = Some(job);
        self.work = Some(Work::Get {
            job,
            hub: self.hub(),
            name: self.name.trim().to_string(),
            data: self.data.clone(),
            mapping: self.edit.as_ref().and_then(|e| e.to_import()).map(Box::new),
            progress: self.progress.clone(),
        });
    }

    /// Whether `d` answers the job this box waits for.
    pub fn owns(&self, d: &HubDone) -> bool {
        self.job == Some(d.job)
    }

    /// What a download the box no longer waits for came to (it was closed, or another name was
    /// asked for since): a line for the notice.
    pub fn orphan(d: &HubDone) -> Option<String> {
        match &d.what {
            Done::Got(Ok(())) => Some(format!("{} 导入好了，在数据集页", d.name)),
            Done::Got(Err(e)) => Some(format!("{} 没有下载好：{e:#}", d.name)),
            Done::Added(Ok(n)) => Some(format!("加了 {}：{n} 个会话，建好索引了", d.name)),
            Done::Added(Err(e)) => Some(format!("加不了 {}：{e:#}", d.name)),
            Done::Listed(_) => None,
        }
    }

    /// What came back. Some(name) when the dataset is in the index. Answers to another job are
    /// dropped (see [`HubOpen::owns`]).
    pub fn work_done(&mut self, d: HubDone) -> Option<String> {
        if !self.owns(&d) {
            return None;
        }
        self.job = None;
        match d.what {
            Done::Listed(Ok((files, bytes, missing, peek))) if self.stage == Stage::Listing => {
                (self.files, self.bytes, self.missing) = (files, bytes, missing);
                match peek {
                    Ok(e) => self.edit = Some(*e),
                    Err(e) => self.note = Some(e),
                }
                self.stage = Stage::Listed;
            }
            Done::Got(Ok(())) => return Some(d.name),
            Done::Listed(Err(e)) | Done::Got(Err(e)) => {
                self.stage = Stage::Failed;
                self.note = Some(format!("{e:#}"));
            }
            Done::Listed(Ok(_)) | Done::Added(_) => {}
        }
        None
    }

    /// The size line under the name.
    pub fn size_line(&self) -> Option<String> {
        match self.stage {
            Stage::Listing => Some("正在问 Hub 这个数据集有哪些文件，读前几行……".into()),
            Stage::Listed | Stage::Mapping if self.local.is_some() => {
                Some(format!("{} 个文件共 {}，在本机：Enter 按改过的映射重新导入。", self.files, size_text(self.bytes)))
            }
            Stage::Getting if self.local.is_some() => Some("正在重新导入……".into()),
            Stage::Listed | Stage::Mapping if self.missing == 0 => {
                Some(format!("{} 个数据文件共 {}，已经都在本机。", self.files, size_text(self.bytes)))
            }
            Stage::Listed | Stage::Mapping => Some(format!(
                "要下载 {}（{} 个数据文件，共 {}），存到本机缓存。",
                size_text(self.missing),
                self.files,
                size_text(self.bytes)
            )),
            Stage::Getting => {
                let (f, have, size) = self.progress.lock().map(|p| p.clone()).unwrap_or_default();
                Some(if size > 0 {
                    format!("正在下载 {f}：{} / {}", size_text(have), size_text(size))
                } else {
                    "开始下载……".into()
                })
            }
            Stage::Typing | Stage::Failed => None,
        }
    }

    pub fn help(&self) -> &'static str {
        match self.stage {
            Stage::Typing | Stage::Failed => "Enter 查看 · Esc 关掉",
            Stage::Listing | Stage::Getting => "Esc 关掉",
            Stage::Listed if self.local.is_some() => "Enter 重新导入 · m 改映射 · Esc 关掉",
            Stage::Listed if self.edit.is_some() => "Enter 下载并打开 · m 改映射 · Esc 关掉",
            Stage::Listed => "Enter 下载并打开 · Esc 关掉",
            Stage::Mapping if self.typing.is_some() => "Enter 改好了 · Esc 不改",
            Stage::Mapping => "j k 选一行 · Enter 改这一行 · w 存为我的映射 · Esc 返回",
        }
    }

    /// What the front ends draw.
    pub fn vm(&self) -> Value {
        let e = self.edit.as_ref();
        let rows: Vec<Value> = match (self.stage, e) {
            (Stage::Mapping, Some(e)) => std::iter::once(
                json!({"label": "步骤的样子", "value": e.shape_name(), "at": self.cursor == 0, "typing": false}),
            )
            .chain(FIELDS.iter().enumerate().map(|(i, (f, label))| {
                let at = self.cursor == i + 1;
                let typing = at && self.typing.is_some();
                let value = if typing { self.typing.clone().unwrap_or_default() } else { e.get(*f) };
                json!({"label": label, "value": value, "at": at, "typing": typing})
            }))
            .collect(),
            _ => Vec::new(),
        };
        let lines = |n| e.map(|e| e.sample_lines(n)).unwrap_or_default();
        json!({
            "stage": format!("{:?}", self.stage).to_lowercase(),
            "local": self.local.is_some(),
            "name": self.name,
            "size": self.size_line(),
            "status": e.filter(|_| matches!(self.stage, Stage::Listed | Stage::Mapping)).map(MapEdit::status),
            "found": e.filter(|_| matches!(self.stage, Stage::Listed | Stage::Mapping)).map(MapEdit::found_line),
            "samples": if matches!(self.stage, Stage::Listed | Stage::Mapping) { lines(3) } else { vec![] },
            "columns": e.filter(|_| self.stage == Stage::Mapping).map(|e| e.columns.join("、")),
            "rows": rows,
            "note": self.note,
            "help": self.help(),
            // Letters are text here, not keys.
            "typing": matches!(self.stage, Stage::Typing | Stage::Failed) || self.typing.is_some(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOut {
    Used,
    Unused,
    Close,
}
