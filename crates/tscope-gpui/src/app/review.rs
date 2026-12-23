//! 审查 (01 L-3, design/v4 b3-review): the service's [`Review`] as a page. What a query picks
//! that has no label yet, one row each as on 会话, the selected one's preview beside. A capital
//! label key marks the one under the cursor whole and it leaves the queue (so does one opened,
//! labelled and come back from); `M` writes a note on it; Ctrl+Z puts the last one back; going
//! on past one is skipping it.

use std::path::PathBuf;

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::labels::{Review, ReviewVm, queue_keys};

use super::home::row_view;
use super::sessions::preview_width;
use super::{AppView, Screen, kbd, now_ms};
use crate::theme::Palette;

impl AppView {
    /// The page, the queue worked out again from the query it came from.
    pub fn enter_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Screen::Review;
        self.cursor = 0;
        self.review_noting = false;
        self.refresh_review(window, cx);
        // What left the queue while away is not this page's to undo.
        if let Some(r) = &mut self.review {
            r.took = None;
        }
        window.focus(&self.focus, cx);
        self.review_moved(cx);
    }

    /// From the query it came from: after a label, or an edit that did not run.
    pub(super) fn refresh_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.review {
            Some(r) => r.refresh(&self.o.data, now_ms()),
            None => self.review = Some(Review::open(&self.o.data, now_ms(), self.o.tz_offset_min)),
        }
        let q = self.review.as_ref().map(|r| r.query.clone()).unwrap_or_default();
        self.review_query.update(cx, |s, cx| s.set_value(q, window, cx));
        self.clamp_review_cursor();
        self.review_moved(cx);
    }

    /// Enter in the box, or 运行: the queue for what it holds. (The keys go back to the page
    /// from the root's key handler, after the box is done with Enter.)
    pub(super) fn run_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.review_query.read(cx).value().to_string();
        if let Some(r) = &mut self.review {
            r.query = q;
            r.run(&self.o.data, now_ms());
            let shown = r.query.clone();
            self.review_query.update(cx, |s, cx| s.set_value(shown, window, cx));
        }
        self.cursor = 0;
        self.review_moved(cx);
    }

    /// Esc in the box: the edit is dropped.
    pub(super) fn leave_review_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.review.as_ref().map(|r| r.ran.clone()).unwrap_or_default();
        self.review_query.update(cx, |s, cx| s.set_value(q, window, cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The query box (tests).
    pub fn review_query_input(&self) -> &Entity<gpui_kit::component::input::InputState> {
        &self.review_query
    }

    /// The note box (tests).
    pub fn review_note_input(&self) -> &Entity<gpui_kit::component::input::InputState> {
        &self.review_note
    }

    /// The note box shows (tests).
    pub fn review_noting(&self) -> bool {
        self.review_noting
    }

    pub(super) fn review_query_focused(&self, window: &Window, cx: &App) -> bool {
        self.review_query.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(super) fn review_note_focused(&self, window: &Window, cx: &App) -> bool {
        self.review_noting && self.review_note.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(super) fn clamp_review_cursor(&mut self) {
        let len = self.review.as_ref().map_or(0, Review::len);
        self.cursor = self.cursor.min(len.saturating_sub(1));
    }

    /// The cursor moved (or the queue changed): its row in view, its preview read.
    pub(super) fn review_moved(&mut self, cx: &mut Context<Self>) {
        self.review_scroll.scroll_to_item(self.cursor);
        self.fetch_preview(cx);
        cx.notify();
    }

    pub(super) fn open_review_row(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.review.as_ref().and_then(|r| r.path(i)).map(PathBuf::from) {
            self.cursor = i;
            self.open_session(&p, window, cx);
        }
    }

    /// The vm, with the codebook it names the labels by.
    pub fn review_vm(&self) -> Option<ReviewVm> {
        let book = tscope_service::labels::codebook(&self.o.data);
        self.review.as_ref().map(|r| r.vm(&book))
    }

    /// The page's own keys (before the list's): j skips; capitals label the one under the
    /// cursor whole; `M` a note on it; Ctrl+Z puts the last one taken off back; past the last
    /// one, Enter queues the skipped again. The note box's Enter and Esc.
    pub(super) fn review_press(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let at = now_ms();
        let i = self.cursor;
        if self.review_noting {
            match key {
                "enter" => {
                    let text = self.review_note.read(cx).value().to_string();
                    self.review_noting = false;
                    if let Some(r) = &mut self.review
                        && let Err(e) = r.note(&self.o.data, i, &text, at)
                    {
                        self.notice = Some(format!("记不下：{e:#}"));
                    }
                    self.clamp_review_cursor();
                }
                "escape" => self.review_noting = false,
                _ => return false,
            }
            window.focus(&self.focus, cx);
            self.review_moved(cx);
            return true;
        }
        let taken = self.keymap.keys_in(&["review"]);
        let data = self.o.data.clone();
        let Some(r) = &mut self.review else { return false };
        match key {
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
            "M" if !r.is_empty() && !r.finished => {
                self.review_noting = true;
                self.review_note.update(cx, |s, cx| {
                    s.set_value("", window, cx);
                    s.focus(window, cx);
                });
            }
            "ctrl+z" => match r.undo(&data, now_ms()) {
                Some(Ok(at)) => self.cursor = at,
                Some(Err(e)) => self.notice = Some(format!("撤销不了：{e:#}")),
                None => self.notice = Some("没有可撤销的".into()),
            },
            _ if key.chars().count() == 1 && key.chars().all(char::is_uppercase) && !r.finished => {
                match r.mark(&data, i, key, &taken, at) {
                    Some(Ok(())) => self.clamp_review_cursor(),
                    Some(Err(e)) => self.notice = Some(format!("标不上：{e:#}")),
                    None => return false,
                }
            }
            _ => return false,
        }
        self.review_moved(cx);
        true
    }

    pub(super) fn review_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = self.o.theme.clone();
        let km = &self.keymap;
        let w = window.viewport_size().width.as_f32();
        let wide = w >= 1600.0;
        let pw = preview_width(w);
        let lw = w - pw;
        let inner = lw - 92.0;
        let vm = self.review_vm();
        let head = div()
            .flex()
            .items_baseline()
            .gap(px(14.))
            .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child("审查"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(p.faint)
                    .child(vm.as_ref().map(|v| v.lead.clone()).unwrap_or_default()),
            );
        let query = div()
            .mt(px(16.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .pl(px(14.))
                    .pr(px(8.))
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
                            .text_size(px(14.))
                            .child(Input::new(&self.review_query).appearance(false)),
                    )
                    .child(kbd(km.hint("review.query"), p, &t)),
            )
            .when(self.tql_ask_offered(), |d| {
                d.child(
                    div()
                        .id("tql-open")
                        .cursor_pointer()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.5))
                        .text_color(p.muted)
                        .hover(|s| s.text_color(p.ink))
                        .when(wide, |d| d.child("用一句话问"))
                        .child(kbd(km.hint("review.ask"), p, &t))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_tql_ask(window, cx);
                        })),
                )
            });
        let mut left = div()
            .flex_none()
            .w(px(lw))
            .h_full()
            .pt(px(26.))
            .pl(px(48.))
            .pr(px(44.))
            .flex()
            .flex_col()
            .child(head)
            .child(query);
        let Some(vm) = vm else { return div().flex_1().min_h_0().flex().child(left) };
        // 12 条看过了 · 还有 34 条, under a bar.
        let done = if vm.total == 0 { 0.0 } else { vm.seen as f32 / vm.total as f32 };
        let bar_w = (inner - 260.0).max(120.0);
        left = left.child(
            div()
                .mt(px(18.))
                .flex()
                .items_center()
                .gap(px(14.))
                .child(
                    div()
                        .flex_none()
                        .w(px(bar_w))
                        .h(px(8.))
                        .rounded(px(4.))
                        .bg(p.track)
                        .child(div().h_full().w(px(bar_w * done)).rounded(px(4.)).bg(p.ink)),
                )
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .text_size(px(13.5))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(vm.seen.to_string()))
                        .child(" 条看过了 · 还有 ")
                        .child(div().font_weight(FontWeight::SEMIBOLD).child((vm.total - vm.seen).to_string()))
                        .child(" 条"),
                ),
        );
        if let Some(f) = &vm.failed {
            left = left.child(div().mt(px(10.)).text_color(p.bad).child(f.clone()));
        }
        if let Some(n) = &self.notice {
            left = left.child(div().mt(px(10.)).text_color(p.bad).child(n.clone()));
        }
        // 刚才: what took the last one off, and Ctrl+Z.
        if self.review_noting {
            let title = self.selected_session().map(|r| r.title.clone()).unwrap_or_default();
            left = left.child(
                div()
                    .mt(px(12.))
                    .p(px(14.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.line2)
                    .bg(p.card)
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(10.))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("整条的笔记"))
                            .child(div().min_w_0().truncate().text_size(px(13.)).text_color(p.faint).child(title)),
                    )
                    .child(
                        div()
                            .h(px(36.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(p.line)
                            .child(Input::new(&self.review_note).appearance(false)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(18.))
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .child(hint(km.hint("review.note.save"), "记下，从队里拿掉", p, &t))
                            .child(hint(km.hint("review.note.cancel"), "不写了", p, &t)),
                    ),
            );
        } else if let Some(took) = &vm.took {
            left = left.child(
                div()
                    .mt(px(10.))
                    .min_h(px(44.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .text_size(px(13.5))
                    .opacity(0.6)
                    .child(div().flex_none().w(px(86.)).child("刚才"))
                    .child(div().flex_1().min_w_0().truncate().child(format!("✓ {}：{}", took.text, took.title)))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_color(p.faint)
                            .child("撤销")
                            .child(kbd(km.hint("review.undo"), p, &t)),
                    ),
            );
        }
        // The queue, or why there is nothing in it.
        if let Some(e) = &vm.empty {
            left = left.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(80.))
                    .gap(px(8.))
                    .child(div().text_size(px(20.)).child(e.head.clone()))
                    .when(!e.sub.is_empty(), |d| {
                        d.child(div().text_size(px(14.)).text_color(p.muted).child(e.sub.clone()))
                    })
                    .child(
                        div()
                            .mt(px(10.))
                            .flex()
                            .gap(px(20.))
                            .text_size(px(14.))
                            .when(e.again, |d| d.child(hint(km.hint("list.open"), "再看跳过的", p, &t)))
                            .child(hint(km.hint("review.query"), "改查询", p, &t)),
                    ),
            );
        } else {
            let sw = if wide { 240.0 } else { 100.0 };
            let tw = (inner - sw - 86.0 - 40.0 - 74.0 - if wide { 86.0 } else { 70.0 } - 5.0 * 18.0 - 14.0).max(180.0);
            let rows = self.review.as_ref().map(|r| r.rows.as_slice()).unwrap_or_default();
            let mut list = div()
                .id("review-list")
                .mt(px(4.))
                .flex_1()
                .min_h_0()
                .mx(px(-14.))
                .px(px(14.))
                .overflow_y_scroll()
                .track_scroll(&self.review_scroll);
            for (i, r) in rows.iter().enumerate() {
                let on = i == self.cursor;
                list = list.child(row_view(("review", i), r, on, true, sw, tw, wide, &[], p).on_click(cx.listener(
                    move |this, _, window, cx| {
                        if this.cursor == i {
                            this.open_review_row(i, window, cx);
                        } else {
                            this.cursor = i;
                            this.review_moved(cx);
                        }
                    },
                )));
            }
            if vm.more > 0 {
                list = list.child(div().py(px(12.)).text_color(p.faint).child(format!("另有 {} 条没列出", vm.more)));
            }
            left = left.child(list);
        }
        // The keys, at the foot.
        let (labels, yielded) = queue_keys(&tscope_service::labels::codebook(&self.o.data), &km.keys_in(&["review"]));
        let labels: Vec<String> = labels.into_iter().map(|(k, _)| k).collect();
        let note_hint = {
            match yielded.first() {
                Some(c) => format!("整条的笔记（标注「{}」的大写让给了笔记）", c.name),
                None => "整条的笔记".to_string(),
            }
        };
        let foot = div()
            .flex_none()
            .h(px(52.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .items_center()
            .gap(px(20.))
            .text_size(px(13.))
            .text_color(p.muted)
            .child(hint(km.hint("list.open"), if wide { "打开，看完 Backspace 回来" } else { "打开" }, p, &t))
            .child(hint(km.hint("list.down"), "跳过", p, &t))
            .when(!labels.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .children(labels.iter().map(|k| kbd(k.clone(), p, &t)))
                        .child(div().pl(px(4.)).child(if wide {
                            "你的标注键（大写 = 整条），在这里直接标"
                        } else {
                            "整条标注"
                        })),
                )
            })
            .child(hint(km.hint("review.note"), &note_hint, p, &t))
            .child(hint(km.hint("review.query"), "改查询", p, &t));
        left = left.child(foot);
        div().flex_1().min_h_0().flex().relative().child(left).child(self.preview_pane(p, pw, cx))
    }
}

/// A key and what it does: `[Enter] 打开`.
fn hint(key: String, what: &str, p: Palette, t: &crate::theme::Theme) -> Div {
    div().flex().items_center().gap(px(6.)).child(kbd(key, p, t)).child(what.to_string())
}
