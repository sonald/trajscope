//! The app shell (03 §12.2): the first open (board Home-first), then the main navigation
//! with the home page (board Home, 05 M2-7) and searching every session (board Sessions,
//! 05 M2-6), and the reader. Started without a file.

mod dropped;
mod export;
mod judges;
mod mapping;
mod review;
mod settings;
mod tql_ask;
pub use settings::SettingsUi;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::input::InputEvent;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashSet;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use tscope_service::filter::{Choices, Filter, Outcome};
use tscope_service::find::{Hit, SessionHits};
use tscope_service::home::{HomeVm, Place, RecentRow};
use tscope_service::index::{Job, JobState, SourceState};
use tscope_service::nav::ReaderNav;
use tscope_service::sources;

use crate::ReaderView;
use crate::theme::{Palette, Theme};
use crate::view::key_name;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    First,
    Home,
    /// Searching every session.
    Sessions,
    Reader,
    /// The datasets imported (board Data-open behind its dialog).
    Datasets,
    /// One dataset's tasks (board Data-tasks).
    Tasks,
    /// One task's samples side by side (board Data-group).
    Group,
    /// Spend and time by project and day (board Stats).
    Stats,
    /// Two samples side by side (05 M5-3).
    Compare,
    /// 设置 (05 M5-6).
    Settings,
    /// 判定列 (05 M5-7, board Data-judge).
    Judges,
    /// 审查队列 (01 L-3).
    Review,
}

/// The 打开 HuggingFace 数据集 dialog (board Data-open).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Opening {
    #[default]
    Typing,
    Listing,
    /// What the Hub has: files, bytes, bytes still to download.
    Listed {
        name: String,
        files: usize,
        bytes: u64,
        missing: u64,
    },
    /// Downloading `file`: bytes so far of its size.
    Getting {
        name: String,
        file: String,
        have: u64,
        size: u64,
    },
    /// Downloaded and imported; indexing.
    Indexing {
        name: String,
    },
    Failed(String),
}

/// Where things are. Everything from the environment in `main`; tests point it at a
/// throwaway home.
pub struct AppOpts {
    pub theme: Rc<Theme>,
    pub forced_dark: Option<bool>,
    /// The home folder whose harness folders are looked in (`~` in paths shown).
    pub home: Option<PathBuf>,
    /// Where added folders are kept (`sources.toml`).
    pub config: Option<PathBuf>,
    /// The index.
    pub data: PathBuf,
    /// Stop indexing after this many files (a screenshot of the progress).
    pub hold_at: Option<usize>,
    pub tz_offset_min: i32,
    /// Start on the search page with this typed (a screenshot of the results).
    pub start_search: Option<String>,
    /// Start on this dataset's task table (`TSCOPE_DATASET`), or with the 打开 HuggingFace 数据集
    /// dialog showing this name typed (`TSCOPE_OPEN`): screenshots.
    pub start_dataset: Option<String>,
    pub start_open: Option<String>,
    /// With `start_dataset`: start on this task's samples (`TSCOPE_TASK`).
    pub start_task: Option<String>,
    /// `TSCOPE_REPORT`: when the process started, and where to write the milliseconds to the
    /// first render of the window.
    pub report: Option<(std::time::Instant, PathBuf)>,
    /// Where the reader's 问这条会话 gets its settings, key and network (05 M5-6). None: no
    /// model features (tests).
    pub llm: Option<tscope_service::shell::LlmEnv>,
}

pub struct AppView {
    o: AppOpts,
    dark: bool,
    focus: FocusHandle,
    pub screen: Screen,
    job: Job,
    /// When the job last started: coming home later starts it again.
    job_started: std::time::Instant,
    pub job_state: JobState,
    poll: Option<Task<()>>,
    /// The home page.
    pub home: HomeVm,
    /// The sessions the filter keeps, for the search page before anything is typed.
    pub all: Vec<RecentRow>,
    /// Every session in the index.
    every: Vec<RecentRow>,
    /// The session list's filter, what its menus offer, and the sessions it keeps (None: the
    /// index could not be asked, so nothing is filtered out).
    pub filter: Filter,
    choices: Choices,
    kept: Option<HashSet<String>>,
    /// The index changed since `kept` was asked for.
    kept_stale: bool,
    /// Search results before the filter.
    found_every: Vec<SessionHits>,
    /// The home page row the keys are on, shown once a key has moved it.
    pub cursor: usize,
    keyed: bool,
    /// The session in the reader, to remember where you were in it.
    reading: Option<(PathBuf, String)>,
    _quit: Option<Subscription>,
    reader: Option<Entity<ReaderView>>,
    /// Where the reader's back key returns to.
    back_to: Screen,
    pub notice: Option<String>,
    query: Entity<InputState>,
    /// The results, and the query they are for.
    pub found: Vec<SessionHits>,
    /// Events matched in all.
    pub found_total: usize,
    pub found_for: String,
    /// The hit the keys are on, counted across sessions.
    pub hit_cursor: usize,
    searching: Option<Task<()>>,
    filtering: Option<Task<()>>,
    /// Datasets in the index: (name, trajectories, tasks).
    pub datasets: Vec<(String, usize, usize)>,
    /// The dataset whose tasks are shown, the tab, and the table.
    pub dataset: Option<String>,
    pub task_tab: tscope_service::tasks::Verdict,
    pub task_table: Option<tscope_service::tasks::TaskTable>,
    loading_tasks: Option<Task<()>>,
    /// The 统计 page: its span, the query box, the page, while working it out.
    pub stats_span: tscope_service::stats::Span,
    stats_query: Entity<InputState>,
    pub review: Option<tscope_service::labels::Review>,
    review_query: Entity<InputState>,
    pub stats: Option<tscope_service::stats::Page>,
    loading_stats: Option<Task<()>>,
    /// The task whose samples are shown.
    pub group: Option<tscope_service::group::Group>,
    pub compare: Option<tscope_service::compare::Compare>,
    /// The dialog, while it is open.
    pub opening: Option<Opening>,
    ds_input: Entity<InputState>,
    getting: Option<Task<()>>,
    /// A dropped dataset being imported (06 M6-10).
    importing: Option<Task<()>>,
    /// Files being dragged over the window.
    dragged: Option<ExternalPaths>,
    /// Shared with the download thread: (file, bytes so far, its size).
    get_progress: std::sync::Arc<std::sync::Mutex<(String, u64, u64)>>,
    /// Open this dataset's tasks once the index has it.
    open_when_indexed: Option<String>,
    /// The 设置 page's boxes and notes, made the first time it is shown.
    pub settings: Option<SettingsUi>,
    /// 判定列: the page, and its plan or run going off the main thread.
    pub judges: Option<tscope_service::judge::JudgePage>,
    judge_input: Entity<InputState>,
    judge_work: Option<Task<()>>,
    /// 导出 (05 M6-2): the sheet, and the writing while it runs.
    pub export: Option<tscope_service::export::Sheet>,
    /// Where exports go; None: `export::export_dir`.
    pub export_dir: Option<PathBuf>,
    /// Counts and writes for the sheet; how many are still going.
    export_work: Vec<Task<()>>,
    export_running: usize,
    judge_tick: Option<Task<()>>,
    /// 用一句话问 (06 M6-6): the box over 统计 / 审查, its sentence box, the request.
    pub tql_ask: Option<tscope_service::tql_ask::TqlAsk>,
    tql_input: Entity<InputState>,
    tql_work: Option<Task<()>>,
    tql_running: bool,
    /// The dataset's first rows and the mapping for them (06 M6-8), once listed.
    pub map_edit: Option<tscope_service::mapedit::MapEdit>,
    /// Why there is no preview, or what saving the mapping did.
    pub map_note: Option<String>,
    /// 改映射 is open, with one box per field.
    pub editing_map: bool,
    map_inputs: Vec<Entity<InputState>>,
    hub_endpoint: Option<String>,
    /// Every key, with the ones you changed (shared/keys.toml, keys.json).
    pub keymap: Rc<tscope_service::keymap::Keymap>,
}

