//! The app shell's state for a front end that only draws (05 M4-1, the terminal): which page,
//! the cursors, the filters, the search, the datasets, the stats and the reader, worked out
//! synchronously with the same service functions the desktop app calls. Its view models are
//! JSON (`tscope serve --stdio` sends them as they are).
//!
//! Keys outside the reader (03 §7 is the reader's): `h` 主页, `s` 会话, `d` 数据集, `t` 统计
//! from pages without a text box; j/k or ↑/↓ move, Enter opens, Esc / Backspace go back. On
//! the search page typed text is the query. In the reader every key is the reader's, and
//! Backspace with nothing to go back to returns to the page it was opened from.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::filter::Filter;
use crate::find::SessionHits;
use crate::home::{HomeRow, HomeVm};
use crate::nav::{Page, ReaderNav};
use crate::stats::Span;
use crate::tasks::Verdict;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    Home,
    Sessions,
    Reader,
    Datasets,
    Tasks,
    Group,
    Stats,
    /// Two samples side by side (05 M5-3).
    Compare,
    /// 设置 (05 M5-6): the model and when to show the send box. The key is given in the
    /// desktop app or with `tscope llm key`, never through here.
    Settings,
    /// 判定列 (05 M5-7): judge columns, their trials and runs.
    Judges,
    /// 审查队列 (01 L-3): what a query picks that has no label yet, one after another.
    Review,
    /// 第一次打开 (design/v4 b2-first, b3-states): the index is being built for the first time.
    First,
}

pub use crate::llm::SETTING_ROWS;

/// Rows of the 会话 list sent each side of the cursor.
pub const LIST_WINDOW: usize = 80;

pub struct Shell {
    pub data: PathBuf,
    pub tz_offset_min: i32,
    /// Milliseconds since the epoch, for "today" and "-7d"; the clock unless a test fixes it.
    pub now: Option<i64>,
    pub screen: Screen,
    back_to: Screen,
    pub notice: Option<String>,
    // 主页
    pub home: HomeVm,
    /// The 接着看 card's strip (read once per place).
    resume_strip: Option<crate::home::ResumeStrip>,
    pub cursor: usize,
    /// The cursor shows once a key has moved it; the first j/k only shows it where it is.
    pub keyed: bool,
    // 会话
    every: Vec<HomeRow>,
    pub filter: Filter,
    pub all: Vec<HomeRow>,
    /// `all` by day (design/v4 B2).
    pub groups: Vec<crate::sessions::DayGroup>,
    /// What the filter menus list.
    pub choices: crate::filter::Choices,
    /// Tab put the keys on filter `i` (None: the search box has them).
    pub filter_at: Option<usize>,
    /// That filter's menu is open, the cursor on this item.
    pub menu: Option<usize>,
    /// 全部快捷键 (`?`, `F1` on 会话) shows over the page.
    pub help: bool,
    /// The selected session's preview, and the last few looked at.
    previews: Vec<std::sync::Arc<crate::sessions::Preview>>,
    pub query: String,
    pub found: Vec<SessionHits>,
    /// Every session with hits, before the filters.
    found_every: Vec<SessionHits>,
    pub found_total: usize,
    // 数据集
    pub datasets: Vec<crate::datasets::Listed>,
    /// The 数据集 page: every dataset's card, the chosen one in full, and the one a first
    /// Delete asked about.
    pub ds_cards: Vec<crate::dataset_view::Card>,
    pub ds_page: Option<crate::dataset_view::Page>,
    pub ds_removing: Option<String>,
    pub dataset: Option<String>,
    pub task_tab: Verdict,
    pub tasks: Option<crate::tasks::TaskTable>,
    /// The 题目表 as shown (design/v4 b3-tasks), and the chosen task beside it.
    pub task_page: Option<crate::task_view::Page>,
    pub task_preview: Option<crate::task_view::Preview>,
    pub group: Option<crate::group::Group>,
    /// 一道题的采样 as the page draws it (design/v4 b3-group).
    pub group_page: Option<crate::group_view::GroupPage>,
    /// 两条对比 (design/v4 b3-compare).
    pub compare: Option<crate::group_view::PairPage>,
    // 统计
    pub stats_span: Span,
    pub stats_query: String,
    /// The stats query is being typed (`/` on the 统计 page; Enter runs it, Esc stops).
    pub editing: bool,
    pub stats: Option<crate::stats::Page>,
    /// The 统计 page being worked out off the RPC thread (b3-states 统计 · "正在算").
    stats_job: Option<std::sync::mpsc::Receiver<anyhow::Result<crate::stats::Page>>>,
    // 阅读器
    pub reader: Option<ReaderNav>,
    /// The LLM features' surroundings (config folder, keychain, network), when the front end
    /// offers them; without it nothing LLM shows.
    pub llm: Option<LlmEnv>,
    // 判定列
    pub judges: Option<crate::judge::JudgePage>,
    pub review: Option<crate::labels::Review>,
    /// 审查's note box (`M`): what is typed so far, for the whole trajectory under the cursor.
    pub review_note: Option<String>,
    /// 导出 (05 M6-2): the plan sheet over the session list, the task table or the review queue
    /// (Ctrl+E); while it shows it has the keys.
    pub export: Option<crate::export::Sheet>,
    /// Where exports go; None: [`crate::export::export_dir`].
    pub export_dir: Option<PathBuf>,
    export_tx: std::sync::mpsc::Sender<crate::export::SheetDone>,
    export_rx: std::sync::mpsc::Receiver<crate::export::SheetDone>,
    /// Requests running off the key path, and where their answers arrive.
    done_tx: std::sync::mpsc::Sender<crate::ask::Done>,
    done_rx: std::sync::mpsc::Receiver<crate::ask::Done>,
    judge_tx: std::sync::mpsc::Sender<crate::judge::JudgeDone>,
    judge_rx: std::sync::mpsc::Receiver<crate::judge::JudgeDone>,
    /// 用一句话问 (06 M6-6) on the stats page or the review queue; while it shows it has the keys.
    pub tql_ask: Option<crate::tql_ask::TqlAsk>,
    tql_tx: std::sync::mpsc::Sender<crate::tql_ask::TqlDone>,
    tql_rx: std::sync::mpsc::Receiver<crate::tql_ask::TqlDone>,
    /// 打开 HuggingFace 数据集 (06 M6-8), `o` on 数据集; while it shows it has the keys.
    pub hub_open: Option<crate::hub_open::HubOpen>,
    /// Ask this Hub instead of `HF_ENDPOINT`'s (tests).
    pub hub_endpoint: Option<String>,
    /// Where your mappings are saved; None: the LLM settings' folder, else the config folder.
    pub config_dir: Option<PathBuf>,
    /// When the playing replay was last moved on.
    replay_clock: Option<std::time::Instant>,
    /// The open session's file, followed as it is written (01 LV-2), and when it was last looked at.
    follower: Option<crate::follow::Follower>,
    followed: Option<std::time::Instant>,
    /// What the 复制 menu last picked, numbered so the terminal puts each on the clipboard once.
    copied: Option<(u64, crate::detail::CopyItem)>,
    /// The chosen theme's colours for the terminal app (06 M6-12), read once.
    theme: std::sync::OnceLock<Value>,
    /// Your home folder, where the default sources are (设置 › 来源); none: they are not listed.
    pub home_dir: Option<PathBuf>,
    /// 设置: the folders as listed when the page opened; the box being typed in (which, what);
    /// what 测试连接 said; a first Delete on a source row; the index being built again (Ctrl+R).
    set_sources: Vec<crate::index::SourceState>,
    pub set_edit: Option<(String, String)>,
    pub set_test: Option<(bool, String)>,
    /// 设置 › 快捷键, when open.
    pub key_center: Option<crate::key_center::Center>,
    /// Where `keys.json` is (the config folder the table was read from); None: not saved.
    pub keys_config: Option<PathBuf>,
    /// When `keys.json` was last read: a change made in the other app is read again.
    keys_stamp: Option<std::time::SystemTime>,
    set_removing: Option<usize>,
    index_job: Option<crate::index::Job>,
    /// 第一次打开's 添加目录 box (the terminal has no file picker): the path as typed.
    pub first_path: Option<String>,
    /// 第一次打开's 已经可以看了, read again as the index grows (at most once a second).
    first_recent: Vec<HomeRow>,
    first_recent_at: Option<(std::time::Instant, usize)>,
    /// 主页 while the index is built: read again every two seconds, new sessions come in.
    home_read_at: Option<std::time::Instant>,
    set_tx: std::sync::mpsc::Sender<Result<String, String>>,
    set_rx: std::sync::mpsc::Receiver<Result<String, String>>,
    /// What was dropped (06 M6-10) and is being imported or indexed: its job.
    dropped: Option<u64>,
    /// What the last drop was taken for, shown until the next key (b3-dialogs 拖进来的东西).
    drop_note: Option<crate::sniff::DropNote>,
    hub_tx: std::sync::mpsc::Sender<crate::hub_open::HubDone>,
    hub_rx: std::sync::mpsc::Receiver<crate::hub_open::HubDone>,
    running: usize,
    /// Every key, with the ones you changed (design/v4 快捷键中心).
    pub keymap: crate::keymap::Keymap,
}

/// Where the LLM features get their settings, key and network.
#[derive(Clone)]
pub struct LlmEnv {
    pub config: PathBuf,
    pub keys: std::sync::Arc<dyn crate::llm::Keys + Send + Sync>,
    pub http: std::sync::Arc<dyn tscope_analysis::llm::Http + Send + Sync>,
}

impl LlmEnv {
    /// Let the reader ask a model, when the settings are on and a key is set.
    pub fn attach(&self, nav: &mut ReaderNav, data: &Path) {
        if let Ok(settings) = crate::llm::Settings::load(&self.config)
            && settings.ready()
        {
            nav.attach_llm(crate::ask::LlmCtx { settings, config: self.config.clone(), data: data.to_path_buf() });
        }
    }
}

fn ms_now() -> i64 {
    crate::home::now_ms()
}

impl Shell {
    pub fn new(data: &Path, tz_offset_min: i32) -> Shell {
        let (tx, rx) = std::sync::mpsc::channel();
        let (judge_tx, judge_rx) = std::sync::mpsc::channel();
        let (export_tx, export_rx) = std::sync::mpsc::channel();
        let (tql_tx, tql_rx) = std::sync::mpsc::channel();
        let (hub_tx, hub_rx) = std::sync::mpsc::channel();
        let (set_tx, set_rx) = std::sync::mpsc::channel();
        let mut s = Shell {
            data: data.to_path_buf(),
            tz_offset_min,
            now: None,
            screen: Screen::Home,
            back_to: Screen::Home,
            notice: None,
            home: HomeVm::default(),
            cursor: 0,
            keyed: false,
            resume_strip: None,
            every: Vec::new(),
            filter: Filter::default(),
            all: Vec::new(),
            groups: Vec::new(),
            choices: Default::default(),
            filter_at: None,
            menu: None,
            help: false,
            previews: Vec::new(),
            query: String::new(),
            found: Vec::new(),
            found_every: Vec::new(),
            found_total: 0,
            datasets: Vec::new(),
            ds_cards: Vec::new(),
            ds_page: None,
            ds_removing: None,
            dataset: None,
            task_tab: Verdict::All,
            tasks: None,
            task_page: None,
            task_preview: None,
            group: None,
            group_page: None,
            compare: None,
            stats_span: Span::Week,
            stats_query: Span::Week.tql(),
            editing: false,
            stats: None,
            stats_job: None,
            reader: None,
            llm: None,
            judges: None,
            review: None,
            review_note: None,
            tql_ask: None,
            tql_tx,
            tql_rx,
            done_tx: tx,
            done_rx: rx,
            judge_tx,
            judge_rx,
            export: None,
            export_dir: None,
            export_tx,
            export_rx,
            hub_open: None,
            hub_endpoint: None,
            config_dir: None,
            theme: Default::default(),
            home_dir: None,
            set_sources: Vec::new(),
            set_edit: None,
            set_test: None,
            key_center: None,
            keys_config: None,
            keys_stamp: None,
            set_removing: None,
            index_job: None,
            first_path: None,
            first_recent: Vec::new(),
            first_recent_at: None,
            home_read_at: None,
            set_tx,
            set_rx,
            replay_clock: None,
            follower: None,
            followed: None,
            copied: None,
            hub_tx,
            hub_rx,
            dropped: None,
            drop_note: None,
            running: 0,
            keymap: crate::keymap::Keymap::builtin(),
        };
        s.enter_home();
        s
    }

    fn now(&self) -> i64 {
        self.now.unwrap_or_else(ms_now)
    }

    fn fail(&mut self, e: anyhow::Error) {
        self.notice = Some(format!("{e:#}"));
    }

    pub fn enter_home(&mut self) {
        self.screen = Screen::Home;
        self.home =
            crate::home::home(&self.data, self.now(), crate::home::HOME_ROWS, self.tz_offset_min).unwrap_or_default();
        self.datasets = crate::dataset_view::ordered(&self.data);
        self.cursor = self.cursor.min(self.home.recent.len().saturating_sub(1));
        match &self.home.resume {
            Some((p, _)) => {
                let kept = self.resume_strip.as_ref().is_some_and(|r| {
                    r.path == p.path && r.turn == p.turn && r.at == p.seq.and_then(|s| r.strip.time_of(s))
                });
                if !kept {
                    self.resume_strip = crate::home::resume_strip(p, self.tz_offset_min);
                }
            }
            None => self.resume_strip = None,
        }
    }

    /// 接着看: the session where you left it.
    pub fn resume(&mut self) {
        let Some((p, _)) = self.home.resume.clone() else { return };
        self.open(Path::new(&p.path));
        if let Some(r) = &mut self.reader {
            r.go_to_place(p.turn, p.step);
        }
    }

    /// Keep where the reader is for 接着看 (inside a subagent nothing is kept: the place is
    /// the session's that opened it).
    fn save_place(&self) {
        let Some(r) = &self.reader else { return };
        if r.depth() > 0 || r.card().is_some() {
            return;
        }
        let p = r.here(&r.traj.path, &r.model.title, self.now());
        let _ = crate::home::save_place(&self.data, &p);
    }

    pub fn enter_sessions(&mut self) {
        self.screen = Screen::Sessions;
        self.every = crate::sessions::rows(&self.data, self.now(), self.tz_offset_min).unwrap_or_default();
        (self.filter_at, self.menu) = (None, None);
        self.refilter();
        self.cursor = 0;
        self.update_preview();
    }

