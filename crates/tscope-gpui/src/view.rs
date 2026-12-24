//! The reader window (Read-convo, Read-step, Read-raw). Everything it shows comes from
//! [`ReaderNav`]; keys go straight to [`ReaderNav::key`].

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::detail::CopyItem;
use tscope_service::detail::{OUTPUT_MORE_LINES, RawView};
use tscope_service::follow::{Follower, Poll};
use tscope_service::nav::{Mode, OutlineItem, OutlineKind, Page, ReaderNav, Row, RowKind};
use tscope_service::reader::duration_text;

use gpui_kit::base::input::InputEvent;
use gpui_kit::component::input::{Input, InputState};

use crate::theme::{Palette, Theme};

mod ask;
mod b1;
mod note;

pub struct ReaderView {
    pub nav: ReaderNav,
    /// Every key, with the ones you changed (shared/keys.toml, keys.json).
    pub keymap: Rc<tscope_service::keymap::Keymap>,
    focus: FocusHandle,
    list: ListState,
    rows: Rc<Vec<Row>>,
    theme: Rc<Theme>,
    dark: bool,
    forced_dark: Option<bool>,
    measure: Option<Measure>,
    /// Worked out when the state changes, not on every frame.
    header: Option<(String, Vec<(String, bool)>)>,
    /// The step on the right (design/v4: always open on the conversation).
    detail: Option<Rc<tscope_service::nav::Pane>>,
    /// Clock times over the turn's rounds, and 值得看的地方 with what happened there.
    axis: Rc<Vec<(f32, String)>>,
    moments: Rc<Vec<tscope_service::nav::Moment>>,
    raw: Option<Result<RawView, String>>,
    overview: Option<Rc<tscope_service::overview::Overview>>,
    /// The detector rules' hits, worked out with the 概览 (05 M5-2).
    flags: Rc<Vec<tscope_service::flags::Flag>>,
    /// 改动 page: the diff side by side (else one above the other); None: by the window's width.
    diff_side: Option<bool>,
    /// 原文 page: the list's scroll, and the line it was last scrolled to.
    raw_scroll: UniformListScrollHandle,
    raw_scrolled: Option<u32>,
    /// The session strip (the reader keeps it while the session is the same).
    strip: Option<std::sync::Arc<tscope_service::strip::Strip>>,
    /// A dataset sample's card (05 M3-5).
    card: Option<tscope_service::sample::Card>,
    outline: Rc<Vec<OutlineItem>>,
    /// The 复制 menu's entries while it is open, and what was copied last.
    copy_items: Vec<CopyItem>,
    copied: Option<String>,
    /// Labels on the whole session, for the title bar.
    whole: Vec<String>,
    /// The search box (03 §2.2). An input component, so an input method can type into it.
    search: Entity<InputState>,
    /// How many subagents deep the list shows, and the scroll position of each level above.
    depth: usize,
    scrolls: Vec<ListOffset>,
    /// A message at the top of the window, e.g. a dropped file that could not be read.
    notice: Option<String>,
    /// Files being dragged over the window.
    dragged: Option<ExternalPaths>,
    /// The open file, watched for growth (01 LV-2), and the task that looks at it.
    follower: Option<Follower>,
    poll_task: Option<Task<()>>,
    /// Moves a playing 回放 on by the wall clock (06 M6-11).
    replay_task: Option<Task<()>>,
    /// The list is in tail mode: it stays at the bottom as rows are added.
    tail: bool,
    live: bool,
    /// The model settings and the index folder, when 问这条会话 is set up (05 M5-6).
    llm: Option<(tscope_service::shell::LlmEnv, PathBuf)>,
    /// The ask panel's box (an input component, for input methods).
    ask_input: Entity<InputState>,
    note_input: Entity<InputState>,
    /// Where the back key and the 「‹ 主页」 link go when there is nothing to go back to in
    /// the reader (the app shell sets it; a reader opened on its own has none).
    on_back: Option<BackFn>,
}

/// What going back out of the reader does (set by the app shell).
pub type BackFn = Rc<dyn Fn(&mut Window, &mut App)>;

/// How often the open file is looked at. One `stat` when nothing changed.
const POLL: Duration = Duration::from_millis(250);

/// Frame timing for `scripts/bench.sh` (05 M1-8): time to the first frame, and optionally
/// scroll the conversation by itself and count frames, like `spike/gpui-check`.
pub struct Measure {
    pub started: Instant,
    pub report: PathBuf,
    pub scroll: Option<Duration>,
    /// Reading the file and building the reader, before the window opened.
    pub open: Duration,
    first: Option<Duration>,
    scroll_from: Option<Instant>,
    last: Option<Instant>,
    frames: u32,
    /// Frames drawn while the window was not the active one (a window started over SSH never gets focus).
    inactive: u32,
    worst: Duration,
    over_16: u32,
    over_33: u32,
    /// Process CPU time (all threads) when scrolling started.
    cpu_from: Duration,
}

/// CPU time used by this process so far, user + system, all threads.
fn cpu_time() -> Duration {
    // SAFETY: getrusage fills the struct we pass.
    let ru = unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut ru);
        ru
    };
    let us = |t: libc::timeval| Duration::from_micros(t.tv_sec as u64 * 1_000_000 + t.tv_usec as u64);
    us(ru.ru_utime) + us(ru.ru_stime)
}

impl Measure {
    pub fn new(started: Instant, open: Duration, report: PathBuf, scroll: Option<Duration>) -> Self {
        Measure {
            started,
            report,
            scroll,
            open,
            first: None,
            scroll_from: None,
            last: None,
            frames: 0,
            inactive: 0,
            worst: Duration::ZERO,
            over_16: 0,
            over_33: 0,
            cpu_from: Duration::ZERO,
        }
    }
}

/// GPUI key name → keymap name: printable keys by the character they type (`?`), named keys
/// (`enter`, `escape`) as they are.
pub fn key_name(k: &Keystroke) -> Option<String> {
    let m = &k.modifiers;
    // Ctrl and a letter has a name of its own (ctrl+e: 导出); other chords are the system's.
    if m.control && !(m.alt || m.platform || m.function) && k.key.chars().count() == 1 {
        return Some(format!("ctrl+{}", k.key.to_lowercase()));
    }
    if m.control || m.alt || m.platform || m.function {
        return None;
    }
    if k.key == "tab" && m.shift {
        return Some("shift+tab".into());
    }
    if k.key.chars().count() == 1 {
        // Without the typed character (a keystroke made up, not typed): Shift and a letter is
        // the capital, as the terminal gets it.
        Some(k.key_char.clone().unwrap_or_else(|| if m.shift { k.key.to_uppercase() } else { k.key.clone() }))
    } else {
        Some(k.key.clone())
    }
}

impl ReaderView {
    /// The key pressed as the reader's handlers know it: through the key table, for where the
    /// reader is now. None: a default key you moved elsewhere.
    pub fn key_of(&self, k: &Keystroke) -> Option<String> {
        self.keymap.translate(&self.nav.scopes(), &key_name(k)?)
    }

