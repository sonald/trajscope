//! 会话 (design/v4 B2, `b2-sessions.png`): the search box has the keys as soon as the page shows;
//! under it the four filters (Tab puts the keys on them, Enter opens one's menu, space ticks);
//! the sessions by day, each a row with its small strip; on the right the selected one's
//! preview: the 概览's sentence and four numbers, its strip, what is worth a look, the files,
//! every turn. ↑/↓ change the selection without leaving the box; Enter opens it.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::filter::{Filter, menus, pick};
use tscope_service::find::{Hit, SessionHits};
use tscope_service::home::HomeRow;
use tscope_service::sessions::Preview;

use super::home::row_view;
use super::{AppView, Screen, kbd};
use crate::theme::Palette;

/// The preview's width.
pub fn preview_width(window_w: f32) -> f32 {
    if window_w >= 1600.0 { 760.0 } else { 560.0 }
}

impl AppView {
    /// The keys the page takes before the search box sees them.
    pub(super) fn sessions_takes(&self, k: &str) -> bool {
        if self.help {
            return true;
        }
        if self.menu.is_some() {
            return matches!(
                k,
                "j" | "k" | "up" | "down" | "space" | "enter" | "escape" | "tab" | "shift+tab" | "ctrl+r"
            );
        }
        if self.filter_at.is_some() {
            return matches!(k, "tab" | "shift+tab" | "left" | "right" | "enter" | "down" | "escape" | "ctrl+r");
        }
        matches!(k, "up" | "down" | "escape" | "tab" | "ctrl+r" | "f1")
    }

    /// The session the keys are on (nothing typed).
    /// In 审查: the one under the cursor in the queue.
    pub fn selected_session(&self) -> Option<&HomeRow> {
        match self.screen {
            Screen::Sessions if self.found_for.is_empty() => self.all.get(self.hit_cursor),
            Screen::Review => self.review.as_ref().filter(|r| !r.finished).and_then(|r| r.rows.get(self.cursor)),
            _ => None,
        }
    }

    /// The search hit the keys are on (words typed): its session, itself, and which of the
    /// session's it is (from 0).
    pub fn selected_hit(&self) -> Option<(&SessionHits, &Hit, usize)> {
        if self.screen != Screen::Sessions || self.found_for.is_empty() {
            return None;
        }
        let mut i = self.hit_cursor;
        for s in &self.found {
            if i < s.hits.len() {
                return Some((s, &s.hits[i], i));
            }
            i -= s.hits.len();
        }
        None
    }

    /// The file the preview is of: the selected session's, or the selected hit's.
    fn preview_path(&self) -> Option<String> {
        match self.selected_hit() {
            Some((_, h, _)) => Some(h.path.clone()),
            None => self.selected_session().map(|r| r.path.clone()),
        }
    }

    /// Its preview, once read.
    pub fn preview(&self) -> Option<&Preview> {
        let path = self.preview_path()?;
        self.previews.iter().find(|p| p.path == path).map(|p| p.as_ref())
    }