    /// The session under the cursor on the 会话 page (nothing typed), or in 审查's queue.
    pub fn selected_session(&self) -> Option<&HomeRow> {
        match self.screen {
            Screen::Sessions if self.query.trim().is_empty() => self.all.get(self.cursor),
            Screen::Review => self.review.as_ref().filter(|r| !r.finished).and_then(|r| r.rows.get(self.cursor)),
            _ => None,
        }
    }

    /// The search hit under the cursor (words typed): its session, itself, and which of the
    /// session's it is (from 0).
    pub fn selected_hit(&self) -> Option<(&crate::find::SessionHits, &crate::find::Hit, usize)> {
        if self.screen != Screen::Sessions || self.query.trim().is_empty() {
            return None;
        }
        let mut i = self.cursor;
        for s in &self.found {
            if i < s.hits.len() {
                return Some((s, &s.hits[i], i));
            }
            i -= s.hits.len();
        }
        None
    }

    /// The file the preview is of: the selected session's, or the selected hit's.
    fn preview_path(&self) -> Option<&str> {
        match self.selected_hit() {
            Some((_, h, _)) => Some(&h.path),
            None => self.selected_session().map(|r| r.path.as_str()),
        }
    }

    /// The preview of the selected session (or hit's file): read once, the last few kept.
    fn update_preview(&mut self) {
        let Some(path) = self.preview_path().map(str::to_string) else { return };
        if let Some(i) = self.previews.iter().position(|p| p.path == path) {
            let p = self.previews.remove(i);
            self.previews.insert(0, p);
            return;
        }
        if let Some(p) = crate::sessions::preview(&path, self.tz_offset_min) {
            self.previews.insert(0, std::sync::Arc::new(p));
            self.previews.truncate(6);
        }
    }

    /// The preview shown: the selected session's, once read.
    pub fn preview(&self) -> Option<&crate::sessions::Preview> {
        let path = self.preview_path()?;
        self.previews.first().filter(|p| p.path == path).map(|p| p.as_ref())
    }

    /// Ask the index which sessions the filter keeps.
    pub fn set_filter(&mut self, f: Filter) {
        self.filter = f;
        self.refilter();
        self.update_preview();
    }

    fn refilter(&mut self) {
        // The selected session stays selected when the filters keep it.
        let was = self.selected_session().map(|r| r.path.clone());
        let applied = crate::filter::apply(&self.data, &self.filter, self.now()).ok();
        let kept = applied.as_ref().map(|(_, k)| k);
        let keep = |p: &str| kept.is_none_or(|k| k.contains(p));
        self.all = self.every.iter().filter(|r| keep(&r.path)).cloned().collect();
        self.groups = crate::sessions::groups(&self.all);
        self.found = self.found_every.iter().filter(|s| keep(&s.session.path)).cloned().collect();
        if let Some((c, _)) = applied {
            self.choices = c;
        }
        // The one cursor is every page's: only 会话's is moved.
        if self.screen == Screen::Sessions {
            self.cursor = was.and_then(|p| self.all.iter().position(|r| r.path == p)).unwrap_or(0);
        }
    }

    /// The 会话 page's keys while Tab has them on the filters (design/v4 b3-states): ←/→ and
    /// Tab between them, Enter opens one's menu; in it j/k, space ticks, Enter is done.
    fn filter_key(&mut self, k: &str) -> bool {
        let Some(at) = self.filter_at else { return false };
        let menu = crate::filter::menus(&self.filter, &self.choices).into_iter().nth(at);
        let n = menu.as_ref().map_or(0, |m| m.items.len());
        let multi = menu.as_ref().is_some_and(|m| m.multi);
        if let Some(i) = self.menu {
            match k {
                "j" | "down" => self.menu = Some((i + 1).min(n.saturating_sub(1))),
                "k" | "up" => self.menu = Some(i.saturating_sub(1)),
                "space" | " " => {
                    let mut f = self.filter.clone();
                    crate::filter::pick(&mut f, &self.choices, at, i);
                    self.set_filter(f);
                }
                // A menu of one choice takes the one under the cursor.
                "enter" => {
                    if !multi && n > 0 {
                        let mut f = self.filter.clone();
                        crate::filter::pick(&mut f, &self.choices, at, i);
                        self.set_filter(f);
                    }
                    self.menu = None;
                }
                "escape" => self.menu = None,
                "tab" => {
                    self.menu = None;
                    self.filter_at = (at + 1 < 4).then_some(at + 1);
                }
                "shift+tab" => {
                    self.menu = None;
                    self.filter_at = at.checked_sub(1);
                }
                "ctrl+r" => {
                    self.menu = None;
                    self.set_filter(Filter::everything());
                }
                _ => return false,
            }
            return true;
        }
        match k {
            "tab" | "right" => self.filter_at = (at + 1 < 4).then_some(at + 1),
            "shift+tab" | "left" => self.filter_at = at.checked_sub(1),
            "enter" | "down" => {
                let on = menu.as_ref().and_then(|m| m.items.iter().position(|x| x.on)).filter(|_| !multi);
                self.menu = Some(on.unwrap_or(0));
            }
            "escape" => self.filter_at = None,
            "ctrl+r" => self.set_filter(Filter::everything()),
            _ => return false,
        }
        true
    }

