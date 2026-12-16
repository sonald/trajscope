//! 审查队列 (01 L-3): the service's [`Review`] as a page. What a query picks that has no
//! label yet, one row each; Enter opens it in the reader, and on the way back the queue is
//! worked out again, so a labelled one drops off and the cursor is on the next.

use std::path::PathBuf;

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::labels::Review;

use super::{AppView, Screen, button, list_row, now_ms};
use crate::theme::Palette;

impl AppView {
    /// The page, the queue worked out again from the query it came from.
    pub fn enter_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Screen::Review;
        self.cursor = 0;
        self.refresh_review(window, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// From the query it came from: after a label, or an edit that did not run.
    pub(super) fn refresh_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.review {
            Some(r) => r.refresh(&self.o.data, now_ms()),
            None => self.review = Some(Review::open(&self.o.data, now_ms())),
        }
        let q = self.review.as_ref().map(|r| r.query.clone()).unwrap_or_default();
        self.review_query.update(cx, |s, cx| s.set_value(q, window, cx));
        self.clamp_review_cursor();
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
        cx.notify();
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

    pub(super) fn review_query_focused(&self, window: &Window, cx: &App) -> bool {
        self.review_query.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(super) fn clamp_review_cursor(&mut self) {
        let len = self.review.as_ref().map_or(0, Review::len);
        self.cursor = self.cursor.min(len.saturating_sub(1));
    }

    pub(super) fn open_review_row(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.review.as_ref().and_then(|r| r.path(i)).map(PathBuf::from) {
            self.cursor = i;
            self.open_session(&p, window, cx);
        }
    }

    pub(super) fn review_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = self.o.theme.clone();
        let vm = self.review.as_ref().map(Review::vm);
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
                    .child("审查队列"),
            )
            .children(vm.as_ref().map(|v| div().text_color(p.muted).child(v.progress.clone())));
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
                    .child(Input::new(&self.review_query).appearance(false)),
            )
            .when(self.tql_ask_offered(), |d| d.child(self.tql_ask_button(p, cx)))
            .child(button("run-review", "运行", false, p).on_click(cx.listener(|this, _, window, cx| {
                this.run_review(window, cx);
                window.focus(&this.focus, cx);
            })));
        let mut col = Self::column(1080.).gap(px(24.)).child(head).child(query);
        let Some(vm) = vm else { return div().flex_1().min_h_0().flex().justify_center().child(col) };
        if let Some(f) = &vm.failed {
            col = col.child(div().text_color(p.bad).child(f.clone()));
        }
        col = col.child(
            div()
                .text_size(px(t.small))
                .text_color(p.faint)
                .child("打开一条，标注或写笔记，退回来它就从队列里拿掉；往下移就是跳过。"),
        );
        if let Some(e) = &vm.empty {
            col = col.child(div().text_color(p.muted).child(e.clone()));
        }
        let rows = vm.rows.iter().enumerate().map(|(i, r)| {
            list_row(("review", i), None, &r.title, &r.path, "", false, i == self.cursor, p, &t)
                .on_click(cx.listener(move |this, _, window, cx| this.open_review_row(i, window, cx)))
        });
        col = col
            .child(div().flex().flex_col().children(rows))
            .when(vm.more > 0, |c| c.child(div().text_color(p.faint).child(format!("另有 {} 条没列出", vm.more))));
        div().flex_1().min_h_0().flex().justify_center().child(col)
    }
}