    pub fn new(
        nav: ReaderNav,
        theme: Rc<Theme>,
        forced_dark: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let rows = Rc::new(nav.rows());
        let list = ListState::new(rows.len(), ListAlignment::Top, px(800.));
        let dark = forced_dark
            .unwrap_or(matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark));
        crate::theme::sync_components(&theme, dark, cx);
        cx.observe_window_appearance(window, |this, window, cx| {
            if this.forced_dark.is_none() {
                this.dark = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
                crate::theme::sync_components(&this.theme, this.dark, cx);
                cx.notify();
            }
        })
        .detach();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("在这条会话里搜索"));
        cx.subscribe_in(&search, window, |this, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                this.nav.set_query(&q);
                this.refresh();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.end_search("enter", window, cx),
            _ => {}
        })
        .detach();
        let ask_input = cx.new(|cx| InputState::new(window, cx).placeholder("问这条会话里的事"));
        cx.subscribe_in(&ask_input, window, |this, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_string();
                this.nav.set_ask_draft(&q);
            }
            InputEvent::PressEnter { .. } => this.submit_ask(window, cx),
            _ => {}
        })
        .detach();
        let note_input = cx.new(|cx| InputState::new(window, cx).placeholder("写点什么；清空再 Enter 就删掉"));
        cx.subscribe_in(&note_input, window, |this, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let text = input.read(cx).value().to_string();
                this.nav.set_note_draft(&text);
            }
            InputEvent::PressEnter { .. } => this.end_note("enter", window, cx),
            _ => {}
        })
        .detach();
        let mut v = ReaderView {
            nav,
            keymap: Rc::new(tscope_service::keymap::Keymap::builtin()),
            focus,
            list,
            rows,
            theme,
            dark,
            forced_dark,
            measure: None,
            header: None,
            detail: None,
            axis: Rc::new(Vec::new()),
            moments: Rc::new(Vec::new()),
            raw: None,
            overview: None,
            flags: Rc::new(Vec::new()),
            diff_side: None,
            raw_scroll: UniformListScrollHandle::new(),
            raw_scrolled: None,
            strip: None,
            card: None,
            outline: Rc::new(Vec::new()),
            copy_items: Vec::new(),
            copied: None,
            whole: Vec::new(),
            search,
            depth: 0,
            scrolls: Vec::new(),
            notice: None,
            dragged: None,
            follower: None,
            poll_task: None,
            replay_task: None,
            tail: false,
            live: false,
            llm: None,
            ask_input,
            note_input,
            on_back: None,
        };
        v.cache();
        v
    }

    /// Watch the open file and show what is appended. A file written to recently is followed
    /// from the start: the latest turn, scrolled to the bottom (01 LV-2).
    pub fn follow(&mut self, f: Follower, follow_now: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.live = f.is_live();
        self.follower = Some(f);
        if self.live && follow_now {
            self.nav.key("end");
            self.refresh();
        }
        self.sync_tail();
        if self.poll_task.is_none() {
            self.poll_task = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(POLL).await;
                    if this.update_in(cx, |v, window, cx| v.poll_file(window, cx)).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    pub fn is_live(&self) -> bool {
        self.live
    }

    /// Put the list in tail mode while the reader follows, and out of it when it stops.
    fn sync_tail(&mut self) {
        if self.nav.following != self.tail {
            self.tail = self.nav.following;
            self.list.set_follow_mode(if self.tail { FollowMode::Tail } else { FollowMode::Normal });
        }
    }

    fn poll_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.follower.as_mut() else { return };
        let polled = f.poll();
        let live = f.is_live();
        match polled {
            Ok(Poll::Grew { delta, subagents }) => {
                if self.tail && !self.list.is_following_tail() {
                    self.nav.following = false;
                }
                self.nav.grow(delta.map(|d| *d), subagents);
                self.refresh();
                self.sync_tail();
                if self.nav.following {
                    self.list.scroll_to_end();
                }
                self.live = live;
                cx.notify();
            }
            Ok(Poll::Reread(t)) => {
                self.nav.replace(*t);
                self.live = live;
                self.sync_tail();
                cx.notify();
            }
            Ok(Poll::Rewritten) => {
                let path = f.path().to_path_buf();
                self.open_path(&path, window, cx);
            }
            // Nothing new, or the file is gone for now: keep what is shown.
            Ok(Poll::Nothing) | Err(_) => {
                if live != self.live {
                    self.live = live;
                    cx.notify();
                }
            }
        }
    }

    pub fn set_measure(&mut self, m: Measure) {
        self.measure = Some(m);
    }

    /// Called at the start of every render while measuring.
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.measure.as_mut() else { return };
        let now = Instant::now();
        if m.first.is_none() {
            m.first = Some(m.started.elapsed());
            if m.scroll.is_none() {
                let report = format!(
                    "first_frame_ms={:.1} open_ms={:.1} rows={}\n",
                    m.first.unwrap().as_secs_f64() * 1e3,
                    m.open.as_secs_f64() * 1e3,
                    self.rows.len()
                );
                std::fs::write(&m.report, report).ok();
                return;
            }
            m.scroll_from = Some(now);
            m.cpu_from = cpu_time();
        }
        let (Some(scroll), Some(from)) = (m.scroll, m.scroll_from) else { return };
        if let Some(last) = m.last {
            let d = now - last;
            m.worst = m.worst.max(d);
            m.over_16 += u32::from(d > Duration::from_micros(16_700));
            m.over_33 += u32::from(d > Duration::from_micros(33_400));
        }
        m.last = Some(now);
        m.frames += 1;
        m.inactive += u32::from(!window.is_window_active());
        if now - from < scroll {
            self.list.scroll_by(px(9.));
            window.request_animation_frame();
        } else {
            let secs = (now - from).as_secs_f64();
            let cpu = (cpu_time() - m.cpu_from).as_secs_f64();
            let report = format!(
                "first_frame_ms={:.1} rows={} frames={} seconds={secs:.2} fps={:.1} worst_frame_ms={:.1} frames_over_16.7ms={} frames_over_33ms={} cpu_ms_per_frame={:.1} cpu_percent={:.0} inactive_frames={}\n",
                m.first.unwrap().as_secs_f64() * 1e3,
                self.rows.len(),
                m.frames,
                m.frames as f64 / secs,
                m.worst.as_secs_f64() * 1e3,
                m.over_16,
                m.over_33,
                cpu * 1e3 / m.frames.max(1) as f64,
                cpu / secs * 100.0,
                m.inactive
            );
            std::fs::write(&m.report, report).ok();
            self.measure = None;
            cx.quit();
        }
    }

    /// The rows on screen, exactly as drawn.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn set_on_back(&mut self, f: BackFn) {
        self.on_back = Some(f);
    }

    pub fn is_dark(&self) -> bool {
        self.dark
    }

    pub fn press(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let used = self.nav.key(key);
        if used {
            self.refresh();
            self.sync_tail();
            self.flush_copy(cx);
            self.pump(cx);
            self.play(cx);
            cx.notify();
        }
        used
    }

    /// While a replay plays, move it on ten times a second by the clock.
    fn play(&mut self, cx: &mut Context<Self>) {
        if !self.nav.replay_playing() || self.replay_task.is_some() {
            return;
        }
        self.replay_task = Some(cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let now = Instant::now();
                let dt = now.duration_since(last).as_millis() as i64;
                last = now;
                let going = this.update(cx, |v, cx| {
                    v.nav.replay_tick(dt);
                    v.refresh();
                    cx.notify();
                    let going = v.nav.replay_playing();
                    if !going {
                        v.replay_task = None;
                    }
                    going
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// Leave the search box with Enter (keep the search, go to the first hit) or Esc (clear it),
    /// and give the keys back to the reader.
    pub fn end_search(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.searching = true;
        self.press(key, cx);
        if key == "escape" {
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
            self.nav.searching = false;
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Search for this text, as if typed into the box, and leave the keys to the reader.
    pub fn set_search(&mut self, q: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_value(q.to_string(), window, cx));
        window.focus(&self.focus, cx);
        self.nav.searching = false;
        self.nav.set_query(q);
        self.refresh();
        cx.notify();
    }

    /// Show event `seq` (a hit found across sessions), with the words searched for marked in
    /// this session too, so n and N go on to the next place. False when no row shows it.
    pub fn go_to(&mut self, seq: u32, query: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.set_search(query, window, cx);
        self.nav.show_page(Page::Convo);
        let shown = self.nav.go_to_seq(seq);
        self.refresh();
        cx.notify();
        shown
    }

    /// Go back to a remembered place: a turn, and the step open in it.
    pub fn go_to_place(&mut self, turn: usize, step: Option<usize>, cx: &mut Context<Self>) {
        self.nav.show_page(Page::Convo);
        self.nav.go_to_place(turn, step);
        self.refresh();
        cx.notify();
    }

    /// `/` was pressed: the search box takes the keys.
    fn start_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.focus(window, cx));
    }

    pub fn search_input(&self) -> &Entity<InputState> {
        &self.search
    }

    /// Put what the 复制 menu picked on the clipboard.
    fn flush_copy(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = self.nav.take_copied() {
            cx.write_to_clipboard(ClipboardItem::new_string(item.text));
            self.copied = Some(format!("已复制：{}", item.label));
        } else if self.nav.selected().is_none() {
            self.copied = None;
        }
    }

    pub fn copied(&self) -> Option<&str> {
        self.copied.as_deref()
    }

    pub fn set_mode(&mut self, m: Mode, cx: &mut Context<Self>) {
        self.nav.set_mode(m);
        cx.notify();
    }

    pub fn toggle_copy_menu(&mut self, cx: &mut Context<Self>) {
        self.nav.toggle_copy_menu();
        self.cache();
        cx.notify();
    }

    pub fn copy(&mut self, i: usize, cx: &mut Context<Self>) {
        self.nav.copy(i);
        self.cache();
        self.flush_copy(cx);
        cx.notify();
    }

    fn refresh(&mut self) {
        let depth = self.nav.depth();
        if depth != self.depth {
            // Entered or left a subagent: another trajectory, so lay the list out afresh, and
            // come back to where the level above was scrolled.
            let rows = self.nav.rows();
            if depth > self.depth {
                self.scrolls.push(self.list.logical_scroll_top());
                self.list.reset(rows.len());
            } else {
                self.list.reset(rows.len());
                if let Some(at) = self.scrolls.pop() {
                    self.list.scroll_to(at);
                }
            }
            self.depth = depth;
            self.rows = Rc::new(rows);
            self.cache();
            return;
        }
        let rows = self.nav.rows();
        // Tell the list only about the rows that changed, so folding one round re-lays out
        // that part and keeps the scroll position and the other rows' measured heights.
        let old = &self.rows;
        let head = rows.iter().zip(old.iter()).take_while(|(a, b)| a == b).count();
        let max_tail = rows.len().min(old.len()) - head;
        let tail = rows.iter().rev().zip(old.iter().rev()).take(max_tail).take_while(|(a, b)| a == b).count();
        if head + tail < old.len().max(rows.len()) {
            self.list.splice(head..old.len() - tail, rows.len() - head - tail);
        }
        let focused = rows.iter().position(|r| r.focused);
        let reveal = self.nav.take_reveal().and_then(|k| rows.iter().position(|r| r.key == k));
        self.rows = Rc::new(rows);
        self.cache();
        if let Some(ix) = reveal.or(focused) {
            self.list.scroll_to_reveal_item(ix);
        }
    }

    /// The turn header, the open step's detail and the raw page, read once per change.
    fn cache(&mut self) {
        self.header = self.nav.header();
        self.detail = self.nav.pane().map(Rc::new);
        self.axis = Rc::new(self.nav.axis());
        self.moments = Rc::new(if self.nav.page == Page::Convo { self.nav.moments() } else { Vec::new() });
        self.outline = Rc::new(self.nav.outline());
        self.copy_items = if self.nav.copy_menu { self.nav.copy_items() } else { Vec::new() };
        self.raw = match self.nav.page {
            Page::Raw => self.nav.raw().map(|r| r.map_err(|e| e.to_string())),
            Page::Convo | Page::Overview | Page::Changes => None,
        };
        self.overview = (self.nav.page == Page::Overview).then(|| Rc::new(self.nav.overview()));
        if self.nav.page == Page::Overview {
            self.flags = Rc::new(tscope_service::flags::flags(&self.nav.model, &self.nav.traj));
        }
        self.card = self.nav.card();
        self.strip = Some(self.nav.strip());
        self.whole = self.nav.trajectory_marks();
    }

    /// Open another session file in this window (a file dropped on it). If it cannot be read,
    /// the current session stays and the window says why.
    pub fn open_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        match Follower::open(path) {
            Ok((traj, follower)) => {
                let tz = self.nav.opts.tz_offset_min;
                let mut nav = ReaderNav::new(traj, tscope_service::is_subagent_path(path), tz);
                nav.carry_labels(&mut self.nav);
                if let Some((env, data)) = &self.llm {
                    env.attach(&mut nav, data);
                }
                self.nav = nav;
                self.pump(cx);
                self.notice = None;
                self.depth = 0;
                self.scrolls.clear();
                let rows = self.nav.rows();
                self.list.reset(rows.len());
                self.rows = Rc::new(rows);
                self.cache();
                self.tail = false;
                self.list.set_follow_mode(FollowMode::Normal);
                self.follow(follower, true, window, cx);
                window.set_window_title(&format!("{} · TrajScope", self.nav.model.title));
            }
            Err(e) => {
                let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into());
                self.notice = Some(format!("打不开 {name}：{e}"));
            }
        }
        cx.notify();
    }

    /// Say something in the reader's notice line.
    pub fn say(&mut self, note: String, cx: &mut Context<Self>) {
        self.notice = Some(note);
        cx.notify();
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Where the conversation list is scrolled to (for tests).
    pub fn scroll_top(&self) -> ListOffset {
        self.list.logical_scroll_top()
    }

    fn click_row(&mut self, key: &str, cx: &mut Context<Self>) {
        self.nav.click(key);
        self.refresh();
        cx.notify();
    }

    pub fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.nav.show_page(page);
        self.refresh();
        cx.notify();
    }

    /// The detail's footer: show another step of this turn.
    pub fn select_step(&mut self, n: usize, cx: &mut Context<Self>) {
        self.nav.select_step(n);
        self.refresh();
        cx.notify();
    }

    /// "展开" under folded output.
    pub fn more_output(&mut self, cx: &mut Context<Self>) {
        self.nav.more_output();
        self.cache();
        cx.notify();
    }

    /// A click on an outline line: a turn, or a subagent, compaction or break inside one.
    pub fn click_outline(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(item) = self.outline.get(i).cloned() else { return };
        let same_turn = item.turn == self.nav.turn;
        let row = self.nav.open_outline(&item);
        self.refresh();
        match row.and_then(|k| self.rows.iter().position(|r| r.key == k)) {
            Some(ix) => self.list.scroll_to_reveal_item(ix),
            None if !same_turn && self.nav.depth() == self.depth => self.list.scroll_to(ListOffset::default()),
            None => {}
        }
        cx.notify();
    }

    pub fn outline_items(&self) -> &[OutlineItem] {
        &self.outline
    }
}