    /// The search page's query: search every session for it (empty: list them all).
    pub fn set_query(&mut self, q: &str) {
        self.query = q.to_string();
        self.cursor = 0;
        self.found.clear();
        self.found_every.clear();
        self.found_total = 0;
        if q.trim().is_empty() {
            return;
        }
        let r = crate::index::open_store_reader(&self.data)
            .and_then(|mut store| crate::find::search(&mut store, q.trim(), self.now(), self.tz_offset_min));
        match r {
            Ok(f) => {
                self.found_every = f.sessions;
                self.found_total = f.total;
                self.refilter();
                self.notice = None;
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn enter_datasets(&mut self) {
        self.screen = Screen::Datasets;
        self.datasets = crate::dataset_view::ordered(&self.data);
        let config = self.config();
        self.ds_cards = crate::dataset_view::cards(&self.data, config.as_deref(), self.now(), self.tz_offset_min)
            .unwrap_or_default();
        self.cursor = 0;
        (self.ds_page, self.ds_removing) = (None, None);
        self.sync_dataset_page();
    }

    /// The chosen dataset in full, read again when the cursor moved to another.
    fn sync_dataset_page(&mut self) {
        let Some(name) = self.datasets.get(self.cursor).map(|d| d.name.clone()) else {
            self.ds_page = None;
            return;
        };
        if self.ds_page.as_ref().is_some_and(|p| p.card.name == name) {
            return;
        }
        let (config, home) = (self.config(), std::env::var_os("HOME").map(PathBuf::from));
        self.ds_page = crate::dataset_view::page(
            &self.data,
            &name,
            config.as_deref(),
            home.as_deref(),
            self.now(),
            self.tz_offset_min,
        )
        .ok();
    }

    /// Delete on 数据集: the first asks, the second takes it out of the index.
    fn remove_dataset(&mut self) {
        let Some(name) = self.datasets.get(self.cursor).map(|d| d.name.clone()) else { return };
        if self.ds_removing.as_deref() != Some(name.as_str()) {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let key = self.keymap.hint("datasets.remove");
            self.notice = Some(crate::dataset_view::remove_question(&self.data, &name, home.as_deref(), &key));
            self.ds_removing = Some(name);
            return;
        }
        self.ds_removing = None;
        match crate::datasets::remove(&self.data, &name) {
            Ok(()) => {
                if self.dataset.as_deref() == Some(name.as_str()) {
                    (self.dataset, self.tasks, self.group, self.group_page, self.compare) =
                        (None, None, None, None, None);
                    (self.task_page, self.task_preview) = (None, None);
                }
                let at = self.cursor;
                self.enter_datasets();
                self.cursor = at.min(self.datasets.len().saturating_sub(1));
                self.sync_dataset_page();
                self.notice = Some(format!("移除了 {name}（原来的文件没动）"));
            }
            Err(e) => self.fail(e),
        }
    }

    /// `m` on 数据集: 改映射 for the chosen dataset, its files read again with the change.
    fn map_dataset(&mut self) {
        let Some(name) = self.datasets.get(self.cursor).map(|d| d.name.clone()) else { return };
        let config = self.config();
        match crate::dataset_view::mapping_for(&self.data, &name, config.as_deref()) {
            Ok((files, m)) => {
                let mut h = crate::hub_open::HubOpen::local(self.data.clone(), config, &name, files, m);
                h.home = self.home_dir.clone();
                self.hub_open = Some(h)
            }
            Err(e) => self.notice = Some(e),
        }
    }

    pub fn show_tasks(&mut self, name: &str) {
        if self.dataset.as_deref() != Some(name) {
            self.task_tab = Verdict::All;
        }
        self.dataset = Some(name.to_string());
        self.screen = Screen::Tasks;
        self.cursor = 0;
        self.read_tasks(name);
    }

    /// The task table of `name` (its page and its rows) under the tab, the preview with it.
    fn read_tasks(&mut self, name: &str) {
        let config = self.config();
        match crate::task_view::page(&self.data, name, self.task_tab, config.as_deref(), self.now(), self.tz_offset_min)
        {
            Ok((page, t)) => {
                self.cursor = self.cursor.min(t.rows.len().saturating_sub(1));
                (self.task_page, self.tasks) = (Some(page), Some(t));
            }
            Err(e) => self.fail(e),
        }
        self.task_preview = None;
        self.sync_task_preview();
    }

    /// The chosen task beside the table, read again when the cursor moved to another.
    fn sync_task_preview(&mut self) {
        let (Some(name), Some(row)) =
            (self.dataset.clone(), self.task_page.as_ref().and_then(|p| p.rows.get(self.cursor)).cloned())
        else {
            self.task_preview = None;
            return;
        };
        if self.task_preview.as_ref().is_some_and(|p| p.task == row.task) {
            return;
        }
        self.task_preview = crate::task_view::preview(&self.data, &name, &row.task, row.n).ok();
    }

    pub fn set_task_tab(&mut self, tab: Verdict) {
        self.task_tab = tab;
        if let Some(name) = self.dataset.clone() {
            self.show_tasks(&name);
        }
    }

    /// Work the task table and the group out again, where they are (06 M6-15: a verdict given
    /// in the reader changes them), the cursor kept.
    fn reload_results(&mut self) {
        let Some(name) = self.dataset.clone() else { return };
        let cursor = self.cursor;
        if self.screen == Screen::Tasks {
            self.read_tasks(&name);
            self.cursor = cursor.min(self.list_len().saturating_sub(1));
        } else {
            let config = self.config();
            let r = crate::task_view::page(
                &self.data,
                &name,
                self.task_tab,
                config.as_deref(),
                self.now(),
                self.tz_offset_min,
            );
            if let Ok((page, t)) = r {
                (self.task_page, self.tasks, self.task_preview) = (Some(page), Some(t), None);
            }
        }
        if let Some(task) = self.group.as_ref().map(|g| g.task_id.clone()) {
            let config = self.config();
            if let Ok((g, page)) = crate::group_view::group_page(&self.data, &name, &task, config.as_deref()) {
                (self.group, self.group_page) = (Some(g), Some(page));
            }
        }
    }

    pub fn show_group(&mut self, task: &str) {
        let Some(name) = self.dataset.clone() else { return };
        let config = self.config();
        match crate::group_view::group_page(&self.data, &name, task, config.as_deref()) {
            Ok((g, page)) => {
                (self.group, self.group_page) = (Some(g), Some(page));
                self.screen = Screen::Group;
                self.cursor = 0;
            }
            Err(e) => self.fail(e),
        }
    }

    /// The task before or after this one in the table (as the table has them now): `←` `→`.
    pub fn step_task(&mut self, forward: bool) {
        let Some(t) = &self.tasks else { return };
        let Some(now) = self.group.as_ref().map(|g| g.task_id.clone()) else { return };
        let ids: Vec<&str> = t.rows.iter().map(|r| r.task_id.as_str()).collect();
        let Some(i) = ids.iter().position(|id| *id == now) else { return };
        let next = if forward { i + 1 } else { i.wrapping_sub(1) };
        if let Some(id) = ids.get(next).map(|s| s.to_string()) {
            self.show_group(&id);
        }
    }

    /// The cursor's sample beside the one `c` picks ([`crate::group_view::compare_with`]).
    pub fn compare_samples(&mut self) {
        let Some(g) = &self.group else { return };
        let Some(other) = crate::group_view::compare_with(g, self.cursor) else { return };
        match crate::group_view::pair_page(g, self.cursor, other) {
            Ok(c) => {
                self.cursor = c.start();
                self.compare = Some(c);
                self.screen = Screen::Compare;
            }
            Err(e) => self.fail(e),
        }
    }

    /// `x` on 两条对比: another sample on the right.
    pub fn swap_right(&mut self) {
        let (Some(g), Some(c)) = (&self.group, &self.compare) else { return };
        let Some(next) = crate::group_view::next_right(g, c.left.i, c.right.i) else { return };
        match crate::group_view::pair_page(g, c.left.i, next) {
            Ok(c) => {
                self.cursor = c.start();
                self.compare = Some(c);
            }
            Err(e) => self.fail(e),
        }
    }

    /// Back from 两条对比: the group, on the left one.
    fn leave_compare(&mut self) {
        self.cursor = self.compare.as_ref().map_or(0, |c| c.left.i);
        self.screen = Screen::Group;
    }

    pub fn enter_settings(&mut self) {
        self.screen = Screen::Settings;
        self.notice = None;
        self.set_edit = None;
        self.set_test = None;
        self.key_center = None;
        self.set_removing = None;
        self.set_sources = self.source_list().into_iter().map(crate::index::SourceState::scanned_now).collect();
        self.cursor = self.settings_page().first_row();
    }

    /// The folders sessions are read from: the defaults under your home, then the ones you added.
    fn source_list(&self) -> Vec<crate::sources::Source> {
        match (&self.home_dir, self.config()) {
            (Some(h), Some(c)) => crate::sources::load(h, &c),
            (Some(h), None) => crate::sources::defaults(h),
            _ => Vec::new(),
        }
    }

    /// 设置 as drawn (design/v4 b3-settings).
    pub fn settings_page(&self) -> crate::settings_page::Page {
        let states = match &self.index_job {
            Some(j) => j.state().sources,
            None => self.set_sources.clone(),
        };
        let lines = states
            .iter()
            .filter(|s| s.source.harness != tscope_model::Harness::Dataset)
            .map(|s| crate::settings_page::source_line(s, self.home_dir.as_deref()))
            .collect();
        let config = self.llm.as_ref().map(|e| e.config.clone());
        let now = crate::home::now_ms();
        crate::settings_page::page(lines, config.as_deref(), &self.data, now, self.tz_offset_min, 15)
    }

    /// A key on 设置; false: the page's generic keys (j/k, Esc, the other pages) take it.
    fn settings_key(&mut self, k: &str) -> bool {
        use crate::settings_page::{self as sp, Pressed};
        if k != "delete" {
            self.set_removing = None;
        }
        let config = self.llm.as_ref().map(|e| e.config.clone());
        if let Some((field, text)) = &mut self.set_edit {
            match k {
                "enter" => {
                    let (field, text) = (field.clone(), text.clone());
                    self.set_edit = None;
                    let Some(config) = config else { return true };
                    let saved = if field == "add" {
                        crate::sources::add(&config, Path::new(text.trim())).map(|_| ())
                    } else {
                        sp::edit_save(&config, &field, &text)
                    };
                    match saved {
                        Ok(()) if field == "add" => {
                            self.notice = None;
                            self.set_sources =
                                self.source_list().into_iter().map(crate::index::SourceState::scanned_now).collect();
                        }
                        Ok(()) => self.notice = None,
                        Err(e) => self.notice = Some(format!("{e:#}")),
                    }
                }
                "escape" => self.set_edit = None,
                "backspace" => {
                    text.pop();
                }
                _ => {}
            }
            return true;
        }
        let page = self.settings_page();
        if let Some(n) = k.strip_prefix("section_").or(Some(k)).and_then(|d| d.parse::<u8>().ok())
            && (1..=5).contains(&n)
        {
            if let Some(i) = page.section_row(n) {
                self.cursor = i;
            }
            return true;
        }
        match k {
            "enter" | "space" | " " => {
                match sp::press(config.as_deref(), &page, self.cursor) {
                    Ok(Pressed::Saved) => self.notice = None,
                    Ok(Pressed::Edit("key")) => {
                        self.notice = Some("key 在桌面版的设置里填，或用 tscope llm key（终端里不收 key）".into())
                    }
                    Ok(Pressed::Edit(f)) => {
                        self.set_edit = Some((f.to_string(), sp::edit_start(config.as_deref(), f, &page)));
                    }
                    Ok(Pressed::Test) => self.settings_test(),
                    Ok(Pressed::Keys) => self.key_center = Some(crate::key_center::Center::new()),
                    Ok(Pressed::Theme) => self.theme = Default::default(),
                    Ok(Pressed::Nothing(n)) => self.notice = n,
                    Err(e) => self.notice = Some(format!("设置存不下：{e:#}")),
                }
                true
            }
            "delete" | "a" if self.index_job.is_some() => {
                self.notice = Some("索引正在建，建完再改来源".into());
                true
            }
            "delete" => {
                let at = page.row(self.cursor).strip_prefix("source:").and_then(|i| i.parse::<usize>().ok());
                let Some(line) = at.and_then(|i| page.sources.get(i)) else { return true };
                if self.set_removing == at {
                    self.set_removing = None;
                    let src =
                        self.source_list().into_iter().find(|s| s.shown_path(self.home_dir.as_deref()) == line.path);
                    if let (Some(config), Some(src)) = (config, src) {
                        self.notice = Some(match sp::remove_source(&config, &self.data, &src, &line.path) {
                            Ok(n) => n,
                            Err(e) => format!("移除不了：{e:#}"),
                        });
                        self.set_sources =
                            self.source_list().into_iter().map(crate::index::SourceState::scanned_now).collect();
                        self.cursor = self.cursor.min(self.settings_page().rows.len().saturating_sub(1));
                    }
                } else {
                    let key = self.keymap.hint("settings.remove");
                    match sp::remove_ask(line, &key) {
                        Ok(ask) => {
                            self.set_removing = at;
                            self.notice = Some(ask);
                        }
                        Err(why) => self.notice = Some(why),
                    }
                }
                true
            }
            "a" => {
                self.set_edit = Some(("add".into(), String::new()));
                true
            }
            "ctrl+r" => {
                self.rebuild_index();
                true
            }
            _ => false,
        }
    }

    /// A key in 设置 › 快捷键. False: not the table's.
    fn center_key(&mut self, k: &str) -> bool {
        let Some(mut c) = self.key_center.take() else { return false };
        let config = self.keys_config.clone();
        let mut cx = crate::key_center::Ctx { km: &mut self.keymap, config: config.as_deref(), data: &self.data };
        let out = c.key(k, &mut cx);
        self.key_center = Some(c);
        use crate::key_center::Out;
        match out {
            Out::Used => true,
            Out::Changed => {
                self.keys_stamp = crate::keymap::Keymap::stamp(self.keys_config.as_deref());
                true
            }
            Out::Leave => {
                self.key_center = None;
                if let Some(i) = self.settings_page().section_row(5) {
                    self.cursor = i;
                }
                true
            }
            Out::Help => {
                self.help = true;
                true
            }
            Out::Unused => false,
        }
    }

    /// Where `keys.json` is: changes in 设置 › 快捷键 are saved there, and read again when the
    /// other app changes it.
    pub fn set_keys_config(&mut self, config: Option<PathBuf>) {
        self.keys_stamp = crate::keymap::Keymap::stamp(config.as_deref());
        self.keys_config = config;
    }

    /// `keys.json` changed (in the other app): read the table again.
    fn reload_keys(&mut self) {
        let Some(config) = self.keys_config.as_deref() else { return };
        let stamp = crate::keymap::Keymap::stamp(Some(config));
        if stamp != self.keys_stamp {
            self.keys_stamp = stamp;
            let (km, warning) = crate::keymap::Keymap::load(Some(config));
            self.keymap = km;
            if warning.is_some() {
                self.notice = warning;
            }
        }
    }

    /// 测试连接: one short request on a thread of its own.
    fn settings_test(&mut self) {
        let Some(env) = self.llm.clone() else { return };
        let Ok(s) = crate::llm::Settings::load(&env.config) else { return };
        self.set_test = Some((false, "正在连……".into()));
        let tx = self.set_tx.clone();
        self.running += 1;
        std::thread::spawn(move || {
            let _ = tx.send(crate::llm::test_connection(&s, env.keys.as_ref(), env.http.as_ref()));
        });
    }

    /// 重建索引 (Ctrl+R on 设置): every folder read again; what did not change is kept.
    pub fn rebuild_index(&mut self) {
        if self.index_job.as_ref().is_some_and(|j| !j.state().finished) {
            self.notice = Some("索引正在建，建完再说".into());
            return;
        }
        self.notice = None;
        self.index_job = Some(crate::index::Job::start(self.data.clone(), self.source_list(), None));
    }

    /// Nothing indexed yet: build the index from the folders and show 第一次打开 while it
    /// goes (`hold`: stop after that many files, for the screenshots). False when there is an
    /// index already.
    pub fn start_first_open(&mut self, hold: Option<usize>) -> bool {
        if !crate::home::is_first_open(&self.data) {
            return false;
        }
        self.index_job = Some(crate::index::Job::start(self.data.clone(), self.source_list(), hold));
        self.screen = Screen::First;
        self.cursor = 0;
        self.first_recent_at = None;
        self.read_first_recent();
        true
    }

    /// 已经可以看了: the newest sessions indexed so far, again when more files are done (at
    /// most once a second, and once more when it is finished).
    fn read_first_recent(&mut self) {
        let st = self.index_job.as_ref().map(|j| j.state());
        let done: usize = st.as_ref().map_or(0, |s| s.sources.iter().map(|x| x.done).sum());
        let finished = st.as_ref().is_none_or(|s| s.finished);
        if let Some((at, seen)) = self.first_recent_at
            && (seen == done && !finished || !finished && at.elapsed() < std::time::Duration::from_secs(1))
        {
            return;
        }
        self.first_recent_at = Some((std::time::Instant::now(), done));
        self.first_recent =
            crate::home::home(&self.data, self.now(), 4, self.tz_offset_min).map(|h| h.recent).unwrap_or_default();
    }

    /// 第一次打开 as drawn: each folder, the month axis, what can be opened already, the box.
    fn first_vm(&self) -> Value {
        let st = self.index_job.as_ref().map(|j| j.state());
        let sources = st.as_ref().map(|s| s.sources.clone()).unwrap_or_else(|| self.set_sources.clone());
        let lines: Vec<crate::first::Line> = sources
            .iter()
            .filter(|s| s.source.harness != tscope_model::Harness::Dataset)
            .map(|s| crate::first::line(s, self.home_dir.as_deref()))
            .collect();
        let now = crate::index::month_of(self.now());
        let (oldest, months) = crate::first::axis(&lines, now, crate::first::MONTHS);
        let most = lines
            .iter()
            .flat_map(|l| l.months.iter().filter(|m| (oldest..=now).contains(&m.0)).map(|m| m.1))
            .max()
            .unwrap_or(1)
            .max(1);
        let label = |m: i64| format!("{} 年 {} 月", m.div_euclid(12), m.rem_euclid(12) + 1);
        let km = &self.keymap;
        json!({
            "title": "找到了这些会话",
            "lead": st.as_ref().and_then(|s| s.error.clone()).unwrap_or_else(|| "只读取，不改动原文件。索引在后台继续，现在就可以进去看。".into()),
            "sources": lines.iter().map(|l| {
                let mut v = serde_json::to_value(l).unwrap_or(Value::Null);
                // A bar a month on the shared axis, 0–1 of the busiest month anywhere.
                v["bars"] = (0..months).map(|i| {
                    let n = l.months.iter().find(|m| m.0 == oldest + i).map_or(0, |m| m.1);
                    n as f64 / most as f64
                }).collect::<Vec<_>>().into();
                v
            }).collect::<Vec<_>>(),
            "axis": {"from": label(oldest), "to": label(now), "months": months},
            "finished": st.as_ref().is_none_or(|s| s.finished),
            "recent": self.first_recent.iter().map(crate::sessions::row_json).collect::<Vec<_>>(),
            "path": self.first_path,
            "keys": {
                "home": km.hint("first.go_home"), "add": km.hint("first.add_folder"), "hub": km.hint("first.open_hub"),
                "complete": km.hint("first.path.complete"), "done": km.hint("first.path.add"), "close": km.hint("first.path.close"),
                "move": km.hint("list.down") + "/" + &km.hint("list.up"),
            },
        })
    }

    /// A key on 第一次打开 (and in its 添加目录 box). False: the generic keys take it.
    fn first_key(&mut self, k: &str) -> bool {
        if let Some(path) = &mut self.first_path {
            match k {
                "tab" => *path = crate::first::complete(path, self.home_dir.as_deref()),
                "backspace" => {
                    path.pop();
                }
                "escape" => self.first_path = None,
                "enter" => {
                    let dir = crate::first::expand(path, self.home_dir.as_deref());
                    let Some(config) = self.config() else {
                        self.notice = Some("没有放设置的目录，加不了".into());
                        return true;
                    };
                    match crate::sources::add(&config, &dir) {
                        Ok(_) => {
                            self.first_path = None;
                            self.notice = None;
                            // The index starts again with the new folder; what is done is kept.
                            let hold = None;
                            self.index_job =
                                Some(crate::index::Job::start(self.data.clone(), self.source_list(), hold));
                        }
                        Err(e) => self.notice = Some(format!("{e:#}")),
                    }
                }
                _ => {}
            }
            return true;
        }
        match k {
            "a" => {
                self.first_path = Some(String::new());
                self.notice = None;
                true
            }
            "enter" => {
                self.enter_home();
                true
            }
            "o" => {
                self.enter_datasets();
                self.open_hub();
                true
            }
            "j" | "down" => {
                self.cursor = (self.cursor + 1).min(self.first_recent.len().saturating_sub(1));
                true
            }
            "k" | "up" => {
                self.cursor = self.cursor.saturating_sub(1);
                true
            }
            _ => false,
        }
    }

    /// Change the setting on row `row` of [`SETTING_ROWS`]: on/off, the other service, the
    /// next model, the send box on/off. Saved at once.
    pub fn toggle_setting(&mut self, row: usize) {
        let Some(config) = self.llm.as_ref().map(|e| e.config.clone()) else { return };
        self.notice = crate::llm::toggle_setting(&config, row).err().map(|e| format!("{e:#}"));
    }

    /// The 判定列 page; what can be sent depends on the LLM settings at the time.
    pub fn enter_judges(&mut self) {
        // A plan, a send box or a run going on stays (coming back must not start another).
        if self.judges.as_ref().is_some_and(|p| p.stage != crate::judge::Stage::Idle) {
            self.screen = Screen::Judges;
            return;
        }
        let settings = self
            .llm
            .as_ref()
            .and_then(|e| crate::llm::Settings::load(&e.config).ok())
            .filter(crate::llm::Settings::ready);
        let at = self.judges.as_ref().map_or(0, |j| j.at);
        self.judges = Some(crate::judge::JudgePage::open(&self.data, settings, self.tz_offset_min, at));
        self.screen = Screen::Judges;
        self.notice = None;
    }

    /// 审查队列: the query kept from the last visit, worked out again.
    pub fn enter_review(&mut self) {
        self.screen = Screen::Review;
        self.cursor = 0;
        self.editing = false;
        self.review_note = None;
        self.run_review(false);
        // What left the queue while away is not this page's to undo.
        if let Some(r) = &mut self.review {
            r.took = None;
        }
        self.update_preview();
    }

    /// The queue again: from the query in the box (`edited`), else from the one it came from.
    fn run_review(&mut self, edited: bool) {
        let now = self.now();
        match &mut self.review {
            Some(r) if edited => r.run(&self.data, now),
            Some(r) => r.refresh(&self.data, now),
            None => self.review = Some(crate::labels::Review::open(&self.data, now, self.tz_offset_min)),
        }
        let len = self.review.as_ref().map_or(0, |r| r.len());
        self.cursor = self.cursor.min(len.saturating_sub(1));
    }

    /// 审查's own keys: the note box's; j skips; capitals label the one under the cursor whole;
    /// `M` a note on it; Ctrl+Z puts the last one taken off back; past the last one, Enter
    /// queues the skipped again.
    fn review_key(&mut self, k: &str) -> bool {
        let at = ms_now();
        let i = self.cursor;
        let (data, now) = (self.data.clone(), self.now());
        if let Some(draft) = &mut self.review_note {
            match k {
                "enter" => {
                    let text = std::mem::take(draft);
                    self.review_note = None;
                    if let Some(r) = &mut self.review
                        && let Err(e) = r.note(&data, i, &text, at)
                    {
                        self.notice = Some(format!("记不下：{e:#}"));
                    }
                    self.clamp_review();
                }
                "escape" => self.review_note = None,
                "backspace" => {
                    draft.pop();
                }
                _ => {}
            }
            return true;
        }
        let taken = self.keymap.keys_in(&["review"]);
        let Some(r) = &mut self.review else { return false };
        match k {
            "j" | "down" => {
                if !r.finished {
                    r.skip(i);
                    if !r.finished {
                        self.cursor = (i + 1).min(r.len().saturating_sub(1));
                    }
                }
            }
            "k" | "up" if r.finished => r.finished = false,
            "enter" if r.finished => {
                r.again();
                self.cursor = 0;
            }
            "M" if !r.is_empty() && !r.finished => self.review_note = Some(String::new()),
            "ctrl+z" => match r.undo(&data, now) {
                Some(Ok(at)) => self.cursor = at,
                Some(Err(e)) => self.notice = Some(format!("撤销不了：{e:#}")),
                None => self.notice = Some("没有可撤销的".into()),
            },
            _ if k.chars().count() == 1 && k.chars().all(|c| c.is_uppercase()) && !r.finished => {
                match r.mark(&data, i, k, &taken, at) {
                    Some(Ok(())) => self.clamp_review(),
                    Some(Err(e)) => self.notice = Some(format!("标不上：{e:#}")),
                    None => return false,
                }
            }
            _ => return false,
        }
        true
    }

    fn clamp_review(&mut self) {
        let len = self.review.as_ref().map_or(0, |r| r.len());
        self.cursor = self.cursor.min(len.saturating_sub(1));
    }

    /// 导出 (05 M6-2): the sheet for what this page lists.
    pub fn open_export(&mut self) {
        let (now, tz) = (self.now(), self.tz_offset_min);
        let Some(dir) = self.export_dir.clone().or_else(crate::export::export_dir) else {
            self.notice = Some("没有放导出文件的目录（设 TSCOPE_EXPORT_DIR）".into());
            return;
        };
        let sheet = match self.screen {
            Screen::Sessions => {
                let paths: Vec<String> = if self.query.trim().is_empty() {
                    self.all.iter().map(|r| r.path.clone()).collect()
                } else {
                    self.found.iter().map(|s| s.session.path.clone()).collect()
                };
                crate::export::Sheet::for_sessions(&self.data, &dir, &paths, &self.query, now, tz)
            }
            Screen::Tasks => match &self.tasks {
                Some(t) => crate::export::Sheet::for_tasks(&self.data, &dir, t, self.task_tab.text(), now, tz),
                None => Err("题目表还没出来".into()),
            },
            Screen::Review => match &self.review {
                Some(r) => crate::export::Sheet::for_review(&self.data, &dir, r, now, tz),
                None => Err("审查队列还没出来".into()),
            },
            Screen::Reader => match &self.reader {
                Some(r) => Ok(crate::export::Sheet::for_reader(&self.data, &dir, Path::new(&r.traj.path), now, tz)),
                None => return,
            },
            _ => return,
        };
        match sheet {
            Ok(s) => {
                self.export = Some(s);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }

    pub fn enter_stats(&mut self) {
        self.screen = Screen::Stats;
        self.cursor = 0;
        self.run_stats();
    }

    pub fn set_stats_span(&mut self, span: Span) {
        self.stats_span = span;
        self.stats_query = span.tql();
        self.run_stats();
    }

    /// Work the page out off the RPC thread: loading the index for the query takes about a
    /// millisecond a session, seconds on a big index; the page says 正在算 meanwhile.
    pub fn run_stats(&mut self) {
        let q = Some(self.stats_query.trim().to_string()).filter(|q| !q.is_empty());
        let (data, now, span, tz) = (self.data.clone(), self.now(), self.stats_span, self.tz_offset_min);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::stats::page_at(&data, now, span, q.as_deref(), tz));
        });
        self.stats_job = Some(rx);
    }

    /// The 统计 page, once worked out.
    fn poll_stats(&mut self) -> bool {
        let Some(rx) = &self.stats_job else { return false };
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(anyhow::anyhow!("统计没算完")),
        };
        self.stats_job = None;
        match r {
            Ok(p) => {
                self.stats = Some(p);
                self.notice = None;
                self.cursor = self.cursor.min(self.list_len().saturating_sub(1));
            }
            Err(e) => self.fail(e),
        }
        true
    }

    /// Open a session (or a dataset sample) in the reader; Backspace at its start comes back.
    pub fn open(&mut self, path: &Path) {
        match crate::follow::Follower::open(path) {
            Ok((t, follower)) => {
                self.follower = Some(follower);
                self.followed = None;
                let mut nav = ReaderNav::new(t, crate::is_subagent_path(path), self.tz_offset_min);
                // Labels live beside the index (05 M5-4); without them the reader still reads.
                nav.attach_labels(&self.data);
                if let Some(env) = &self.llm {
                    env.attach(&mut nav, &self.data);
                }
                // As in the desktop app: a session written in the last two minutes is followed
                // (its latest turn, in the conversation); a finished one opens on its 概览.
                let live = std::fs::metadata(path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|m| m.elapsed().ok())
                    .is_some_and(|d| d < crate::follow::LIVE_FOR);
                if live {
                    nav.key("end");
                } else {
                    nav.show_page(Page::Overview);
                }
                self.reader = Some(nav);
                self.pump();
                if self.screen != Screen::Reader {
                    self.back_to = self.screen;
                }
                self.screen = Screen::Reader;
                self.notice = None;
            }
            Err(e) => self.notice = Some(format!("读不了 {}：{e}", path.display())),
        }
    }

    fn back_from_reader(&mut self) {
        self.save_place();
        self.reader = None;
        match self.back_to {
            Screen::Home | Screen::Reader => self.enter_home(),
            Screen::Sessions => self.screen = Screen::Sessions,
            // What was just labelled drops off; the cursor stays, on the next one.
            Screen::Review => {
                self.screen = Screen::Review;
                self.run_review(false);
            }
            s @ (Screen::Tasks | Screen::Group) => {
                self.screen = s;
                self.reload_results();
            }
            s => self.screen = s,
        }
    }

    /// Typed text: the search page's query, the reader's search box, the stats query.
    pub fn type_text(&mut self, text: &str) {
        self.type_inner(text);
        self.pump();
        if self.screen == Screen::Sessions {
            self.update_preview();
        }
    }

    fn type_inner(&mut self, text: &str) {
        if let Some(h) = &mut self.hub_open {
            h.text(text);
            return;
        }
        if let Some(a) = &mut self.tql_ask {
            a.text(text);
            return;
        }
        match self.screen {
            Screen::Sessions => {
                let q = self.query.clone() + text;
                self.set_query(&q);
            }
            Screen::Stats if self.editing => self.stats_query.push_str(text),
            Screen::Settings if self.key_center.as_ref().is_some_and(|c| c.typing()) => {
                if let Some(c) = &mut self.key_center {
                    c.type_text(text);
                }
            }
            Screen::Settings if self.set_edit.is_some() => {
                if let Some((_, t)) = &mut self.set_edit {
                    t.push_str(text);
                }
            }
            Screen::First if self.first_path.is_some() => {
                if let Some(p) = &mut self.first_path {
                    p.push_str(text);
                }
            }
            Screen::Review if self.editing => {
                if let Some(r) = &mut self.review {
                    r.query.push_str(text);
                }
            }
            Screen::Review if self.review_note.is_some() => {
                if let Some(n) = &mut self.review_note {
                    n.push_str(text);
                }
            }
            Screen::Judges => {
                if let Some(p) = &mut self.judges {
                    p.type_text(text);
                }
            }
            Screen::Reader => {
                if let Some(r) = &mut self.reader {
                    if r.note_typing() {
                        r.note_type(text);
                    } else if r.ask_typing() {
                        r.ask_type(text);
                    } else if r.searching {
                        let q = r.query.clone() + text;
                        r.set_query(&q);
                    }
                }
            }
            _ => {}
        }
    }

    /// A key by name (`j`, `enter`, `backspace`, `escape`, `down`…). False when nothing used it.
    pub fn key(&mut self, k: &str) -> bool {
        self.reload_keys();
        self.drop_note = None;
        // Waiting for a new key in 设置 › 快捷键: the key as pressed.
        if self.screen == Screen::Settings && !self.help && self.key_center.as_ref().is_some_and(|c| c.raw()) {
            let used = self.center_key(&crate::keymap::normalize(k));
            self.pump();
            return used;
        }
        // Your keys become the actions' standard keys; a default you moved does nothing.
        let Some(k) = self.keymap.translate(&self.scopes(), k) else { return false };
        if self.screen == Screen::Datasets && self.ds_removing.is_some() && k != "delete" {
            // Anything but a second Delete leaves the dataset in.
            self.ds_removing = None;
            self.notice = None;
        }
        let used = self.key_inner(&k);
        self.pump();
        if matches!(self.screen, Screen::Sessions | Screen::Review) {
            self.update_preview();
        }
        if self.screen == Screen::Datasets {
            self.sync_dataset_page();
        }
        if self.screen == Screen::Tasks {
            self.sync_task_preview();
        }
        used
    }

    /// Start what the reader or the 判定列 page asked to run (LLM requests) on a thread.
    fn pump(&mut self) {
        while let Some(w) = self.export.as_mut().and_then(crate::export::Sheet::take_work) {
            let tx = self.export_tx.clone();
            self.running += 1;
            std::thread::spawn(move || {
                let _ = tx.send(w.run());
            });
        }
        if let Some(w) = self.hub_open.as_mut().and_then(crate::hub_open::HubOpen::take_work) {
            let tx = self.hub_tx.clone();
            self.running += 1;
            std::thread::spawn(move || {
                let _ = tx.send(w.run());
            });
        }
        let Some(env) = self.llm.clone() else { return };
        if let Some(w) = self.tql_ask.as_mut().and_then(crate::tql_ask::TqlAsk::take_work) {
            let (env, tx) = (env.clone(), self.tql_tx.clone());
            self.running += 1;
            std::thread::spawn(move || {
                let _ = tx.send(w.run(env.http.as_ref(), env.keys.as_ref()));
            });
        }
        if let Some(w) = self.reader.as_mut().and_then(ReaderNav::take_work) {
            let (env, tx) = (env.clone(), self.done_tx.clone());
            self.running += 1;
            std::thread::spawn(move || {
                let _ = tx.send(w.run(env.http.as_ref(), env.keys.as_ref()));
            });
        }
        if let Some(w) = self.judges.as_mut().and_then(crate::judge::JudgePage::take_work) {
            let tx = self.judge_tx.clone();
            self.running += 1;
            std::thread::spawn(move || {
                let _ = tx.send(w.run(env.http.as_ref(), env.keys.as_ref()));
            });
        }
    }

    fn judge_done(&mut self, d: crate::judge::JudgeDone) {
        self.running -= 1;
        if let Some(p) = &mut self.judges {
            p.work_done(d);
        }
    }

    /// Hand the reader what came back. True when something did.
    /// Read what was appended to the open session's file, at most twice a second. True when
    /// something changed.
    fn follow(&mut self) -> bool {
        use crate::follow::{Follower, Poll};
        let (Some(f), Some(r)) = (self.follower.as_mut(), self.reader.as_mut()) else { return false };
        if self.followed.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(500)) {
            return false;
        }
        self.followed = Some(std::time::Instant::now());
        match f.poll() {
            Ok(Poll::Grew { delta, subagents }) => {
                r.grow(delta.map(|d| *d), subagents);
                true
            }
            Ok(Poll::Reread(t)) => {
                r.replace(*t);
                true
            }
            Ok(Poll::Rewritten) => match Follower::open(f.path()) {
                Ok((t, again)) => {
                    r.replace(t);
                    *f = again;
                    true
                }
                Err(_) => false,
            },
            Ok(Poll::Nothing) | Err(_) => false,
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut got = false;
        // A replay plays by the wall clock between polls.
        if self.reader.as_ref().is_some_and(ReaderNav::replay_playing) {
            let now = std::time::Instant::now();
            if let Some(last) = self.replay_clock {
                self.replay_tick(now.duration_since(last).as_millis() as i64);
                got = true;
            }
            self.replay_clock = Some(now);
        } else {
            self.replay_clock = None;
        }
        if self.follow() {
            got = true;
        }
        if self.poll_stats() {
            got = true;
        }
        while let Ok(d) = self.done_rx.try_recv() {
            self.running -= 1;
            if let Some(r) = &mut self.reader {
                r.work_done(d);
            }
            got = true;
        }
        while let Ok(d) = self.judge_rx.try_recv() {
            self.judge_done(d);
            got = true;
        }
        while let Ok(r) = self.set_rx.try_recv() {
            self.running -= 1;
            self.set_test = Some(match r {
                Ok(t) => (false, t),
                Err(e) => (true, e),
            });
            got = true;
        }
        // 重建索引 running: drawn as it goes; when done, 来源 lists what it found.
        if let Some(j) = &self.index_job {
            let st = j.state();
            if st.finished {
                self.set_sources = st.sources;
                self.index_job = None;
                match self.screen {
                    Screen::First => {
                        self.first_recent_at = None;
                        self.read_first_recent();
                    }
                    Screen::Home => self.enter_home(),
                    _ => {}
                }
            } else if self.screen == Screen::First {
                self.read_first_recent();
            } else if self.screen == Screen::Home
                && self.home_read_at.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2))
            {
                // New sessions come in one after another while it is built.
                self.home_read_at = Some(std::time::Instant::now());
                self.enter_home();
            }
            got = true;
        }
        while let Ok(d) = self.tql_rx.try_recv() {
            self.running -= 1;
            self.tql_done(d);
            got = true;
        }
        while let Ok(d) = self.hub_rx.try_recv() {
            self.running -= 1;
            if self.dropped == Some(d.job) {
                self.dropped = None;
                self.drop_done(d);
                got = true;
                continue;
            }
            // An answer the box no longer waits for (closed, or another name asked for since):
            // what was downloaded is imported all the same, and the notice says so.
            if !self.hub_open.as_ref().is_some_and(|h| h.owns(&d)) {
                if let Some(n) = crate::hub_open::HubOpen::orphan(&d) {
                    self.notice = Some(n);
                }
            } else if let Some(name) = self.hub_open.as_mut().and_then(|h| h.work_done(d)) {
                self.hub_open = None;
                self.enter_datasets();
                self.show_tasks(&name);
                self.notice = Some(format!("{name} 导入好了"));
            }
            got = true;
        }
        while let Ok(r) = self.export_rx.try_recv() {
            self.running -= 1;
            if let Some(s) = &mut self.export {
                s.work_done(r);
            }
            got = true;
        }
        // A plan that came back may be followed by nothing; a send starts here.
        self.pump();
        got
    }

    /// A file or folder dropped on the app, or its path pasted (06 M6-10): opened by what is in
    /// it. A session (or JSON nothing recognises) opens in the reader; rows of a dataset are
    /// imported, then its task table shows; a folder of sessions is added and indexed; anything
    /// else is said why not. What it was taken for is in the notice.
    pub fn open_dropped(&mut self, path: &Path) -> crate::sniff::Kind {
        use crate::sniff::Kind;
        // Over a box (export, 用一句话问, the Hub dialog, a dataset being added) nothing opens
        // underneath it.
        if self.export.is_some() || self.tql_ask.is_some() || self.hub_open.is_some() || self.dropped.is_some() {
            let why =
                if self.dropped.is_some() { "上一个拖进来的还没导入好" } else { "先关掉上面的框" };
            self.notice = Some(format!("没有打开 {}：{why}", path.display()));
            return crate::sniff::Kind::No(why.into());
        }
        let config = self.config();
        let kind = crate::sniff::sniff(path, config.as_deref());
        self.drop_note = Some(crate::sniff::drop_note(path, &kind));
        let work = match &kind {
            Kind::Session(_) => {
                self.open(path);
                return kind;
            }
            Kind::Unknown(_) => {
                self.open(path);
                if self.screen == Screen::Reader {
                    if let Some(r) = &mut self.reader {
                        r.show_page(Page::Convo);
                    }
                    self.notice = Some(format!("{}：每条记录照原样显示", kind.label()));
                }
                return kind;
            }
            Kind::No(_) => {
                self.notice = Some(format!("{}：{}", path.display(), kind.label()));
                return kind;
            }
            Kind::Rows { preset } => {
                let files = if path.is_dir() {
                    crate::datasets::files_in(path).unwrap_or_default()
                } else {
                    vec![path.to_path_buf()]
                };
                let Some(mapping) = crate::datasets::presets(config.as_deref()).into_iter().find(|m| &m.name == preset)
                else {
                    self.notice = Some(format!("没有叫 {preset} 的映射"));
                    return kind;
                };
                let name = crate::sniff::dropped_name(&self.data, path);
                self.notice = Some(format!("正在导入 {name}（{}）…", kind.label()));
                crate::hub_open::Work::Import {
                    job: crate::hub_open::next_job(),
                    files,
                    mapping: Box::new(mapping),
                    name,
                    data: self.data.clone(),
                    index: true,
                }
            }
            Kind::Folder(harness) => {
                let Some(config) = config else {
                    self.notice = Some("没有放设置的目录，加不了文件夹".into());
                    return kind;
                };
                self.notice = Some(format!("正在加 {}（{}）…", path.display(), kind.label()));
                crate::hub_open::Work::Folder {
                    job: crate::hub_open::next_job(),
                    dir: path.to_path_buf(),
                    harness: *harness,
                    data: self.data.clone(),
                    config,
                }
            }
        };
        self.dropped = Some(work.job());
        let tx = self.hub_tx.clone();
        self.running += 1;
        std::thread::spawn(move || {
            let _ = tx.send(work.run());
        });
        kind
    }

    fn drop_done(&mut self, d: crate::hub_open::HubDone) {
        use crate::hub_open::Done;
        let note = crate::hub_open::HubOpen::orphan(&d);
        match &d.what {
            Done::Got(Ok(())) => {
                self.enter_datasets();
                self.show_tasks(&d.name);
                self.notice = Some(format!("{} 导入好了", d.name));
                if let Some(n) = &mut self.drop_note {
                    n.status = "导入好了".into();
                }
            }
            Done::Added(Ok(_)) => {
                self.enter_home();
                self.notice = note;
            }
            Done::Got(Err(e)) => {
                self.notice = Some(format!("导入不了 {}：{e:#}", d.name));
                if let Some(n) = &mut self.drop_note {
                    n.status = "导入不了".into();
                }
            }
            _ => self.notice = note,
        }
    }

    /// The LLM settings, when the LLM features are on and a key is set: 用一句话问 shows only then.
    pub fn llm_ctx(&self) -> Option<crate::ask::LlmCtx> {
        let env = self.llm.as_ref()?;
        let settings = crate::llm::Settings::load(&env.config).ok().filter(crate::llm::Settings::ready)?;
        Some(crate::ask::LlmCtx { settings, config: env.config.clone(), data: self.data.clone() })
    }

    /// Where the user's settings are: the one set for this shell, the LLM's, else the default.
    fn config(&self) -> Option<PathBuf> {
        self.config_dir
            .clone()
            .or_else(|| self.llm.as_ref().map(|e| e.config.clone()))
            .or_else(crate::sources::config_root)
    }

    /// The chosen theme for the terminal app, or null: the terminal's own colours.
    fn theme_vm(&self) -> &Value {
        self.theme.get_or_init(|| {
            let (t, _) = crate::theme::chosen(self.config().as_deref());
            crate::theme::vm(t.as_ref())
        })
    }

    /// 打开 HuggingFace 数据集 (`o` on 数据集).
    pub fn open_hub(&mut self) {
        let config = self.config();
        let mut h = crate::hub_open::HubOpen::new(self.data.clone(), config, self.hub_endpoint.clone());
        h.home = self.home_dir.clone();
        self.hub_open = Some(h);
    }

    /// 用一句话问 on this page (`a`), when it is offered here.
    pub fn open_tql_ask(&mut self) -> bool {
        let target = match self.screen {
            Screen::Stats => crate::tql_ask::Target::Stats,
            Screen::Review => crate::tql_ask::Target::Review,
            _ => return false,
        };
        let Some(ctx) = self.llm_ctx() else { return false };
        self.editing = false;
        self.tql_ask = Some(crate::tql_ask::TqlAsk::new(target, ctx));
        true
    }

    /// A query came back: shown in the box until Enter puts it in the page's.
    fn tql_done(&mut self, d: crate::tql_ask::TqlDone) {
        if let Some(a) = &mut self.tql_ask {
            a.work_done(d);
        }
    }

    /// Enter on what came back: into the page's box, being edited, not run.
    fn tql_put(&mut self, target: crate::tql_ask::Target, g: crate::tql_ask::Generated) {
        self.tql_ask = None;
        match target {
            crate::tql_ask::Target::Stats => self.stats_query = g.tql,
            crate::tql_ask::Target::Review => {
                if let Some(r) = &mut self.review {
                    r.query = g.tql;
                }
            }
        }
        self.editing = true;
        self.notice = Some(match g.problem {
            Some(p) => format!("生成的查询还不能运行：{p}。改好再按 Enter（{}）", g.cost),
            None => format!("查询已经填进框里，看一看、可以改，按 Enter 运行（{}）", g.cost),
        });
    }

    /// Requests still running (the front end keeps asking for the state while there are).
    /// Work is running in the background: the front end should ask for the state again soon.
    /// (A playing replay also wants asking, but is not work: `page.replay.playing` says it.)
    pub fn busy(&self) -> bool {
        self.running > 0 || self.stats_job.is_some() || self.index_job.as_ref().is_some_and(|j| !j.state().finished)
    }

    /// The replay on the 时间线 page plays on by `dt` milliseconds of the wall clock.
    pub fn replay_tick(&mut self, dt: i64) {
        if let Some(r) = &mut self.reader {
            r.replay_tick(dt);
        }
    }

    /// Wait for every running request (tests).
    pub fn settle(&mut self) {
        let start = std::time::Instant::now();
        while (self.running > 0 || self.stats_job.is_some()) && start.elapsed() < std::time::Duration::from_secs(30) {
            if !self.poll() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    /// Where the keys go now, innermost first (`shared/keys.toml` scopes), in the order
    /// [`Shell::key_inner`] tries them.
    pub fn scopes(&self) -> Vec<&'static str> {
        if let Some(sheet) = &self.export {
            return vec![match sheet.stage {
                crate::export::SheetStage::Done | crate::export::SheetStage::Failed => "export.done",
                _ => "export",
            }];
        }
        if let Some(h) = &self.hub_open {
            return vec![h.scope()];
        }
        if let Some(a) = &self.tql_ask {
            use crate::tql_ask::Stage;
            return vec![match a.stage {
                Stage::Typing => "tql",
                Stage::Confirm => "tql.confirm",
                Stage::Waiting => "tql.waiting",
                Stage::Answered => "tql.answered",
                Stage::Failed => "tql.failed",
            }];
        }
        match self.screen {
            Screen::Reader => self.reader.as_ref().map_or(vec!["reader"], ReaderNav::scopes),
            Screen::Judges => match &self.judges {
                Some(p) => vec![p.scope()],
                None => vec!["judges"],
            },
            Screen::Stats if self.editing => vec!["stats.query"],
            Screen::Review if self.editing => vec!["review.query"],
            Screen::Review if self.review_note.is_some() => vec!["review.note"],
            Screen::Home => vec!["home"],
            Screen::Sessions if self.menu.is_some() => vec!["sessions.menu"],
            Screen::Sessions if self.filter_at.is_some() => vec!["sessions.filters"],
            Screen::Sessions => vec!["sessions"],
            Screen::Datasets => vec!["datasets"],
            Screen::Tasks => vec!["tasks"],
            Screen::Group => vec!["group"],
            Screen::Compare => vec!["compare"],
            Screen::Stats => vec!["stats"],
            Screen::Settings if self.key_center.is_some() => {
                vec![self.key_center.as_ref().map_or("settings.keys", crate::key_center::Center::scope)]
            }
            Screen::Settings if self.set_edit.is_some() => vec!["settings.edit"],
            Screen::Settings => vec!["settings"],
            Screen::Review => vec!["review"],
            Screen::First if self.first_path.is_some() => vec!["first.path"],
            Screen::First => vec!["first"],
        }
    }

    fn key_inner(&mut self, k: &str) -> bool {
        if let Some(sheet) = &mut self.export {
            if !sheet.key(k) {
                self.export = None;
            }
            return true;
        }
        if let Some(h) = &mut self.hub_open {
            match h.key(k) {
                crate::hub_open::KeyOut::Close => self.hub_open = None,
                crate::hub_open::KeyOut::Background => {
                    self.notice = Some(format!("{} 在后台下载，下好了会说一声", h.name));
                    self.hub_open = None;
                }
                crate::hub_open::KeyOut::Unused => return false,
                crate::hub_open::KeyOut::Used => {}
            }
            return true;
        }
        if self.screen == Screen::Datasets && k == "o" {
            self.open_hub();
            return true;
        }
        // 主页: 打开 HuggingFace 数据集 (on the 数据集 page, as from there).
        if self.screen == Screen::Home && k == "o" {
            self.enter_datasets();
            self.open_hub();
            return true;
        }
        if let Some(a) = &mut self.tql_ask {
            let target = a.target;
            match a.key(k) {
                crate::tql_ask::KeyOut::Close => self.tql_ask = None,
                crate::tql_ask::KeyOut::Put(g) => self.tql_put(target, g),
                crate::tql_ask::KeyOut::Unused => return false,
                crate::tql_ask::KeyOut::Used => {}
            }
            return true;
        }
        if k == "ctrl+e" && matches!(self.screen, Screen::Sessions | Screen::Tasks | Screen::Review | Screen::Reader) {
            self.open_export();
            return true;
        }
        if self.screen == Screen::Settings && !self.help && self.key_center.is_some() {
            if self.center_key(k) {
                return true;
            }
            // Not the table's: only the page keys (h s d t p r ,) go on from here.
            if !self.keymap.scope("global").is_some_and(|g| g.actions.iter().any(|a| a.defaults[0] == k)) {
                return false;
            }
        }
        if self.screen == Screen::First && !self.help && self.first_key(k) {
            return true;
        }
        if self.screen == Screen::Settings && !self.help && self.settings_key(k) {
            return true;
        }
        if self.screen == Screen::Reader {
            let handled = self.reader_key(k);
            if let Some(item) = self.reader.as_mut().and_then(ReaderNav::take_copied) {
                let n = self.copied.as_ref().map_or(1, |c| c.0 + 1);
                self.copied = Some((n, item));
            }
            return handled;
        }
        if self.screen == Screen::Judges
            && let Some(p) = &mut self.judges
        {
            // The send box is modal; a run going on keeps its keys.
            let used = p.key(k) || p.stage != crate::judge::Stage::Idle;
            // Enter on a row of the list: the conversation, at the step the answer cites.
            if let Some((path, seq)) = p.take_open() {
                self.open(Path::new(&path));
                if let (Some(seq), Some(r)) = (seq, self.reader.as_mut()) {
                    r.show_page(Page::Convo);
                    r.go_to_seq(seq);
                }
                return true;
            }
            if used {
                return true;
            }
        }
        if self.screen == Screen::Stats && self.editing {
            match k {
                "enter" => {
                    self.editing = false;
                    self.run_stats();
                }
                "escape" => self.editing = false,
                "backspace" => {
                    self.stats_query.pop();
                }
                _ => return false,
            }
            return true;
        }
        if self.screen == Screen::Review
            && self.editing
            && let Some(r) = &mut self.review
        {
            match k {
                "enter" => {
                    self.editing = false;
                    self.cursor = 0;
                    self.run_review(true);
                }
                // The edit is dropped: the box shows the query the queue is from.
                "escape" => {
                    self.editing = false;
                    r.query = r.ran.clone();
                }
                "backspace" => {
                    r.query.pop();
                }
                _ => return false,
            }
            return true;
        }
        if self.screen == Screen::Review && !self.help && self.review_key(k) {
            return true;
        }
        // 全部快捷键: over the page until a key closes it.
        if self.help {
            if matches!(k, "escape" | "?" | "f1" | "enter") {
                self.help = false;
            }
            return true;
        }
        if self.screen == Screen::Sessions {
            if self.filter_key(k) {
                return true;
            }
            match k {
                "tab" => {
                    self.filter_at = Some(0);
                    return true;
                }
                "ctrl+r" => {
                    self.set_filter(Filter::everything());
                    return true;
                }
                "f1" => {
                    self.help = true;
                    return true;
                }
                _ => {}
            }
        } else if k == "?" {
            self.help = true;
            return true;
        }
        // Page switches, on pages without a text box.
        let typing = self.screen == Screen::Sessions;
        if !typing {
            match k {
                "h" => {
                    self.enter_home();
                    return true;
                }
                "s" => {
                    self.enter_sessions();
                    return true;
                }
                "d" => {
                    self.enter_datasets();
                    return true;
                }
                "t" if self.screen != Screen::Stats => {
                    self.enter_stats();
                    return true;
                }
                "," => {
                    self.enter_settings();
                    return true;
                }
                "p" => {
                    self.enter_judges();
                    return true;
                }
                "r" => {
                    self.enter_review();
                    return true;
                }
                _ => {}
            }
        }
        let down = matches!(k, "j" | "down") && !typing || k == "down";
        let up = matches!(k, "k" | "up") && !typing || k == "up";
        let len = self.list_len();
        if down || up {
            // As the desktop app: the first key shows the cursor where it is.
            if !self.keyed && self.screen == Screen::Home {
                self.cursor = 0;
            } else if down {
                self.cursor = (self.cursor + 1).min(len.saturating_sub(1));
            } else {
                self.cursor = self.cursor.saturating_sub(1);
            }
            if self.screen == Screen::Home {
                self.keyed = true;
            }
            return true;
        }
        match (self.screen, k) {
            (Screen::Home, "/") => {
                self.enter_sessions();
                true
            }
            // Enter is 接着看 until j puts the cursor in the list.
            (Screen::Home, "enter") if !self.keyed && self.home.resume.is_some() => {
                self.resume();
                true
            }
            (Screen::Home, "escape") if self.keyed => {
                self.keyed = false;
                true
            }
            (Screen::Settings | Screen::Judges, "escape" | "backspace") => {
                self.enter_home();
                true
            }
            (_, "enter") => {
                self.enter();
                true
            }
            (Screen::Sessions, "backspace") => {
                let mut q = self.query.clone();
                q.pop();
                self.set_query(&q);
                true
            }
            (Screen::Sessions, "escape") => {
                if self.query.is_empty() {
                    self.enter_home();
                } else {
                    self.set_query("");
                }
                true
            }
            (Screen::Tasks, "tab" | "right" | "shift+tab" | "left") => {
                let forward = matches!(k, "tab" | "right");
                self.set_task_tab(crate::tasks::next_tab(self.tasks.as_ref(), self.task_tab, forward));
                true
            }
            (Screen::Tasks, "backspace" | "escape") => {
                self.enter_datasets();
                true
            }
            (Screen::Group, "backspace" | "escape") => {
                // Back to the table, on this task.
                let task = self.group.as_ref().map(|g| g.task_id.clone());
                self.screen = Screen::Tasks;
                if let Some(i) = task.and_then(|id| self.tasks.as_ref()?.rows.iter().position(|r| r.task_id == id)) {
                    self.cursor = i;
                    self.sync_task_preview();
                }
                true
            }
            (Screen::Group, "c") => {
                self.compare_samples();
                true
            }
            (Screen::Group, "left" | "right") => {
                self.step_task(k == "right");
                true
            }
            (Screen::Compare, "backspace" | "escape") => {
                self.leave_compare();
                true
            }
            (Screen::Compare, "x") => {
                self.swap_right();
                true
            }
            (Screen::Datasets, "delete") => {
                self.remove_dataset();
                true
            }
            (Screen::Datasets, "m") => {
                self.map_dataset();
                true
            }
            (Screen::Datasets | Screen::Stats, "escape") => {
                self.enter_home();
                true
            }
            (Screen::Stats, "w") => {
                self.set_stats_span(Span::Week);
                true
            }
            (Screen::Stats, "m") => {
                self.set_stats_span(Span::Month);
                true
            }
            (Screen::Stats, "/") => {
                self.editing = true;
                true
            }
            (Screen::Review, "/") => {
                self.editing = true;
                true
            }
            (Screen::Stats | Screen::Review, "a") => self.open_tql_ask(),
            (Screen::Review, "escape" | "backspace") => {
                self.enter_home();
                true
            }
            _ => false,
        }
    }

    fn reader_key(&mut self, k: &str) -> bool {
        let Some(r) = &mut self.reader else { return false };
        if r.ask.is_some() || r.note_typing() {
            return r.key(k);
        }
        if r.searching {
            match k {
                "backspace" => {
                    let mut q = r.query.clone();
                    q.pop();
                    r.set_query(&q);
                    return true;
                }
                "escape" | "enter" => return r.key(k),
                _ => return false,
            }
        }
        if r.is_back_key(k) && !r.can_go_back() && r.depth() == 0 {
            self.back_from_reader();
            return true;
        }
        r.key(k)
    }

    fn list_len(&self) -> usize {
        match self.screen {
            Screen::Home => self.home.recent.len(),
            Screen::Sessions if self.query.trim().is_empty() => self.all.len(),
            Screen::Sessions => self.found.iter().map(|s| s.hits.len()).sum(),
            Screen::Datasets => self.datasets.len(),
            Screen::Tasks => self.tasks.as_ref().map_or(0, |t| t.rows.len()),
            Screen::Group => self.group.as_ref().map_or(0, |g| g.samples.len()),
            Screen::Stats => self.stats.as_ref().map_or(0, |p| p.top.len()),
            Screen::Settings => self.settings_page().rows.len(),
            Screen::Review => self.review.as_ref().map_or(0, |r| r.len()),
            Screen::Compare => self.compare.as_ref().map_or(0, |c| c.rows.len()),
            Screen::First => self.first_recent.len(),
            Screen::Reader | Screen::Judges => 0,
        }
    }

    fn enter(&mut self) {
        let i = self.cursor;
        match self.screen {
            Screen::Home => {
                if let Some(r) = self.home.recent.get(i) {
                    let p = PathBuf::from(&r.path);
                    self.open(&p);
                }
            }
            Screen::Sessions if self.query.trim().is_empty() => {
                if let Some(r) = self.all.get(i) {
                    let p = PathBuf::from(&r.path);
                    self.open(&p);
                }
            }
            Screen::Sessions => {
                let hit = self.found.iter().flat_map(|s| s.hits.iter()).nth(i).cloned();
                if let Some(h) = hit {
                    let q = self.query.clone();
                    self.open(Path::new(&h.path));
                    if let Some(r) = &mut self.reader {
                        // Into the conversation, at the hit, the words marked.
                        r.show_page(Page::Convo);
                        r.set_query(&q);
                        r.go_to_seq(h.seq);
                    }
                }
            }
            Screen::Datasets => {
                if let Some(d) = self.datasets.get(i).map(|d| d.name.clone()) {
                    self.show_tasks(&d);
                }
            }
            Screen::Tasks => {
                if let Some(t) = self.tasks.as_ref().and_then(|t| t.rows.get(i)).map(|r| r.task_id.clone()) {
                    self.show_group(&t);
                }
            }
            Screen::Group => {
                if let Some(p) = self.group.as_ref().and_then(|g| g.samples.get(i)).map(|s| s.path.clone()) {
                    self.open(&p);
                }
            }
            Screen::Stats => {
                if let Some(p) = self.stats.as_ref().and_then(|p| p.top.get(i)).map(|t| PathBuf::from(&t.path)) {
                    self.open(&p);
                }
            }
            Screen::Review => {
                if let Some(p) = self.review.as_ref().and_then(|r| r.path(i)).map(PathBuf::from) {
                    self.open(&p);
                }
            }
            // In the conversation, at that step (the left one's, else the right one's).
            Screen::Compare => {
                if let Some((p, seq)) = self.compare.as_ref().and_then(|c| c.open_at(i)) {
                    self.open(&p);
                    if let Some(r) = &mut self.reader {
                        r.show_page(Page::Convo);
                        r.go_to_seq(seq);
                    }
                }
            }
            Screen::First => {
                if let Some(r) = self.first_recent.get(i) {
                    let p = PathBuf::from(&r.path);
                    self.open(&p);
                }
            }
            Screen::Reader | Screen::Settings | Screen::Judges => {}
        }
    }

    /// The page as JSON for a front end to draw. The reader's rows are not in it: ask for a
    /// window of them with [`Shell::rows`].
    /// The index being built (主页 · 索引还在建): "正在建索引 180 / 412 · 新的会一条条加进来"
    /// and how far, 0–1. None when it is not.
    fn indexing(&self) -> Option<Value> {
        let st = self.index_job.as_ref().map(|j| j.state()).filter(|s| !s.finished)?;
        let done: usize = st.sources.iter().map(|s| s.done).sum();
        let total: usize = st.sources.iter().map(|s| s.total).sum();
        (total > 0).then(|| {
            json!({
                "text": format!("正在建索引 {done} / {total} · 新的会一条条加进来"),
                "fill": done as f64 / total as f64,
                "still": "还在算",
            })
        })
    }

    /// Nothing indexed and nothing being built: 主页 and 会话 say one line.
    fn no_sessions(&self) -> Option<Value> {
        (self.every.is_empty() && self.home.recent.is_empty() && self.indexing().is_none()).then(|| {
            json!({"text": crate::sessions::NO_SESSIONS, "settings": self.keymap.hint("global.settings"), "add": self.keymap.hint("settings.add_folder")})
        })
    }

    pub fn vm(&self) -> Value {
        let page = match self.screen {
            Screen::Home => {
                let w = &self.home.week;
                let km = &self.keymap;
                json!({
                    "resume": self.home.resume.as_ref().map(|(p, line)| json!({
                        "path": p.path, "title": p.title, "place": line, "meta": self.home.resume_meta, "turn": p.turn,
                    })),
                    "recent": self.home.recent.iter().map(crate::sessions::row_json).collect::<Vec<_>>(),
                    "week": {
                        "text": crate::home::week_text(w), "range": w.range, "sessions": w.sessions,
                        "work": crate::reader::duration_text(w.work_ms()), "cost": crate::home::money_text(w.cost_usd),
                        "without_cost": w.without_cost,
                        "days": w.days.iter().map(|(l, ms)| json!({"label": l, "ms": ms})).collect::<Vec<_>>(),
                        "split": [
                            {"name": "模型在想", "kind": "model", "ms": w.model_ms, "text": crate::reader::duration_text(w.model_ms)},
                            {"name": "跑工具", "kind": "tool", "ms": w.tool_ms, "text": crate::reader::duration_text(w.tool_ms)},
                            {"name": "你离开", "kind": "away", "ms": w.away_ms, "text": crate::reader::duration_text(w.away_ms)},
                        ],
                    },
                    "datasets": self.home.datasets.iter().map(|d| json!({"name": d.name, "tasks": d.tasks, "passed": d.passed})).collect::<Vec<_>>(),
                    "indexing": self.indexing(),
                    "nosessions": self.no_sessions(),
                    "keys": {
                        "resume": km.hint("home.resume"), "list": km.hint("list.down"), "all": km.hint("global.sessions"),
                        "stats": km.hint("global.stats"), "hub": km.hint("home.open_hub"), "search": km.hint("home.search"),
                        "move": km.hints(&[("list.down/list.up", "")]).first().map(|h| h.0.clone()).unwrap_or_default(),
                        "help": km.hint("reader.help"),
                    },
                })
            }
            Screen::Sessions => json!({
                "query": self.query,
                "filters": self.filters_vm(),
                // The rows around the cursor (a list of thousands would not fit an answer).
                "list": self.list_vm(),
                "preview": self.preview().filter(|_| self.query.trim().is_empty()).map(|p| {
                    let row = self.selected_session();
                    let mut v = crate::sessions::overview_json(&p.overview, &p.strip);
                    v["meta"] = row.map(|r| r.span.clone()).into();
                    v["title"] = row.map(|r| r.title.clone()).into();
                    // Which session the strip asked for next belongs to.
                    v["path"] = p.path.clone().into();
                    v
                }),
                "keys": {
                    "move": self.keymap.hint("sessions.down") + "/" + &self.keymap.hint("sessions.up"),
                    "open": self.keymap.hint("sessions.open"), "filters": self.keymap.hint("sessions.filters"),
                    "clear": self.keymap.hint("sessions.clear"), "export": self.keymap.hint("sessions.export"),
                    "help": self.keymap.hint("sessions.help"), "clear_filters": self.keymap.hint("sessions.clear_filters"),
                    "tick": self.keymap.hint("sessions.menu.tick"), "done": self.keymap.hint("sessions.menu.done"),
                    "next": self.keymap.hint("sessions.menu.next"),
                },
                "found": self.found.iter().map(|s| {
                    let mut v = crate::sessions::row_json(&s.session);
                    v["more"] = s.more.into();
                    v["ticks"] = json!(s.ticks);
                    v["hits"] = s.hits.iter().map(crate::sessions::hit_json).collect::<Vec<_>>().into();
                    v
                }).collect::<Vec<_>>(),
                "hit": self.selected_hit().map(|(s, h, i)| {
                    let view = self.preview().filter(|p| p.path == h.path).and_then(|p| p.hit(h.seq));
                    json!({
                        "head": format!("{} · {} · 这条会话里第 {}/{} 处", s.session.title, h.label, i + 1, s.hits.len() + s.more),
                        "path": h.path, "tag": h.tag, "excerpt": h.excerpt, "mark": h.mark, "code": h.code,
                        "view": view.map(|v| json!({"tag": v.tag, "title": v.title, "outcome": v.outcome, "failed": v.failed, "output": v.output, "bad": v.bad})),
                    })
                }),
                "total": self.found_total,
                "status": crate::sessions::found_status(&self.found, self.found_every.len(), self.found_total, &self.query, false),
                // 搜不到 (design/v4 b3-states): what to try instead.
                "nohit": (!self.query.trim().is_empty() && self.found.is_empty()).then(|| {
                    let hidden = self.found_every.len().saturating_sub(self.found.len());
                    crate::sessions::no_hits(&self.query, self.all.len(), self.every.len(), hidden)
                }),
                "nosessions": self.no_sessions(),
            }),
            Screen::Datasets => json!({
                "title": "数据集",
                "count": crate::dataset_view::count_text(self.ds_cards.len()),
                "datasets": self.ds_cards,
                "page": self.ds_page,
                "removing": self.ds_removing,
                "legend": crate::dataset_view::KINDS.iter().map(|k| json!({"kind": crate::dataset_view::kind_code(*k), "name": k.text()})).collect::<Vec<_>>(),
                "keys": {
                    "down": self.keymap.hint("list.down"), "up": self.keymap.hint("list.up"),
                    "open": self.keymap.hint("list.open"), "hub": self.keymap.hint("datasets.open_hub"),
                    "remove": self.keymap.hint("datasets.remove"), "mapping": self.keymap.hint("datasets.mapping"),
                    "back": self.keymap.hint("datasets.back"), "judges": self.keymap.hint("global.judges"),
                },
            }),
            Screen::Tasks => match &self.task_page {
                Some(t) => {
                    let mut v = serde_json::to_value(t).unwrap_or(Value::Null);
                    v["tab"] = json!(self.task_tab.text());
                    v["preview"] = serde_json::to_value(&self.task_preview).unwrap_or(Value::Null);
                    v["legend"] = json!([
                        {"kind": "pass", "name": "通过"}, {"kind": "fail", "name": "没通过"},
                        {"kind": "none", "name": "没评测"}, {"kind": "infra", "name": "环境出错"},
                    ]);
                    v["keys"] = json!({
                        "down": self.keymap.hint("list.down"), "up": self.keymap.hint("list.up"),
                        "open": self.keymap.hint("list.open"), "tab": self.keymap.hint("tasks.next_tab"),
                        "export": self.keymap.hint("tasks.export"), "back": self.keymap.hint("tasks.back"),
                    });
                    v
                }
                None => Value::Null,
            },
            Screen::Group => match &self.group_page {
                Some(g) => {
                    let mut v = serde_json::to_value(g).unwrap_or(Value::Null);
                    let km = &self.keymap;
                    v["keys"] = json!({
                        "down": km.hint("list.down"), "up": km.hint("list.up"), "open": km.hint("list.open"),
                        "compare": km.hint("group.compare"), "prev": km.hint("group.prev_task"),
                        "next": km.hint("group.next_task"), "back": km.hint("group.back"),
                    });
                    v
                }
                None => Value::Null,
            },
            Screen::Stats => match &self.stats {
                Some(p) => json!({
                    "title": p.span.title(), "span": if p.span == crate::stats::Span::Week { "week" } else { "month" },
                    "range": format!("最近 {} 天 · {}", p.span.days(), p.range), "query": self.stats_query,
                    "keys": {
                        "week": self.keymap.hint("stats.week"), "month": self.keymap.hint("stats.month"),
                        "query": self.keymap.hint("stats.query"), "ask": self.keymap.hint("stats.ask"),
                    },
                    "figures": p.figures(),
                    "days": p.days.iter().map(|d| json!({
                        "label": d.label, "work": d.work_ms, "work_text": crate::stats::hours_text(d.work_ms),
                        "cost": d.cost_usd, "cost_text": crate::stats::dollars_text(d.cost_usd),
                    })).collect::<Vec<_>>(),
                    "split": p.split().iter().map(|(kind, name, ms)| json!({
                        "kind": kind, "name": name, "ms": ms, "text": crate::reader::duration_text(*ms),
                    })).collect::<Vec<_>>(),
                    "projects": p.by_project.iter().map(|x| json!({
                        "name": x.name, "cost": x.cost_usd, "cost_text": crate::stats::cents_text(x.cost_usd),
                        "plus": x.without_cost > 0, "work_text": crate::reader::duration_text(x.work_ms),
                        "sessions": x.sessions, "fails": x.fails,
                    })).collect::<Vec<_>>(),
                    "top": p.top.iter().map(crate::sessions::row_json).collect::<Vec<_>>(),
                    "computing": self.stats_job.is_some(),
                }),
                None => json!({"query": self.stats_query, "computing": self.stats_job.is_some()}),
            },
            Screen::Reader => self.reader.as_ref().map_or(Value::Null, |r| {
                let mut v = reader_vm(r);
                v["keys"] = json!(self.reader_keys(r));
                // Being written: the terminal asks again now and then, and says so on top.
                // A dataset sample is a finished run's record: never "正在写入".
                v["live"] = json!(
                    r.card().is_none()
                        && (self
                            .follower
                            .as_ref()
                            .is_some_and(|f| f.is_live() && f.path() == std::path::Path::new(&r.traj.path))
                            || (r.depth() > 0 && self.follower.as_ref().is_some_and(crate::follow::Follower::is_live)))
                );
                v["following"] = json!(r.following);
                // The 复制 menu (its entries, by number) and what it last copied.
                v["copy_menu"] = json!(r.copy_menu.then(|| r.copy_items().into_iter().map(|i| i.label).collect::<Vec<_>>()));
                v["copied"] = json!(self.copied.as_ref().map(|(n, i)| json!({"n": n, "label": i.label, "text": i.text})));
                // The 快捷键 card (design/v4 B1): four groups, keys as the table has them now.
                v["help_card"] = json!(r.help.then(|| json!({
                    "close": format!("{} 或 {} 关掉", self.keymap.hint("reader.help"), self.keymap.hint("reader.close")),
                    "groups": r.help(&self.keymap).into_iter().map(|(name, rows)| json!({"name": name, "rows": rows})).collect::<Vec<_>>(),
                })));
                v
            }),
            Screen::Compare => match &self.compare {
                Some(c) => {
                    let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
                    let km = &self.keymap;
                    v["keys"] = json!({
                        "down": km.hint("list.down"), "up": km.hint("list.up"), "open": km.hint("list.open"),
                        "swap": km.hint("compare.swap"), "back": km.hint("compare.back"),
                    });
                    v
                }
                None => Value::Null,
            },
            Screen::Settings => {
                let km = &self.keymap;
                let mut v = serde_json::to_value(self.settings_page()).unwrap_or(Value::Null);
                v["edit"] = self.set_edit.as_ref().map_or(Value::Null, |(f, t)| json!({"field": f, "text": t}));
                v["test"] = self.set_test.as_ref().map_or(Value::Null, |(bad, t)| json!({"bad": bad, "text": t}));
                v["removing"] = json!(self.set_removing);
                v["keys_line"] = json!(crate::key_center::summary(&self.keymap, &crate::labels::codebook(&self.data)));
                v["center"] = match &self.key_center {
                    Some(c) => json!(c.vm(&self.keymap, &crate::labels::codebook(&self.data))),
                    None => Value::Null,
                };
                v["keys"] = json!({
                    "sections": format!("{}–{}", km.hint("settings.section_1"), km.hint("settings.section_5")),
                    "down": km.hint("settings.down"), "up": km.hint("settings.up"),
                    "toggle": km.hint("settings.toggle"), "space": km.hint("settings.flip"),
                    "add": km.hint("settings.add_folder"), "remove": km.hint("settings.remove"),
                    "rebuild": km.hint("settings.rebuild"), "back": km.hint("settings.back"), "help": km.hint("settings.help"),
                    "save": km.hint("settings.edit.save"), "cancel": km.hint("settings.edit.cancel"),
                });
                v
            }
            Screen::Judges => match &self.judges {
                Some(p) => {
                    let mut v = serde_json::to_value(p.vm()).unwrap_or(Value::Null);
                    // 一列都还没有 (design/v4 b3-states).
                    // Only with no column yet (the two ends' states stay the same otherwise).
                    if let Some(e) = p.empty() {
                        v["empty"] = serde_json::to_value(e).unwrap_or(Value::Null);
                    }
                    let km = &self.keymap;
                    v["keys"] = json!({
                        "down": km.hint("judges.down"), "up": km.hint("judges.up"), "rows": km.hint("judges.rows"),
                        "start": km.hint("judges.start"), "edit": km.hint("judges.edit"), "new": km.hint("judges.new"),
                        "tab": km.hint("judges.next_tab"), "back": km.hint("judges.back"),
                        "row_down": km.hint("judges.rows.down"), "row_up": km.hint("judges.rows.up"),
                        "open": km.hint("judges.rows.open"), "row_back": km.hint("judges.rows.back"),
                        "stop": km.hint("judges.running.stop"),
                    });
                    v
                }
                None => Value::Null,
            },
            Screen::Review => self.review.as_ref().map_or(Value::Null, |r| self.review_vm(r)),
            Screen::First => self.first_vm(),
        };
        let ask_tql = matches!(self.screen, Screen::Stats | Screen::Review) && self.llm_ctx().is_some();
        let help_card = self.help.then(|| {
            let scopes = self.scopes();
            json!({
                "close": "Esc 关掉",
                "groups": self.keymap.help(&scopes).into_iter().map(|(name, rows)| json!({"name": name, "rows": rows})).collect::<Vec<_>>(),
            })
        });
        json!({"screen": self.screen, "cursor": self.cursor, "keyed": self.keyed, "help_card": help_card, "notice": self.notice, "drop_note": self.drop_note, "editing": self.editing, "busy": self.busy(), "page": page,
            "export": self.export.as_ref().map(|s| {
                let mut v = json!(s.vm());
                let k = &self.keymap;
                let done = matches!(s.stage, crate::export::SheetStage::Done | crate::export::SheetStage::Failed);
                v["keys"] = json!({
                    "next": k.hint("export.next_format"), "go": k.hint("export.go"),
                    "close": k.hint(if done { "export.done.close" } else { "export.close" }),
                });
                v
            }), "ask_tql": ask_tql, "tql_ask": self.tql_ask.as_ref().map(|a| {
                let mut v = json!(a.vm());
                let k = &self.keymap;
                v["keys"] = json!({
                    "ask": k.hint("tql.ask"), "close": k.hint("tql.close"),
                    "send": k.hint("tql.confirm.send"), "back": k.hint("tql.confirm.back"),
                    "never": k.hint("tql.confirm.never_again"), "wait_close": k.hint("tql.waiting.close"),
                    "put": k.hint("tql.answered.put"), "again": k.hint("tql.answered.again"),
                    "answered_close": k.hint("tql.answered.close"), "retry": k.hint("tql.failed.again"),
                    "failed_close": k.hint("tql.failed.close"),
                });
                v
            }),
            "hub_open": self.hub_open.as_ref().map(|h| h.vm(&self.keymap)), "theme": self.theme_vm(), "nav": self.nav_vm()})
    }

    /// 审查 as JSON: the queue, the keys (your label keys in capitals), the note box, the
    /// selected one's preview as on 会话.
    fn review_vm(&self, r: &crate::labels::Review) -> Value {
        let codebook = crate::labels::codebook(&self.data);
        let mut v = serde_json::to_value(r.vm(&codebook)).unwrap_or(Value::Null);
        let km = &self.keymap;
        let (labels, yielded) = crate::labels::queue_keys(&codebook, &km.keys_in(&["review"]));
        let note = km.hint("review.note");
        v["keys"] = json!({
            "open": km.hint("list.open"), "back": km.hint("reader.back"), "skip": km.hint("list.down"),
            "up": km.hint("list.up"), "query": km.hint("review.query"), "ask": km.hint("review.ask"),
            "note": note, "undo": km.hint("review.undo"), "home": km.hint("review.back"),
            "labels": labels.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(),
            "label_names": labels.iter().map(|(k, c)| json!({"key": k, "name": c.name})).collect::<Vec<_>>(),
            "yielded": yielded.iter().map(|c| format!("标注「{}」的大写让给了笔记", c.name)).collect::<Vec<_>>(),
            "save": km.hint("review.note.save"), "cancel": km.hint("review.note.cancel"),
        });
        v["note"] = self
            .review_note
            .as_ref()
            .map(|d| {
                let title = self.selected_session().map(|r| r.title.clone()).unwrap_or_default();
                json!({"draft": d, "title": title})
            })
            .into();
        v["preview"] = self
            .preview()
            .map(|p| {
                let row = self.selected_session();
                let mut o = crate::sessions::overview_json(&p.overview, &p.strip);
                o["meta"] = row.map(|r| r.span.clone()).into();
                o["title"] = row.map(|r| r.title.clone()).into();
                o["path"] = p.path.clone().into();
                o
            })
            .into();
        v
    }

    /// The reader's hint line and the detail pane's keys, from the key table.
    fn reader_keys(&self, r: &ReaderNav) -> Value {
        let k = &self.keymap;
        let foot = r.foot();
        json!({
            "foot": k.hints(&foot),
            "close": k.hint("reader.close"), "copy": k.hint("reader.copy_menu"),
            "changes": k.hint("reader.show_changes"), "raw": k.hint("reader.open_raw"),
            "copy_close": k.hint("reader.copy.close"),
            "note_save": k.hint("reader.note.save"), "note_cancel": k.hint("reader.note.cancel"),
            "ask": k.hint("reader.ask"), "send": k.hint("reader.ask.confirm.send"),
            "send_back": k.hint("reader.ask.confirm.back"), "never": k.hint("reader.ask.confirm.never_again"),
        })
    }

    /// The top line's pages, each `[screen, name, key]`, the key from the key table.
    fn nav_vm(&self) -> Value {
        let pages = ["home", "sessions", "datasets", "stats", "judges", "review", "settings"];
        Value::Array(
            pages
                .iter()
                .map(|id| {
                    let action = format!("global.{id}");
                    let name = self.keymap.action(&action).map(|a| a.name.clone()).unwrap_or_default();
                    json!([id, name, self.keymap.hint(&action)])
                })
                .collect(),
        )
    }

    /// The reader's session strip in `columns` cells (design/v4 §v4.1, a terminal's track):
    /// the cells, the turn on screen, where a replay is.
    /// The 会话 page's four filters: what each shows, the one Tab is on, its open menu.
    fn filters_vm(&self) -> Value {
        let menus = crate::filter::menus(&self.filter, &self.choices);
        json!({
            "menus": menus.iter().enumerate().map(|(i, m)| json!({
                "name": m.name, "value": m.value, "multi": m.multi, "at": self.filter_at == Some(i),
                "items": m.items.iter().map(|x| json!({"label": x.label, "count": x.count, "on": x.on})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "at": self.filter_at, "menu": self.menu,
            "count": self.all.len(), "dropped": self.every.len() - self.all.len(), "on": self.filter.is_on(),
        })
    }

    /// The 会话 list around the cursor: rows `from..`, at most [`LIST_WINDOW`] each side, and
    /// every day's header (its rows by index in the whole list).
    fn list_vm(&self) -> Value {
        if !self.query.trim().is_empty() {
            return Value::Null;
        }
        let from = self.cursor.saturating_sub(LIST_WINDOW);
        let to = (self.cursor + LIST_WINDOW).min(self.all.len());
        json!({
            "from": from, "total": self.all.len(),
            "rows": self.all[from..to].iter().map(crate::sessions::row_json).collect::<Vec<_>>(),
            "groups": self.groups.iter().map(|g| json!({"label": g.label, "text": g.text, "start": g.start, "len": g.len})).collect::<Vec<_>>(),
        })
    }

    pub fn strip(&self, columns: usize) -> Value {
        if matches!(self.screen, Screen::Sessions | Screen::Review) {
            // The preview's: the whole session, no turn standing out; for a search hit, its
            // turn stands out and the session's hits are ticked under it.
            let Some(p) = self.preview() else { return Value::Null };
            if p.strip.turns.is_empty() {
                return Value::Null;
            }
            let l = p.strip.layout_in(columns.clamp(10, 2000) as f64, self.tz_offset_min, &crate::strip::CELLS);
            let cell = |t| (l.x(t).floor() as usize).min(columns.saturating_sub(1));
            let (on, marks) = match self.selected_hit() {
                Some((s, h, _)) => {
                    let marks: Vec<usize> = s
                        .hits
                        .iter()
                        .filter(|x| x.path == p.path)
                        .filter_map(|x| p.strip.time_of(x.seq))
                        .map(cell)
                        .collect();
                    (crate::sessions::turn_index(&p.strip, h.seq), marks)
                }
                None => (None, Vec::new()),
            };
            return json!({
                "cells": l.cells(), "playhead": null, "marks": marks, "changes": false, "on": on, "dim": on.is_some(),
                "frame": null, "timed": p.strip.timed, "path": p.path,
            });
        }
        if self.screen == Screen::Home {
            // 接着看: the session's strip, a tick where you stopped.
            let Some(rs) = &self.resume_strip else { return Value::Null };
            if rs.strip.turns.is_empty() {
                return Value::Null;
            }
            let l = rs.strip.layout_in(columns.clamp(10, 2000) as f64, self.tz_offset_min, &crate::strip::CELLS);
            let cell = |t| (l.x(t).floor() as usize).min(columns.saturating_sub(1));
            return json!({
                "cells": l.cells(), "playhead": null, "marks": rs.at.map(cell).into_iter().collect::<Vec<_>>(),
                "mark_label": "停在这里", "changes": false, "on": rs.turn, "dim": true, "frame": null, "timed": rs.strip.timed,
            });
        }
        let Some(r) = &self.reader else { return Value::Null };
        // The session you opened, also inside a subagent (its call's stretch framed).
        let strip = r.top_strip();
        if strip.turns.is_empty() {
            return Value::Null;
        }
        let l = strip.layout_in(columns.clamp(10, 2000) as f64, r.model.tz_offset_min, &crate::strip::CELLS);
        let cell = |t| (l.x(t).floor() as usize).min(columns.saturating_sub(1));
        let playhead = r.replay_moment(1.0).map(|m| cell(m.at));
        let marks: Vec<usize> = r.strip_marks().into_iter().map(cell).collect();
        let frame = r.strip_frame().map(|(a, b)| {
            let x0 = cell(a);
            [x0, (l.x(b).ceil() as usize).clamp(x0 + 1, columns)]
        });
        json!({
            "cells": l.cells(), "playhead": playhead, "marks": marks, "changes": r.page == Page::Changes,
            // The 概览 is the whole session: no turn stands out there.
            "on": r.strip_focus(),
            "dim": r.page == Page::Convo && frame.is_none(),
            "frame": frame, "timed": strip.timed,
        })
    }

    /// Rows `from..from + count` of the 原文 page (lines from 1, at most 200), and the whole
    /// file in `cells` pieces for the column beside them.
    pub fn raw_rows(&self, from: u32, count: u32, cells: usize) -> Value {
        let Some(r) = &self.reader else { return json!({"total": 0, "rows": []}) };
        let Some(lines) = r.raw_lines() else { return json!({"total": 0, "rows": []}) };
        let column: Vec<Value> =
            lines.column(&r.traj, cells.min(2000)).into_iter().map(|(k, t)| json!([k, t])).collect();
        json!({"total": lines.len(), "from": from, "rows": r.raw_rows(from, count.min(200)), "column": column})
    }

    /// Rows `from..from + count` of the reader's conversation (at most 100, 02 §7.2).
    pub fn rows(&self, from: usize, count: usize) -> Value {
        let Some(r) = &self.reader else { return json!({"total": 0, "rows": []}) };
        let rows = r.rows();
        let to = (from + count.min(100)).min(rows.len());
        json!({"total": rows.len(), "from": from, "rows": rows.get(from.min(to)..to).unwrap_or_default()})
    }
}

/// The 改动 page (design/v4 B1): the files by folder, the picked file's changes, the diff on
/// the right.
fn changes_vm(r: &ReaderNav) -> Value {
    let c = r.changes_shared();
    let Some((at, shown)) = r.changes_pick(&c) else { return json!({"files": []}) };
    let tz = r.opts.tz_offset_min;
    let files: Vec<Value> = c
        .files
        .iter()
        .map(|f| {
            let (added, removed) = f.counts();
            json!({"dir": f.dir, "name": f.name, "path": f.sum.path, "added": added, "removed": removed,
                "calls": f.changes.len(), "undone": f.undone, "net": f.net.is_some()})
        })
        .collect();
    let f = &c.files[at];
    let changes: Vec<Value> = f
        .changes
        .iter()
        .map(|v| {
            json!({"place": v.change.place(), "clock": v.ts.map(|t| crate::reader::clock(t, tz)),
                "added": v.change.added, "removed": v.change.removed, "after": v.after, "places": v.places,
                "seq": v.change.seq})
        })
        .collect();
    let (added, removed) = c.files.iter().map(|f| f.counts()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let shown_vm = r.changes_shown().map(|(path, what, blocks)| json!({"path": path, "what": what, "blocks": blocks}));
    json!({
        "files": files, "added": added, "removed": removed, "file": at, "col": r.changes_col,
        "item": r.changes_item, "net": f.net.as_ref().map(|n| json!({"added": n.added, "removed": n.removed})),
        "change": shown, "changes": changes, "shown": shown_vm, "undone": f.undone,
    })
}

/// The 原文 page: the picked line and its record (the rows come with `raw_rows`).
fn raw_vm(r: &ReaderNav) -> Value {
    let Some(lines) = r.raw_lines() else {
        return Value::Null;
    };
    let file =
        std::path::Path::new(&r.traj.path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let view = r.raw().and_then(|x| x.ok());
    let tree: Vec<Value> = view
        .as_ref()
        .map(|v| {
            v.rows
                .iter()
                .zip(&v.values)
                .enumerate()
                .map(|(i, (x, (value, bad)))| {
                    json!({"depth": x.depth, "label": x.label, "kind": x.kind, "value": value, "bad": bad,
                        "focus": v.focus == Some(i)})
                })
                .collect()
        })
        .unwrap_or_default();
    json!({
        "file": file, "size": r.raw_size(), "total": lines.len(), "line": r.raw_line, "what": r.raw_what(),
        "source_mode": r.raw_source, "status": view.as_ref().map(|v| v.status),
        "span": view.as_ref().map(|v| json!({"from": v.span.offset, "to": v.span.offset + v.span.len as u64})),
        "tree": tree, "cut": view.as_ref().is_some_and(|v| v.cut),
        "source": view.as_ref().map(|v| v.source.chars().take(8000).collect::<String>()),
    })
}

/// The reader's page without its rows: header, tabs, outline, what is selected, and the page's
/// own content (the 概览, 改动 and 原文 pages are small).
fn reader_vm(r: &ReaderNav) -> Value {
    let m = &r.model;
    let page = match r.page {
        Page::Overview => "overview",
        Page::Convo => "convo",
        Page::Changes => "changes",
        Page::Raw => "raw",
    };
    let rows = r.rows();
    let strip = r.strip();
    let focus = r.focus_key().and_then(|k| rows.iter().position(|x| x.key == k));
    let flag = |o: &crate::nav::OutlineItem| o.flagged;
    // The step on the right: what a terminal draws of it, not megabytes of output.
    let pane = r.pane().map(|p| {
        let d = p.detail.as_ref().ok();
        json!({
            "preview": p.preview, "turn": p.turn, "n": p.step.n, "head": p.head, "tag": p.tag, "title": p.title,
            "facts": p.facts, "lines": p.lines, "bad": p.bad, "prev": p.prev, "next": p.next,
            "last_edit": p.last_edit, "note": p.note,
            "name": d.map(|d| d.name.clone()), "command": d.and_then(|d| d.command.clone()),
            "output_head": d.map(|d| head_lines(&d.output_head, 400, 64 * 1024)),
            "output_tail": d.map(|d| head_lines(&d.output_tail, 100, 16 * 1024)),
            "hidden_lines": d.map(|d| d.output_hidden_lines), "is_error": d.map(|d| d.is_error), "exit_code": d.and_then(|d| d.exit_code),
            "error": p.detail.as_ref().err().map(|e| e.to_string()),
            "raw_line": d.map(|d| d.call.line),
            "file": std::path::Path::new(&r.traj.path).file_name().map(|f| f.to_string_lossy().to_string()),
        })
    });
    let content = match r.page {
        Page::Overview => {
            let mut v = serde_json::to_value(r.overview()).unwrap_or(Value::Null);
            // Each turn's rounds at one scale, the longest turn's (每个回合做了什么).
            let longest = strip.turns.iter().map(|t| t.b - t.a).max().unwrap_or(1).max(1) as f64;
            let tracks: serde_json::Map<String, Value> = strip
                .turns
                .iter()
                .map(|t| {
                    let f = |ms: i64| (ms - t.a) as f64 / longest;
                    let parts: Vec<Value> =
                        t.rounds.iter().flat_map(|r| &r.parts).map(|p| json!([p.kind, f(p.a), f(p.b)])).collect();
                    (t.index.to_string(), Value::Array(parts))
                })
                .collect();
            v["tracks"] = Value::Object(tracks);
            v["source"] = crate::overview::SOURCE_NOTE.into();
            // 模型写的 under its turn.
            let sums = r.turn_summaries();
            if let Some(turns) = v["turns"].as_array_mut() {
                for t in turns {
                    let n = t["turn"].as_u64().unwrap_or(0) as usize;
                    if let Some(x) = sums.iter().find(|x| x.turn == n) {
                        t["summary"] = json!({"text": x.text, "cites": x.cites});
                    }
                }
            }
            v
        }
        Page::Changes => changes_vm(r),
        Page::Raw => raw_vm(r),
        Page::Convo => Value::Null,
    };
    let (hits, at) = r.hits();
    json!({
        "title": m.title, "harness": if m.harness == "other" { "未识别" } else { m.harness }, "project": m.project, "page": page, "trail": r.trail(),
        "turn": r.current().map(|t| t.index), "turns": m.turns.iter().filter(|t| t.prompt_seq.is_some()).count(),
        "outline": r.outline().iter().map(|o| {
            // A turn's time and its failed rounds, for its bar.
            let t = m.turns.get(o.turn);
            let st = t.and_then(|t| strip.turns.iter().find(|x| x.index == t.index));
            json!({"kind": o.kind, "lead": o.lead, "title": o.title, "sub": o.sub, "tag": o.tag, "flagged": flag(o), "on": o.on, "row": o.row,
                "ms": t.and_then(|t| t.duration_ms), "fails": st.map_or(0, |s| s.rounds.iter().filter(|r| r.failed()).count())})
        }).collect::<Vec<_>>(),
        "rows": rows.len(), "focus": focus, "focus_key": r.focus_key(), "selected": r.selected(),
        "pane": pane, "content": content,
        "meta": reader_meta(r), "header": r.header().map(|(facts, sub)| json!({"facts": facts, "sub": sub})),
        "moments": if r.page == Page::Convo { r.moments() } else { Vec::new() }, "axis": r.axis(),
        "replay": r.replay.as_ref().map(|x| json!({"speed": x.speed, "playing": x.playing, "line": r.replay_line()})),
        "card": r.card().map(|c| json!({"head": c.head, "verdict": c.verdict, "passed": c.passed, "detail": c.detail, "sample": c.sample})),
        "sub": r.subagent_facts(),
        "flags": if r.page == Page::Overview {
            crate::flags::flags(&r.model, &r.traj).iter().map(|f| json!({"title": f.hit.title, "detail": f.hit.detail, "at": f.at, "rule": f.hit.rule})).collect::<Vec<_>>()
        } else { Vec::new() },
        "search": {"on": r.searching, "query": r.query, "hits": hits, "at": at},
        "highlights": m.highlights.len(), "help": r.help,
        "marks": r.trajectory_marks(), "marked": r.marked,
        "note": r.note.as_ref().map(|b| json!({"what": b.what, "draft": b.draft, "had": !b.had.is_empty()})),
        "llm": r.llm_ready(), "ask": r.ask_vm(),
        "summaries": r.summaries_vm().map(|(by, claims)| json!({"by": by, "claims": claims})),
        "codebook": r.codebook().iter().map(|c| json!({"key": c.key, "name": c.name})).collect::<Vec<_>>(),
    })
}

/// "Claude Code · 12月12日 18:02–19:01".
fn reader_meta(r: &ReaderNav) -> String {
    let mut out = vec![crate::sources::label(r.traj.harness).to_string()];
    out.extend(crate::overview::when(&r.traj, r.opts.tz_offset_min));
    out.join(" · ")
}

/// The first `lines` lines of `s`, at most `max` bytes.
fn head_lines(s: &str, lines: usize, max: usize) -> String {
    let end = s.match_indices('\n').nth(lines.saturating_sub(1)).map_or(s.len(), |(i, _)| i);
    cut(&s[..end], max)
}

fn cut(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}
