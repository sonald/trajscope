//! The app shell (03 §12.2): the first open (board Home-first), then the main navigation
//! with the home page (board Home, 05 M2-7) and searching every session (board Sessions,
//! 05 M2-6), and the reader. Started without a file.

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
    /// `TSCOPE_REPORT`: when the process started, and where to write the milliseconds to the
    /// first render of the window.
    pub report: Option<(std::time::Instant, PathBuf)>,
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
        let first = tscope_service::home::is_first_open(&o.data);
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
            found_every: Vec::new(),
            cursor: 0,
            keyed: false,
            reading: None,
            _quit: None,
            reader: None,
            back_to: Screen::Home,
            notice: None,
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
        let Some(config) = self.o.config.clone() else {
            self.notice = Some("不知道把添加的目录记在哪里（没有配置目录）".into());
            cx.notify();
            return;
        };
        match sources::add(&config, dir) {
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
        if self.back_to == Screen::Sessions {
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
        let nav = ReaderNav::new(traj, tscope_service::is_subagent_path(path), self.o.tz_offset_min);
        self.reading = Some((path.to_path_buf(), nav.model.title.clone()));
        let (theme, forced) = (self.o.theme.clone(), self.o.forced_dark);
        let shell = cx.entity().downgrade();
        let reader = cx.new(|cx| {
            let mut r = ReaderView::new(nav, theme, forced, window, cx);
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
        self.back_to = if self.screen == Screen::Sessions { Screen::Sessions } else { Screen::Home };
        self.screen = Screen::Reader;
        self.notice = None;
        cx.notify();
    }

    pub fn reader(&self) -> Option<&Entity<ReaderView>> {
        self.reader.as_ref()
    }

    pub fn press(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match (self.screen, key) {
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
                            // Datasets come in M3.
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .text_color(p.faint)
                                    .child("打开 HuggingFace 数据集（还没做）"),
                            ),
                    ),
            ),
        )
    }

    /// The main navigation on the left (board app shell). 数据集, 统计 and 设置 come in M3.
    fn nav(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let item = |id: &'static str, icon: IconName, name: &'static str, on: bool, ready: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(12.))
                .h(px(40.))
                .px(px(12.))
                .rounded(px(8.))
                .when(on, |d| d.bg(p.sel).font_weight(FontWeight::MEDIUM))
                .text_color(if on {
                    p.ink
                } else if ready {
                    p.muted
                } else {
                    p.faint
                })
                .when(ready && !on, |d| d.cursor_pointer().hover(|s| s.text_color(p.ink)))
                .child(Icon::new(icon).size(px(18.)).text_color(if on { p.ink } else { p.faint }))
                .child(name)
        };
        div()
            .flex_none()
            .w(px(220.))
            .h_full()
            .bg(p.side)
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(12.))
            .py(px(20.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .px(px(12.))
                    .pb(px(20.))
                    .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child("TrajScope"))
                    .child(div().text_size(px(13.)).text_color(p.faint).child("轨迹镜")),
            )
            .child(
                item("nav-home", IconName::LayoutDashboard, "主页", self.screen == Screen::Home, true)
                    .on_click(cx.listener(|this, _, window, cx| this.enter_home(window, cx))),
            )
            .child(
                item("nav-sessions", IconName::Inbox, "会话", self.screen == Screen::Sessions, true)
                    .on_click(cx.listener(|this, _, window, cx| this.enter_sessions(window, cx))),
            )
            .child(item("nav-data", IconName::Folder, "数据集", false, false))
            .child(item("nav-stats", IconName::ChartPie, "统计", false, false))
            .child(div().flex_1())
            .child(item("nav-settings", IconName::Settings, "设置", false, false))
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
            .child(div().flex().flex_col().gap(px(6.)).child(section_label("数据集", p)).child(
                div().py(px(8.)).text_size(px(14.)).text_color(p.faint).child("打开 HuggingFace 数据集（还没做）"),
            ))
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
        if let (Screen::Reader, Some(r)) = (self.screen, &self.reader) {
            return div().size_full().child(r.clone()).into_any_element();
        }
        let p = self.o.theme.palette(self.dark);
        let t = self.o.theme.clone();
        let body = match self.screen {
            Screen::First => self.first_open(p, cx),
            Screen::Sessions => div().flex_1().min_h_0().flex().child(self.nav(p, cx)).child(self.sessions(p, cx)),
            _ => div().flex_1().min_h_0().flex().child(self.nav(p, cx)).child(self.home(p, cx)),
        };
        div()
            .track_focus(&self.focus)
            // On the search page the box has the keys; these are the page's before it sees them.
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.screen == Screen::Sessions
                    && let Some(k) = key_name(&ev.keystroke)
                    && matches!(k.as_str(), "up" | "down" | "escape")
                    && this.press(&k, window, cx)
                {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if let Some(k) = key_name(&ev.keystroke)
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