/// Text that turns red from the first `✗` on: only the failure words are red (03 §12.1).
fn failure_text(text: &str, p: Palette) -> Div {
    match text.find('✗') {
        Some(i) => div()
            .flex()
            .gap(px(4.))
            .min_w_0()
            .child(div().truncate().child(text[..i].trim_end().to_string()))
            .child(div().flex_none().text_color(p.bad).child(text[i..].to_string())),
        None => div().truncate().child(text.to_string()),
    }
}

/// The reply drawn as Markdown (01 RDR-3), safely (RDR-8): links are plain text, images are
/// never loaded, and a reply too big for Markdown stays plain text.
fn reply_body(key: &str, text: &str) -> AnyElement {
    match tscope_service::reader::markdown_safe(text) {
        Some(md) => gpui_kit::component::text::TextView::markdown(SharedString::from(format!("reply-{key}")), md)
            .link(|_, _| None)
            .image_source(|_| ImageSource::Custom(std::sync::Arc::new(|_, _| None)))
            .into_any_element(),
        None => div().child(text.to_string()).into_any_element(),
    }
}

/// A label on a step or a turn (design/v4 B1 标注): a small rounded tag, no colour of its own.
/// A note shows as "笔记"; the step's pane holds it whole.
fn chip(mark: &str, p: Palette) -> Div {
    let name = if mark.starts_with("笔记：") { "笔记" } else { mark };
    div()
        .flex_none()
        .px(px(8.))
        .h(px(22.))
        .flex()
        .items_center()
        .rounded(px(11.))
        .bg(p.line)
        .text_size(px(12.5))
        .text_color(p.ink)
        .child(name.to_string())
}

fn kbd(k: &str, p: Palette) -> Div {
    div()
        .px(px(6.))
        .rounded(px(4.))
        .border_1()
        .border_color(p.line2)
        .text_size(px(12.))
        .text_color(p.muted)
        .child(k.to_string())
}