    /// Read the selected session's (or hit's file's) preview off the main thread (the newest
    /// selection wins); the last few are kept.
    pub(super) fn fetch_preview(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.preview_path() else { return };
        if self.previews.iter().any(|p| p.path == path) || self.preview_job.as_ref().is_some_and(|(p, _)| *p == path) {
            return;
        }
        let tz = self.o.tz_offset_min;
        let asked = path.clone();
        let work = cx.background_spawn(async move { tscope_service::sessions::preview(&asked, tz) });
        let task = cx.spawn(async move |this, cx| {
            let got = work.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(p) = got {
                    v.previews.retain(|x| x.path != p.path);
                    v.previews.insert(0, Arc::new(p));
                    v.previews.truncate(6);
                }
                v.preview_job = None;
                // The selection moved on meanwhile: its turn.
                v.fetch_preview(cx);
                cx.notify();
            });
        });
        // A job for another session is dropped: its answer is not wanted any more.
        self.preview_job = Some((path, task));
    }

    /// Open the selected session.
    pub(super) fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.selected_session().map(|r| PathBuf::from(&r.path)) {
            self.open_session(&path, window, cx);
        }
    }

    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        self.hit_cursor = i;
        if self.found_for.is_empty() {
            // Its row in the list: headers come before each day's rows.
            let day = self.groups.iter().position(|g| i < g.start + g.len).unwrap_or(0);
            self.sessions_scroll.scroll_to_item(i + day + 1);
        } else {
            // Its session's block of hits.
            let mut n = 0;
            let gi = self.found.iter().position(|s| {
                n += s.hits.len();
                i < n
            });
            self.sessions_scroll.scroll_to_item(gi.unwrap_or(0));
        }
        self.fetch_preview(cx);
        cx.notify();
    }

    /// A key on the 会话 page (the box's own keys are the box's).
    pub(super) fn sessions_press(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(at) = self.filter_at {
            let ms = menus(&self.filter, &self.choices);
            let n = ms.get(at).map_or(0, |m| m.items.len());
            let multi = ms.get(at).is_some_and(|m| m.multi);
            let next = (at + 1 < ms.len()).then_some(at + 1);
            if let Some(i) = self.menu {
                match key {
                    "j" | "down" => self.menu = Some((i + 1).min(n.saturating_sub(1))),
                    "k" | "up" => self.menu = Some(i.saturating_sub(1)),
                    "space" | " " => {
                        let mut f = self.filter.clone();
                        pick(&mut f, &self.choices, at, i);
                        self.set_filter(f, cx);
                    }
                    // A menu of one choice takes the one under the cursor.
                    "enter" => {
                        if !multi && n > 0 {
                            let mut f = self.filter.clone();
                            pick(&mut f, &self.choices, at, i);
                            self.set_filter(f, cx);
                        }
                        self.menu = None;
                    }
                    "escape" => self.menu = None,
                    "tab" => (self.menu, self.filter_at) = (None, next),
                    "shift+tab" => (self.menu, self.filter_at) = (None, at.checked_sub(1)),
                    "ctrl+r" => {
                        self.menu = None;
                        self.set_filter(Filter::everything(), cx);
                    }
                    _ => return false,
                }
            } else {
                match key {
                    "tab" | "right" => self.filter_at = next,
                    "shift+tab" | "left" => self.filter_at = at.checked_sub(1),
                    "enter" | "down" => {
                        let on = ms.get(at).and_then(|m| m.items.iter().position(|x| x.on)).filter(|_| !multi);
                        self.menu = Some(on.unwrap_or(0));
                    }
                    "escape" => self.filter_at = None,
                    "ctrl+r" => self.set_filter(Filter::everything(), cx),
                    _ => return false,
                }
            }
            cx.notify();
            return true;
        }
        let len = if self.found_for.is_empty() { self.all.len() } else { self.hits_shown().len() };
        match key {
            "down" => self.select((self.hit_cursor + 1).min(len.saturating_sub(1)), cx),
            "up" => self.select(self.hit_cursor.saturating_sub(1), cx),
            "tab" => self.filter_at = Some(0),
            "ctrl+r" => self.set_filter(Filter::everything(), cx),
            "f1" => self.help = true,
            "enter" if self.found_for.is_empty() => self.open_selected(window, cx),
            "enter" => self.open_hit_at(self.hit_cursor, window, cx),
            "escape" => {
                if self.found_for.is_empty() && self.query.read(cx).value().is_empty() {
                    self.enter_home(window, cx);
                } else {
                    self.query.update(cx, |s, cx| s.set_value("", window, cx));
                    self.search("", cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The page: on the left the box, the filters and the list (or the search's hits); the
    /// preview on the right.
    pub(super) fn sessions_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = window.viewport_size().width.as_f32();
        let wide = w >= 1600.0;
        let pw = preview_width(w);
        let main_w = w - pw;
        let pad = 44.0;
        let left = div()
            .flex_none()
            .w(px(main_w))
            .h_full()
            .px(px(pad))
            .pt(px(22.))
            .flex()
            .flex_col()
            .child(self.big_search_box(p))
            .child(self.filter_bar(p, cx))
            .when_some(self.notice.clone(), |d, n| d.child(div().pb(px(8.)).text_color(p.bad).child(n)))
            .child(if self.found_for.is_empty() {
                self.day_list(p, main_w - 2.0 * pad, wide, cx)
            } else {
                self.found_list(p, main_w - 2.0 * pad, wide, cx)
            });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .relative()
            .child(left)
            .child(self.preview_pane(p, pw, cx))
            .when(self.help, |d| d.child(self.help_card(p)))
    }

    /// The box, as wide as the list.
    fn big_search_box(&self, p: Palette) -> Div {
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(44.))
            .px(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(if self.filter_at.is_none() { p.line2 } else { p.line })
            .bg(p.card)
            .child(div().flex_1().min_w_0().text_size(px(16.)).child(Input::new(&self.query).appearance(false)))
    }

    /// 项目 · 时间 · 来源 · 结果, Tab 到筛选, and how many sessions are listed.
    fn filter_bar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let ms = menus(&self.filter, &self.choices);
        let chips: Vec<Div> = ms
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let at = self.filter_at == Some(i);
                let open = at && self.menu.is_some();
                let chip = div()
                    .id(("filter", i))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(32.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .bg(p.sel)
                    .border_1()
                    .border_color(if at { p.ink } else { p.sel })
                    .text_size(px(14.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let open = this.filter_at == Some(i) && this.menu.is_some();
                        this.filter_at = Some(i);
                        this.menu = if open { None } else { Some(0) };
                        cx.notify();
                    }))
                    .child(div().text_color(p.muted).child(m.name))
                    .child(div().child(m.value.clone()))
                    .child(
                        Icon::new(if open { IconName::ChevronUp } else { IconName::ChevronDown })
                            .size(px(12.))
                            .text_color(p.faint),
                    );
                div()
                    .relative()
                    .child(chip)
                    .when(open, |d| d.child(deferred(self.filter_menu(i, p, cx)).with_priority(1)))
            })
            .collect();
        let dropped = self.every.len().saturating_sub(self.all.len());
        let status = if !self.found_for.is_empty() {
            div().min_w_0().truncate().child(self.found_status())
        } else if dropped > 0 && self.filter.is_on() {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(format!("{} 个会话 · 筛掉了 {dropped} 个", self.all.len()))
                .child(kbd(self.keymap.hint("sessions.clear_filters"), p, t))
                .child("清掉筛选")
        } else {
            div().child(format!("{} 个会话", self.all.len()))
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .pt(px(14.))
            .pb(px(10.))
            .children(chips)
            // Said until the keys are on the filters.
            .when(self.filter_at.is_none(), |d| {
                d.child(
                    div()
                        .ml(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child(kbd(self.keymap.hint("sessions.filters"), p, t))
                        .child("到筛选"),
                )
            })
            .child(div().flex_1().min_w_0().flex().justify_end().text_size(px(13.)).text_color(p.faint).child(status))
    }

    /// Filter `at`'s menu, under its chip.
    fn filter_menu(&self, at: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let Some(m) = menus(&self.filter, &self.choices).into_iter().nth(at) else { return div() };
        let cursor = self.menu.unwrap_or(0);
        let items: Vec<Stateful<Div>> = m
            .items
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let mark = if m.multi {
                    div()
                        .flex_none()
                        .size(px(14.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(if x.on { p.ink } else { p.faint })
                        .when(x.on, |d| d.bg(p.ink))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.))
                        .text_color(p.card)
                        .when(x.on, |d| d.child("✓"))
                } else {
                    div().flex_none().w(px(14.)).text_size(px(13.)).child(if x.on { "✓" } else { "" })
                };
                div()
                    .id(("menu-item", i))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(36.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .when(i == cursor, |d| d.bg(p.sel))
                    .hover(|d| d.bg(p.sel))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut f = this.filter.clone();
                        pick(&mut f, &this.choices, at, i);
                        this.menu = Some(i);
                        if !m.multi {
                            this.menu = None;
                        }
                        this.set_filter(f, cx);
                    }))
                    .child(mark)
                    .child(div().flex_1().min_w_0().truncate().child(x.label.clone()))
                    .when_some(x.count, |d, n| {
                        d.child(div().text_size(px(13.)).text_color(p.faint).child(n.to_string()))
                    })
            })
            .collect();
        let hint =
            |k: String, what: &'static str| div().flex().items_center().gap(px(4.)).child(kbd(k, p, t)).child(what);
        div()
            .absolute()
            .top(px(38.))
            .left_0()
            .w(px(250.))
            .p(px(6.))
            .rounded(px(10.))
            .bg(p.card)
            .border_1()
            .border_color(p.line2)
            .shadow_lg()
            .flex()
            .flex_col()
            .text_size(px(14.))
            .children(items)
            .child(
                div()
                    .mt(px(6.))
                    .px(px(8.))
                    .pb(px(4.))
                    .flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .when(m.multi, |d| d.child(hint(self.keymap.hint("sessions.menu.tick"), "勾选")))
                    .child(hint(self.keymap.hint("sessions.menu.done"), "好了"))
                    .child(hint(self.keymap.hint("sessions.menu.next"), "下一个筛选")),
            )
    }

    /// Every session the filter keeps, by day.
    fn day_list(&self, p: Palette, width: f32, wide: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let sw = if wide { 360.0 } else { 150.0 };
        let tw = (width - sw - 86.0 - 40.0 - 74.0 - if wide { 86.0 } else { 70.0 } - 5.0 * 18.0 - 14.0).max(180.0);
        // 14 px each side for the rows' own margin (and the selected one's bar), inside the clip.
        let mut list = div()
            .id("day-list")
            .flex_1()
            .min_h_0()
            .mx(px(-14.))
            .px(px(14.))
            .overflow_y_scroll()
            .track_scroll(&self.sessions_scroll);
        for (gi, g) in self.groups.iter().enumerate() {
            list = list.child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(12.))
                    .pt(px(if gi == 0 { 6. } else { 22. }))
                    .pb(px(4.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(g.label.clone()))
                    .child(div().text_size(px(13.)).text_color(p.faint).child(g.text.clone())),
            );
            for i in g.start..g.start + g.len {
                let r = &self.all[i];
                let on = i == self.hit_cursor;
                list = list.child(row_view(("srow", i), r, on, false, sw, tw, wide, &[], p).on_click(cx.listener(
                    move |this, _, window, cx| {
                        if this.hit_cursor == i {
                            this.open_selected(window, cx);
                        } else {
                            this.select(i, cx);
                        }
                    },
                )));
            }
        }
        if self.groups.is_empty() {
            list = list.child(div().py(px(20.)).text_color(p.muted).child(if self.indexing().is_some() {
                "正在建索引，新的会一条条加进来。"
            } else if self.every.is_empty() {
                tscope_service::sessions::NO_SESSIONS
            } else {
                "筛选之后没有会话。"
            }));
        }
        list
    }

    /// The selected session on the right.
    pub(super) fn preview_pane(&self, p: Palette, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = &self.o.theme;
        let pad = 36.0;
        let pane = div()
            .id("preview")
            .flex_none()
            .w(px(width))
            .h_full()
            .bg(p.side)
            .border_l_1()
            .border_color(p.line)
            .px(px(pad))
            .pt(px(30.))
            .pb(px(24.))
            .flex()
            .flex_col()
            .overflow_y_scroll();
        if self.screen == Screen::Sessions && !self.found_for.is_empty() {
            return self.hit_pane(pane, p, width - 2.0 * pad, cx);
        }
        let Some(row) = self.selected_session() else { return pane };
        let head = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().text_size(px(13.)).text_color(p.faint).child(row.span.clone()))
            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).truncate().child(row.title.clone()));
        let Some(pv) = self.preview() else {
            return pane.child(head).child(div().pt(px(16.)).text_color(p.faint).child("正在读这条会话…"));
        };
        let o = &pv.overview;
        let inner = width - 2.0 * pad;
        let layout = Rc::new(pv.strip.layout(inner as f64, self.o.tz_offset_min));
        let strip = crate::strip::StripView {
            layout,
            focus: None,
            dim_others: false,
            live: row.live,
            playhead: None,
            marks: Vec::new(),
            frame: None,
            sweep_id: None,
            timed: pv.strip.timed,
        };
        let section =
            |title: &'static str| div().pt(px(22.)).pb(px(6.)).text_size(px(13.)).text_color(p.muted).child(title);
        // four numbers in a row; on a narrow pane they step down a size and sit closer
        let (num_gap, num_size) = if width >= 700.0 { (44.0, 28.0) } else { (24.0, 22.0) };
        let numbers = div().flex().gap(px(num_gap)).pt(px(18.)).pb(px(6.)).border_t_1().border_color(p.line).children(
            o.numbers.iter().map(|n| {
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(4.))
                            .text_size(px(num_size))
                            .font_weight(FontWeight::MEDIUM)
                            .child(n.value.clone())
                            .when(!n.light.is_empty(), |d| d.child(div().text_color(p.faint).child(n.light.clone()))),
                    )
                    .child(div().text_size(px(13.)).text_color(p.muted).child(n.sub.clone()))
            }),
        );
        let moments = o.moments.iter().take(6).map(|m| {
            div()
                .flex()
                .items_center()
                .gap(px(18.))
                .h(px(44.))
                .child(
                    div()
                        .flex_none()
                        .min_w(px(56.))
                        .whitespace_nowrap()
                        .text_size(px(14.))
                        .text_color(if m.minor { p.faint } else { p.fail })
                        .child(m.label.clone()),
                )
                .child(div().flex_1().min_w_0().truncate().child(m.detail.clone()))
                .child(div().flex_none().text_size(px(13.)).text_color(p.faint).child(m.at.clone()))
        });
        let most =
            o.files.iter().map(|f| crate::view::file_lines(&f.change)).map(|(a, r)| a + r).max().unwrap_or(1).max(1);
        let files = o.files.iter().take(3).map(|f| {
            let (a, r) = crate::view::file_lines(&f.change);
            let bar_w = 110.0;
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .h(px(44.))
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
                .child(
                    div()
                        .flex_none()
                        .w(px(84.))
                        .flex()
                        .justify_end()
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child(f.change.clone()),
                )
        });
        let longest = pv.strip.turns.iter().map(|t| t.b - t.a).max().unwrap_or(1).max(1);
        let turns = o.turns.iter().map(|r| {
            let st = pv.strip.turns.iter().find(|x| x.index == r.turn).cloned();
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .h(px(44.))
                .child(div().flex_none().w(px(18.)).text_color(p.muted).child(r.turn.to_string()))
                .child(div().flex_1().min_w_0().truncate().child(r.title.clone()))
                .child(
                    div()
                        .flex_none()
                        .w(px(if width > 600. { 180. } else { 110. }))
                        .h(px(12.))
                        .children(st.map(|st| crate::view::mini_strip(st, longest, p))),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(110.))
                        .flex()
                        .justify_end()
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child(r.size.clone()),
                )
        });
        let keys = div()
            .pt(px(24.))
            .flex()
            .items_center()
            .gap(px(18.))
            .text_size(px(13.))
            .text_color(p.muted)
            .child(div().flex().items_center().gap(px(6.)).child("打开").child(kbd(
                self.keymap.hint("sessions.open"),
                p,
                t,
            )))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child("上下换一条")
                    .child(kbd(self.keymap.hint("sessions.up"), p, t))
                    .child(kbd(self.keymap.hint("sessions.down"), p, t)),
            );
        let path = PathBuf::from(&row.path);
        pane.child(head)
            .child(div().pt(px(6.)).text_color(p.muted).child(o.result.clone()))
            .child(
                div()
                    .id("preview-strip")
                    .cursor_pointer()
                    .mx(px(-24.))
                    .mt(px(10.))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx)))
                    .child(strip.render(p, 13.)),
            )
            .child(numbers)
            .when(!o.moments.is_empty(), |d| d.child(section("值得看的地方")).children(moments))
            .when(!o.files.is_empty(), |d| d.child(section("改了哪些文件")).children(files))
            .when(!o.turns.is_empty(), |d| d.child(section("每个回合")).children(turns))
            .child(keys)
    }

    /// 全部快捷键: what the keys do here, from the key table.
    pub(super) fn help_card(&self, p: Palette) -> Div {
        let window_scopes: Vec<&'static str> = match self.screen {
            Screen::Sessions => vec!["sessions"],
            Screen::Home => vec!["home"],
            Screen::Datasets => vec!["datasets"],
            Screen::Tasks => vec!["tasks"],
            Screen::Group => vec!["group"],
            Screen::Stats => vec!["stats"],
            Screen::Settings => vec!["settings"],
            Screen::Review => vec!["review"],
            Screen::Judges => vec!["judges"],
            _ => vec!["global"],
        };
        let groups = self.keymap.help(&window_scopes);
        div().absolute().inset_0().flex().items_center().justify_center().bg(p.bg.opacity(0.6)).child(
            div()
                .w(px(560.))
                .p(px(28.))
                .rounded(px(14.))
                .bg(p.card)
                .border_1()
                .border_color(p.line2)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(14.))
                .children(groups.into_iter().map(|(name, rows)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().text_size(px(13.)).text_color(p.muted).child(name))
                        .children(rows.into_iter().map(|(k, what)| {
                            div()
                                .flex()
                                .gap(px(16.))
                                .child(div().flex_none().w(px(150.)).font_family(self.o.theme.mono.clone()).child(k))
                                .child(div().text_color(p.muted).child(what))
                        }))
                }))
                .child(div().text_size(px(13.)).text_color(p.faint).child("Esc 关掉")),
        )
    }
}

