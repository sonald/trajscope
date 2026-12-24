//! 打开 HuggingFace 数据集 and 改映射, for both apps (06 M6-8; design/v4 b3-dialog-data):
//! type `org/name`; Enter lists its files and reads its first rows with Range requests (nothing
//! downloaded): what they are recognised as, the files, the first 3 rows as read. `m` changes the
//! mapping a row at a time (Enter: the next column or shape), row 1 read again on every change;
//! Ctrl+S saves it as yours. Enter downloads, a bar a file; Enter again puts it in the background,
//! Esc stops it (what is done stays). A download that broke off says which file; Enter tries
//! again, only what is left. The network work runs on a thread ([`Work::run`]); the box only
//! holds what came back.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::Result;
use serde_json::{Value, json};

use crate::keymap::Keymap;
use crate::mapedit::{Item, MapEdit};
use crate::remote::{Hub, PEEK_CAP, PEEK_ROWS, RemoteFile, STOPPED, size_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Typing,
    Listing,
    Listed,
    /// 改映射: a row of [`MapEdit::items`] is chosen.
    Mapping,
    Getting,
    /// The download broke off: what is done stays, Enter gets the rest.
    Unfinished,
    Failed,
}

/// The file under way and its bytes so far.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub file: String,
    pub have: u64,
    pub size: u64,
}

pub struct HubOpen {
    pub stage: Stage,
    pub name: String,
    /// The data files, and the bytes of each on this computer when they were listed.
    files: Vec<RemoteFile>,
    had: Vec<u64>,
    rows_total: Option<u64>,
    free: Option<u64>,
    pub edit: Option<MapEdit>,
    pub note: Option<String>,
    /// The chosen row in 改映射.
    pub cursor: usize,
    /// The row's text being written, when it is.
    pub typing: Option<String>,
    /// 更多 asked for: every row of the mapping shows.
    pub more: bool,
    progress: Arc<Mutex<Progress>>,
    stop: Arc<AtomicBool>,
    /// When this download started, and the bytes there were then (for 还要多久).
    started: Option<(Instant, u64)>,
    /// The file a download broke off in (from 0), and why.
    broke: Option<(usize, String)>,
    work: Option<Work>,
    /// The job whose answer this box waits for.
    job: Option<u64>,
    data: PathBuf,
    config: Option<PathBuf>,
    pub endpoint: Option<String>,
    /// 改映射 for a dataset already imported (the 数据集 page's `m`): its files on this
    /// computer, read again with the changed mapping instead of downloading.
    pub local: Option<Vec<PathBuf>>,
    /// Paths under it are written `~/…`.
    pub home: Option<PathBuf>,
    /// The work indexes what it imported (the terminal); false: the app indexes it itself.
    pub index: bool,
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
    /// A dropped file or folder of dataset rows (06 M6-10), or an imported dataset's files
    /// again with a changed mapping: imported under `name`, and indexed.
    Import {
        job: u64,
        files: Vec<PathBuf>,
        mapping: Box<tscope_adapters::hf::Mapping>,
        name: String,
        data: PathBuf,
        index: bool,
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
        progress: Arc<Mutex<Progress>>,
        index: bool,
    },
}

/// What a listing found: the files, the bytes of each here, the rows in all (when counted),
/// and the first rows (or why not).
pub struct Listing {
    pub files: Vec<RemoteFile>,
    pub had: Vec<u64>,
    pub rows_total: Option<u64>,
    pub peek: Result<Box<MapEdit>, String>,
}

/// What came back, for which job and dataset: a box only takes the answer to the job it asked
/// for last, so a late answer to an earlier name never lands on the one typed since.
pub struct HubDone {
    pub job: u64,
    pub name: String,
    pub what: Done,
}

pub enum Done {
    Listed(Result<Listing>),
    /// Downloaded (or a dropped file read), imported (and indexed when the work does).
    Got(Result<()>),
    /// A dropped folder of sessions added and indexed: how many sessions it has.
    Added(Result<usize>),
}

/// Jobs are numbered across boxes, so closing one and opening another can't reuse a number.
static JOBS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn next_job() -> u64 {
    JOBS.fetch_add(1, Ordering::Relaxed)
}

fn index_datasets(data: &std::path::Path) -> Result<()> {
    let mut store = crate::index::open_store(data)?;
    crate::index::index_scan(&mut store, &crate::index::scan(&crate::datasets::source(data)), &mut |_| {})?;
    Ok(())
}