impl ReaderView {
    fn top_bar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.theme;
        let m = &self.nav.model;
        let trail = self.nav.trail();
        // A dataset sample is a finished run's record: no "正在写入" even when its file is new.
        let badge = (self.live && self.nav.card().is_none()).then(|| self.live_badge(p, cx));
        let ask = self.ask_button(p, cx);
        // Inside a subagent (design/v4 B1 states): "‹ 主会话  子代理：… 7 步 · 18 秒 · 没有出错".
        let sub = self.nav.subagent_facts();
        let meta = match &sub {
            Some(facts) => facts.clone(),
            None => [
                Some(tscope_service::sources::label(self.nav.traj.harness).to_string()),
                tscope_service::overview::when(&self.nav.traj, m.tz_offset_min),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        };
        let title = match (&sub, trail.last()) {
            (Some(_), Some(last)) => format!("子代理：{}", last.strip_prefix("子代理 ").unwrap_or(last)),
            _ => m.title.clone(),
        };
        let up = (trail.len() >= 2).then(|| format!("‹ {}", trail[trail.len() - 2]));
        let (count, at) = self.nav.hits();
        let search = div()
            .flex_none()
            .w(px(280.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(Input::new(&self.search).cleanable(true).prefix(div().text_color(p.faint).child("/")))
            .when(!self.nav.query.is_empty(), |d| {
                d.child(div().flex_none().text_size(px(12.5)).text_color(p.muted).child(match (count, at) {
                    (0, _) => "没有找到".to_string(),
                    (c, Some(i)) => format!("第 {i} / {c} 处"),
                    (c, None) => format!("{c} 处"),
                }))
            });
        let tab = |name: &'static str, page: Page| {
            let on = self.nav.page == page;
            div()
                .id(name)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.show_page(page, cx)))
                .h_full()
                .flex()
                .items_center()
                .border_b_2()
                .border_color(if on { p.ink } else { transparent_black() })
                .text_color(if on { p.ink } else { p.muted })
                .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                .child(name.to_string())
        };
        div()
            .flex_none()
            .h(px(t.top_bar))
            .px(px(20.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(p.line)
            .when_some(up, |d, up| {
                d.child(
                    div()
                        .id("up")
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(t.small))
                        .text_color(p.muted)
                        .hover(|s| s.text_color(p.ink))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.press("backspace", cx);
                        }))
                        .child(up),
                )
            })
            .when_some(self.on_back.clone().filter(|_| sub.is_none()), |d, back| {
                d.child(
                    div()
                        .id("home")
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(t.small))
                        .text_color(p.muted)
                        .hover(|s| s.text_color(p.ink))
                        .on_click(move |_, window, cx| back(window, cx))
                        .child("‹ 主页"),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .when(sub.is_none(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(t.small))
                                .text_color(p.faint)
                                .child(m.project.clone().unwrap_or_default()),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink(1.)
                            .min_w_0()
                            .truncate()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().flex_none().text_size(px(13.)).text_color(p.faint).child(meta)),
            )
            .children(badge)
            .children(self.whole.iter().map(|m| {
                // A label on the whole session (design/v4 B1): a dark pill beside the pages.
                let name =
                    if m.starts_with("笔记：") { "整条：有笔记".to_string() } else { format!("整条：{m}") };
                div()
                    .flex_none()
                    .px(px(10.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .rounded(px(12.))
                    .bg(p.ink)
                    .text_color(p.bg)
                    .text_size(px(12.5))
                    .child(name)
            }))
            .children(ask)
            .child(search)
            .child(
                div()
                    .h_full()
                    .flex()
                    .gap(px(28.))
                    .child(tab("概览", Page::Overview))
                    .child(tab("对话", Page::Convo))
                    .child(tab("改动", Page::Changes))
                    .child(tab("原文", Page::Raw)),
            )
    }

    /// The session strip under the title bar (design/v4): every page has it.
    fn strip_row(&self, p: Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        // The session you opened, also inside a subagent (its call's stretch framed).
        let strip = self.nav.top_strip();
        if strip.turns.is_empty() {
            return None;
        }
        let width = crate::strip::track_width(window.viewport_size().width.as_f32());
        let layout = Rc::new(strip.layout(width, self.nav.model.tz_offset_min));
        let playhead = self.nav.replay_moment(1.0).map(|m| layout.x(m.at));
        let view = crate::strip::StripView {
            layout: layout.clone(),
            // The 概览 is the whole session: no turn in ink there.
            focus: self.nav.strip_focus(),
            dim_others: matches!(self.nav.page, Page::Convo | Page::Raw) && self.nav.depth() == 0,
            live: self.live,
            playhead,
            marks: self.nav.strip_marks().into_iter().map(|t| layout.x(t)).collect(),
            frame: self.nav.strip_frame().map(|(a, b)| (layout.x(a), layout.x(b))),
            // Once per session: not again on entering a subagent (the strip stays).
            sweep_id: Some(format!("sweep-{}", self.nav.top_path()).into()),
            timed: strip.timed,
        };
        Some(
            div()
                .id("strip-row")
                .flex_none()
                .pt(px(10.))
                .pb(px(4.))
                .border_b_1()
                .border_color(p.line)
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        // Inside a subagent the strip is the session's: its events are not here.
                        if this.nav.depth() > 0 {
                            return;
                        }
                        if let Some(seq) = crate::strip::hit(&layout, ev.position.x.as_f32()) {
                            this.open_at(seq, cx);
                        }
                    }),
                )
                .child(view.render(p, self.theme.small)),
        )
    }

    /// "● 正在写入", and while not following, how to catch up.
    fn live_badge(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.theme;
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(t.small))
            .text_color(p.muted)
            .child(div().size(px(7.)).rounded_full().bg(p.accent))
            .child(if self.nav.following { "正在写入 · 跟着最新" } else { "正在写入" })
            .when(!self.nav.following, |d| {
                d.child(
                    div()
                        .id("follow")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.press("end", cx);
                        }))
                        .child(kbd("End", p))
                        .child("跟到最新"),
                )
            })
    }

    /// Whether the reader follows the latest turn (for tests).
    pub fn following(&self) -> bool {
        self.nav.following && self.tail
    }

    /// The left pane (design/v4): where to look, listed, then the turns, each with its
    /// rounds to one scale.
    fn outline(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.theme;
        let m = &self.nav.model;
        let strip = self.strip.clone();
        let mut col = div().flex_none().w(px(t.outline)).h_full().bg(p.side).flex().flex_col().overflow_hidden();
        let head =
            |text: String| div().px(px(24.)).pt(px(18.)).pb(px(6.)).text_size(px(13.)).text_color(p.faint).child(text);
        if !self.moments.is_empty() {
            col = col.child(head(format!("值得看的地方 · {}", self.moments.len())));
            let mut list = div().id("outline-flags").flex_none().max_h(px(240.)).overflow_y_scroll().flex().flex_col();
            for (i, h) in self.moments.iter().enumerate() {
                let seq = h.seq;
                list = list.child(
                    div()
                        .id(("flag", i))
                        .mx(px(12.))
                        .px(px(12.))
                        .h(px(44.))
                        .flex_none()
                        .rounded(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .cursor_pointer()
                        .when(h.on, |d| d.bg(p.sel))
                        .hover(|s| s.bg(p.sel))
                        .on_click(cx.listener(move |this, _, _, cx| this.go_seq(seq, cx)))
                        .child(div().flex_none().text_color(p.fail).child(h.label))
                        .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).child(h.text.clone()))
                        .child(div().flex_none().text_size(px(12.5)).text_color(p.faint).child(h.at.clone())),
                );
            }
            col = col.child(list);
        }
        col = col.child(head("回合".into()));
        let longest = strip.as_ref().and_then(|s| s.turns.iter().map(|t| t.b - t.a).max()).unwrap_or(1).max(1);
        let mut turns = div().id("outline-turns").flex_1().min_h_0().overflow_y_scroll().flex().flex_col();
        for (i, it) in self.outline.iter().enumerate() {
            let line = div()
                .id(("outline", i))
                .mx(px(12.))
                .px(px(12.))
                .rounded(px(8.))
                .flex()
                .gap(px(12.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.click_outline(i, cx)));
            turns = turns.child(match it.kind {
                OutlineKind::Turn => {
                    let index = m.turns.get(it.turn).map(|t| t.index);
                    let st = strip.as_ref().and_then(|s| s.turns.iter().find(|x| Some(x.index) == index).cloned());
                    let fails = st.as_ref().map_or(0, |s| s.rounds.iter().filter(|r| r.failed()).count());
                    let dur = m.turns.get(it.turn).and_then(|t| t.duration_ms).map(duration_text);
                    line.py(px(10.))
                        .when(it.on, |d| d.bg(p.sel))
                        .child(
                            div()
                                .flex_none()
                                .w(px(18.))
                                .text_size(px(t.small))
                                .text_color(p.faint)
                                .child(it.lead.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .line_clamp(2)
                                        .when(it.on, |d| d.font_weight(FontWeight::MEDIUM))
                                        .child(it.title.clone()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.))
                                        .text_size(px(12.5))
                                        .text_color(p.faint)
                                        .children(st.map(|st| {
                                            let w = (130.0 * (st.b - st.a) as f32 / longest as f32).max(16.0);
                                            let own = (st.b - st.a).max(1);
                                            div().flex_none().w(px(w)).h(px(6.)).child(mini_strip(st, own, p))
                                        }))
                                        .children(dur)
                                        .when(fails > 0, |d| {
                                            d.child(div().text_color(p.fail).child(format!("✗ {fails}")))
                                        }),
                                ),
                        )
                }
                // Subagents, compactions and breaks hang under their turn, smaller.
                _ => line
                    .py(px(4.))
                    .pl(px(42.))
                    .text_size(px(t.small))
                    .text_color(p.muted)
                    .child(div().flex_none().text_color(p.faint).child(if it.kind == OutlineKind::Subagent {
                        "子代理"
                    } else {
                        "·"
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(if it.sub.is_empty() {
                        it.title.clone()
                    } else {
                        format!("{} · {}", it.title, it.sub)
                    })),
            });
        }
        col.child(turns).child(
            div()
                .px(px(24.))
                .py(px(14.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(p.faint)
                .child(kbd(&self.keymap.hint("reader.help"), p))
                .child("全部快捷键"),
        )
    }

    /// Go to an event in the conversation (a highlight in the left pane).
    pub fn go_seq(&mut self, seq: u32, cx: &mut Context<Self>) {
        self.nav.go_to_seq(seq);
        self.refresh();
        cx.notify();
    }

    fn convo(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = self.theme.clone();
        let rows = self.rows.clone();
        let view = cx.entity().downgrade();
        let header = self.header.clone();
        let axis = self.axis.clone();
        let list = list(self.list.clone(), move |ix, _window, _cx| {
            let r = &rows[ix];
            row_element(r, ix, &t, p, header.clone(), view.clone(), &axis).into_any_element()
        })
        .size_full();
        div().flex_1().min_w_0().h_full().flex().justify_center().child(
            div()
                .w_full()
                .max_w(px(self.theme.body_max))
                .h_full()
                .pl(px(20.))
                .pr(px(40.))
                .flex()
                .flex_col()
                .child(div().flex_1().min_h_0().child(list))
                .children(self.note_band(p)),
        )
    }

    fn detail(&self, p: Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let pane = self.detail.clone()?;
        let t = &self.theme;
        let mono = t.mono.clone();
        let keys = &self.keymap;
        let mut col = div()
            .id("detail")
            .flex_none()
            .w(px(t.detail))
            .h_full()
            .border_l_1()
            .border_color(p.line)
            .bg(p.card)
            .px(px(28.))
            .py(px(24.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .overflow_y_scroll();
        // 第 2 回合 · 第 2 轮 · 第 12 步, then 上一步 / 下一步, and Esc where a step was picked.
        let link = |id: &'static str, label: &'static str, n: Option<usize>, cx: &mut Context<Self>| {
            div()
                .id(id)
                .text_color(if n.is_some() { p.muted } else { p.line2 })
                .when_some(n, |d, n| {
                    d.cursor_pointer()
                        .hover(|d| d.text_color(p.ink))
                        .on_click(cx.listener(move |this, _, _, cx| this.select_step(n, cx)))
                })
                .child(label)
        };
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .text_size(px(t.small))
                .child(div().flex_1().text_color(p.faint).child(pane.head.clone()))
                .child(link("prev-step", "‹ 上一步", pane.prev, cx))
                .child(link("next-step", "下一步 ›", pane.next, cx))
                .when(!pane.preview, |d| d.child(kbd(&keys.hint("reader.close"), p))),
        );
        col = col.child(
            div()
                .flex()
                .items_baseline()
                .gap(px(10.))
                .child(div().flex_none().text_size(px(15.)).text_color(p.muted).child(pane.tag.clone()))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(mono.clone())
                        .text_size(px(17.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(pane.title.clone()),
                ),
        );
        col = col.child(said(&pane.facts, p).text_size(px(t.small)).text_color(p.muted));
        if let Some(note) = &pane.note {
            col = col.child(
                div()
                    .flex()
                    .gap(px(10.))
                    .text_size(px(t.small))
                    .child(div().flex_none().text_color(p.faint).child("笔记"))
                    .child(div().min_w_0().child(note.clone())),
            );
        }
        let detail = pane.detail.as_ref().map_err(|e| e.to_string());
        // 渲染 / 源文本 / 原始写法 (and 解析后 where a string holds JSON) and 复制 ▾ (03 §2.4
        // item 2, §8 C1 C2).
        let mode = self.nav.mode;
        let nested = detail.as_ref().is_ok_and(|d| d.input_parsed.is_some() || d.output_parsed.is_some());
        let seg = |name: &'static str, m: Mode, cx: &mut Context<Self>| {
            let on = mode == m;
            div()
                .id(name)
                .px(px(10.))
                .py(px(3.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(on, |d| d.bg(p.bg).text_color(p.ink))
                .when(!on, |d| d.text_color(p.muted))
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode(m, cx)))
                .child(name)
        };
        let mut bar = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(13.))
            .child(
                div()
                    .flex()
                    .p(px(2.))
                    .rounded(px(8.))
                    .bg(p.code)
                    .child(seg("渲染", Mode::Rendered, cx))
                    .child(seg("源文本", Mode::Source, cx))
                    .child(seg("原始写法", Mode::Literal, cx))
                    .when(nested, |d| d.child(seg("解析后", Mode::Parsed, cx))),
            )
            .child(
                div()
                    .id("copy")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_color(p.muted)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_copy_menu(cx)))
                    .child("复制 ▾")
                    .child(kbd(&keys.hint("reader.copy_menu"), p)),
            );
        if self.nav.copy_menu {
            let mut menu = div()
                .absolute()
                .top(px(34.))
                .right_0()
                .w(px(320.))
                .p(px(8.))
                .bg(p.card)
                .border_1()
                .border_color(p.line2)
                .rounded(px(10.))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(2.));
            for (i, item) in self.copy_items.iter().enumerate() {
                menu = menu.child(
                    div()
                        .id(("copy-item", i))
                        .px(px(10.))
                        .h(px(40.))
                        .items_center()
                        .rounded(px(6.))
                        .when(i == 0, |d| d.bg(p.sel))
                        .flex()
                        .gap(px(10.))
                        .cursor_pointer()
                        .hover(|d| d.bg(p.sel))
                        .on_click(cx.listener(move |this, _, _, cx| this.copy(i, cx)))
                        .child(kbd(&(i + 1).to_string(), p))
                        .child(item.label.clone()),
                );
            }
            if self.copy_items.is_empty() {
                menu = menu.child(div().px(px(10.)).py(px(6.)).text_color(p.faint).child("这一步没有可以复制的内容"));
            } else {
                menu = menu.child(
                    div()
                        .px(px(10.))
                        .pt(px(6.))
                        .pb(px(2.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(p.faint)
                        .child("按数字复制 ·")
                        .child(kbd(&keys.hint("reader.copy.close"), p))
                        .child("关掉"),
                );
            }
            // Drawn after everything else, so the code blocks below do not cover it.
            bar = bar.child(deferred(menu).with_priority(1));
        }
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .text_size(px(t.small))
                .text_color(p.faint)
                .child(format!("输出 · {} 行", pane.lines))
                .child(div().flex_1())
                .child(bar),
        );
        if let Some(c) = &self.copied {
            col = col.child(div().text_size(px(12.)).text_color(p.faint).child(c.clone()));
        }
        match detail {
            Ok(d) => {
                let code = |s: String| {
                    div()
                        .bg(p.code)
                        .rounded(px(10.))
                        .px(px(16.))
                        .py(px(14.))
                        .font_family(mono.clone())
                        .text_size(px(13.))
                        .child(s)
                };
                // Long literals are cut on screen; 复制 still gives the whole value.
                let cut = |s: &str| -> String {
                    const MAX: usize = 6000;
                    if s.len() <= MAX {
                        return s.to_string();
                    }
                    let mut end = MAX;
                    while !s.is_char_boundary(end) {
                        end -= 1;
                    }
                    format!("{}…\n（后面还有 {} 字节，用复制拿全部）", &s[..end], s.len() - end)
                };
                // The command is the title already; other inputs show here.
                if mode != Mode::Rendered || d.command.is_none() {
                    match mode {
                        Mode::Rendered => {
                            if !d.input.is_empty() {
                                col = col.child(code(d.input.lines().take(30).collect::<Vec<_>>().join("\n")));
                            }
                        }
                        Mode::Source => {
                            if !d.input.is_empty() {
                                col = col.child(code(d.input.lines().take(200).collect::<Vec<_>>().join("\n")));
                            }
                        }
                        Mode::Literal => {
                            col = col.child(code(cut(&d.input_literal)));
                            if !d.output_literal.is_empty() {
                                col = col.child(code(cut(&d.output_literal)));
                            }
                        }
                        Mode::Parsed => {
                            if !nested {
                                col = col.child(
                                    div()
                                        .text_size(px(t.small))
                                        .text_color(p.faint)
                                        .child("这一步没有写成字符串的 JSON"),
                                );
                            }
                            let input = d.input_parsed.clone().unwrap_or_else(|| d.input.clone());
                            if !input.is_empty() {
                                col = col.child(code(cut(&input)));
                            }
                            if let Some(o) = &d.output_parsed {
                                col = col.child(code(cut(o)));
                            }
                        }
                    }
                }
                let output_shown = mode == Mode::Parsed && d.output_parsed.is_some();
                if mode != Mode::Literal && !output_shown && !d.output_head.is_empty() {
                    // Line by line: the ones that say what failed in red.
                    let mut out = div()
                        .bg(p.code)
                        .rounded(px(10.))
                        .py(px(12.))
                        .font_family(mono.clone())
                        .text_size(px(13.))
                        .flex()
                        .flex_col();
                    for (i, l) in d.output_head.lines().take(400).enumerate() {
                        let bad = pane.bad.contains(&i);
                        out = out.child(
                            div()
                                .px(px(16.))
                                .min_h(px(19.))
                                .when(bad, |d| d.bg(p.bad_soft).text_color(p.bad))
                                .child(l.to_string()),
                        );
                    }
                    if d.output_hidden_lines > 0 {
                        out = out
                            .child(
                                div()
                                    .id("more-output")
                                    .mx(px(16.))
                                    .my(px(6.))
                                    .font_family(t.sans.clone())
                                    .text_color(p.accent)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.more_output(cx)))
                                    .child(if d.output_hidden_lines > OUTPUT_MORE_LINES {
                                        format!(
                                            "中间 {} 行已折叠 · 再显示 {OUTPUT_MORE_LINES} 行",
                                            d.output_hidden_lines
                                        )
                                    } else {
                                        format!("中间 {} 行已折叠 · 展开", d.output_hidden_lines)
                                    }),
                            )
                            .child(div().px(px(16.)).child(d.output_tail.clone()));
                    }
                    col = col.child(out);
                }
                // 失败前最后一次改这里.
                if let Some(e) = &pane.last_edit {
                    let path = e.path.clone();
                    col = col.child(
                        div()
                            .mt(px(6.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(t.small))
                            .text_color(p.faint)
                            .child(format!("失败前最后一次改这里 · 第 {} 步 ·", e.step))
                            .child(div().font_family(mono.clone()).text_color(p.muted).child(e.path.clone()))
                            .child(format!("+{} −{}", e.added, e.removed))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id("to-changes")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .cursor_pointer()
                                    .hover(|d| d.text_color(p.ink))
                                    .on_click(cx.listener(move |this, _, _, cx| this.show_file(&path, cx)))
                                    .child("去改动页")
                                    .child(kbd(&keys.hint("reader.show_changes"), p)),
                            ),
                    );
                    let mut diff = div()
                        .bg(p.code)
                        .rounded(px(10.))
                        .py(px(10.))
                        .font_family(mono.clone())
                        .text_size(px(13.))
                        .flex()
                        .flex_col();
                    for (mark, n, text) in &e.lines {
                        use tscope_service::changes::Mark;
                        let (sign, bg) = match mark {
                            Mark::Added => ("+", Some(p.add_bg)),
                            Mark::Removed => ("−", Some(p.del_bg)),
                            Mark::Same => (" ", None),
                        };
                        diff = diff.child(
                            div()
                                .flex()
                                .gap(px(10.))
                                .px(px(16.))
                                .when_some(bg, |d, bg| d.bg(bg))
                                .when(*mark == Mark::Removed, |d| d.text_color(p.faint))
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(30.))
                                        .flex()
                                        .justify_end()
                                        .text_color(p.faint)
                                        .child(n.map(|n| n.to_string()).unwrap_or_default()),
                                )
                                .child(div().flex_none().w(px(12.)).text_color(p.faint).child(sign))
                                .child(div().min_w_0().truncate().child(text.clone())),
                        );
                    }
                    col = col.child(diff);
                }
                let file = std::path::Path::new(&self.nav.traj.path)
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_default();
                col = col.child(
                    div()
                        .mt(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(t.small))
                        .text_color(p.faint)
                        .child(format!("原文 · {file} 第 {} 行", d.call.line))
                        .child(kbd(&keys.hint("reader.open_raw"), p))
                        .child("打开"),
                );
            }
            Err(e) if e.is_empty() => {}
            Err(e) => col = col.child(div().text_color(p.bad).child(format!("读不了这一步：{e}"))),
        }
        Some(col)
    }

    /// From the 概览: show this row in the conversation.
    pub fn open_at(&mut self, seq: u32, cx: &mut Context<Self>) {
        self.nav.open_at(seq);
        self.refresh();
        cx.notify();
    }

    /// A file row of the 概览: that file on the 改动 page.
    pub fn show_file(&mut self, path: &str, cx: &mut Context<Self>) {
        self.nav.show_file(path);
        self.refresh();
        cx.notify();
    }

    pub fn pick_file(&mut self, i: usize, cx: &mut Context<Self>) {
        self.nav.pick_file(i);
        self.refresh();
        cx.notify();
    }

    /// The 概览 page (board Read-overview).
    fn overview_page(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = &self.theme;
        let main = div().id("overview").flex_1().min_w_0().h_full().overflow_y_scroll();
        let Some(o) = self.overview.clone() else { return main };
        let strip = self.strip.clone();
        let head = |title: &'static str, note: String| {
            div()
                .flex()
                .items_baseline()
                .gap(px(12.))
                .pb(px(10.))
                .border_b_1()
                .border_color(p.line)
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_size(px(13.)).text_color(p.faint).child(note))
        };
        let right = |text: String| div().flex_none().text_size(px(13.)).text_color(p.faint).child(text);

        // The sentence and the four numbers.
        let numbers = o.numbers.iter().map(|n| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(4.))
                        .text_size(px(30.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(n.value.clone())
                        .when(!n.light.is_empty(), |d| d.child(div().text_color(p.faint).child(n.light.clone()))),
                )
                .child(div().text_size(px(13.)).text_color(p.muted).child(n.sub.clone()))
        });
        let top = div()
            .flex()
            .items_start()
            .gap(px(40.))
            .pb(px(28.))
            .border_b_1()
            .border_color(p.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(24.))
                            .line_height(relative(1.45))
                            .font_weight(FontWeight::MEDIUM)
                            .child(o.result.clone()),
                    )
                    .child(div().text_size(px(13.)).text_color(p.faint).child(tscope_service::overview::SOURCE_NOTE)),
            )
            .child(div().flex_none().flex().gap(px(56.)).children(numbers));

        // Every turn: what you asked, what came of it, its rounds to one scale.
        let longest = strip.as_ref().and_then(|s| s.turns.iter().map(|t| t.b - t.a).max()).unwrap_or(1).max(1);
        // 模型写的 goes under its turn (design/v4 b3-states); turns without one take no room.
        let sums = self.nav.turn_summaries();
        let turn_rows: Vec<Stateful<Div>> = o
            .turns
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let st = strip.as_ref().and_then(|s| s.turns.iter().find(|x| x.index == r.turn).cloned());
                let seq = r.seq;
                let sum = sums.iter().find(|x| x.turn == r.turn).map(|x| {
                    div()
                        .pl(px(40.))
                        .pb(px(12.))
                        .flex()
                        .gap(px(8.))
                        .text_size(px(13.5))
                        .text_color(p.muted)
                        .child(div().flex_none().text_color(p.faint).child("模型写的 ·"))
                        .child(div().min_w_0().child(format!("{}{}", x.text, x.cites)))
                });
                div()
                    .id(("turn-row", i))
                    .flex()
                    .flex_col()
                    .border_b_1()
                    .border_color(p.line)
                    .when_some(seq, |d, seq| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(p.sel))
                            .on_click(cx.listener(move |this, _, _, cx| this.open_at(seq, cx)))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(18.))
                            .min_h(px(84.))
                            .py(px(10.))
                            .child(div().flex_none().w(px(22.)).text_color(p.muted).child(r.turn.to_string()))
                            .child(
                                // Narrower when the panel on the right is open; the rest stays in place.
                                div()
                                    .flex_shrink(1.)
                                    .min_w(px(160.))
                                    .w(px(500.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(div().truncate().text_size(px(16.)).child(r.title.clone()))
                                    .child(
                                        div()
                                            .flex()
                                            .text_size(px(13.))
                                            .when(!r.tag.is_empty(), |d| {
                                                d.child(div().text_color(p.fail).child(r.tag.clone()))
                                            })
                                            .child(div().text_color(p.muted).child(if r.tag.is_empty() {
                                                r.outcome.clone()
                                            } else {
                                                format!("，{}", r.outcome)
                                            })),
                                    ),
                            )
                            .child(
                                div().flex_1().min_w_0().h(px(16.)).children(st.map(|st| mini_strip(st, longest, p))),
                            )
                            .child(right(r.size.clone()).flex_none().w(px(130.)).flex().justify_end()),
                    )
                    .children(sum)
            })
            .collect();
        // With the model on, how to ask for the summaries sits on the heading's right.
        let llm = self.nav.llm_ready();
        let turns_head = head(
            "每个回合做了什么",
            if llm {
                "回合摘要放在这一行下面；没生成的不占地方".into()
            } else {
                "一段是一轮（看 → 改 → 验证），宽度是用时；蓝 = 模型，青 = 工具，红 = 没通过".into()
            },
        )
        .when(llm, |d| {
            d.child(div().flex_1()).child(
                div()
                    .id("ask-summaries")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .hover(|s| s.text_color(p.ink))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.press("s", cx);
                    }))
                    .child("让模型写摘要")
                    .child(kbd("s", p)),
            )
        });

        // Files, two to a row: a bar of lines added (dark) and removed (light).
        let most = o.files.iter().map(|f| file_lines(&f.change)).map(|(a, r)| a + r).max().unwrap_or(1).max(1);
        let file_cell = |i: usize, f: &tscope_service::overview::FileRow| {
            let (a, r) = file_lines(&f.change);
            let path = f.path.clone();
            let bar_w = 150.0;
            div()
                .id(("file", i))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(14.))
                .h(px(44.))
                .cursor_pointer()
                .hover(|s| s.bg(p.sel))
                .on_click(cx.listener(move |this, _, _, cx| this.show_file(&path, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(t.mono.clone())
                        .text_size(px(14.5))
                        .child(f.path.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(bar_w))
                        .h(px(6.))
                        .flex()
                        .child(div().h_full().w(px(bar_w * a as f32 / most as f32)).bg(p.add_bar).rounded_l(px(2.)))
                        .child(div().h_full().w(px(bar_w * r as f32 / most as f32)).bg(p.del_bar).rounded_r(px(2.))),
                )
                .child(right(f.change.clone()).w(px(84.)).flex().justify_end())
        };
        let mut files = div().flex().flex_col();
        for (k, pair) in o.files.chunks(2).enumerate() {
            let mut row = div().flex().gap(px(56.));
            for (j, f) in pair.iter().enumerate() {
                row = row.child(file_cell(k * 2 + j, f));
            }
            if pair.len() == 1 {
                row = row.child(div().flex_1());
            }
            files = files.child(row);
        }

        let left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(40.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(turns_head)
                    .when(turn_rows.is_empty(), |d| d.child(div().py(px(12.)).text_color(p.faint).child("没有回合")))
                    .children(turn_rows),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(head("改了哪些文件", "深色是加的行，浅色是删的行".into()))
                    .when(o.files.is_empty(), |d| {
                        d.child(div().py(px(12.)).text_color(p.faint).child("没有编辑文件的调用"))
                    })
                    .child(files),
            );

        // Where to look, the rules' findings, the model's summaries, where the time went.
        let moments: Vec<Stateful<Div>> = o
            .moments
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let seq = m.seq;
                div()
                    .id(("moment", i))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .h(px(44.))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.sel))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_at(seq, cx)))
                    .child(div().flex_none().text_color(if m.minor { p.faint } else { p.fail }).child(m.label.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(if m.minor { p.faint } else { p.ink })
                            .child(m.detail.clone()),
                    )
                    .child(right(m.at.clone()))
            })
            .collect();
        let flags: Vec<Stateful<Div>> = self
            .flags
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let seq = f.seq;
                let detail = if f.hit.detail.is_empty() {
                    f.hit.title.to_string()
                } else {
                    format!("{}：{}", f.hit.title, f.hit.detail)
                };
                div()
                    .id(("flag", i))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .h(px(44.))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.sel))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_at(seq, cx)))
                    .child(div().flex_1().min_w_0().truncate().child(detail))
                    .child(right(f.at.clone()))
            })
            .collect();
        let total = o.time_total_ms.max(1);
        let mut shares: Vec<&tscope_service::overview::TimeShare> = o.time.iter().collect();
        shares.sort_by_key(|s| time_order(s.label));
        let bar =
            div().h(px(16.)).w_full().flex().gap(px(2.)).children(shares.iter().map(|s| {
                div().h_full().w(relative(s.ms as f32 / total as f32)).rounded(px(3.)).bg(time_bg(s.label, p))
            }));
        let legend = shares.iter().map(|s| {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(44.))
                .child(div().flex_none().size(px(12.)).rounded(px(3.)).bg(time_bg(s.label, p)))
                .child(div().flex_1().child(s.label))
                .child(right(duration_text(s.ms)))
                .child(right(format!("{}%", s.ms * 100 / total)).w(px(50.)).flex().justify_end())
        });
        let right_col = div()
            .flex_none()
            .w(px(560.))
            .flex()
            .flex_col()
            .gap(px(40.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(head("值得看的地方", "n / p 逐个跳".into()))
                    .when(moments.is_empty(), |d| d.child(div().py(px(12.)).text_color(p.faint).child("没有")))
                    .children(moments),
            )
            .when(!flags.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(head("规则检测到的", "只说看到了什么，要你看证据".into()))
                        .children(flags),
                )
            })
            .children(self.summaries_section(p, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(head("时间花在哪", format!("共 {}", duration_text(o.time_total_ms))))
                    .when(shares.is_empty(), |d| d.child(div().text_color(p.faint).child("记录里没有时间")))
                    .when(!shares.is_empty(), |d| d.child(bar).child(div().flex().flex_col().children(legend))),
            );
        main.child(
            div()
                .w_full()
                .px(px(40.))
                .pt(px(32.))
                .pb(px(48.))
                .flex()
                .flex_col()
                .gap(px(32.))
                .child(top)
                .child(div().flex().items_start().gap(px(64.)).child(left).child(right_col)),
        )
    }

    fn help(&self, p: Palette) -> Div {
        // The 快捷键 card (design/v4 B1): 移动 and 看 side by side, then 记 and 回放; every key
        // from the key table (shared/keys.toml with your keys.json), your label keys from your
        // label table.
        let t = &self.theme;
        let groups = self.nav.help(&self.keymap);
        let group =
            |(name, rows): &(&'static str, Vec<(String, String)>)| {
                let mut g =
                    div().flex().flex_col().flex_1().min_w_0().child(
                        div().h(px(28.)).flex().items_end().text_size(px(t.small)).text_color(p.faint).child(*name),
                    );
                for (k, what) in rows {
                    g = g.child(
                        div()
                            .h(px(36.))
                            .flex()
                            .items_center()
                            .child(div().w(px(110.)).flex_none().font_family(t.mono.clone()).child(k.clone()))
                            .child(div().min_w_0().truncate().child(what.clone())),
                    );
                }
                g
            };
        let close = format!("{} 或 {} 关掉", self.keymap.hint("reader.help"), self.keymap.hint("reader.close"));
        let mut card = div()
            .w(px(920.))
            .bg(p.card)
            .rounded(px(12.))
            .border_1()
            .border_color(p.line)
            .shadow_lg()
            .px(px(32.))
            .py(px(24.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().flex_1().text_size(px(17.)).font_weight(FontWeight::MEDIUM).child("快捷键"))
                    .child(div().text_size(px(t.small)).text_color(p.muted).child(close)),
            );
        for pair in groups.chunks(2) {
            let mut row = div().flex().gap(px(48.));
            for g in pair {
                row = row.child(group(g));
            }
            card = card.child(row);
        }
        div().absolute().inset_0().flex().items_center().justify_center().child(card)
    }
}