impl AppView {
    /// What the search found, said above the list: "37 处，在 9 个会话里 · 最相关的在前".
    fn found_status(&self) -> String {
        tscope_service::sessions::found_status(
            &self.found,
            self.found_every.len(),
            self.found_total,
            &self.found_for,
            self.is_searching(),
        )
    }

    /// The sessions with hits, best first: each its row (the hits ticked under its small
    /// strip), then the hits it lists — what it is, the words in place, how it went, where.
    fn found_list(&self, p: Palette, width: f32, wide: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let sw = if wide { 360.0 } else { 150.0 };
        let tw = (width - sw - 86.0 - 40.0 - 74.0 - if wide { 86.0 } else { 70.0 } - 5.0 * 18.0 - 14.0).max(180.0);
        let mono = self.o.theme.mono.clone();
        let mut list = div()
            .id("hits")
            .flex_1()
            .min_h_0()
            .mx(px(-14.))
            .px(px(14.))
            .overflow_y_scroll()
            .track_scroll(&self.sessions_scroll);
        let mut flat = 0usize;
        for (gi, s) in self.found.iter().enumerate() {
            let first = flat;
            let mut g = div().flex().flex_col().pb(px(18.)).child(
                row_view(("found", gi), &s.session, false, true, sw, tw, wide, &s.ticks, p)
                    .on_click(cx.listener(move |this, _, window, cx| this.open_hit_at(first, window, cx))),
            );
            for h in &s.hits {
                let i = flat;
                flat += 1;
                let on = i == self.hit_cursor;
                g = g.child(hit_row(i, h, on, &self.found_for, mono.clone(), p).on_click(cx.listener(
                    move |this, _, window, cx| {
                        if this.hit_cursor == i {
                            this.open_hit_at(i, window, cx);
                        } else {
                            this.select(i, cx);
                        }
                    },
                )));
            }
            if s.more > 0 {
                g = g.child(
                    div()
                        .pl(px(118.))
                        .pt(px(2.))
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child(format!("还有 {} 处", s.more)),
                );
            }
            list = list.child(g);
        }
        if self.found.is_empty() && !self.is_searching() {
            let n = tscope_service::sessions::no_hits(
                &self.found_for,
                self.all.len(),
                self.every.len(),
                self.found_every.len().saturating_sub(self.found.len()),
            );
            let t = &self.o.theme;
            let km = &self.keymap;
            let mut again = div().flex().items_center().gap(px(28.)).pt(px(14.)).text_color(p.muted);
            if n.clear {
                again = again.child(div().flex().items_center().gap(px(8.)).child("在全部会话里找").child(kbd(
                    km.hint("sessions.clear_filters"),
                    p,
                    t,
                )));
            }
            again = again.child(if n.clear { "或者少打几个字再找" } else { "少打几个字再找" });
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(120.))
                    .gap(px(6.))
                    .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(n.title))
                    .when_some(n.sub, |d, s| d.child(div().text_color(p.muted).child(s)))
                    .child(again),
            );
        }
        list
    }

    /// The selected hit without opening its session (design/v4 b2-search): where it is, the
    /// session's strip with its turn standing out and the hits ticked, the call and how it
    /// went, the start of its output.
    fn hit_pane(&self, pane: Stateful<Div>, p: Palette, inner: f32, _cx: &mut Context<Self>) -> Stateful<Div> {
        let t = &self.o.theme;
        let Some((s, h, n)) = self.selected_hit() else { return pane };
        let head = div().text_size(px(13.)).text_color(p.faint).child(format!(
            "{} · {} · 这条会话里第 {}/{} 处",
            s.session.title,
            h.label,
            n + 1,
            s.hits.len() + s.more
        ));
        let Some(pv) = self.preview().filter(|pv| pv.path == h.path) else {
            return pane.child(head).child(div().pt(px(16.)).text_color(p.faint).child("正在读这条会话…"));
        };
        let layout = Rc::new(pv.strip.layout(inner as f64, self.o.tz_offset_min));
        let marks: Vec<f64> = s
            .hits
            .iter()
            .filter(|x| x.path == pv.path)
            .filter_map(|x| pv.strip.time_of(x.seq))
            .map(|t| layout.x(t))
            .collect();
        let strip = crate::strip::StripView {
            layout,
            focus: tscope_service::sessions::turn_index(&pv.strip, h.seq),
            dim_others: true,
            live: s.session.live,
            playhead: None,
            marks,
            frame: None,
            sweep_id: None,
            timed: pv.strip.timed,
        };
        let view = pv.hit(h.seq);
        let mono = t.mono.clone();
        let what: Div = match &view {
            Some(v) => div()
                .pt(px(20.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(12.))
                        .child(div().flex_none().text_size(px(15.)).text_color(p.muted).child(v.tag.clone()))
                        .child(marked(&v.title, &self.found_for, true, mono.clone(), p).text_size(px(19.))),
                )
                .when(!v.outcome.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(14.))
                            .text_color(if v.failed { p.fail } else { p.muted })
                            .child(v.outcome.clone()),
                    )
                }),
            None => div()
                .pt(px(20.))
                .flex()
                .items_baseline()
                .gap(px(12.))
                .child(div().flex_none().text_size(px(15.)).text_color(p.muted).child(h.tag))
                .child(
                    marked(&h.excerpt, &self.found_for, h.code, mono.clone(), p).text_size(px(16.)).whitespace_normal(),
                ),
        };
        let output = view.as_ref().filter(|v| !v.output.is_empty()).map(|v| {
            div()
                .mt(px(16.))
                .p(px(14.))
                .rounded(px(8.))
                .bg(p.code)
                .flex()
                .flex_col()
                .font_family(mono.clone())
                .text_size(px(13.))
                .line_height(relative(1.5))
                .children(v.output.iter().enumerate().map(|(i, l)| {
                    let bad = v.bad.contains(&i);
                    div()
                        .px(px(4.))
                        .min_h(px(19.))
                        .truncate()
                        .when(bad, |d| d.bg(p.fail.opacity(0.10)).text_color(p.fail))
                        .child(if l.is_empty() { " ".to_string() } else { l.clone() })
                }))
        });
        let keys = div()
            .pt(px(20.))
            .flex()
            .items_center()
            .gap(px(18.))
            .text_size(px(13.))
            .text_color(p.muted)
            .child(div().flex().items_center().gap(px(6.)).child("在对话里打开这一处").child(kbd(
                self.keymap.hint("sessions.open"),
                p,
                t,
            )))
            .child(div().flex().items_center().gap(px(6.)).child("下一处").child(kbd(
                self.keymap.hint("sessions.down"),
                p,
                t,
            )));
        pane.child(head)
            .child(div().mx(px(-24.)).pt(px(10.)).child(strip.render(p, 13.)))
            .child(what)
            .children(output)
            .child(keys)
    }
}

