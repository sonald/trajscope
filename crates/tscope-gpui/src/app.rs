//! The app shell (03 §12.2): the first open (board Home-first), the home page and the
//! reader. Started without a file. The home page is a stub until 05 M2-7: the latest
//! sessions in the index, each opening the reader.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::home::RecentRow;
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
}

pub struct AppView {
    o: AppOpts,
    dark: bool,
    focus: FocusHandle,
    pub screen: Screen,
    job: Job,
    pub job_state: JobState,
    poll: Option<Task<()>>,
    pub recent: Vec<RecentRow>,
    /// The home page row the keys are on.
    pub cursor: usize,
    reader: Option<Entity<ReaderView>>,
    pub notice: Option<String>,
}

const POLL: Duration = Duration::from_millis(100);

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
        let mut v = AppView {
            o,
            dark,
            focus,
            screen: if first { Screen::First } else { Screen::Home },
            job_state: job.state(),
            job,
            poll: None,
            recent: Vec::new(),
            cursor: 0,
            reader: None,
            notice: None,
        };
        v.load_recent();
        v.watch_job(window, cx);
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
            self.load_recent();
            cx.notify();
        } else if changed {
            self.job_state = st;
            cx.notify();
        }
        finished
    }

    fn load_recent(&mut self) {
        self.recent = tscope_service::home::recent(&self.o.data, 30, self.o.tz_offset_min).unwrap_or_default();
        self.cursor = self.cursor.min(self.recent.len().saturating_sub(1));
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
        self.screen = Screen::Home;
        self.load_recent();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Open a session in the reader; its back key comes back here.
    pub fn open_session(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let (traj, follower) = match tscope_service::follow::Follower::open(path) {
            Ok(x) => x,
            Err(e) => {
                self.notice = Some(format!("读不了 {}：{e}", path.display()));
                cx.notify();
                return;
            }
        };
        let nav = ReaderNav::new(traj, tscope_service::is_subagent_path(path), self.o.tz_offset_min);
        let (theme, forced) = (self.o.theme.clone(), self.o.forced_dark);
        let shell = cx.entity().downgrade();
        let reader = cx.new(|cx| {
            let mut r = ReaderView::new(nav, theme, forced, window, cx);
            r.follow(follower, true, window, cx);
            r.set_on_back(Rc::new(move |window, cx| {
                let _ = shell.update(cx, |v, cx| v.enter_home(window, cx));
            }));
            r
        });
        self.reader = Some(reader);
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
            (Screen::Home, "j" | "down") => self.cursor = (self.cursor + 1).min(self.recent.len().saturating_sub(1)),
            (Screen::Home, "k" | "up") => self.cursor = self.cursor.saturating_sub(1),
            (Screen::Home, "enter") => {
                if let Some(r) = self.recent.get(self.cursor) {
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

    fn home(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let indexing = !self.job_state.finished;
        let done: usize = self.job_state.sources.iter().map(|s| s.done).sum();
        let total: usize = self.job_state.sources.iter().map(|s| s.total).sum();
        let rows: Vec<Stateful<Div>> = self
            .recent
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let path = PathBuf::from(&r.path);
                let on = i == self.cursor;
                let mut meta = vec![r.harness.to_string()];
                if !r.project.is_empty() {
                    meta.push(r.project.clone());
                }
                meta.push(format!("{} 个回合 · {} 步", r.turns, r.steps));
                div()
                    .id(("recent", i))
                    .cursor_pointer()
                    .px(px(14.))
                    .py(px(12.))
                    .rounded(px(8.))
                    .when(on, |d| d.bg(p.sel))
                    .hover(|s| s.bg(p.sel))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx)))
                    .flex()
                    .items_baseline()
                    .gap(px(16.))
                    .child(div().flex_1().min_w_0().truncate().child(r.title.clone()))
                    .child(div().flex_none().text_size(px(t.small)).text_color(p.muted).child(meta.join(" · ")))
                    .when(r.errors > 0, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(t.small))
                                .text_color(p.bad)
                                .child(format!("报错 {}", r.errors)),
                        )
                    })
                    .child(
                        div().flex_none().w(px(96.)).text_size(px(t.small)).text_color(p.faint).child(r.when.clone()),
                    )
            })
            .collect();
        div().flex_1().flex().flex_col().min_h_0().child(self.brand(p)).child(
            div().flex_1().min_h_0().flex().justify_center().child(
                div()
                    .id("home-list")
                    .w_full()
                    .max_w(px(t.body_max + 160.))
                    .px(px(32.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(12.))
                            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("最近的会话"))
                            .when(indexing && total > 0, |d| {
                                d.child(
                                    div()
                                        .text_size(px(t.small))
                                        .text_color(p.faint)
                                        .child(format!("正在建索引 {done} / {total}")),
                                )
                            }),
                    )
                    .when_some(self.notice.clone().or(self.job_state.error.clone()), |d, n| {
                        d.child(div().text_color(p.bad).child(n))
                    })
                    .when(self.recent.is_empty(), |d| {
                        d.child(div().text_color(p.muted).child(if indexing {
                            "索引还没建好，会话会陆续出现。"
                        } else {
                            "还没有会话。可以在第一次打开的页面添加目录。"
                        }))
                    })
                    .child(div().flex().flex_col().children(rows)),
            ),
        )
    }
}

impl Focusable for AppView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let (Screen::Reader, Some(r)) = (self.screen, &self.reader) {
            return div().size_full().child(r.clone()).into_any_element();
        }
        let p = self.o.theme.palette(self.dark);
        let t = self.o.theme.clone();
        let body = match self.screen {
            Screen::First => self.first_open(p, cx),
            _ => self.home(p, cx),
        };
        div()
            .track_focus(&self.focus)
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