fn row_element(
    r: &Row,
    ix: usize,
    t: &Theme,
    p: Palette,
    header: Option<(String, Vec<(String, bool)>)>,
    view: WeakEntity<ReaderView>,
    axis: &[(f32, String)],
) -> Stateful<Div> {
    // 20 px of gutter on the left of every row hold the search mark; the list clips anything
    // drawn outside it.
    let indent = px(20. + 30. * r.depth as f32);
    let key = r.key.clone();
    let clickable = r.focusable;
    let base = div()
        .w_full()
        .pl(indent)
        .when(r.focused && !matches!(r.kind, RowKind::Step | RowKind::Reads), |d| d.border_l_2().border_color(p.accent))
        .when(clickable, |d| {
            d.cursor_pointer().on_mouse_down(MouseButton::Left, move |_, _, cx| {
                view.update(cx, |v, cx| v.click_row(&key, cx)).ok();
            })
        });
    match r.kind {
        RowKind::Prompt => {
            let (facts, sub) = header.unwrap_or_default();
            base.pt(px(36.))
                .pb(px(16.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(div().text_size(px(t.small)).text_color(p.faint).child(facts))
                .children(
                    (!r.marks.is_empty())
                        .then(|| div().flex().gap(px(6.)).children(r.marks.iter().map(|m| chip(m, p)))),
                )
                .child(
                    div()
                        .text_size(px(t.title))
                        .line_height(relative(1.5))
                        .font_weight(FontWeight::MEDIUM)
                        .child(r.title.lines().take(12).collect::<Vec<_>>().join("\n")),
                )
                .child(said(&sub, p).text_color(p.muted))
                // Clock times over the rounds' tracks.
                .when(axis.len() > 1, |d| {
                    let mut scale = div().flex_none().w(px(TRACK_W)).h(px(18.)).relative();
                    for (f, text) in axis {
                        let x = f * TRACK_W;
                        scale = scale.child(
                            div()
                                .absolute()
                                .top_0()
                                .left(px(x - 20.))
                                .w(px(40.))
                                .flex()
                                .justify_center()
                                .text_size(px(12.5))
                                .text_color(p.faint)
                                .child(text.clone()),
                        );
                    }
                    d.child(
                        div()
                            .mt(px(10.))
                            .flex()
                            .justify_end()
                            .gap(px(14.))
                            .child(scale)
                            .child(div().flex_none().w(px(RIGHT_W))),
                    )
                })
        }
        RowKind::Round => base
            .h(px(52.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .items_center()
            .gap(px(14.))
            .child(div().flex_none().w(px(52.)).text_size(px(14.)).text_color(p.faint).child(r.lead.clone()))
            .child(failure_text(&r.title, p).flex_1().when(r.open == Some(true), |d| d.font_weight(FontWeight::MEDIUM)))
            .children(r.track.as_ref().map(|tr| row_track(tr, true, p)))
            .child(
                div()
                    .flex_none()
                    .w(px(RIGHT_W))
                    .flex()
                    .justify_end()
                    .text_size(px(13.))
                    .text_color(p.faint)
                    .child(r.right.clone()),
            ),
        RowKind::Segment => base
            .py(px(9.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(div().flex_none().w(px(64.)).text_size(px(14.)).text_color(p.muted).child(r.tag.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(10.))
                    .text_size(px(14.5))
                    .child(div().flex_none().child(r.title.clone()))
                    .child(failure_text(&r.fact, p).text_color(if r.failed { p.bad } else { p.muted })),
            )
            .children(r.track.as_ref().map(|tr| row_track(tr, false, p)))
            .child(
                div()
                    .flex_none()
                    .w(px(RIGHT_W))
                    .flex()
                    .justify_end()
                    .text_size(px(13.))
                    .text_color(p.faint)
                    .child(r.right.clone()),
            ),
        // The selection background and focus bar start at the indent, inside the row.
        RowKind::Step | RowKind::Reads => base.child(
            div()
                .py(px(7.))
                .px(px(8.))
                .rounded(px(6.))
                .when(r.selected, |d| d.bg(p.sel))
                .when(r.focused, |d| d.border_l_2().border_color(p.accent))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().flex_none().w(px(36.)).text_size(px(13.)).text_color(p.faint).child(r.lead.clone()))
                .child(div().flex_none().w(px(44.)).text_size(px(13.)).text_color(p.muted).child(r.tag.clone()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .gap(px(10.))
                        .text_size(px(14.5))
                        .child(
                            div()
                                .flex_shrink(1.)
                                .min_w_0()
                                .truncate()
                                .when(r.mono, |d| d.font_family(t.mono.clone()).text_size(px(14.)))
                                .child(r.title.clone()),
                        )
                        .children(r.detail.clone().map(|d| {
                            div()
                                .flex_shrink(1.)
                                .min_w_0()
                                .truncate()
                                .font_family(t.mono.clone())
                                .text_size(px(13.))
                                .text_color(p.faint)
                                .child(d)
                        })),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(if r.failed { p.bad } else { p.muted })
                        .child(r.fact.clone()),
                )
                .children(r.marks.iter().map(|m| chip(m, p)))
                .children(r.track.as_ref().map(|tr| row_track(tr, false, p)))
                .child(
                    div()
                        .flex_none()
                        .w(px(RIGHT_W - 8.))
                        .flex()
                        .justify_end()
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child(r.right.clone()),
                ),
        ),
        RowKind::Text => base
            .py(px(6.))
            .pl(indent + px(78.))
            .text_size(px(14.5))
            .text_color(p.muted)
            .child(r.title.lines().take(8).collect::<Vec<_>>().join("\n")),
        RowKind::Reply => base
            .mt(px(12.))
            .pt(px(20.))
            .pb(px(40.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_size(px(t.small)).text_color(p.faint).child("回复"))
            .child(reply_body(&r.key, &r.title)),
        RowKind::Thinking => note_row(base, r, t, p),
        // 回头重来 (design/v4 B1 states): a card; its Enter shows the route that was left.
        RowKind::Note if r.tag == "分支" && r.title.starts_with("回头重来") => {
            let mut lines = r.title.lines();
            let head = lines.next().unwrap_or_default().to_string();
            let route = lines.next().unwrap_or_default().to_string();
            let first = lines.next().unwrap_or_default().to_string();
            base.py(px(10.)).pr(px(24.)).child(
                div()
                    .rounded(px(8.))
                    .bg(p.side)
                    .when(r.focused, |d| d.border_1().border_color(p.ink))
                    .px(px(18.))
                    .py(px(14.))
                    .flex()
                    .gap(px(12.))
                    .child(div().flex_none().text_size(px(16.)).text_color(p.ink).child("↶"))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(head))
                            .child(div().text_size(px(13.5)).text_color(p.muted).child(route))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(px(13.))
                                    .child(div().font_weight(FontWeight::MEDIUM).child("看那条路线"))
                                    .child(kbd("Enter", p))
                                    .child(div().ml(px(10.)).min_w_0().truncate().text_color(p.faint).child(first)),
                            ),
                    ),
            )
        }
        RowKind::Note => note_row(base, r, t, p),
    }
    .when(r.hit, |d| {
        d.relative().child(
            div()
                .absolute()
                .left(indent - px(13.))
                .top_0()
                .h_full()
                .flex()
                .items_center()
                .child(div().size(px(6.)).rounded_full().bg(p.accent)),
        )
    })
    .id(("row", ix))
}

/// A row that is not the body (design/v4 b3-states, B1 欠的): a small tag, the line, as tall as
/// what the model said; on the right what Enter opens.
fn note_row(base: Div, r: &Row, t: &Theme, p: Palette) -> Div {
    base.py(px(5.)).pr(px(24.)).child(
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .min_h(px(32.))
            .px(px(8.))
            .rounded(px(6.))
            .when(r.focused, |d| d.bg(p.sel))
            .child(
                div()
                    .flex_none()
                    .w(px(52.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .bg(p.side)
                    .text_size(px(13.))
                    .text_color(if r.failed { p.bad } else { p.muted })
                    .child(r.tag.clone()),
            )
            // A route (分支) says what was left; it wraps rather than being cut, up to three
            // lines (a pi branch can quote a long first message).
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.5))
                    .when(r.mono, |d| d.font_family(t.mono.clone()).text_size(px(14.)))
                    .when(r.tag == "分支", |d| d.line_clamp(3))
                    .when(r.tag != "分支", |d| d.truncate())
                    .child(r.title.clone()),
            )
            .when(!r.right.is_empty(), |d| {
                d.child(div().flex_none().text_size(px(13.)).text_color(p.faint).child(r.right.clone()))
            }),
    )
}

impl Focusable for ReaderView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ReaderView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick(window, cx);
        // Scrolled up while following: stop following (01 LV-2); End starts again.
        if self.tail && !self.list.is_following_tail() {
            self.nav.following = false;
            self.sync_tail();
        }
        // The search was dropped (a subagent entered or left, another file opened): empty the box
        // too, unless it is being typed in.
        if self.nav.query.is_empty() {
            let (stale, typing) = {
                let s = self.search.read(cx);
                (!s.value().is_empty(), s.focus_handle(cx).is_focused(window))
            };
            if stale && !typing {
                self.search.update(cx, |s, cx| s.clean(window, cx));
            }
        }
        let p = self.theme.palette(self.dark);
        let t = self.theme.clone();
        // 问这条会话 takes the right side, where a step's detail goes (board Ask-answer).
        let mut panel = self.ask_panel(p, cx);
        let mut body = match self.nav.page {
            Page::Convo => {
                // Narrower than about 1600 px the left pane goes; the strip picks turns then.
                let wide = window.viewport_size().width.as_f32() >= 1600.;
                let mut b = div()
                    .flex_1()
                    .flex()
                    .min_h_0()
                    .when(wide, |d| d.child(self.outline(p, cx)))
                    // While the panel asks, the conversation is faint but still moves.
                    .child(self.convo(p, cx).when(panel.is_some(), |d| d.opacity(0.45)));
                if let Some(a) = panel.take() {
                    b = b.child(a);
                } else if let Some(d) = self.detail(p, cx) {
                    b = b.child(d);
                }
                b
            }
            Page::Raw => self.raw_page(p, window, cx),
            Page::Overview => div().flex_1().flex().min_h_0().child(self.overview_page(p, cx)),
            Page::Changes => self.changes_page(p, window, cx),
        };
        if let Some(a) = panel {
            body = body.child(a);
        }
        crate::drop::drop_target(
            div(),
            cx,
            |v| &mut v.dragged,
            |v, paths, window, cx| {
                if let Some(path) = paths.paths().first() {
                    v.open_path(&path.clone(), window, cx);
                }
            },
        )
        .id("reader")
        .key_context("Reader")
        .track_focus(&self.focus)
        // While the search box has focus, Esc is the reader's (clear the search) before the
        // box sees it; every other key goes to the box, so typing j or n types j or n.
        .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            // Whether the box has the keys is where focus is (a click can move it too).
            this.nav.searching = this.search.read(cx).focus_handle(cx).is_focused(window);
            if this.nav.searching && this.key_of(&ev.keystroke).as_deref() == Some("escape") {
                this.end_search("escape", window, cx);
                cx.stop_propagation();
            }
            // The note box: Esc drops the edit.
            if this.note_focused(window, cx) && this.key_of(&ev.keystroke).as_deref() == Some("escape") {
                this.end_note("escape", window, cx);
                cx.stop_propagation();
            }
            // The ask box likewise: Esc closes the panel, the rest is typed.
            if this.ask_focused(window, cx) && this.key_of(&ev.keystroke).as_deref() == Some("escape") {
                this.close_ask(window, cx);
                cx.stop_propagation();
            }
        }))
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            if this.nav.searching || this.ask_focused(window, cx) || this.note_focused(window, cx) {
                return;
            }
            if let Some(k) = this.key_of(&ev.keystroke)
                && this.nav.is_back_key(&k)
                && !this.nav.can_go_back()
                && this.nav.depth() == 0
                && let Some(back) = this.on_back.clone()
            {
                cx.stop_propagation();
                back(window, cx);
                return;
            }
            if let Some(k) = this.key_of(&ev.keystroke)
                && this.press(&k, cx)
            {
                cx.stop_propagation();
                if this.nav.searching {
                    this.start_search(window, cx);
                }
                if this.nav.ask_typing() {
                    this.start_ask(window, cx);
                }
                if this.nav.note_typing() {
                    this.start_note(window, cx);
                }
            }
        }))
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .bg(p.bg)
        .text_color(p.ink)
        .font_family(t.sans.clone())
        .text_size(px(t.body))
        .line_height(relative(1.6))
        .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(p.sel))
        .child(self.top_bar(p, cx))
        // A dataset sample: how it was scored, on every page, above the strip.
        .children(self.card.as_ref().filter(|_| self.nav.depth() == 0).map(|c| card_element(c, p, &self.sample_keys())))
        .children(self.strip_row(p, window, cx))
        .children(self.nav.marked.clone().filter(|_| self.notice.is_none()).map(|m| {
            div()
                .flex_none()
                .px(px(20.))
                .py(px(8.))
                .bg(p.card)
                .border_b_1()
                .border_color(p.line)
                .text_color(p.accent)
                .child(m)
        }))
        .children(self.notice.clone().map(|n| {
            div()
                .flex_none()
                .px(px(20.))
                .py(px(8.))
                .bg(p.card)
                .border_b_1()
                .border_color(p.line)
                .text_color(p.bad)
                .child(n)
        }))
        .child(body)
        // On other pages (M: a note on the whole session) the note bar is the window's foot.
        .children(self.note_band(p).filter(|_| self.nav.page != Page::Convo))
        .when(self.nav.help, |d| d.child(self.help(p)))
    }
}