/// One hit under its session's row: what it is (测试, 读, 你 …), the words found inverted in
/// place, how the call went, where it is.
fn hit_row(i: usize, h: &Hit, on: bool, query: &str, mono: SharedString, p: Palette) -> Stateful<Div> {
    div()
        .id(("hit", i))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(14.))
        .min_h(px(44.))
        .ml(px(64.))
        .px(px(14.))
        .rounded(px(8.))
        .relative()
        .when(on, |d| {
            d.bg(p.sel).child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).rounded_l(px(8.)).bg(p.ink))
        })
        .hover(|d| d.bg(p.sel))
        .child(div().flex_none().w(px(36.)).text_size(px(13.)).text_color(p.muted).child(h.tag))
        .child(marked(&h.excerpt, query, h.code, mono, p).flex_shrink(1.).min_w_0().text_size(px(14.5)))
        .when_some(h.outcome.clone(), |d, o| {
            d.child(div().flex_none().text_size(px(13.)).text_color(if h.failed { p.fail } else { p.faint }).child(o))
        })
        .child(div().flex_1())
        .child(div().flex_none().text_size(px(13.)).text_color(p.faint).child(h.label.clone()))
}

/// `text` with every place `query` is (any case) inverted: ink behind, the page's colour on it.
fn marked(text: &str, query: &str, code: bool, mono: SharedString, p: Palette) -> Div {
    let lower = text.to_lowercase();
    let q = query.trim().to_lowercase();
    let mut ranges = Vec::new();
    // Lower-casing can change byte lengths: only mark when it did not.
    if !q.is_empty() && lower.len() == text.len() {
        let mut from = 0;
        while let Some(at) = lower[from..].find(&q) {
            let a = from + at;
            ranges.push((
                a..a + q.len(),
                HighlightStyle { color: Some(p.bg), background_color: Some(p.ink), ..Default::default() },
            ));
            from = a + q.len();
        }
    }
    div()
        .truncate()
        .when(code, |d| d.font_family(mono))
        .child(StyledText::new(text.to_string()).with_highlights(ranges))
}