const POLL: Duration = Duration::from_millis(100);
/// Coming back to the home page indexes again when the last pass started this long ago.
const REINDEX_AFTER: Duration = Duration::from_secs(30);

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl AppView {
    pub fn new(o: AppOpts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let dark = o
            .forced_dark
            .unwrap_or(matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark));
        crate::theme::sync_components(&o.theme, dark, cx);
        let first = tscope_service::home::is_first_open(&o.data);
        let (keymap, key_warning) = tscope_service::keymap::Keymap::load(o.config.as_deref());
        let list = match (&o.home, &o.config) {
            (Some(h), Some(c)) => sources::load(h, c),
            (Some(h), None) => sources::defaults(h),
            _ => Vec::new(),
        };
        let job = Job::start(o.data.clone(), list, o.hold_at);
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索全部会话：提问、回复、命令、文件名、输出"));
        cx.subscribe_in(&query, window, |this, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                // Typing in the home page's box goes on in the search page.
                if this.screen == Screen::Home && !q.trim().is_empty() {
                    this.screen = Screen::Sessions;
                    if this.kept_stale {
                        this.refilter(cx);
                    }
                }
                this.search(&q, cx);
            }
            InputEvent::PressEnter { .. } => this.open_hit_at(this.hit_cursor, window, cx),
            _ => {}
        })
        .detach();
        let ds_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("组织/名字，比如 SWE-Gym/OpenHands-Sampled-Trajectories")
        });
        cx.subscribe_in(&ds_input, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev
                && !this.editing_map
            {
                match this.opening {
                    Some(Opening::Listed { .. }) => this.get_dataset(window, cx),
                    Some(Opening::Typing | Opening::Failed(_)) => this.list_dataset(cx),
                    _ => {}
                }
            }
        })
        .detach();
        let stats_query =
            cx.new(|cx| InputState::new(window, cx).default_value(tscope_service::stats::Span::Week.tql()));
        cx.subscribe_in(&stats_query, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.run_stats(cx);
            }
        })
        .detach();
        let review_query = cx.new(|cx| InputState::new(window, cx).default_value(tscope_service::labels::ALL));
        cx.subscribe_in(&review_query, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.run_review(window, cx);
            }
        })
        .detach();
        let judge_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("例如：这条采样有没有改动题目自带的测试文件？"));
        cx.subscribe_in(&judge_input, window, |this, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                if let Some(p) = &mut this.judges {
                    p.set_draft(&q);
                }
            }
            InputEvent::PressEnter { .. } => this.judge_question_done(window, cx),
            _ => {}
        })
        .detach();
        let tql_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("例如：上个月花费超过 5 美元、用了 Opus 的会话"));
        cx.subscribe_in(&tql_input, window, |this, input, ev: &InputEvent, window, cx| match ev {
            // Kept as typed, so focus moving away and back does not lose it.
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                if let Some(a) = &mut this.tql_ask
                    && a.stage == tscope_service::tql_ask::Stage::Typing
                {
                    a.draft = q;
                }
            }
            InputEvent::PressEnter { .. } => this.tql_sentence_done(window, cx),
            _ => {}
        })
        .detach();
        let mut v = AppView {
            o,
            dark,
            focus,
            screen: if first { Screen::First } else { Screen::Home },
            job_state: job.state(),
            job,
            job_started: std::time::Instant::now(),
            poll: None,
            home: HomeVm::default(),
            all: Vec::new(),
            every: Vec::new(),
            filter: Filter::default(),
            choices: Choices::default(),
            kept: None,
            kept_stale: true,
            filtering: None,
            datasets: Vec::new(),
            dataset: None,
            task_tab: tscope_service::tasks::Verdict::All,
            task_table: None,
            loading_tasks: None,
            stats_span: tscope_service::stats::Span::Week,
            stats_query,
            review: None,
            review_query,
            stats: None,
            loading_stats: None,
            group: None,
            compare: None,
            opening: None,
            ds_input,
            getting: None,
            importing: None,
            dragged: None,
            get_progress: Default::default(),
            open_when_indexed: None,
            settings: None,
            judges: None,
            judge_input,
            judge_work: None,
            export: None,
            export_dir: None,
            export_work: Vec::new(),
            export_running: 0,
            judge_tick: None,
            tql_ask: None,
            tql_input,
            tql_work: None,
            tql_running: false,
            map_edit: None,
            map_note: None,
            editing_map: false,
            map_inputs: Vec::new(),
            hub_endpoint: None,
            keymap: Rc::new(keymap),
            found_every: Vec::new(),
            cursor: 0,
            keyed: false,
            reading: None,
            _quit: None,
            reader: None,
            back_to: Screen::Home,
            notice: key_warning,
            query,
            found: Vec::new(),
            found_total: 0,
            found_for: String::new(),
            hit_cursor: 0,
            searching: None,
        };
        v.load_recent(cx);
        v.watch_job(window, cx);
        // Closing the app keeps the place in the session being read.
        v._quit = Some(cx.on_app_quit(|v, cx| {
            v.save_place(cx);
            async {}
        }));
        if let Some(q) = v.o.start_search.clone().filter(|_| !first) {
            v.query.update(cx, |s, cx| s.set_value(q.clone(), window, cx));
            v.enter_sessions(window, cx);
            v.search(&q, cx);
        }
        if let Some(d) = v.o.start_dataset.clone().filter(|_| !first) {
            v.show_tasks(&d, cx);
            if let Some(task) = v.o.start_task.clone() {
                v.show_group(&task, cx);
            }
        }
        if let Some(name) = v.o.start_open.clone() {
            v.enter_datasets(window, cx);
            v.open_dialog(window, cx);
            v.ds_input.update(cx, |s, cx| s.set_value(name, window, cx));
        }
        v
    }

    /// Look at the job until it finishes; the home page's list is read again then.
    fn watch_job(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.poll = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let Ok(done) = this.update(cx, |v, cx| v.look_at_job(cx)) else { break };
                if done {
                    break;
                }
            }
        }));
    }

    /// Read the job's state; true when it has finished.
    pub fn look_at_job(&mut self, cx: &mut Context<Self>) -> bool {
        let st = self.job.state();
        let changed = progress_key(&st) != progress_key(&self.job_state);
        let finished = st.finished;
        if finished && !self.job_state.finished {
            self.job_state = st;
            self.load_recent(cx);
            if let Some(name) = self.open_when_indexed.take() {
                self.datasets = tscope_service::tasks::datasets_at(&self.o.data).unwrap_or_default();
                if self.datasets.iter().any(|d| d.0 == name) {
                    self.opening = None;
                    self.show_tasks(&name, cx);
                } else if self.job.again() {
                    // The pass that was running had already gone past the datasets folder.
                    self.open_when_indexed = Some(name);
                    self.job_state = self.job.state();
                    cx.notify();
                    return false;
                } else {
                    self.opening = Some(Opening::Failed("导入了，但索引里没有找到它".into()));
                }
            }
            cx.notify();
        } else if changed {
            self.job_state = st;
            cx.notify();
        }
        finished
    }

    pub fn load_recent(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        self.home = tscope_service::home::home(&self.o.data, now, 8, self.o.tz_offset_min).unwrap_or_default();
        self.every = tscope_service::home::recent(&self.o.data, 500, self.o.tz_offset_min).unwrap_or_default();
        // The filter asks the index (~80 ms): only when the list is looked at.
        self.kept_stale = true;
        if self.screen == Screen::Sessions {
            self.refilter(cx);
        } else {
            self.show_kept();
        }
        self.cursor = self.cursor.min(self.home.recent.len().saturating_sub(1));
    }

    /// Ask the index which sessions the filter keeps, and show only those.
    /// Off the main thread (~100 ms on a real index); the newest filter wins, and the list
    /// stays as it was until the answer comes.
    fn refilter(&mut self, cx: &mut Context<Self>) {
        let (data, f) = (self.o.data.clone(), self.filter.clone());
        let work = cx.background_spawn(async move { tscope_service::filter::apply(&data, &f, now_ms()) });
        self.kept_stale = false;
        self.filtering = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |v, cx| {
                match result {
                    Ok((choices, kept)) => {
                        v.choices = choices;
                        v.kept = Some(kept);
                    }
                    Err(_) => v.kept = None,
                }
                v.show_kept();
                v.filtering = None;
                cx.notify();
            });
        }));
    }

    /// Whether the filter is still being worked out (tests wait for it).
    pub fn is_filtering(&self) -> bool {
        self.filtering.is_some()
    }

    /// The list and the search results, cut to the sessions the filter keeps.
    fn show_kept(&mut self) {
        let keep = |p: &str| self.kept.as_ref().is_none_or(|k| k.contains(p));
        self.all = self.every.iter().filter(|r| keep(&r.path)).cloned().collect();
        self.found = self.found_every.iter().filter(|s| keep(&s.session.path)).cloned().collect();
        self.hit_cursor = 0;
    }

    pub fn set_filter(&mut self, f: Filter, cx: &mut Context<Self>) {
        self.filter = f;
        self.refilter(cx);
        cx.notify();
    }

    /// Remember where the reader is in its session (接着看 on the home page). Inside a
    /// subagent nothing is kept: the place is the session's that opened it.
    fn save_place(&mut self, cx: &App) {
        let (Some((path, title)), Some(r)) = (&self.reading, &self.reader) else { return };
        let nav = &r.read(cx).nav;
        if nav.depth() > 0 {
            return;
        }
        let (turn, step) = nav.place();
        let p = Place { path: path.to_string_lossy().into_owned(), title: title.clone(), turn, step };
        let _ = tscope_service::home::save_place(&self.o.data, &p);
    }

    /// 接着看: open the session where you left it.
    pub fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((p, _)) = self.home.resume.clone() else { return };
        self.open_session(Path::new(&p.path), window, cx);
        if let Some(r) = &self.reader {
            r.update(cx, |r, cx| r.go_to_place(p.turn, p.step, cx));
        }
    }

    /// Add a folder (from the folder picker): remember it and index it.
    pub fn add_source(&mut self, dir: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.add_source_as(dir, None, window, cx);
    }

    /// Add a folder whose harness may be known already (a dropped one, sniffed): then it is not
    /// walked again here.
    pub fn add_source_as(
        &mut self,
        dir: &Path,
        harness: Option<tscope_model::Harness>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(config) = self.o.config.clone() else {
            self.notice = Some("不知道把添加的目录记在哪里（没有配置目录）".into());
            cx.notify();
            return;
        };
        let added = match harness {
            Some(h) => sources::add_as(&config, dir, h),
            None => sources::add(&config, dir),
        };
        match added {
            Ok(s) => {
                self.notice = None;
                self.job.add(s);
                self.job_state = self.job.state();
                if self.poll.is_none() || self.job_state.sources.iter().any(|s| !s.finished) {
                    self.watch_job(window, cx);
                }
            }
            Err(e) => self.notice = Some(e.to_string()),
        }
        cx.notify();
    }

    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("添加目录".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(dir) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |v, window, cx| v.add_source(&dir, window, cx));
            }
        })
        .detach();
    }

    pub fn enter_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Sessions started, and files written, since the last pass.
        if self.job_started.elapsed() > REINDEX_AFTER && self.job.again() {
            self.job_started = std::time::Instant::now();
            self.job_state = self.job.state();
            self.watch_job(window, cx);
        }
        self.screen = Screen::Home;
        self.load_recent(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The 统计 page.
    pub fn enter_stats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Screen::Stats;
        self.cursor = 0;
        window.focus(&self.focus, cx);
        self.run_stats(cx);
    }

    /// Work the page out for the query in the box, off the main thread.
    pub fn run_stats(&mut self, cx: &mut Context<Self>) {
        let (data, span, tz) = (self.o.data.clone(), self.stats_span, self.o.tz_offset_min);
        let tql = self.stats_query.read(cx).value().trim().to_string();
        let work = cx.background_spawn(async move {
            let q = Some(tql.as_str()).filter(|t| !t.is_empty());
            tscope_service::stats::page_at(&data, now_ms(), span, q, tz)
        });
        self.loading_stats = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                match r {
                    Ok(p) => {
                        v.stats = Some(p);
                        v.notice = None;
                    }
                    Err(e) => v.notice = Some(format!("{e:#}")),
                }
                v.loading_stats = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Whether the 统计 page is still being worked out (tests wait for it).
    pub fn is_loading_stats(&self) -> bool {
        self.loading_stats.is_some()
    }

    /// 周 / 月: the span's own query goes in the box.
    pub fn set_stats_span(&mut self, span: tscope_service::stats::Span, window: &mut Window, cx: &mut Context<Self>) {
        self.stats_span = span;
        self.stats_query.update(cx, |s, cx| s.set_value(span.tql(), window, cx));
        self.run_stats(cx);
    }

    /// Put a query in the 统计 page's box (tests, and gestures that write TQL).
    pub fn set_stats_query(&mut self, tql: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.stats_query.update(cx, |s, cx| s.set_value(tql.to_string(), window, cx));
        self.run_stats(cx);
    }

    /// The datasets page.
    pub fn enter_datasets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Screen::Datasets;
        self.cursor = 0;
        self.datasets = tscope_service::tasks::datasets_at(&self.o.data).unwrap_or_default();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A dataset's task table, worked out off the main thread.
    pub fn show_tasks(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.dataset.as_deref() != Some(name) {
            self.task_table = None;
            self.task_tab = tscope_service::tasks::Verdict::All;
        }
        self.dataset = Some(name.to_string());
        self.screen = Screen::Tasks;
        self.cursor = 0;
        let (data, name, tab) = (self.o.data.clone(), name.to_string(), self.task_tab);
        let work = cx.background_spawn(async move { tscope_service::tasks::tasks_at(&data, &name, tab) });
        self.loading_tasks = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                match r {
                    Ok(t) => v.task_table = Some(t),
                    Err(e) => v.notice = Some(format!("读不了题目表：{e:#}")),
                }
                v.loading_tasks = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Work the task table and the group out again, where they are (06 M6-15: a verdict given
    /// in the reader changes them), the cursor kept.
    fn reload_results(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.dataset.clone() else { return };
        let (data, n, tab) = (self.o.data.clone(), name.clone(), self.task_tab);
        let work = cx.background_spawn(async move { tscope_service::tasks::tasks_at(&data, &n, tab) });
        self.loading_tasks = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                if let Ok(t) = r {
                    v.task_table = Some(t);
                }
                v.loading_tasks = None;
                cx.notify();
            });
        }));
        if let Some(task) = self.group.as_ref().map(|g| g.task_id.clone())
            && let Ok(g) = tscope_service::group::group_at(&self.o.data, &name, &task)
        {
            self.group = Some(g);
        }
        cx.notify();
    }

    /// A task's samples side by side (reads its samples' files: a few, quick).
    pub fn show_group(&mut self, task_id: &str, cx: &mut Context<Self>) {
        let Some(name) = self.dataset.clone() else { return };
        match tscope_service::group::group_at(&self.o.data, &name, task_id) {
            Ok(g) => {
                self.group = Some(g);
                self.screen = Screen::Group;
                self.cursor = 0;
            }
            Err(e) => self.notice = Some(format!("读不了这道题的采样：{e:#}")),
        }
        cx.notify();
    }

    /// Whether a key has moved the home page's cursor (it shows from then on).
    pub fn keyed(&self) -> bool {
        self.keyed
    }

    /// Whether the task table is still being worked out (tests wait for it).
    pub fn is_loading_tasks(&self) -> bool {
        self.loading_tasks.is_some()
    }

    pub fn set_task_tab(&mut self, tab: tscope_service::tasks::Verdict, cx: &mut Context<Self>) {
        self.task_tab = tab;
        if let Some(name) = self.dataset.clone() {
            self.show_tasks(&name, cx);
        }
    }

    /// Open the 打开 HuggingFace 数据集 dialog.
    pub fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.opening = Some(Opening::Typing);
        self.ds_input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A download keeps going in the background only while the dialog shows it.
        self.getting = None;
        self.opening = None;
        self.editing_map = false;
        self.map_inputs.clear();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Ask the Hub what the typed dataset holds.
    pub fn list_dataset(&mut self, cx: &mut Context<Self>) {
        let name = self.ds_input.read(cx).value().trim().to_string();
        if !name.contains('/') {
            self.opening = Some(Opening::Failed("写成 组织/名字".into()));
            cx.notify();
            return;
        }
        self.opening = Some(Opening::Listing);
        self.map_edit = None;
        self.map_note = None;
        let data = self.o.data.clone();
        let config = self.o.config.clone();
        let asked = name.clone();
        let hub = self.hub();
        let work = cx.background_spawn(async move {
            // The first rows too, read with Range requests (nothing downloaded).
            let peek = hub
                .peek(&asked, "main", tscope_service::remote::PEEK_ROWS, tscope_service::remote::PEEK_CAP)
                .map(|p| tscope_service::mapedit::MapEdit::new(&asked, p.rows, p.columns, config.as_deref()));
            hub.manifest(&asked, "main").map(|m| {
                let d = tscope_service::remote::dir(&data, &asked);
                let missing: u64 = m
                    .files
                    .iter()
                    .map(|f| {
                        f.size.saturating_sub(std::fs::metadata(d.join(&f.path)).map_or(0, |x| x.len()).min(f.size))
                    })
                    .sum();
                (m.files.len(), m.bytes(), missing, peek)
            })
        });
        self.getting = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                v.opening = Some(match r {
                    Ok((files, bytes, missing, peek)) => {
                        match peek {
                            Ok(e) => v.map_edit = Some(e),
                            Err(e) => v.map_note = Some(format!("看不了前几行：{e:#}")),
                        }
                        Opening::Listed { name, files, bytes, missing }
                    }
                    Err(e) => Opening::Failed(format!("{e:#}")),
                });
                v.getting = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Download what is missing, import, and index; then show the tasks.
    pub fn get_dataset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Opening::Listed { name, .. }) = self.opening.clone() else { return };
        self.opening = Some(Opening::Getting { name: name.clone(), file: String::new(), have: 0, size: 0 });
        let (data, asked, progress) = (self.o.data.clone(), name.clone(), self.get_progress.clone());
        let mapping = self.map_edit.as_ref().and_then(tscope_service::mapedit::MapEdit::to_import);
        let hub = self.hub();
        let work = cx.background_spawn(async move {
            tscope_service::remote::get(&data, &hub, &asked, "main", mapping, &mut |_, _| true, &mut |f, have, size| {
                if let Ok(mut p) = progress.lock() {
                    *p = (f.to_string(), have, size);
                }
            })
        });
        // Show the download's progress while it lasts.
        let progress = self.get_progress.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let p = progress.lock().map(|p| p.clone()).unwrap_or_default();
                let going = this.update(cx, |v, cx| {
                    let Some(Opening::Getting { file, have, size, .. }) = &mut v.opening else { return false };
                    (*file, *have, *size) = p;
                    cx.notify();
                    true
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        self.getting = Some(cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |v, window, cx| {
                match result {
                    Ok(tscope_service::remote::Got::Ready { .. }) => {
                        v.opening = Some(Opening::Indexing { name: name.clone() });
                        v.open_when_indexed = Some(name.clone());
                        let source = tscope_service::datasets::source(&v.o.data);
                        if v.job.state().sources.iter().any(|s| s.source.root == source.root) {
                            v.job.again();
                        } else {
                            v.job.add(source);
                        }
                        v.job_state = v.job.state();
                        v.watch_job(window, cx);
                    }
                    Ok(tscope_service::remote::Got::Declined) => v.opening = None,
                    Err(e) => v.opening = Some(Opening::Failed(format!("{e:#}"))),
                }
                v.getting = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The page that searches every session, with the keys in its box.
    pub fn enter_sessions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Screen::Sessions;
        if self.kept_stale {
            self.refilter(cx);
        }
        self.query.update(cx, |s, cx| s.focus(window, cx));
        // Indexed since the last search: look again.
        let q = self.found_for.clone();
        self.found_for.clear();
        self.search(&q, cx);
        cx.notify();
    }

    /// Search the index for `q` off the main thread; the newest search wins.
    pub fn search(&mut self, q: &str, cx: &mut Context<Self>) {
        let q = q.trim().to_string();
        if q == self.found_for {
            return;
        }
        if q.is_empty() {
            self.searching = None;
            self.found.clear();
            self.found_every.clear();
            self.found_for.clear();
            self.hit_cursor = 0;
            cx.notify();
            return;
        }
        let (data, tz) = (self.o.data.clone(), self.o.tz_offset_min);
        let asked = q.clone();
        let work = cx.background_spawn(async move {
            let mut store = tscope_service::index::open_store_reader(&data)?;
            tscope_service::find::search(&mut store, &asked, now_ms(), tz)
        });
        self.searching = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |v, cx| {
                match result {
                    Ok(found) => {
                        v.found_total = found.total;
                        v.found_every = found.sessions;
                        v.notice = None;
                    }
                    Err(_) => {
                        v.found_every.clear();
                        v.notice = Some("索引还没建好，建好以后就能搜索".into());
                    }
                }
                v.found_for = q;
                v.show_kept();
                v.searching = None;
                cx.notify();
            });
        }));
    }

    /// Whether a search is still running (tests wait for it).
    pub fn is_searching(&self) -> bool {
        self.searching.is_some()
    }

    fn hits_shown(&self) -> Vec<&Hit> {
        self.found.iter().flat_map(|s| s.hits.iter()).collect()
    }

    /// Open the reader at hit `i` (counted across sessions), the words searched for marked.
    pub fn open_hit_at(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.hits_shown().get(i).map(|h| (*h).clone()) else { return };
        self.hit_cursor = i;
        self.open_hit(&h, window, cx);
    }

    fn open_hit(&mut self, h: &Hit, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.found_for.clone();
        self.open_session(Path::new(&h.path), window, cx);
        if let Some(r) = &self.reader {
            r.update(cx, |r, cx| r.go_to(h.seq, &q, window, cx));
        }
    }

    /// Back from the reader: to the page it was opened from.
    fn back_from_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_place(cx);
        if self.back_to == Screen::Review {
            self.screen = Screen::Review;
            self.refresh_review(window, cx);
            window.focus(&self.focus, cx);
            cx.notify();
        } else if matches!(self.back_to, Screen::Tasks | Screen::Group | Screen::Stats) {
            self.screen = self.back_to;
            if self.back_to != Screen::Stats {
                self.reload_results(cx);
            }
            window.focus(&self.focus, cx);
            cx.notify();
        } else if self.back_to == Screen::Sessions {
            self.screen = Screen::Sessions;
            self.query.update(cx, |s, cx| s.focus(window, cx));
            cx.notify();
        } else {
            self.enter_home(window, cx);
        }
    }

    /// Open a session in the reader; its back key comes back here.
    pub fn open_session(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.save_place(cx);
        let (traj, follower) = match tscope_service::follow::Follower::open(path) {
            Ok(x) => x,
            Err(e) => {
                self.notice = Some(format!("读不了 {}：{e}", path.display()));
                cx.notify();
                return;
            }
        };
        let mut nav = ReaderNav::new(traj, tscope_service::is_subagent_path(path), self.o.tz_offset_min);
        nav.attach_labels(&self.o.data);
        self.reading = Some((path.to_path_buf(), nav.model.title.clone()));
        let (theme, forced) = (self.o.theme.clone(), self.o.forced_dark);
        let llm = self.o.llm.clone().map(|env| (env, self.o.data.clone()));
        let shell = cx.entity().downgrade();
        let keymap = self.keymap.clone();
        let reader = cx.new(|cx| {
            let mut r = ReaderView::new(nav, theme, forced, window, cx);
            r.keymap = keymap;
            if let Some((env, data)) = llm {
                r.set_llm(env, data, cx);
            }
            r.follow(follower, true, window, cx);
            // A session that is not being written opens on its 概览 (board Read-overview).
            if !r.nav.following {
                r.show_page(tscope_service::nav::Page::Overview, cx);
            }
            r.set_on_back(Rc::new(move |window, cx| {
                // After the reader's own update: going back reads where it is.
                let shell = shell.clone();
                window.defer(cx, move |window, cx| {
                    let _ = shell.update(cx, |v, cx| v.back_from_reader(window, cx));
                });
            }));
            r
        });
        self.reader = Some(reader);
        self.back_to = match self.screen {
            Screen::Sessions | Screen::Tasks | Screen::Group | Screen::Stats | Screen::Review => self.screen,
            _ => Screen::Home,
        };
        self.screen = Screen::Reader;
        self.notice = None;
        cx.notify();
    }

    pub fn reader(&self) -> Option<&Entity<ReaderView>> {
        self.reader.as_ref()
    }

    /// Where the keys go now, innermost first (`shared/keys.toml` scopes), in the order
    /// [`AppView::press`] and the key listeners try them.
    pub fn scopes(&self, window: &Window, cx: &App) -> Vec<&'static str> {
        if let Some(a) = &self.tql_ask {
            use tscope_service::tql_ask::Stage;
            return vec![match a.stage {
                Stage::Typing => "tql",
                Stage::Confirm => "tql.confirm",
                Stage::Waiting => "tql.waiting",
                Stage::Failed => "tql.failed",
            }];
        }
        if let Some(sheet) = &self.export {
            use tscope_service::export::SheetStage;
            return vec![match sheet.stage {
                SheetStage::Done | SheetStage::Failed => "export.done",
                _ => "export",
            }];
        }
        if self.opening.is_some() {
            return vec![if self.editing_map { "mapping.typing" } else { "hub" }];
        }
        let focused = |b: &Entity<InputState>| b.read(cx).focus_handle(cx).is_focused(window);
        match self.screen {
            Screen::Reader => match &self.reader {
                Some(r) => r.read(cx).nav.scopes(),
                None => vec!["reader"],
            },
            Screen::Judges => match &self.judges {
                Some(p) => vec![p.scope()],
                None => vec!["judges"],
            },
            Screen::First => vec!["first"],
            Screen::Home if focused(&self.query) => vec!["sessions"],
            Screen::Home => vec!["home"],
            Screen::Sessions => vec!["sessions"],
            Screen::Datasets => vec!["datasets"],
            Screen::Tasks => vec!["tasks"],
            Screen::Group => vec!["group"],
            Screen::Compare => vec!["compare"],
            Screen::Stats if focused(&self.stats_query) => vec!["stats.query"],
            Screen::Stats => vec!["stats"],
            Screen::Settings => vec!["settings"],
            Screen::Review if focused(&self.review_query) => vec!["review.query"],
            Screen::Review => vec!["review"],
        }
    }

    /// The key pressed as the handlers know it: through the key table, for where the app is
    /// A key from a script (`TSCOPE_KEYS`), as if pressed: through the key table, then the page.
    pub fn script_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let scopes = self.scopes(window, cx);
        if let Some(k) = self.keymap.translate(&scopes, &tscope_service::keymap::normalize(key)) {
            self.press(&k, window, cx);
        }
    }

    /// now. None: a default key you moved elsewhere.
    pub fn key_of(&self, k: &Keystroke, window: &Window, cx: &App) -> Option<String> {
        self.keymap.translate(&self.scopes(window, cx), &key_name(k)?)
    }

    pub fn press(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.tql_ask.is_some() {
            self.tql_ask_key(key, window, cx);
            return true;
        }
        if self.export.is_some() {
            self.export_key(key, cx);
            return true;
        }
        if key == "ctrl+e" && matches!(self.screen, Screen::Sessions | Screen::Tasks | Screen::Review | Screen::Reader)
        {
            self.open_export(cx);
            return true;
        }
        if self.opening.is_some() {
            // The dialog has the keys: Esc closes it (改映射 first), the rest go to its box.
            if key == "escape" && self.editing_map {
                self.close_map_edit(window, cx);
                return true;
            }
            if key == "escape" {
                self.close_dialog(window, cx);
                return true;
            }
            return false;
        }
        if self.screen == Screen::Judges && self.judge_key(key, cx) {
            self.judge_focus(window, cx);
            return true;
        }
        let no_box = matches!(
            self.screen,
            Screen::Home
                | Screen::Datasets
                | Screen::Tasks
                | Screen::Group
                | Screen::Stats
                | Screen::Settings
                | Screen::Judges
                | Screen::Review
        );
        let lists = matches!(
            self.screen,
            Screen::Datasets | Screen::Tasks | Screen::Group | Screen::Stats | Screen::Settings | Screen::Review
        );
        let len = match self.screen {
            Screen::Datasets => tscope_service::datasets::listed(&self.o.data).len(),
            Screen::Tasks => self.task_table.as_ref().map_or(0, |t| t.rows.len()),
            Screen::Group => self.group.as_ref().map_or(0, |g| g.samples.len()),
            Screen::Stats => self.stats.as_ref().map_or(0, |p| p.top.len()),
            Screen::Settings => settings::ROWS,
            Screen::Review => self.review.as_ref().map_or(0, |r| r.len()),
            _ => 0,
        };
        match (self.screen, key) {
            // Pages by letter, where no box takes the keys (as the terminal app).
            (_, "h") if no_box => self.enter_home(window, cx),
            (_, "s") if no_box => self.enter_sessions(window, cx),
            (_, "d") if no_box => self.enter_datasets(window, cx),
            (s, "t") if no_box && s != Screen::Stats => self.enter_stats(window, cx),
            (_, ",") if no_box => self.enter_settings(window, cx),
            (_, "p") if no_box => self.enter_judges(window, cx),
            (_, "r") if no_box => self.enter_review(window, cx),
            (Screen::Review, "escape") if self.review_query_focused(window, cx) => self.leave_review_query(window, cx),
            (Screen::Review, "escape" | "backspace") => self.enter_home(window, cx),
            (Screen::Review, "enter") => self.open_review_row(self.cursor, window, cx),
            (Screen::Review, "/") => self.review_query.update(cx, |s, cx| s.focus(window, cx)),
            (Screen::Review | Screen::Stats, "a") if self.tql_ask_offered() => {
                self.open_tql_ask(window, cx);
            }
            (Screen::Judges, "escape" | "backspace") => self.enter_home(window, cx),
            (Screen::Settings, "enter" | "space" | " ") => {
                self.settings_keyed();
                self.toggle_setting(self.cursor, window, cx);
            }
            (Screen::Settings, "escape" | "backspace") => self.enter_home(window, cx),
            (_, "j" | "down") if lists => {
                self.cursor = (self.cursor + 1).min(len.saturating_sub(1));
                self.settings_keyed();
            }
            (_, "k" | "up") if lists => {
                self.cursor = self.cursor.saturating_sub(1);
                self.settings_keyed();
            }
            // 打开 HuggingFace 数据集, as the terminal has it.
            (Screen::Datasets, "o") => self.open_dialog(window, cx),
            (Screen::Datasets, "enter") => {
                if let Some(d) = tscope_service::datasets::listed(&self.o.data).get(self.cursor) {
                    let name = d.name.clone();
                    self.show_tasks(&name, cx);
                }
            }
            (Screen::Tasks, "enter") => {
                if let Some(t) =
                    self.task_table.as_ref().and_then(|t| t.rows.get(self.cursor)).map(|r| r.task_id.clone())
                {
                    self.show_group(&t, cx);
                }
            }
            (Screen::Tasks, "tab" | "right" | "shift+tab" | "left") => {
                let forward = matches!(key, "tab" | "right");
                let next = tscope_service::tasks::next_tab(self.task_table.as_ref(), self.task_tab, forward);
                self.set_task_tab(next, cx);
            }
            (Screen::Group, "enter") => {
                if let Some(p) = self.group.as_ref().and_then(|g| g.samples.get(self.cursor)).map(|s| s.path.clone()) {
                    self.open_session(&p, window, cx);
                }
            }
            (Screen::Stats, "enter") => {
                if let Some(p) = self.stats.as_ref().and_then(|s| s.top.get(self.cursor)).map(|t| PathBuf::from(&t.0)) {
                    self.open_session(&p, window, cx);
                }
            }
            (Screen::Stats, "w") => self.set_stats_span(tscope_service::stats::Span::Week, window, cx),
            (Screen::Stats, "m") => self.set_stats_span(tscope_service::stats::Span::Month, window, cx),
            (Screen::Stats, "/") => self.stats_query.update(cx, |s, cx| s.focus(window, cx)),
            (Screen::Stats, "escape") => self.enter_home(window, cx),
            (Screen::Tasks, "backspace" | "escape") => self.enter_datasets(window, cx),
            (Screen::Group, "c") => {
                // The cursor's sample beside the first (the second, when on the first).
                if let Some(g) = self.group.as_ref().filter(|g| g.samples.len() >= 2) {
                    let other = if self.cursor == 0 { 1 } else { 0 };
                    match tscope_service::compare::compare_files(&g.samples[other].path, &g.samples[self.cursor].path) {
                        Ok(c) => {
                            self.compare = Some(c);
                            self.screen = Screen::Compare;
                        }
                        Err(e) => self.notice = Some(format!("{e:#}")),
                    }
                }
            }
            (Screen::Compare, "backspace" | "escape") => self.screen = Screen::Group,
            (Screen::Group, "backspace" | "escape") => {
                self.screen = Screen::Tasks;
                cx.notify();
            }
            (Screen::Datasets, "escape") => self.enter_home(window, cx),
            (Screen::First, "enter") => self.enter_home(window, cx),
            (Screen::Home, "j" | "down") => {
                self.cursor =
                    if self.keyed { (self.cursor + 1).min(self.home.recent.len().saturating_sub(1)) } else { 0 };
                self.keyed = true;
            }
            (Screen::Home, "k" | "up") => {
                self.cursor = self.cursor.saturating_sub(1);
                self.keyed = true;
            }
            (Screen::Home, "/") => self.query.update(cx, |s, cx| s.focus(window, cx)),
            (Screen::Sessions, "down") => {
                self.hit_cursor = (self.hit_cursor + 1).min(self.hits_shown().len().saturating_sub(1));
            }
            (Screen::Sessions, "up") => self.hit_cursor = self.hit_cursor.saturating_sub(1),
            (Screen::Sessions, "escape") => {
                if self.found_for.is_empty() && self.query.read(cx).value().is_empty() {
                    self.enter_home(window, cx);
                } else {
                    self.query.update(cx, |s, cx| s.set_value("", window, cx));
                    self.search("", cx);
                }
            }
            (Screen::Home, "enter") => {
                if let Some(r) = self.home.recent.get(self.cursor) {
                    let path = PathBuf::from(&r.path);
                    self.open_session(&path, window, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

/// What on the job's state is drawn: redraw only when it changes.
fn progress_key(s: &JobState) -> Vec<(bool, usize, usize, bool)> {
    s.sources.iter().map(|x| (x.scanned, x.done, x.total, x.finished)).collect()
}

fn size_text(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b < MB {
        format!("{} KB", (b / 1024.0).ceil() as u64)
    } else if b < 1024.0 * MB {
        format!("{} MB", (b / MB).round() as u64)
    } else {
        format!("{:.1} GB", b / MB / 1024.0)
    }
}

/// The right-hand text of a source row.
pub fn source_status(s: &SourceState) -> String {
    if !s.scanned {
        "正在查找…".into()
    } else if !s.exists || s.sessions == 0 {
        "没找到".into()
    } else {
        format!("{} 个会话 · {}", s.sessions, size_text(s.bytes))
    }
}

fn button(id: &'static str, label: impl Into<SharedString>, primary: bool, p: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(16.))
        .py(px(9.))
        .rounded(px(8.))
        .border_1()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .when(primary, |d| d.bg(p.ink).text_color(p.bg).border_color(p.ink))
        .when(!primary, |d| d.border_color(p.line2).text_color(p.ink).hover(|s| s.bg(p.sel)))
        .child(label.into())
}

impl AppView {
    fn brand(&self, p: Palette) -> Div {
        div()
            .flex_none()
            .flex()
            .items_baseline()
            .gap(px(8.))
            .px(px(32.))
            .py(px(24.))
            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child("TrajScope"))
            .child(div().text_size(px(13.)).text_color(p.faint).child("轨迹镜"))
    }

    fn source_row(&self, i: usize, s: &SourceState, p: Palette) -> Div {
        let t = &self.o.theme;
        let missing = s.scanned && (!s.exists || s.sessions == 0);
        let indexing = s.scanned && s.exists && s.total > 0 && !s.finished;
        let pct = if s.total == 0 { 0.0 } else { s.done as f32 / s.total as f32 };
        div()
            .py(px(18.))
            .border_b_1()
            .border_color(p.line)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(120.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if missing { p.muted } else { p.ink })
                            .child(sources::label(s.source.harness)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(t.mono.clone())
                            .text_size(px(13.5))
                            .text_color(p.faint)
                            .child(s.source.shown_path(self.o.home.as_deref())),
                    )
                    .child(
                        div()
                            .id(("status", i))
                            .flex_none()
                            .text_size(px(14.))
                            .text_color(if missing { p.faint } else { p.muted })
                            .child(source_status(s)),
                    ),
            )
            .when(indexing, |d| {
                d.child(
                    div()
                        .mt(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .child(
                            div()
                                .flex_1()
                                .h(px(6.))
                                .rounded(px(3.))
                                .bg(p.line)
                                .overflow_hidden()
                                .child(div().h_full().w(relative(pct)).rounded(px(3.)).bg(p.accent)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.5))
                                .text_color(p.faint)
                                .child(format!("建索引 {} / {}", s.done, s.total)),
                        ),
                )
            })
    }

    fn first_open(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let rows: Vec<Div> = self.job_state.sources.iter().enumerate().map(|(i, s)| self.source_row(i, s, p)).collect();
        let lead = match &self.job_state.error {
            Some(e) => e.clone(),
            None => "只读取，不改动原文件。索引在后台继续，现在就可以进去看。".to_string(),
        };
        div().flex_1().flex().flex_col().min_h_0().child(self.brand(p)).child(
            div().flex_1().flex().justify_center().items_start().pt(px(72.)).child(
                div()
                    .w_full()
                    .max_w(px(640.))
                    .px(px(32.))
                    .flex()
                    .flex_col()
                    .gap(px(28.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(28.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_height(relative(1.3))
                                    .child("找到了这些会话"),
                            )
                            .child(div().text_color(p.muted).child(lead)),
                    )
                    .child(div().flex().flex_col().border_t_1().border_color(p.line).children(rows))
                    .when_some(self.notice.clone(), |d, n| d.child(div().text_color(p.bad).child(n)))
                    .child(
                        div().flex().child(
                            button("add", "+  添加目录", false, p)
                                .on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx))),
                        ),
                    )
                    .child(
                        div()
                            .mt(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(20.))
                            .child(
                                button("enter", "进入主页", true, p)
                                    .on_click(cx.listener(|this, _, window, cx| this.enter_home(window, cx))),
                            )
                            .child(
                                div()
                                    .id("first-open-ds")
                                    .cursor_pointer()
                                    .text_size(px(14.5))
                                    .text_color(p.accent)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.enter_datasets(window, cx);
                                        this.open_dialog(window, cx);
                                    }))
                                    .child("打开 HuggingFace 数据集"),
                            ),
                    ),
            ),
        )
    }

    /// The main navigation on the left (board app shell). 数据集, 统计 and 设置 come in M3.
    /// The top row (design/v4 B2): the wordmark, then the pages, each with its key from the key
    /// table; the page you are on in ink, underlined.
    fn nav(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        type Go = fn(&mut AppView, &mut Window, &mut Context<AppView>);
        let pages: [(&'static str, &'static str, bool, Go); 7] = [
            ("nav-home", "global.home", self.screen == Screen::Home, |v, w, cx| v.enter_home(w, cx)),
            ("nav-sessions", "global.sessions", self.screen == Screen::Sessions, |v, w, cx| v.enter_sessions(w, cx)),
            (
                "nav-data",
                "global.datasets",
                matches!(self.screen, Screen::Datasets | Screen::Tasks | Screen::Group | Screen::Compare),
                |v, w, cx| v.enter_datasets(w, cx),
            ),
            ("nav-stats", "global.stats", self.screen == Screen::Stats, |v, w, cx| v.enter_stats(w, cx)),
            ("nav-judges", "global.judges", self.screen == Screen::Judges, |v, w, cx| v.enter_judges(w, cx)),
            ("nav-review", "global.review", self.screen == Screen::Review, |v, w, cx| v.enter_review(w, cx)),
            ("nav-settings", "global.settings", self.screen == Screen::Settings, |v, w, cx| v.enter_settings(w, cx)),
        ];
        let mut row = div()
            .flex_none()
            .h(px(56.))
            .w_full()
            .flex()
            .items_center()
            .gap(px(30.))
            .px(px(32.))
            .border_b_1()
            .border_color(p.line)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(6.))
                    .mr(px(18.))
                    .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child("TrajScope"))
                    .child(div().text_size(px(13.)).text_color(p.faint).child("轨迹镜")),
            );
        for (id, action, on, go) in pages {
            let name = self.keymap.action(action).map(|a| a.name.clone()).unwrap_or_default();
            let key = self.keymap.hint(action);
            row = row.child(
                div()
                    .id(id)
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .border_b_2()
                    .border_color(if on { p.ink } else { gpui_kit::transparent_black() })
                    .cursor_pointer()
                    .text_color(if on { p.ink } else { p.muted })
                    .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(!on, |d| d.hover(|s| s.text_color(p.ink)))
                    .child(name)
                    .child(div().text_size(px(12.)).text_color(p.faint).font_weight(FontWeight::NORMAL).child(key))
                    .on_click(cx.listener(move |this, _, window, cx| go(this, window, cx))),
            );
        }
        row
    }

    /// The search box, big, as on both pages.
    fn search_box(&self, p: Palette) -> Div {
        let t = &self.o.theme;
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(48.))
            .px(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.line2)
            .bg(p.card)
            .child(Icon::new(IconName::Search).size(px(18.)).text_color(p.faint))
            .child(div().flex_1().min_w_0().text_size(px(16.)).child(Input::new(&self.query).appearance(false)))
            .child(kbd("/", p, t))
    }

    /// The content column of a page: centred, with generous room.
    fn column(max_w: f32) -> Stateful<Div> {
        div().id("page").w_full().max_w(px(max_w)).px(px(56.)).py(px(40.)).flex().flex_col().overflow_y_scroll()
    }

    fn home(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let indexing = !self.job_state.finished;
        let done: usize = self.job_state.sources.iter().map(|s| s.done).sum();
        let total: usize = self.job_state.sources.iter().map(|s| s.total).sum();
        let rows: Vec<Stateful<Div>> = self
            .home
            .recent
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let path = PathBuf::from(&r.path);
                list_row(
                    ("recent", i),
                    r.live.then(|| live_dot(p)),
                    &r.title,
                    &r.sub,
                    &r.when,
                    r.errors > 0,
                    self.keyed && i == self.cursor,
                    p,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx)))
            })
            .collect();
        let resume = self.home.resume.clone().map(|(place, text)| {
            div()
                .id("resume")
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(20.))
                .px(px(24.))
                .py(px(20.))
                .rounded(px(12.))
                .bg(p.card)
                .border_1()
                .border_color(p.line)
                .hover(|s| s.border_color(p.line2))
                .on_click(cx.listener(|this, _, window, cx| this.resume(window, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().text_size(px(13.)).text_color(p.faint).child("接着看"))
                        .child(div().truncate().text_size(px(18.)).font_weight(FontWeight::MEDIUM).child(place.title))
                        .child(div().text_color(p.muted).child(text)),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_color(p.accent)
                        .font_weight(FontWeight::MEDIUM)
                        .child("继续")
                        .child(Icon::new(IconName::ChevronRight).size(px(16.)).text_color(p.accent)),
                )
        });
        let w = &self.home.week;
        let stat = |n: String, what: &'static str| {
            div()
                .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child(n))
                .child(div().text_size(px(13.)).text_color(p.faint).child(what))
        };
        let cost = if w.cost_usd >= 10.0 { format!("${:.0}", w.cost_usd) } else { format!("${:.2}", w.cost_usd) };
        let week = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .gap(px(28.))
                    .child(stat(w.sessions.to_string(), "个会话"))
                    .child(stat(tscope_service::reader::duration_text(w.active_ms), "运行"))
                    .child(stat(cost, "花费")),
            )
            .when(w.without_cost > 0, |d| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child(format!("其中 {} 个会话没有记花费", w.without_cost)),
                )
            });
        let left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(12.))
                    .child(section_label("最近的会话", p))
                    .when(indexing && total > 0, |d| {
                        d.child(
                            div().text_size(px(13.)).text_color(p.faint).child(format!("正在建索引 {done} / {total}")),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("all")
                            .cursor_pointer()
                            .text_size(px(13.))
                            .text_color(p.accent)
                            .on_click(cx.listener(|this, _, window, cx| this.enter_sessions(window, cx)))
                            .child("全部"),
                    ),
            )
            .when(self.home.recent.is_empty(), |d| {
                d.child(div().py(px(12.)).text_color(p.muted).child(if indexing {
                    "索引还没建好，会话会陆续出现。"
                } else {
                    "还没有会话。"
                }))
            })
            .child(div().flex().flex_col().children(rows));
        let right = div()
            .flex_none()
            .w(px(300.))
            .flex()
            .flex_col()
            .gap(px(40.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(section_label("数据集", p))
                    .children(tscope_service::datasets::listed(&self.o.data).into_iter().take(4).enumerate().map(
                        |(i, d)| {
                            let name = d.name.clone();
                            div()
                                .id(("home-ds", i))
                                .cursor_pointer()
                                .py(px(6.))
                                .flex()
                                .flex_col()
                                .hover(|s| s.text_color(p.accent))
                                .on_click(cx.listener(move |this, _, _, cx| this.show_tasks(&name, cx)))
                                .child(div().truncate().text_size(px(14.5)).child(d.name.clone()))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(p.faint)
                                        .child(format!("{} 条轨迹", d.trajectories)),
                                )
                        },
                    ))
                    .child(
                        div()
                            .id("home-open-ds")
                            .cursor_pointer()
                            .py(px(8.))
                            .text_size(px(14.))
                            .text_color(p.accent)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.enter_datasets(window, cx);
                                this.open_dialog(window, cx);
                            }))
                            .child("打开 HuggingFace 数据集"),
                    ),
            )
            .child(div().flex().flex_col().gap(px(12.)).child(section_label("这一周", p)).child(week));
        div().flex_1().min_h_0().flex().justify_center().child(
            Self::column(1120.)
                .gap(px(32.))
                .child(self.search_box(p))
                .when_some(self.notice.clone().or(self.job_state.error.clone()), |d, n| {
                    d.child(div().text_color(p.bad).child(n))
                })
                .children(resume)
                .child(div().flex().items_start().gap(px(56.)).child(left).child(right)),
        )
    }

    fn sessions(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let total = self.found_total;
        let mut flat = 0usize;
        let groups: Vec<Div> = self
            .found
            .iter()
            .enumerate()
            .map(|(gi, s)| {
                let r = &s.session;
                let hits: Vec<Stateful<Div>> = s
                    .hits
                    .iter()
                    .map(|h| {
                        let i = flat;
                        flat += 1;
                        div()
                            .id(("hit", i))
                            .cursor_pointer()
                            .flex()
                            .items_baseline()
                            .gap(px(20.))
                            .min_h(px(44.))
                            .py(px(10.))
                            .pl(px(28.))
                            .pr(px(8.))
                            .rounded(px(6.))
                            .when(i == self.hit_cursor, |d| d.bg(p.sel))
                            .hover(|d| d.bg(p.sel))
                            .on_click(cx.listener(move |this, _, window, cx| this.open_hit_at(i, window, cx)))
                            .child(excerpt(h, p).flex_1().min_w_0())
                            .child(div().flex_none().text_size(px(13.5)).text_color(p.faint).child(h.label.clone()))
                    })
                    .collect();
                let more = s.more;
                let first = flat - s.hits.len();
                div()
                    .border_b_1()
                    .border_color(p.line)
                    .pb(px(6.))
                    .child(
                        div()
                            .id(("session", gi))
                            .cursor_pointer()
                            .flex()
                            .items_baseline()
                            .gap(px(14.))
                            .pt(px(16.))
                            .pb(px(4.))
                            .on_click(cx.listener(move |this, _, window, cx| this.open_hit_at(first, window, cx)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(r.title.clone()),
                            )
                            .child(div().flex_none().text_size(px(13.5)).text_color(p.faint).child(r.project.clone()))
                            .child(div().flex_none().text_size(px(13.5)).text_color(p.faint).child(r.when.clone())),
                    )
                    .children(hits)
                    .when(more > 0, |d| {
                        d.child(
                            div()
                                .id(("more", gi))
                                .cursor_pointer()
                                .pt(px(4.))
                                .pb(px(8.))
                                .pl(px(28.))
                                .text_size(px(14.))
                                .text_color(p.accent)
                                .on_click(cx.listener(move |this, _, window, cx| this.open_hit_at(first, window, cx)))
                                .child(format!("还有 {more} 处")),
                        )
                    })
            })
            .collect();
        let filtered = self.found.len() < self.found_every.len();
        let status = if self.found_for.is_empty() {
            format!("{} 个会话", self.all.len())
        } else if self.found.is_empty() && filtered {
            format!("筛选后没有“{}”", self.found_for)
        } else if self.found.is_empty() {
            format!("没有找到“{}”", self.found_for)
        } else if filtered {
            let shown: usize = self.found.iter().map(|s| s.hits.len() + s.more).sum();
            format!(
                "{} 个会话 · {shown} 处（筛掉了 {} 个会话）",
                self.found.len(),
                self.found_every.len() - self.found.len()
            )
        } else if total > tscope_service::find::MAX_HITS {
            format!("{total} 处，列出最相关的 {} 处所在的 {} 个会话", tscope_service::find::MAX_HITS, self.found.len())
        } else {
            format!("{} 个会话 · {total} 处", self.found.len())
        };
        // Nothing typed: every session, newest first.
        let all: Vec<Stateful<Div>> = if self.found_for.is_empty() {
            self.all
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let path = PathBuf::from(&r.path);
                    let sub =
                        [r.harness.to_string(), r.project.clone(), format!("{} 个回合 · {} 步", r.turns, r.steps)]
                            .into_iter()
                            .filter(|x| !x.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                    list_row(("all", i), None, &r.title, &sub, &r.when, r.errors > 0, false, p, t)
                        .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx)))
                })
                .collect()
        } else {
            Vec::new()
        };
        div().flex_1().min_h_0().flex().justify_center().child(
            Self::column(1080.)
                .gap(px(28.))
                .child(
                    div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child("会话"),
                )
                .child(self.search_box(p))
                .child(
                    div()
                        .mt(px(-12.))
                        .mb(px(-8.))
                        .ml(px(-10.))
                        .flex()
                        .items_center()
                        .child(self.filters(p, cx))
                        .child(div().flex_1())
                        .child(div().text_size(px(13.5)).text_color(p.faint).child(status)),
                )
                .when_some(self.notice.clone(), |d, n| d.child(div().text_color(p.bad).child(n)))
                .child(div().flex().flex_col().children(groups).children(all)),
        )
    }
}