/// The card on top of a dataset sample (board Data-rollout): which task and sample, how it
/// was scored.
fn card_element(c: &tscope_service::sample::Card, p: Palette, keys: &str) -> Div {
    let which = match c.sample {
        Some((me, n)) => format!("第 {me} / {n} 条采样"),
        None => c.head.clone(),
    };
    let verdict = match c.passed {
        Some(false) => format!("✗ {}", c.verdict),
        Some(true) => format!("✓ {}", c.verdict),
        None => c.verdict.clone(),
    };
    div()
        .flex_none()
        .h(px(52.))
        .px(px(32.))
        .bg(p.side)
        .border_b_1()
        .border_color(p.line)
        .flex()
        .items_center()
        .gap(px(20.))
        .text_size(px(13.5))
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(which))
        .child(
            div()
                .flex_none()
                .text_color(if c.passed == Some(false) { p.bad } else { p.ink })
                .font_weight(FontWeight::MEDIUM)
                .child(verdict),
        )
        .child(div().flex_1().min_w_0().truncate().text_color(p.muted).child(c.detail.clone()))
        .when(c.sample.is_some(), |d| {
            d.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.5))
                    .text_color(p.muted)
                    .child(kbd(keys, p))
                    .child("换这道题的另一条采样"),
            )
        })
}

