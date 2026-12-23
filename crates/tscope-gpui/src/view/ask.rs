//! 问这条会话 in the reader (05 M5-6, boards Ask-send and Ask-answer): the button in the top
//! bar, the panel on the right, the box shown before anything is sent, and the turn summaries
//! on the 概览. What they show comes from [`ReaderNav`]; requests run off the main thread.

use std::path::PathBuf;

use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::ask::{AskKind, ClaimVm, Stage};
use tscope_service::nav::Page;
use tscope_service::shell::LlmEnv;

use super::{ReaderView, kbd};
use crate::theme::Palette;

impl ReaderView {
    /// Let this reader ask a model, when the settings are on and a key is set; the turn
    /// summaries already kept for this session are looked up (no request).
    pub fn set_llm(&mut self, env: LlmEnv, data: PathBuf, cx: &mut Context<Self>) {
        env.attach(&mut self.nav, &data);
        self.llm = Some((env, data));
        self.pump(cx);
        cx.notify();
    }

    /// Run what the reader asked for (a lookup in the kept answers, or a request) on a
    /// background thread, and show what comes back.
    pub(super) fn pump(&mut self, cx: &mut Context<Self>) {
        let Some((env, _)) = &self.llm else { return };
        while let Some(w) = self.nav.take_work() {
            let (http, keys) = (env.http.clone(), env.keys.clone());
            let task = cx.background_spawn(async move { w.run(&*http, &*keys) });
            cx.spawn(async move |this, cx| {
                let done = task.await;
                let _ = this.update(cx, |v, cx| {
                    v.nav.work_done(done);
                    v.cache();
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn ask_focused(&self, window: &Window, cx: &App) -> bool {
        self.ask_input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// The panel wants a question: the box takes the keys, with what was asked before in it.
    pub(super) fn start_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.nav.ask.as_ref().map(|a| a.draft.clone()).unwrap_or_default();
        self.ask_input.update(cx, |s, cx| {
            if s.value().is_empty() && !draft.is_empty() {
                s.set_value(draft, window, cx);
            }
            s.focus(window, cx);
        });
    }

    /// Enter in the box, or 发送: ask what it holds. The send box comes next, unless this
    /// project said not to ask again.
    pub(super) fn submit_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.ask_input.read(cx).value().to_string();
        if q.trim().is_empty() {
            return;
        }
        if !self.nav.ask_typing() {
            self.nav.key("a");
        }
        self.nav.set_ask_draft(&q);
        self.press("enter", cx);
        if !self.nav.ask_typing() {
            self.ask_input.update(cx, |s, cx| s.set_value("", window, cx));
            window.focus(&self.focus, cx);
        }
    }

    /// Esc in the box, or the panel's ×.
    pub(super) fn close_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.press("escape", cx);
        self.ask_input.update(cx, |s, cx| s.set_value("", window, cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A claim's grounds: that step in the conversation.
    fn go_to_cite(&mut self, seq: u32, cx: &mut Context<Self>) {
        self.nav.show_page(Page::Convo);
        self.nav.go_to_seq(seq);
        self.refresh();
        cx.notify();
    }

    /// The button in the top bar, when a model is set up.
    pub(super) fn ask_button(&self, p: Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.nav.llm_ready() {
            return None;
        }
        let on = self.nav.ask.is_some();
        Some(
            div()
                .id("ask-button")
                .flex_none()
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .when(on, |d| d.bg(p.sel))
                .hover(|s| s.bg(p.sel))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if on {
                        this.close_ask(window, cx);
                    } else {
                        this.press("a", cx);
                        this.start_ask(window, cx);
                    }
                }))
                .child(Icon::new(IconName::Bot).size(px(18.)).text_color(if on { p.ink } else { p.muted })),
        )
    }

    /// One claim: its text, then where its grounds are (each a link), or that it has none.
    fn claim(&self, i: usize, c: &ClaimVm, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut d = div().flex().flex_wrap().items_baseline().gap(px(6.)).line_height(relative(1.65));
        // Numbered: the number is the key that goes to its first cited step.
        d = d
            .child(div().flex_none().text_color(p.muted).child(format!("{}.", i + 1)))
            .child(div().child(c.text.clone()));
        if c.cites.is_empty() {
            return d.child(div().flex_none().text_size(px(13.)).text_color(p.faint).child("没有依据"));
        }
        for (j, cite) in c.cites.iter().enumerate() {
            let seq = cite.seq;
            d = d.child(
                div()
                    .id(("cite", i * 100 + j))
                    .flex_none()
                    .px(px(6.))
                    .rounded(px(4.))
                    .bg(p.sel)
                    .text_size(px(13.))
                    .text_color(p.accent)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.go_to_cite(seq, cx)))
                    .child(cite.label.clone()),
            );
        }
        d
    }

    /// The model's words, marked as such: who wrote them, the claims, what it cost.
    fn model_block(
        &self,
        by: String,
        claims: &[ClaimVm],
        cost: Option<String>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut d = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .pl(px(14.))
            .border_l_2()
            .border_color(p.line2)
            .child(div().text_size(px(13.)).text_color(p.faint).child(by));
        for (i, c) in claims.iter().enumerate() {
            d = d.child(self.claim(i, c, p, cx));
        }
        d.children(cost.map(|c| div().text_size(px(12.5)).text_color(p.faint).child(c)))
    }

    /// The panel on the right (design/v4 B1 问这条会话): the question, the answer claim by claim,
    /// and before anything is sent, what goes, how much and to whom, inside the panel.
    pub(super) fn ask_panel(&self, p: Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let a = self.nav.ask_vm()?;
        let t = &self.theme;
        let title = if a.kind == AskKind::Summaries { "回合摘要" } else { "问这条会话" };
        let hint = |id: &'static str, key: String, what: &'static str| {
            div()
                .id(id)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_size(px(t.small))
                .text_color(p.muted)
                .hover(|s| s.text_color(p.ink))
                .child(kbd(&key, p))
                .child(what)
        };
        let again = matches!(a.stage, Stage::Answer | Stage::Failed) && a.kind == AskKind::Question;
        let head = div()
            .flex_none()
            .h(px(56.))
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(24.))
            .border_b_1()
            .border_color(p.line)
            .child(div().flex_1().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(title))
            .when(again, |d| {
                d.child(hint("ask-again", self.keymap.hint("reader.ask"), "再问").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.press("a", cx);
                    },
                )))
            })
            .child(
                hint("ask-close", self.keymap.hint("reader.close"), "关掉")
                    .on_click(cx.listener(|this, _, window, cx| this.close_ask(window, cx))),
            );
        let mut body =
            div().id("ask-body").flex_1().min_h_0().overflow_y_scroll().p(px(24.)).flex().flex_col().gap(px(20.));
        if a.kind == AskKind::Question && !a.asked.is_empty() {
            // What you asked, as a bubble.
            body = body.child(
                div().px(px(14.)).py(px(10.)).rounded(px(10.)).bg(p.sel).text_size(px(15.)).child(a.asked.clone()),
            );
        }
        body = match a.stage {
            Stage::Typing if a.asked.is_empty() => body
                .child(div().text_color(p.muted).child("问这条会话里发生的事。发送之前，先给你看要发什么、多少钱。")),
            Stage::Typing | Stage::Confirm => body,
            Stage::Waiting => body.child(div().text_color(p.muted).child("正在等模型回答……")),
            Stage::Failed => body.child(div().text_color(p.bad).child(a.failed.clone().unwrap_or_default())),
            Stage::Answer => {
                let by = a.by.clone().unwrap_or_default();
                body.child(self.model_block(by, &a.claims, a.cost.clone(), p, cx)).child(
                    div()
                        .text_size(px(t.small))
                        .text_color(p.faint)
                        .child("按数字跳到引用的那一步 · 回答是模型写的，引用的步骤是原文"),
                )
            }
        };
        let foot = (a.stage == Stage::Typing || a.stage == Stage::Failed).then(|| {
            div()
                .flex_none()
                .px(px(24.))
                .pt(px(16.))
                .pb(px(20.))
                .border_t_1()
                .border_color(p.line)
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().flex_1().min_w_0().child(Input::new(&self.ask_input).suffix(kbd("Enter", p))))
                .child(button("ask-send", "问", false, p).on_click(cx.listener(|this, _, window, cx| {
                    this.submit_ask(window, cx);
                })))
        });
        Some(
            div()
                .id("ask")
                .flex_none()
                .w(px(t.detail))
                .h_full()
                .border_l_1()
                .border_color(p.line)
                .bg(p.bg)
                .flex()
                .flex_col()
                .child(head)
                .child(body)
                .children(self.send_box(p, cx))
                .children(foot),
        )
    }

    /// 发送给模型之前 (design/v4 B1), at the foot of the panel: what goes, how much, to whom.
    /// Nothing goes without 发送.
    pub(super) fn send_box(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let a = self.nav.ask_vm()?;
        if a.stage != Stage::Confirm {
            return None;
        }
        let s = a.send.clone()?;
        let t = &self.theme;
        let k = |a: &str| kbd(&self.keymap.hint(a), p);
        // "这条会话的摘录 · 约 3.8 万 token · 约 $0.12 · 发给 …": one line, the parts after it.
        let what: Vec<&str> =
            s.parts.iter().map(|part| part.split_once('：').map_or(part.as_str(), |(w, _)| w)).collect();
        let line = format!("{} · {} · 发给 {}", what.join("、"), s.size, s.to);
        let never = a.never_again;
        let check = div()
            .id("ask-never")
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.press("x", cx);
            }))
            .child(
                div()
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if never { p.ink } else { p.line2 })
                    .when(never, |d| d.bg(p.ink))
                    .when(never, |d| d.child(Icon::new(IconName::Check).size(px(12.)).text_color(p.bg))),
            )
            .child("这个项目以后不用再问")
            .child(k("reader.ask.confirm.never_again"));
        let mut row =
            div().flex().items_center().gap(px(10.)).text_size(px(t.small)).child(check).child(div().flex_1()).child(
                div()
                    .id("ask-cancel")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_color(p.muted)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.press("escape", cx);
                    }))
                    .child("返回")
                    .child(k("reader.ask.confirm.back")),
            );
        if s.ok {
            row = row.child(
                div()
                    .id("ask-go")
                    .flex_none()
                    .h(px(34.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(p.ink)
                    .text_color(p.bg)
                    .font_weight(FontWeight::MEDIUM)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.press("enter", cx);
                    }))
                    .child(format!("发送 {}", self.keymap.hint("reader.ask.confirm.send"))),
            );
        } else {
            row = row.child(div().text_color(p.bad).child("有一段太大，单独一次也放不进，不能发送"));
        }
        Some(
            div().flex_none().px(px(24.)).pb(px(24.)).child(
                div()
                    .p(px(18.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.line2)
                    .bg(p.card)
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("发送给模型之前"))
                    .child(div().text_size(px(t.small)).text_color(p.muted).child(line))
                    .child(row),
            ),
        )
    }

    /// 模型写的摘要 on the 概览: kept summaries, or how to ask for them.
    pub(super) fn summaries_section(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        if !self.nav.llm_ready() {
            return None;
        }
        let label = div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(p.faint);
        let Some((model, claims)) = self.nav.summaries_vm() else {
            return Some(
                div().flex().flex_col().gap(px(6.)).child(label.child("模型写的摘要")).child(
                    div()
                        .id("ask-summaries")
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .min_h(px(48.))
                        .border_b_1()
                        .border_color(p.line)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.sel))
                        .text_color(p.muted)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.press("s", cx);
                        }))
                        .child(kbd("s", p))
                        .child("让模型写回合摘要（先给你看发什么、多少钱）"),
                ),
            );
        };
        Some(div().flex().flex_col().gap(px(6.)).child(label.child("模型写的摘要")).child(self.model_block(
            format!("模型写的 · {model}"),
            &claims,
            None,
            p,
            cx,
        )))
    }
}

/// A button as on the boards: outlined, or filled for the one that does the thing.
fn button(id: &'static str, text: &'static str, primary: bool, p: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(40.))
        .px(px(18.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .font_weight(FontWeight::MEDIUM)
        .when(primary, |d| d.bg(p.ink).text_color(p.bg))
        .when(!primary, |d| d.border_1().border_color(p.line2).hover(|s| s.bg(p.sel)))
        .child(text)
}