impl AppView {
    /// The session list's filters (board Sessions): 项目, 时间, 来源, 结果, each a menu.
    fn filters(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let view = cx.entity().downgrade();
        let f = self.filter.clone();
        // One menu: its name, the value shown, and (label, the filter it sets, chosen).
        let menu = |id: &'static str, name: &'static str, value: String, items: Vec<(String, Filter, bool)>| {
            let view = view.clone();
            Button::new(id)
                .ghost()
                .compact()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(14.))
                        .text_color(p.muted)
                        .child(name)
                        .child(div().text_color(p.ink).child(value))
                        .child(Icon::new(IconName::ChevronDown).size(px(14.)).text_color(p.faint)),
                )
                .dropdown_menu(move |mut m, _, _| {
                    for (label, to, on) in items.clone() {
                        let view = view.clone();
                        m = m.item(PopupMenuItem::new(label).checked(on).on_click(move |_, _, cx| {
                            let _ = view.update(cx, |v, cx| v.set_filter(to.clone(), cx));
                        }));
                    }
                    m
                })
        };
        let with = |g: &dyn Fn(&mut Filter)| {
            let mut x = f.clone();
            g(&mut x);
            x
        };
        let mut projects = vec![("全部".to_string(), with(&|x| x.project = None), f.project.is_none())];
        projects.extend(self.choices.projects.iter().map(|(name, n)| {
            let n2 = name.clone();
            (format!("{name}（{n}）"), with(&|x| x.project = Some(n2.clone())), f.project.as_deref() == Some(name))
        }));
        let spans = tscope_service::filter::SPANS
            .iter()
            .map(|d| (tscope_service::filter::span_text(*d), with(&|x| x.days = *d), f.days == *d))
            .collect();
        let mut sources = vec![("全部".to_string(), with(&|x| x.harness = None), f.harness.is_none())];
        sources.extend(self.choices.harnesses.iter().map(|(id, name, n)| {
            let id2 = id.clone();
            (format!("{name}（{n}）"), with(&|x| x.harness = Some(id2.clone())), f.harness.as_deref() == Some(id))
        }));
        let outcomes = [Outcome::All, Outcome::Errors, Outcome::Interrupted]
            .into_iter()
            .map(|o| (o.text().to_string(), with(&|x| x.outcome = o), f.outcome == o))
            .collect();
        let source_name = f
            .harness
            .as_deref()
            .map(|h| tscope_service::filter::harness_name(h).to_string())
            .unwrap_or_else(|| "全部".into());
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(menu("filter-project", "项目", f.project.clone().unwrap_or_else(|| "全部".into()), projects))
            .child(menu("filter-time", "时间", tscope_service::filter::span_text(f.days), spans))
            .child(menu("filter-source", "来源", source_name, sources))
            .child(menu("filter-outcome", "结果", f.outcome.text().to_string(), outcomes))
    }
}