/// A turn's rounds on the 概览, to the scale of the longest turn (design/v4).
pub(crate) fn mini_strip(st: tscope_service::strip::Turn, longest: i64, p: Palette) -> impl IntoElement {
    use tscope_service::strip::Kind;
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (x0, y0, w) = (b.origin.x.as_f32(), b.origin.y.as_f32(), b.size.width.as_f32());
            let k = w / longest as f32;
            for r in &st.rounds {
                let rx0 = x0 + (r.a - st.a) as f32 * k;
                let rx1 = (x0 + (r.b - st.a) as f32 * k - 3.0).max(rx0 + 2.0);
                for (i, part) in r.parts.iter().enumerate() {
                    let a = (x0 + (part.a - st.a) as f32 * k).max(rx0);
                    let z = (x0 + (part.b - st.a) as f32 * k).min(rx1);
                    if z <= a {
                        continue;
                    }
                    let bg: Background = match part.kind {
                        Kind::Model => p.model.into(),
                        Kind::Tool => p.tool.into(),
                        Kind::Subagent => pattern_slash(p.tool, 1.5, 3.0),
                        Kind::Fail => p.fail.into(),
                        Kind::Guess => crate::strip::guess_hatch(&p, 1.0),
                    };
                    let bounds = Bounds::new(point(px(a), px(y0)), size(px(z - a), px(b.size.height.as_f32())));
                    if part.kind == Kind::Guess {
                        window.paint_quad(fill(bounds, crate::strip::guess_under(&p, 1.0)));
                    }
                    let mut q = fill(bounds, bg);
                    let l = if i == 0 { px(3.) } else { px(0.) };
                    let rr = if i + 1 == r.parts.len() || z >= rx1 - 0.5 { px(3.) } else { px(0.) };
                    q.corner_radii = Corners { top_left: l, bottom_left: l, top_right: rr, bottom_right: rr };
                    window.paint_quad(q);
                }
            }
        },
    )
    .size_full()
}