/// The bytes of each file already on this computer (a whole file, or a part being resumed).
fn had(data: &std::path::Path, name: &str, files: &[RemoteFile]) -> Vec<u64> {
    let d = crate::remote::dir(data, name);
    files
        .iter()
        .map(|f| {
            let p = d.join(&f.path);
            let part = PathBuf::from(format!("{}.part", p.display()));
            std::fs::metadata(&p).or_else(|_| std::fs::metadata(&part)).map_or(0, |m| m.len()).min(f.size)
        })
        .collect()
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
                    let peek = hub.peek(&name, "main", PEEK_ROWS, PEEK_CAP);
                    let (files, rows_total, peek) = match peek {
                        Ok(p) => {
                            let e = MapEdit::new(&name, p.rows, p.columns, config.as_deref());
                            (p.manifest.files, p.rows_total, Ok(Box::new(e)))
                        }
                        Err(e) => (hub.manifest(&name, "main")?.files, None, Err(format!("看不了前几行：{e:#}"))),
                    };
                    let had = had(&data, &name, &files);
                    Ok(Listing { files, had, rows_total, peek })
                })());
                HubDone { job, name, what }
            }
            Work::Import { job, files, mapping, name, data, index } => {
                let what = Done::Got((|| {
                    crate::datasets::import_mapped(&data, &files, Some(*mapping), Some(&name), &[])?;
                    if index {
                        index_datasets(&data)?;
                    }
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
            Work::Get { job, hub, name, data, mapping, progress, index } => {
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
                                *p = Progress { file: f.to_string(), have, size };
                            }
                        },
                    )?;
                    if index {
                        index_datasets(&data)?;
                    }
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
            files: Vec::new(),
            had: Vec::new(),
            rows_total: None,
            free: None,
            edit: None,
            note: None,
            cursor: 0,
            typing: None,
            more: false,
            progress: Default::default(),
            stop: Default::default(),
            started: None,
            broke: None,
            work: None,
            job: None,
            data,
            config,
            endpoint,
            local: None,
            home: None,
            index: true,
        }
    }

    /// 改映射 for the imported dataset `name` (from `files`, with `mapping`): the box opens on
    /// the mapping; Esc shows what it would import, and Enter there imports the files again.
    pub fn local(
        data: PathBuf,
        config: Option<PathBuf>,
        name: &str,
        files: Vec<PathBuf>,
        mapping: tscope_adapters::hf::Mapping,
    ) -> HubOpen {
        let mut h = HubOpen::new(data, config.clone(), None);
        h.name = name.to_string();
        h.files = files
            .iter()
            .map(|f| RemoteFile {
                path: f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                size: std::fs::metadata(f).map_or(0, |m| m.len()),
            })
            .collect();
        h.had = h.files.iter().map(|f| f.size).collect();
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

    /// Open on `name` as typed (the window's `--open`).
    pub fn named(mut self, name: &str) -> HubOpen {
        self.name = name.to_string();
        self
    }

    fn hub(&self) -> Hub {
        match &self.endpoint {
            Some(e) => Hub::new(e, std::env::var("HF_TOKEN").ok()),
            None => Hub::from_env(),
        }
        .with_stop(self.stop.clone())
    }

    pub fn take_work(&mut self) -> Option<Work> {
        self.work.take()
    }

    /// Text typed: the name, or the row being written.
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

    /// The scope of `shared/keys.toml` its keys are read in now.
    pub fn scope(&self) -> &'static str {
        match self.stage {
            Stage::Typing | Stage::Failed => "hub",
            Stage::Listing => "hub.busy",
            Stage::Getting => "hub.getting",
            Stage::Unfinished => "hub.unfinished",
            Stage::Listed => "hub.listed",
            Stage::Mapping if self.typing.is_some() => "mapping.typing",
            Stage::Mapping => "mapping",
        }
    }

    /// A key (as the table's standard key for the scope).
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
            Stage::Listing => match k {
                "escape" => return KeyOut::Close,
                _ => return KeyOut::Unused,
            },
            Stage::Getting => match k {
                // The download goes on; when it is done the notice says so.
                "enter" => return KeyOut::Background,
                "escape" => {
                    if self.local.is_none() {
                        self.stop.store(true, Ordering::SeqCst);
                    }
                    return KeyOut::Close;
                }
                _ => return KeyOut::Unused,
            },
            Stage::Unfinished => match k {
                "enter" => self.get(),
                "escape" => return KeyOut::Close,
                _ => return KeyOut::Unused,
            },
            Stage::Listed => match k {
                "escape" => return KeyOut::Close,
                "enter" => self.get(),
                "m" if self.edit.is_some() => {
                    self.stage = Stage::Mapping;
                    self.cursor = 0;
                    self.note = None;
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
        let more = self.more;
        let Some(e) = &mut self.edit else { return KeyOut::Unused };
        let items = e.items(more);
        let at = items.get(self.cursor).map(|(i, _)| *i);
        if let Some(t) = &mut self.typing {
            match k {
                "escape" => self.typing = None,
                "backspace" => {
                    t.pop();
                }
                "enter" => {
                    let t = self.typing.take().unwrap_or_default();
                    if let Some(Item::Field(f)) = at {
                        e.set(f, &t);
                    }
                    self.note = None;
                }
                _ => return KeyOut::Unused,
            }
            return KeyOut::Used;
        }
        match k {
            "escape" => {
                self.stage = Stage::Listed;
                self.note = None;
            }
            "j" | "down" => self.cursor = (self.cursor + 1).min(items.len().saturating_sub(1)),
            "k" | "up" => self.cursor = self.cursor.saturating_sub(1),
            "enter" => {
                self.note = None;
                match at {
                    Some(Item::Field(f)) => e.cycle(f),
                    Some(Item::Shape) => e.next_shape(),
                    Some(Item::Command) => self.note = Some("现在只认 ``` 代码块里的命令".into()),
                    Some(Item::Errors) => e.toggle_guess(),
                    Some(Item::More) => self.more = true,
                    None => {}
                }
            }
            "e" => match at {
                Some(Item::Field(f)) => self.typing = Some(e.get(f)),
                _ => return KeyOut::Unused,
            },
            "ctrl+s" => {
                self.note = Some(match &self.config {
                    Some(c) => match e.save(c) {
                        Ok(p) => format!("存好了：{}", self.shown(&p)),
                        Err(err) => format!("{err:#}"),
                    },
                    None => "没有配置目录，存不了".into(),
                })
            }
            _ => return KeyOut::Unused,
        }
        // The rows can change with the shape (命令在) and 更多.
        let n = self.edit.as_ref().map_or(0, |e| e.items(self.more).len());
        self.cursor = self.cursor.min(n.saturating_sub(1));
        KeyOut::Used
    }

    fn list(&mut self) {
        let name = self.name.trim().to_string();
        if !name.contains('/') {
            self.stage = Stage::Failed;
            self.note = Some("写成 组织/名字".into());
            return;
        }
        self.name = name.clone();
        self.stage = Stage::Listing;
        self.edit = None;
        self.note = None;
        self.more = false;
        let job = next_job();
        self.job = Some(job);
        self.work =
            Some(Work::List { job, hub: self.hub(), name, data: self.data.clone(), config: self.config.clone() });
    }

    fn get(&mut self) {
        self.broke = None;
        self.note = None;
        self.stage = Stage::Getting;
        let job = next_job();
        self.job = Some(job);
        if let (Some(files), Some(e)) = (&self.local, &self.edit) {
            self.work = Some(Work::Import {
                job,
                files: files.clone(),
                mapping: Box::new(e.mapping.clone()),
                name: self.name.clone(),
                data: self.data.clone(),
                index: self.index,
            });
            return;
        }
        self.stop.store(false, Ordering::SeqCst);
        // What is here now: a retry starts from it.
        self.had = had(&self.data, &self.name, &self.files);
        self.started = Some((Instant::now(), self.had.iter().sum()));
        *self.progress.lock().expect("not poisoned") = Progress::default();
        self.work = Some(Work::Get {
            job,
            hub: self.hub(),
            name: self.name.clone(),
            data: self.data.clone(),
            mapping: self.edit.as_ref().and_then(|e| e.to_import()).map(Box::new),
            progress: self.progress.clone(),
            index: self.index,
        });
    }

    /// Whether `d` answers the job this box waits for.
    pub fn owns(&self, d: &HubDone) -> bool {
        self.job == Some(d.job)
    }

    /// What work the box no longer waits for came to (it was closed or put in the background,
    /// or another name was asked for since): a line for the notice.
    pub fn orphan(d: &HubDone) -> Option<String> {
        match &d.what {
            Done::Got(Ok(())) => Some(format!("{} 导入好了，在数据集页", d.name)),
            Done::Got(Err(e)) if format!("{e:#}").contains(STOPPED) => Some(format!("{} {STOPPED}", d.name)),
            Done::Got(Err(e)) => Some(format!("{} 没有下载好：{e:#}", d.name)),
            Done::Added(Ok(n)) => Some(format!("加了 {}：{n} 个会话，建好索引了", d.name)),
            Done::Added(Err(e)) => Some(format!("加不了 {}：{e:#}", d.name)),
            Done::Listed(_) => None,
        }
    }

    /// What came back. Some(name) when the dataset is imported. Answers to another job are
    /// dropped (see [`HubOpen::owns`]).
    pub fn work_done(&mut self, d: HubDone) -> Option<String> {
        if !self.owns(&d) {
            return None;
        }
        self.job = None;
        match d.what {
            Done::Listed(Ok(l)) if self.stage == Stage::Listing => {
                (self.files, self.had, self.rows_total) = (l.files, l.had, l.rows_total);
                self.free = crate::remote::free_space(&crate::remote::dir(&self.data, &self.name));
                match l.peek {
                    Ok(e) => self.edit = Some(*e),
                    Err(e) => self.note = Some(e),
                }
                self.stage = Stage::Listed;
            }
            Done::Got(Ok(())) => return Some(d.name),
            Done::Got(Err(e)) if self.local.is_none() && !self.files.is_empty() => {
                let p = self.progress.lock().map(|p| p.clone()).unwrap_or_default();
                let at = self.files.iter().position(|f| f.path == p.file).unwrap_or(0);
                // Downloaded whole and then the import failed: that is not a broken download.
                let whole = had(&self.data, &self.name, &self.files).iter().zip(&self.files).all(|(h, f)| *h == f.size);
                if whole {
                    self.stage = Stage::Failed;
                    self.note = Some(format!("{e:#}"));
                } else {
                    self.stage = Stage::Unfinished;
                    self.broke = Some((at, why(&format!("{e:#}"))));
                }
            }
            Done::Listed(Err(e)) | Done::Got(Err(e)) => {
                self.stage = Stage::Failed;
                self.note = Some(format!("{e:#}"));
            }
            Done::Listed(Ok(_)) | Done::Added(_) => {}
        }
        None
    }

    fn shown(&self, p: &std::path::Path) -> String {
        match self.home.as_deref().and_then(|h| p.strip_prefix(h).ok()) {
            Some(rel) => format!("~/{}", rel.display()),
            None => p.display().to_string(),
        }
    }

    /// "4 个 parquet · 共 186 MB".
    fn files_line(&self) -> String {
        let kinds: Vec<&str> = self.files.iter().map(|f| f.path.rsplit('.').next().unwrap_or("")).collect();
        let kind = match kinds.first() {
            Some(k) if kinds.iter().all(|x| x == k) => format!(" {k}"),
            _ => " 文件".into(),
        };
        let bytes: u64 = self.files.iter().map(|f| f.size).sum();
        format!("{} 个{kind} · 共 {}", self.files.len(), size_text(bytes))
    }

    /// Bytes still to download.
    fn missing(&self) -> u64 {
        self.files.iter().zip(&self.had).map(|(f, h)| f.size - h.min(&f.size)).sum()
    }

    /// Each file while downloading: its name, bytes so far of its size, and in words.
    fn file_bars(&self) -> Vec<Value> {
        let p = self.progress.lock().map(|p| p.clone()).unwrap_or_default();
        let now = self.files.iter().position(|f| f.path == p.file);
        self.files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let have = match now {
                    Some(n) if i < n => f.size,
                    Some(n) if i == n => p.have,
                    _ => self.had.get(i).copied().unwrap_or(0),
                };
                let broke = self.broke.as_ref().is_some_and(|(b, _)| *b == i);
                let text = if have >= f.size {
                    "下好了".to_string()
                } else if Some(i) == now || broke || have > 0 {
                    format!("{} / {}", size_text(have), size_text(f.size))
                } else {
                    "等着".into()
                };
                json!({"name": f.path.rsplit('/').next().unwrap_or(&f.path), "fill": if f.size == 0 { 1.0 } else { have as f64 / f.size as f64 },
                    "text": text, "broke": broke})
            })
            .collect()
    }

    /// "114 / 186 MB", and how long it may still take ("还要 1 分钟左右"; empty at first).
    fn total(&self) -> (String, String) {
        let bars = self.file_bars();
        let total: u64 = self.files.iter().map(|f| f.size).sum();
        let have: u64 =
            bars.iter().zip(&self.files).map(|(b, f)| (b["fill"].as_f64().unwrap_or(0.0) * f.size as f64) as u64).sum();
        let (num, unit) = match size_text(total).split_once(' ') {
            Some((n, u)) => (n.to_string(), u.to_string()),
            None => (size_text(total), String::new()),
        };
        let scale = |b: u64| match unit.as_str() {
            "GB" => format!("{:.1}", b as f64 / 1e9),
            "MB" => format!("{:.0}", b as f64 / 1e6),
            "KB" => format!("{:.0}", b as f64 / 1e3),
            _ => b.to_string(),
        };
        let line = format!("{} / {num} {unit}", scale(have));
        let eta = match self.started {
            Some((at, from)) if at.elapsed().as_secs_f64() >= 2.0 && have > from => {
                let rate = (have - from) as f64 / at.elapsed().as_secs_f64();
                let left = (total.saturating_sub(have)) as f64 / rate;
                if left < 60.0 {
                    "还要不到 1 分钟".into()
                } else {
                    format!("还要 {} 分钟左右", (left / 60.0).round())
                }
            }
            _ => String::new(),
        };
        (line, eta)
    }

    /// The key hints at the bottom, from the key table as it is now.
    pub fn help(&self, km: &Keymap) -> String {
        let h = |a: &str| km.hint(a);
        match self.stage {
            Stage::Typing | Stage::Failed => format!("{} 查看 · {} 关掉", h("hub.look"), h("hub.close")),
            Stage::Listing => format!("{} 关掉", h("hub.busy.close")),
            Stage::Getting if self.local.is_some() => format!("{} 关掉（接着导入）", h("hub.getting.stop")),
            Stage::Getting => format!("{} 放到后台 · {} 停下", h("hub.getting.background"), h("hub.getting.stop")),
            Stage::Unfinished => format!("{} 再试一次 · {} 关掉", h("hub.unfinished.again"), h("hub.unfinished.close")),
            Stage::Listed => format!(
                "{} {} · {} 改映射 · {} 取消",
                h("hub.listed.get"),
                self.go(),
                h("hub.listed.mapping"),
                h("hub.listed.close")
            ),
            Stage::Mapping if self.typing.is_some() => {
                format!("{} 改好了 · {} 不改", h("mapping.typing.done"), h("mapping.typing.cancel"))
            }
            Stage::Mapping => format!(
                "{}/{} 选一项 · {} 换列或换样子 · {} 自己写 · {} 存为我的映射 · {} 返回",
                h("mapping.down"),
                h("mapping.up"),
                h("mapping.change"),
                h("mapping.write"),
                h("mapping.save"),
                h("mapping.back")
            ),
        }
    }

    /// The main button's words.
    fn go(&self) -> &'static str {
        if self.local.is_some() {
            "按改过的映射重新导入"
        } else if self.missing() == 0 && !self.files.is_empty() {
            "打开"
        } else {
            "下载并打开"
        }
    }

    /// What the front ends draw.
    pub fn vm(&self, km: &Keymap) -> Value {
        let e = self.edit.as_ref();
        let shown = matches!(self.stage, Stage::Listed | Stage::Mapping);
        let rows: Vec<Value> = match (self.stage, e) {
            (Stage::Mapping, Some(e)) => e
                .items(self.more)
                .iter()
                .enumerate()
                .map(|(i, (item, label))| {
                    let at = self.cursor == i;
                    let typing = at && self.typing.is_some();
                    let (value, note) = e.item_text(*item);
                    let value = if typing { self.typing.clone().unwrap_or_default() } else { value };
                    let kind = match item {
                        Item::Field(_) => "column",
                        Item::Shape => "shape",
                        Item::Command => "info",
                        Item::Errors => "shape",
                        Item::More => "more",
                    };
                    json!({"label": label, "value": value, "note": note, "kind": kind, "at": at, "typing": typing})
                })
                .collect(),
            _ => Vec::new(),
        };
        let reads = e.filter(|_| shown).map(|e| e.read_lines(3)).unwrap_or_default();
        let most = reads.iter().map(|r| r.steps).max().unwrap_or(0);
        let here = match (self.local.is_some(), self.missing()) {
            (true, _) => "在本机".to_string(),
            (false, 0) => "都在本机".into(),
            (false, _) if self.had.iter().all(|h| *h == 0) => "本机还没有".into(),
            (false, m) => format!("本机已有一部分，还要下 {}", size_text(m)),
        };
        let files = (!self.files.is_empty() && shown).then(|| {
            json!({
                "line": self.files_line(),
                "here": here,
                "to": (self.local.is_none()).then(|| format!("下到 {}", self.shown(&crate::remote::dir(&self.data, &self.name)))),
                "free": self.free.filter(|_| self.local.is_none()).map(|f| format!("盘上还剩 {}", size_text(f))),
            })
        });
        let foot = shown.then(|| {
            let rows = self.rows_total.map(|n| format!("{} 行 · ", thousands(n))).unwrap_or_default();
            if self.local.is_some() {
                format!("{rows}按这个映射重新导入，原文件不动")
            } else {
                format!("{rows}下好后导入，索引建好直接进题目表")
            }
        });
        let (total, eta) =
            if self.stage == Stage::Getting && self.local.is_none() { self.total() } else { Default::default() };
        let unfinished = self.broke.as_ref().filter(|_| self.stage == Stage::Unfinished).map(|(at, why)| {
            let done = self.file_bars().iter().filter(|b| b["text"] == "下好了").count();
            json!({
                "line": format!("✗ 第 {} 个文件没下完：{why}", at + 1),
                "sub": if done > 0 { format!("前 {done} 个已经下好；再试只下剩下的。") } else { "下了的部分留着；再试从断的地方接着下。".into() },
            })
        });
        let title = e.filter(|_| shown).map(|e| e.title());
        json!({
            "stage": format!("{:?}", self.stage).to_lowercase(),
            "local": self.local.is_some(),
            "name": self.name,
            "title": title.as_ref().map(|t| &t.0),
            "sub": title.as_ref().map(|t| &t.1),
            "status": e.filter(|_| shown).map(MapEdit::status),
            "found": e.filter(|_| shown).map(MapEdit::found_line),
            "format": e.filter(|_| shown).map(MapEdit::format_rows).unwrap_or_default(),
            "reads": reads,
            "most": most,
            "files": files,
            "foot": foot,
            "go": self.go(),
            "getting": (self.stage == Stage::Getting).then(|| json!({
                "total": total, "eta": eta,
                "files": if self.local.is_some() { Vec::new() } else { self.file_bars() },
                "say": if self.local.is_some() { "正在按改过的映射重新导入……" } else { "关掉也会在后台接着下；下好了会说一声。" },
            })),
            "unfinished": unfinished,
            "mapping": (self.stage == Stage::Mapping).then(|| json!({
                "title": format!("改映射 · {}", self.name),
                "first": e.and_then(MapEdit::first_read),
            })),
            "rows": rows,
            "note": self.note,
            "help": self.help(km),
            "keys": {
                "go": km.hint("hub.listed.get"), "mapping": km.hint("hub.listed.mapping"), "close": km.hint("hub.listed.close"),
                "look": km.hint("hub.look"), "background": km.hint("hub.getting.background"), "stop": km.hint("hub.getting.stop"),
                "again": km.hint("hub.unfinished.again"), "save": km.hint("mapping.save"), "back": km.hint("mapping.back"),
                "down": km.hint("mapping.down"), "up": km.hint("mapping.up"), "change": km.hint("mapping.change"),
            },
            // Letters are text here, not keys.
            "typing": matches!(self.stage, Stage::Typing | Stage::Failed) || self.typing.is_some(),
        })
    }
}

/// "80,036".
fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Why a download broke off, in a few words.
fn why(e: &str) -> String {
    let l = e.to_ascii_lowercase();
    if e.contains("下载中断")
        || e.contains("只下到")
        || l.contains("connection")
        || l.contains("reset")
        || l.contains("eof")
    {
        "连接被断开了".into()
    } else if e.contains("没有权限") {
        "没有权限（受限的数据集要设置 HF_TOKEN）".into()
    } else if e.contains("连不上") {
        "连不上 Hub".into()
    } else {
        e.lines().next().unwrap_or(e).chars().take(60).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOut {
    Used,
    Unused,
    Close,
    /// Close the box; its download goes on (the notice says when it is done).
    Background,
}