impl AppView {
    /// 数据集 (board Data-open, behind its dialog): the datasets imported, and the way to open
    /// one from the Hub.
    fn datasets_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let listed = tscope_service::datasets::listed(&self.o.data);
        let head = div()
            .flex()
            .items_end()
            .gap(px(16.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(relative(1.3))
                    .child("数据集"),
            )
            .when(!listed.is_empty(), |d| {
                d.child(
                    button("open-ds", "打开 HuggingFace 数据集", false, p)
                        .on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx))),
                )
            });
        let body = if listed.is_empty() {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(16.))
                .py(px(48.))
                .border_t_1()
                .border_color(p.line)
                .child(div().text_color(p.muted).child("还没有打开过数据集。"))
                .child(
                    button("open-ds-empty", "打开 HuggingFace 数据集", true, p)
                        .on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx))),
                )
        } else {
            div().flex().flex_col().children(listed.into_iter().enumerate().map(|(i, d)| {
                let name = d.name.clone();
                let sub = format!("{} 行 · {} 条轨迹 · 预设 {}", d.rows, d.trajectories, d.preset);
                list_row(("ds", i), None, &d.name, &sub, "", false, i == self.cursor, p, &self.o.theme)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_tasks(&name, cx)))
            }))
        };
        div().flex_1().min_h_0().flex().justify_center().child(Self::column(1080.).gap(px(28.)).child(head).child(body))
    }

    /// One dataset's tasks (board Data-tasks): tabs by verdict, a table of tasks.
    fn tasks_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let name = self.dataset.clone().unwrap_or_default();
        let mut col = Self::column(1080.).gap(px(28.));
        let Some(t) = self.task_table.clone() else {
            return div().flex_1().min_h_0().flex().justify_center().child(
                col.child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(div().text_color(p.faint).child("正在整理题目……")),
            );
        };
        let mut sub = format!("{} 道题", t.tasks);
        match t.per_task {
            Some(k) => sub += &format!("，每题 {k} 条采样"),
            None => sub += &format!("，{} 条采样", t.trajectories),
        }
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child(name),
                )
                .child(div().text_color(p.muted).child(sub)),
        );
        let tabs = div().flex().gap(px(4.)).children(t.tabs().into_iter().enumerate().map(|(i, (v, n))| {
            let on = v == self.task_tab;
            div()
                .id(("tab", i))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(36.))
                .px(px(14.))
                .rounded(px(8.))
                .text_size(px(14.5))
                .when(on, |d| d.bg(p.sel).text_color(p.ink).font_weight(FontWeight::MEDIUM))
                .when(!on, |d| d.text_color(p.muted).hover(|s| s.text_color(p.ink)))
                .on_click(cx.listener(move |this, _, _, cx| this.set_task_tab(v, cx)))
                .child(v.text())
                .child(div().text_size(px(13.)).text_color(p.faint).child(n.to_string()))
        }));
        let cell =
            |w: f32, right: bool| div().flex_none().w(relative(w)).px(px(14.)).when(right, |d| d.flex().justify_end());
        // 05 M5-7: judge columns whose trial passed, at most two.
        let judges: Vec<String> = t.judges.iter().take(2).cloned().collect();
        let jn = judges.len();
        let head = div()
            .flex()
            .py(px(10.))
            .border_b_1()
            .border_color(p.line)
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.faint)
            .child(cell(0.52 - 0.14 * jn as f32, false).child("题目"))
            .child(cell(0.14, true).child("通过"))
            .child(cell(0.14, true).child("平均步数"))
            .children(
                judges.iter().map(|j| cell(0.14, false).child(div().truncate().text_color(p.ink).child(j.clone()))),
            )
            .child(cell(0.20, false).child("结束方式"));
        let rows = t.rows.iter().enumerate().map(|(i, r)| {
            let task = r.task_id.clone();
            div()
                .id(("task", i))
                .cursor_pointer()
                .flex()
                .items_center()
                .py(px(13.))
                .border_b_1()
                .border_color(p.line)
                .text_size(px(14.5))
                .when(i == self.cursor, |d| d.bg(p.sel))
                .hover(|s| s.bg(p.sel))
                .on_click(cx.listener(move |this, _, _, cx| this.show_group(&task, cx)))
                .child(cell(0.52 - 0.14 * jn as f32, false).child(div().truncate().child(r.task_id.clone())))
                .child(cell(0.14, true).child(r.passed_text()))
                .child(cell(0.14, true).child(format!("{:.0}", r.avg_steps)))
                .children(r.judged.iter().take(jn).map(|v| cell(0.14, false).child(v.clone())))
                .child(cell(0.20, false).text_color(p.muted).child(div().truncate().child(r.ending_text())))
        });
        let empty = t.rows.is_empty().then(|| div().py(px(24.)).text_color(p.faint).child("这一类没有题"));
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(tabs)
                .child(div().flex().flex_col().child(head).children(rows).children(empty)),
        );
        div().flex_1().min_h_0().flex().justify_center().child(col)
    }

    /// Two samples side by side, their steps aligned (05 M5-3): the same in faint, different
    /// in ink, a step only one has against an empty cell.
    fn compare_page(&self, p: Palette) -> Div {
        use tscope_service::compare::Mark;
        let Some(c) = self.compare.clone() else { return div() };
        let cell = |s: &Option<tscope_service::compare::Side>, faint: bool| {
            let d = div().flex_1().min_w_0().px(px(14.)).truncate();
            match s {
                Some(s) => d
                    .text_color(if s.failed {
                        p.bad
                    } else if faint {
                        p.faint
                    } else {
                        p.ink
                    })
                    .child(format!("{:>3}  {}", s.step, s.title)),
                None => d.text_color(p.faint).child("—"),
            }
        };
        let rows = c.rows.iter().map(|r| {
            let faint = r.mark == Mark::Same;
            div()
                .flex()
                .items_center()
                .min_h(px(40.))
                .border_b_1()
                .border_color(p.line)
                .font_family(self.o.theme.mono.clone())
                .text_size(px(13.5))
                .child(cell(&r.left, faint))
                .child(div().flex_none().w(px(28.)).text_color(p.faint).child(match r.mark {
                    Mark::Same => "=",
                    Mark::Changed => "≠",
                    Mark::OnlyLeft => "‹",
                    Mark::OnlyRight => "›",
                }))
                .child(cell(&r.right, faint))
        });
        let head =
            |t: String| div().flex_1().min_w_0().px(px(14.)).truncate().text_size(px(13.)).text_color(p.faint).child(t);
        div().flex_1().min_h_0().flex().justify_center().child(
            Self::column(1180.)
                .gap(px(20.))
                .child(div().text_size(px(14.)).text_color(p.muted).child("‹ 回到这道题的采样（Backspace）"))
                .child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child("两条对比"))
                .child(div().text_color(p.muted).child(c.summary()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .py(px(8.))
                                .child(head(c.left.clone()))
                                .child(div().w(px(28.)))
                                .child(head(c.right.clone())),
                        )
                        .children(rows),
                ),
        )
    }

    /// One task's samples side by side (board Data-group): a column per sample.
    fn group_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let Some(g) = self.group.clone() else { return div() };
        let n = g.samples.len().max(1) as f32;
        let label_w = 0.16;
        let col_w = (1.0 - label_w) / n;
        let row = |name: String, cells: Vec<Div>| {
            div()
                .flex()
                .items_center()
                .py(px(13.))
                .border_b_1()
                .border_color(p.line)
                .child(
                    div()
                        .flex_none()
                        .w(relative(label_w))
                        .px(px(14.))
                        .text_size(px(14.))
                        .text_color(p.muted)
                        .child(name),
                )
                .children(cells.into_iter().map(|c| div().flex_none().w(relative(col_w)).px(px(14.)).child(c)))
        };
        let txt = |s: String| div().truncate().child(s);
        let head = div()
            .flex()
            .py(px(10.))
            .border_b_1()
            .border_color(p.line)
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.faint)
            .child(div().flex_none().w(relative(label_w)))
            .children(g.samples.iter().enumerate().map(|(i, s)| {
                div()
                    .flex_none()
                    .w(relative(col_w))
                    .px(px(14.))
                    .when(i == self.cursor, |d| d.text_color(p.ink).bg(p.sel).rounded(px(6.)))
                    .child(s.label.clone())
            }));
        let result = g
            .samples
            .iter()
            .map(|s| {
                let c = match s.passed {
                    Some(true) => p.ink,
                    Some(false) => p.bad,
                    None => p.faint,
                };
                div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(c).child(s.result.clone())
            })
            .collect();
        let short = |r: f64| format!("{r:.3}").trim_end_matches('0').trim_end_matches('.').to_string();
        let reward = g.samples.iter().map(|s| txt(s.reward.map_or("没有".into(), short))).collect();
        let steps = g.samples.iter().map(|s| txt(s.steps.to_string())).collect();
        let ending = g.samples.iter().map(|s| txt(s.ending.clone())).collect();
        let mut table =
            div().flex().flex_col().child(head).child(row("结果".into(), result)).child(row("奖励".into(), reward));
        if g.samples.iter().any(|s| !s.reward_parts.is_empty()) {
            let parts = g
                .samples
                .iter()
                .map(|s| {
                    div().flex().flex_col().text_size(px(13.)).text_color(p.muted).children(s.reward_parts.iter().map(
                        |(k, v)| div().truncate().child(format!("{} {}", k.trim_end_matches("_reward"), short(*v))),
                    ))
                })
                .collect();
            table = table.child(row("奖励分项".into(), parts));
        }
        table = table.child(row("步数".into(), steps)).child(row("结束方式".into(), ending));
        if let Some(k) = g.split_at {
            let at =
                g.samples.iter().map(|s| txt(s.at_split.clone().unwrap_or_else(|| "（没有这一步）".into()))).collect();
            table = table.child(row(format!("第 {k} 步"), at));
        }
        let open = g
            .samples
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let path = s.path.clone();
                div().child(
                    div()
                        .id(("open-sample", i))
                        .cursor_pointer()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.accent)
                        .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx)))
                        .child("打开 ›"),
                )
            })
            .collect();
        table = table.child(row(String::new(), open));
        let back = div()
            .id("group-back")
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(14.))
            .text_color(p.muted)
            .on_click(cx.listener(|this, _, _, cx| {
                this.screen = Screen::Tasks;
                cx.notify();
            }))
            .child("‹")
            .child(g.dataset.clone());
        div().flex_1().min_h_0().flex().justify_center().child(
            Self::column(1080.)
                .gap(px(24.))
                .child(back)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(24.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(relative(1.3))
                                .child(g.task_id.clone()),
                        )
                        .child(div().text_color(p.muted).child(g.summary())),
                )
                .when(!g.prompt.is_empty(), |d| {
                    d.child(
                        div().max_w(px(720.)).text_color(p.muted).child(g.prompt.chars().take(400).collect::<String>()),
                    )
                })
                .child(table),
        )
    }

    /// 统计 (board Stats): the query, three numbers, by project, by day, the costliest sessions.
    fn stats_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        use tscope_service::reader::duration_text;
        use tscope_service::stats::Span;
        let t = &self.o.theme;
        let money = |c: f64| if c >= 10.0 { format!("${c:.0}") } else { format!("${c:.2}") };
        let seg = div().flex().gap(px(2.)).p(px(3.)).rounded(px(9.)).bg(p.side).children(
            [Span::Week, Span::Month].into_iter().map(|s| {
                let on = s == self.stats_span;
                div()
                    .id(if s == Span::Week { "span-week" } else { "span-month" })
                    .cursor_pointer()
                    .px(px(14.))
                    .py(px(4.))
                    .rounded(px(7.))
                    .text_size(px(13.))
                    .when(on, |d| d.bg(p.card).text_color(p.ink))
                    .when(!on, |d| d.text_color(p.muted))
                    .on_click(cx.listener(move |this, _, window, cx| this.set_stats_span(s, window, cx)))
                    .child(if s == Span::Week { "周" } else { "月" })
            }),
        );
        let page = self.stats.clone().unwrap_or_default();
        let head = div()
            .flex()
            .items_end()
            .gap(px(16.))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(relative(1.3))
                            .child(self.stats_span.title()),
                    )
                    .child(div().text_color(p.muted).child(page.range.clone())),
            )
            .child(seg);
        let query = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .h(px(44.))
            .pl(px(14.))
            .pr(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.line2)
            .bg(p.card)
            .child(div().flex_none().text_size(px(13.5)).text_color(p.faint).child("查询"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(t.mono.clone())
                    .text_size(px(13.5))
                    .child(Input::new(&self.stats_query).appearance(false)),
            )
            .when(self.tql_ask_offered(), |d| d.child(self.tql_ask_button(p, cx)))
            .child(button("run-stats", "运行", false, p).on_click(cx.listener(|this, _, _, cx| this.run_stats(cx))));
        let figure = |big: String, small: String| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(30.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.2)).child(big))
                .child(div().text_size(px(13.5)).text_color(p.faint).child(small))
        };
        let cost_note = if page.without_cost > 0 {
            format!("花费（{} 个会话没记）", page.without_cost)
        } else {
            "花费".into()
        };
        let figures = div()
            .flex()
            .gap(px(64.))
            .child(figure(money(page.cost_usd), cost_note))
            .child(figure(duration_text(page.active_ms), "用时".into()))
            .child(figure(page.sessions.to_string(), "个会话".into()));
        let pmax = page.by_project.iter().map(|x| x.1).fold(0.0, f64::max).max(1e-9);
        let projects =
            div().flex_1().min_w_0().flex().flex_col().gap(px(8.)).child(section_label("按项目，花费", p)).children(
                page.by_project.iter().map(|(n, v)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .h(px(36.))
                        .child(div().flex_none().w(px(116.)).truncate().text_size(px(14.5)).child(n.clone()))
                        .child(div().flex_1().min_w_0().h(px(8.)).child(
                            div().h_full().rounded(px(4.)).bg(p.muted).w(relative((*v / pmax).clamp(0.0, 1.0) as f32)),
                        ))
                        .child(
                            div()
                                .flex_none()
                                .w(px(64.))
                                .flex()
                                .justify_end()
                                .text_size(px(14.))
                                .text_color(p.muted)
                                .child(money(*v)),
                        )
                }),
            );
        let dmax = page.by_day.iter().map(|x| x.1).fold(0.0, f64::max).max(1e-9);
        let narrow = page.by_day.len() > 10;
        let n_days = page.by_day.len();
        let bars = page.by_day.iter().enumerate().map(|(i, (d, v))| {
            let show_day = !narrow || i % 5 == 0 || i + 1 == n_days;
            let bar = div().h(relative((*v / dmax).clamp(0.0, 1.0) as f32)).rounded_t(px(4.)).bg(p.muted);
            let bar = if narrow { bar.w_full() } else { bar.w(px(28.)) };
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(div().text_size(px(12.5)).text_color(p.faint).child(if narrow {
                    String::new()
                } else {
                    format!("{v:.0}")
                }))
                .child(div().flex_1().w_full().flex().items_end().justify_center().child(bar))
                .child(div().text_size(px(13.)).text_color(p.faint).child(if show_day {
                    d.clone()
                } else {
                    String::new()
                }))
        });
        let days = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(section_label("按天，花费（美元）", p))
            .child(div().h(px(156.)).flex().gap(px(if narrow { 2. } else { 8. })).children(bars));
        let rows = page.top.iter().enumerate().map(|(i, (path, title, project, c, ms))| {
            let path = std::path::PathBuf::from(path);
            let title = if title.is_empty() { "（没有标题）".to_string() } else { title.clone() };
            div()
                .id(("top", i))
                .cursor_pointer()
                .flex()
                .items_center()
                .py(px(13.))
                .border_b_1()
                .border_color(p.line)
                .when(i == self.cursor, |d| d.bg(p.sel))
                .hover(|s| s.bg(p.sel))
                .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx)))
                .child(div().flex_none().w(relative(0.5)).pr(px(14.)).truncate().text_size(px(14.5)).child(title))
                .child(
                    div()
                        .flex_none()
                        .w(relative(0.2))
                        .px(px(14.))
                        .truncate()
                        .text_color(p.muted)
                        .child(project.clone()),
                )
                .child(div().flex_none().w(relative(0.14)).px(px(14.)).flex().justify_end().child(money(*c)))
                .child(
                    div()
                        .flex_none()
                        .w(relative(0.16))
                        .px(px(14.))
                        .flex()
                        .justify_end()
                        .text_color(p.muted)
                        .child(duration_text(*ms)),
                )
        });
        let top = div().flex().flex_col().gap(px(4.)).child(section_label("花得最多的会话", p)).children(rows);
        let mut col = Self::column(1080.).gap(px(28.)).child(head).child(query);
        if let Some(n) = &self.notice {
            col = col.child(div().text_color(p.bad).child(n.clone()));
        }
        if self.stats.is_some() {
            col = col.child(figures).child(div().flex().gap(px(64.)).child(projects).child(days)).child(top);
        } else {
            col = col.child(div().text_color(p.faint).child("正在算……"));
        }
        div().flex_1().min_h_0().flex().justify_center().child(col)
    }

    /// The 打开 HuggingFace 数据集 dialog over the page (board Data-open).
    fn dialog(&self, o: &Opening, p: Palette, cx: &mut Context<Self>) -> Div {
        use tscope_service::remote::size_text;
        if self.editing_map
            && let Some(e) = &self.map_edit
        {
            return self.map_editor(e, p, cx);
        }
        let t = &self.o.theme;
        let field = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(px(14.)).text_color(p.muted).child("数据集"))
            .child(
                div()
                    .h(px(44.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.accent)
                    .bg(p.card)
                    .font_family(t.mono.clone())
                    .child(div().flex_1().child(Input::new(&self.ds_input).appearance(false))),
            );
        let (text, primary): (Option<String>, Option<(&'static str, bool)>) = match o {
            Opening::Typing => (None, Some(("查看", true))),
            Opening::Listing => (Some("正在问 Hub 这个数据集有哪些文件……".into()), None),
            Opening::Listed { files, bytes, missing, .. } if *missing == 0 => {
                (Some(format!("{files} 个数据文件共 {}，已经都在本机。", size_text(*bytes))), Some(("打开", true)))
            }
            Opening::Listed { files, bytes, missing, .. } => (
                Some(format!(
                    "要下载 {}（{files} 个数据文件，共 {}），存到本机缓存。",
                    size_text(*missing),
                    size_text(*bytes)
                )),
                Some(("下载并打开", true)),
            ),
            Opening::Getting { file, have, size, .. } if *size > 0 => {
                (Some(format!("正在下载 {file}：{} / {}", size_text(*have), size_text(*size))), None)
            }
            Opening::Getting { .. } => (Some("开始下载……".into()), None),
            Opening::Indexing { .. } => (Some("下载好了，正在导入和建索引……".into()), None),
            Opening::Failed(e) => (Some(e.clone()), Some(("再试一次", false))),
        };
        let failed = matches!(o, Opening::Failed(_));
        let listed = matches!(o, Opening::Listed { .. });
        let action = primary.map(|(label, primary)| {
            button("dialog-go", label, primary, p).on_click(cx.listener(|this, _, window, cx| match this.opening {
                Some(Opening::Listed { .. }) => this.get_dataset(window, cx),
                _ => this.list_dataset(cx),
            }))
        });
        let card = div()
            .w(px(560.))
            .p(px(28.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .rounded(px(14.))
            .bg(p.bg)
            .border_1()
            .border_color(p.line2)
            .shadow_lg()
            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("打开 HuggingFace 数据集"))
            .child(field)
            .children(text.map(|x| div().text_color(if failed { p.bad } else { p.ink }).child(x)))
            .children(listed.then(|| self.map_edit.as_ref().map(|e| self.map_preview(e, 3, p))).flatten())
            .children(listed.then(|| self.map_note.clone().map(|n| div().text_color(p.muted).child(n))).flatten())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(12.))
                    .child(
                        button("dialog-cancel", "取消", false, p)
                            .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))),
                    )
                    .children((listed && self.map_edit.is_some()).then(|| {
                        button("dialog-map", "改映射", false, p)
                            .on_click(cx.listener(|this, _, window, cx| this.open_map_edit(window, cx)))
                    }))
                    .children(action),
            );
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::hsla(0., 0., 0., 0.25))
            // The page under it takes no clicks while it shows.
            .occlude()
            .child(card)
    }
}