/// (+added, −removed) of a file row's "+96 −21" / "新文件 +22".
pub(crate) fn file_lines(change: &str) -> (u32, u32) {
    let num = |sign: char| {
        change.split_whitespace().find_map(|w| w.strip_prefix(sign).and_then(|n| n.parse::<u32>().ok())).unwrap_or(0)
    };
    (num('+'), num('−'))
}

/// 时间花在哪 in the strip's order: the model, the tools, then waiting and away.
fn time_order(label: &str) -> usize {
    ["模型", "跑命令", "读写文件", "子代理", "其他", "等后台任务", "等你", "你离开"]
        .iter()
        .position(|l| *l == label)
        .unwrap_or(9)
}

fn time_bg(label: &str, p: Palette) -> Background {
    match label {
        "模型" => p.model.into(),
        "跑命令" => p.tool.into(),
        "读写文件" => p.tool2.into(),
        "子代理" => pattern_slash(p.tool, 1.5, 3.0),
        "等后台任务" => p.bgtask.into(),
        "等你" => p.line2.into(),
        "你离开" => p.away.into(),
        _ => p.faint.into(),
    }
}

/// How wide a round's track is, and the time on its right.
const TRACK_W: f32 = 200.0;
const RIGHT_W: f32 = 84.0;

/// Where a round or a step is in its turn (design/v4): for a round, the turn's whole time as a
/// grey track with the round in its colours on it; for a step, its mark alone.
fn row_track(tr: &tscope_service::nav::Track, round: bool, p: Palette) -> Div {
    use tscope_service::strip::Kind;
    let parts = tr.parts.clone();
    let (a, b) = (tr.a, tr.b);
    div().flex_none().w(px(TRACK_W)).h(px(8.)).relative().when(round, |d| d.rounded(px(4.)).bg(p.track)).child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let (x0, y0, h) = (bounds.origin.x.as_f32(), bounds.origin.y.as_f32(), bounds.size.height.as_f32());
                let w = bounds.size.width.as_f32();
                // A step is at least a dot; a round at least a few pixels.
                let (ra, rb) = (a * w, (b * w).max(a * w + 6.0).min(w));
                for (i, &(kind, pa, pb)) in parts.iter().enumerate() {
                    let (l, z) = ((pa * w).max(ra), if i + 1 == parts.len() { rb } else { (pb * w).min(rb) });
                    // Something with no time still shows as a dot.
                    let z = z.max(l + 4.0).min(w);
                    if z <= l {
                        continue;
                    }
                    let bg: Background = match kind {
                        Kind::Model => p.model.into(),
                        Kind::Tool => p.tool.into(),
                        Kind::Subagent => pattern_slash(p.tool, 1.5, 3.0),
                        Kind::Fail => p.fail.into(),
                        Kind::Guess => crate::strip::guess_hatch(&p, 1.0),
                    };
                    let bounds = Bounds::new(point(px(x0 + l), px(y0)), size(px(z - l), px(h)));
                    if kind == Kind::Guess {
                        window.paint_quad(fill(bounds, crate::strip::guess_under(&p, 1.0)));
                    }
                    let mut q = fill(bounds, bg);
                    let left = if i == 0 { px(4.) } else { px(0.) };
                    let right = if i + 1 == parts.len() { px(4.) } else { px(0.) };
                    q.corner_radii =
                        Corners { top_left: left, bottom_left: left, top_right: right, bottom_right: right };
                    window.paint_quad(q);
                }
            },
        )
        .size_full(),
    )
}

/// Text in parts, " · " between, the ones marked true in red.
fn said(parts: &[(String, bool)], p: Palette) -> Div {
    let mut d = div().flex().flex_wrap();
    for (i, (text, bad)) in parts.iter().enumerate() {
        if i > 0 {
            d = d.child(div().px(px(6.)).child("·"));
        }
        d = d.child(div().when(*bad, |d| d.text_color(p.bad)).child(text.clone()));
    }
    d
}