/// A small key cap.
fn kbd(k: &'static str, p: Palette, t: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(5.))
        .rounded(px(5.))
        .border_1()
        .border_b_2()
        .border_color(p.line2)
        .font_family(t.mono.clone())
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(p.muted)
        .child(k)
}

fn section_label(text: &'static str, p: Palette) -> Div {
    div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(p.faint).child(text)
}

/// The accent dot of a session still being written.
fn live_dot(p: Palette) -> Div {
    div()
        .flex_none()
        .size(px(16.))
        .rounded_full()
        .bg(p.sel)
        .flex()
        .items_center()
        .justify_center()
        .child(div().size(px(8.)).rounded_full().bg(p.accent))
}

/// A two-line row of a list: title, one fact below, the time on the right.
#[allow(clippy::too_many_arguments)]
fn list_row(
    id: impl Into<ElementId>,
    lead: Option<Div>,
    title: &str,
    sub: &str,
    right: &str,
    failed: bool,
    on: bool,
    p: Palette,
    t: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(14.))
        .min_h(px(56.))
        .py(px(8.))
        .px(px(8.))
        .mx(px(-8.))
        .rounded(px(6.))
        .border_b_1()
        .border_color(p.line)
        .when(on, |d| d.bg(p.sel))
        .hover(|d| d.bg(p.sel))
        .children(lead)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().child(title.to_string()))
                .when(!sub.is_empty(), |d| {
                    d.child(div().truncate().text_size(px(t.small)).text_color(p.faint).child(sub.to_string()))
                }),
        )
        .when(failed, |d| d.child(div().flex_none().size(px(7.)).rounded_full().bg(p.bad)))
        .child(div().flex_none().text_size(px(t.small)).text_color(p.faint).child(right.to_string()))
}

/// A hit's line, the words found marked.
fn excerpt(h: &Hit, p: Palette) -> Div {
    let line = div().truncate().text_size(px(14.5)).text_color(p.muted);
    let marked = h.mark.and_then(|(a, b)| {
        // Char positions to byte positions.
        let at = |n: usize| {
            h.excerpt
                .char_indices()
                .nth(n)
                .map(|(i, _)| i)
                .or((n == h.excerpt.chars().count()).then_some(h.excerpt.len()))
        };
        Some(at(a)?..at(b)?)
    });
    match marked {
        Some(range) => {
            let style = HighlightStyle { color: Some(p.ink), background_color: Some(p.sel), ..Default::default() };
            line.child(StyledText::new(h.excerpt.clone()).with_highlights(vec![(range, style)]))
        }
        None => line.child(h.excerpt.clone()),
    }
}

impl Focusable for AppView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((started, file)) = self.o.report.take() {
            let _ = std::fs::write(file, format!("first_render_ms {}\n", started.elapsed().as_millis()));
        }
        let p = self.o.theme.palette(self.dark);
        if let (Screen::Reader, Some(r)) = (self.screen, &self.reader) {
            // The reader has the keys; Ctrl+E (导出这一条) and the sheet's keys are taken first.
            let reader = self
                .drop_target(div(), cx)
                .size_full()
                .relative()
                .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    let Some(k) = this.key_of(&ev.keystroke, window, cx) else { return };
                    if (this.export.is_some() || k == "ctrl+e") && this.press(&k, window, cx) {
                        cx.stop_propagation();
                    }
                }))
                .child(r.clone());
            return match &self.export {
                Some(s) => reader.child(self.export_sheet(s, p, cx)),
                None => reader,
            }
            .into_any_element();
        }
        let t = self.o.theme.clone();
        let body = match self.screen {
            Screen::First => self.first_open(p, cx),
            Screen::Sessions => {
                div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.sessions(p, cx))
            }
            Screen::Datasets => {
                div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.datasets_page(p, cx))
            }
            Screen::Tasks => {
                div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.tasks_page(p, cx))
            }
            Screen::Group => {
                div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.group_page(p, cx))
            }
            Screen::Stats => {
                div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.stats_page(p, cx))
            }
            Screen::Compare => {
                div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.compare_page(p))
            }
            Screen::Settings => {
                div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.settings_page(p, cx))
            }
            Screen::Judges => {
                div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.judges_page(p, cx))
            }
            Screen::Review => {
                div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.review_page(p, cx))
            }
            _ => div().flex_1().min_h_0().flex().flex_col().child(self.nav(p, cx)).child(self.home(p, cx)),
        };
        let body = match self.opening.clone() {
            Some(o) => div().flex_1().min_h_0().flex().relative().child(body).child(self.dialog(&o, p, cx)),
            None => body,
        };
        let body = match &self.export {
            Some(s) => div().flex_1().min_h_0().flex().relative().child(body).child(self.export_sheet(s, p, cx)),
            None => body,
        };
        let body = match &self.tql_ask {
            Some(a) => div().flex_1().min_h_0().flex().relative().child(body).child(self.tql_ask_box(a, p, cx)),
            None => body,
        };
        self.drop_target(div(), cx)
            .key_context("App")
            .track_focus(&self.focus)
            // On the search page the box has the keys; these are the page's before it sees them.
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let Some(k) = this.key_of(&ev.keystroke, window, cx) else { return };
                let page_key = this.screen == Screen::Sessions && matches!(k.as_str(), "up" | "down" | "escape");
                let dialog_key = this.opening.is_some() && k == "escape" || this.export.is_some() || k == "ctrl+e";
                if this.editing_map && matches!(k.as_str(), "tab" | "shift+tab") {
                    this.map_tab(k == "tab", window, cx);
                    cx.stop_propagation();
                    return;
                }
                if k == "escape" && this.tql_typing(window, cx) {
                    this.tql_ask_key("escape", window, cx);
                    cx.stop_propagation();
                    return;
                }
                if k == "escape" && this.judge_typing(window, cx) {
                    this.judge_key("escape", cx);
                    window.focus(&this.focus, cx);
                    cx.stop_propagation();
                    return;
                }
                if (page_key || dialog_key) && this.press(&k, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.settings_typing(window, cx) || this.judge_typing(window, cx) || this.tql_typing(window, cx) {
                    return;
                }
                // A letter typed into a search or query box is the box's, not a page key.
                let in_box = [&this.query, &this.stats_query, &this.review_query]
                    .iter()
                    .any(|b| b.read(cx).focus_handle(cx).is_focused(window));
                if in_box && this.key_of(&ev.keystroke, window, cx).is_some_and(|k| k.chars().count() == 1) {
                    return;
                }
                // Every key in the review queue's box is the box's (backspace, arrows), except Esc,
                // which leaves it. Enter runs the query (its own handler) and gives the keys back
                // to the page; it does not open a row.
                if this.review_query_focused(window, cx) {
                    match this.key_of(&ev.keystroke, window, cx).as_deref() {
                        Some("escape") => {}
                        Some("enter") => {
                            window.focus(&this.focus, cx);
                            return;
                        }
                        _ => return,
                    }
                }
                if let Some(k) = this.key_of(&ev.keystroke, window, cx)
                    && this.press(&k, window, cx)
                {
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.ink)
            .font_family(t.sans.clone())
            .text_size(px(t.body))
            .line_height(relative(1.6))
            .child(body)
            .into_any_element()
    }
}
