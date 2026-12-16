//! 用一句话问 (06 M6-6): on the 统计 page and the 审查 queue, `a` opens a box over the page; the
//! sentence goes to the model (after the send box, unless turned off) and the query that comes
//! back is put into the page's query box, focused, not run. Enter there runs it.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::tql_ask::{Generated, KeyOut, Stage, Target, TqlAsk};

use super::{AppView, Screen, button};
use crate::theme::Palette;

impl AppView {
    /// Offered here: the page takes a query and a model is set up.
    pub fn tql_ask_offered(&self) -> bool {
        matches!(self.screen, Screen::Stats | Screen::Review) && self.llm_ctx().is_some()
    }

    fn llm_ctx(&self) -> Option<tscope_service::ask::LlmCtx> {
        let env = self.o.llm.as_ref()?;
        let settings =
            tscope_service::llm::Settings::load(&env.config).ok().filter(tscope_service::llm::Settings::ready)?;
        Some(tscope_service::ask::LlmCtx { settings, config: env.config.clone(), data: self.o.data.clone() })
    }

    /// `a` on the page. False when it is not offered here.
    pub fn open_tql_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let target = match self.screen {
            Screen::Stats => Target::Stats,
            Screen::Review => Target::Review,
            _ => return false,
        };
        let Some(ctx) = self.llm_ctx() else { return false };
        self.tql_ask = Some(TqlAsk::new(target, ctx));
        self.tql_focus(window, cx);
        cx.notify();
        true
    }

    /// A key while the box shows: it has them all.
    pub(super) fn tql_ask_key(&mut self, k: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(a) = &mut self.tql_ask
            && a.key(k) == KeyOut::Close
        {
            self.tql_ask = None;
        }
        self.pump_tql(window, cx);
        self.tql_focus(window, cx);
        cx.notify();
    }

    /// Enter in the sentence box.
    pub(super) fn tql_sentence_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.tql_input.read(cx).value().to_string();
        if let Some(a) = &mut self.tql_ask {
            a.draft = q;
        }
        self.tql_ask_key("enter", window, cx);
    }

    /// The sentence box has the keys.
    pub fn tql_typing(&self, window: &Window, cx: &App) -> bool {
        self.tql_input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// While a sentence is being written its box has the keys; else the window does.
    fn tql_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typing = self.tql_ask.as_ref().is_some_and(|a| a.stage == Stage::Typing);
        if typing && !self.tql_typing(window, cx) {
            let draft = self.tql_ask.as_ref().map(|a| a.draft.clone()).unwrap_or_default();
            self.tql_input.update(cx, |s, cx| {
                s.set_value(draft, window, cx);
                s.focus(window, cx);
            });
        } else if !typing && self.tql_typing(window, cx) {
            window.focus(&self.focus, cx);
        }
    }

    fn pump_tql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(env) = self.o.llm.clone() else { return };
        let Some(w) = self.tql_ask.as_mut().and_then(TqlAsk::take_work) else { return };
        let work = cx.background_spawn(async move { w.run(env.http.as_ref(), env.keys.as_ref()) });
        // A request it replaces is dropped with its task, so this is set, not counted.
        self.tql_running = true;
        self.tql_work = Some(cx.spawn_in(window, async move |this, cx| {
            let d = work.await;
            let _ = this.update_in(cx, |v, window, cx| {
                v.tql_running = false;
                let Some(a) = &mut v.tql_ask else { return };
                if let Some(g) = a.work_done(d) {
                    let target = a.target;
                    v.tql_ask = None;
                    v.tql_fill(target, g, window, cx);
                }
                v.tql_focus(window, cx);
                cx.notify();
            });
        }));
    }

    /// A query that came back goes into its page's box, focused, not run.
    fn tql_fill(&mut self, target: Target, g: Generated, window: &mut Window, cx: &mut Context<Self>) {
        let input = match target {
            Target::Stats => self.stats_query.clone(),
            Target::Review => self.review_query.clone(),
        };
        input.update(cx, |s, cx| {
            s.set_value(g.tql.clone(), window, cx);
            s.focus(window, cx);
        });
        self.notice = Some(match g.problem {
            Some(p) => format!("生成的查询还不能运行：{p}。改好再按 Enter（{}）", g.cost),
            None => format!("查询已经填进框里，看一看、可以改，按 Enter 运行（{}）", g.cost),
        });
    }

    /// The 统计 page's query box (tests read what was filled in).
    pub fn stats_query_input(&self) -> &Entity<gpui_kit::component::input::InputState> {
        &self.stats_query
    }

    /// The sentence box.
    pub fn tql_input(&self) -> &Entity<gpui_kit::component::input::InputState> {
        &self.tql_input
    }

    /// A request still going (tests wait for it).
    pub fn is_asking_tql(&self) -> bool {
        self.tql_running
    }

    /// Beside 运行 in the query row, when offered.
    pub(super) fn tql_ask_button(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        button("tql-open", "用一句话问", false, p).on_click(cx.listener(|this, _, window, cx| {
            this.open_tql_ask(window, cx);
        }))
    }

    /// The box over the page.
    pub(super) fn tql_ask_box(&self, a: &TqlAsk, p: Palette, cx: &mut Context<Self>) -> Div {
        let vm = a.vm();
        let fact = |k: &'static str, v: String| {
            div().flex().gap(px(12.)).child(div().flex_none().w(px(72.)).text_color(p.faint).child(k)).child(v)
        };
        let title = match a.target {
            Target::Stats => "用一句话说要统计哪些会话",
            Target::Review => "用一句话说要审查哪些轨迹",
        };
        let body = match vm.stage {
            Stage::Typing => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .h(px(44.))
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(p.line2)
                        .child(Input::new(&self.tql_input).appearance(false)),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(p.faint)
                        .child("生成的查询会填进页面的查询框，看过、改过再按 Enter 运行。"),
                ),
            Stage::Confirm => {
                let s = vm.send.clone().unwrap_or_else(|| tscope_service::ask::SendVm {
                    summary: String::new(),
                    size: String::new(),
                    to: String::new(),
                    parts: Vec::new(),
                    ok: true,
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(div().text_color(p.muted).child("按发送之前，什么都不会发出去。"))
                    .child(div().flex().flex_col().gap(px(4.)).children(s.parts.iter().map(|x| div().child(x.clone()))))
                    .child(div().flex().flex_col().gap(px(6.)).child(fact("大小", s.size)).child(fact("发给", s.to)))
                    .child(
                        div()
                            .id("tql-never")
                            .cursor_pointer()
                            .text_color(p.muted)
                            .child(if vm.never_again { "☑ 以后不用再问" } else { "☐ 以后不用再问" })
                            .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("x", window, cx))),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(12.))
                            .child(
                                button("tql-back", "返回", false, p).on_click(
                                    cx.listener(|this, _, window, cx| this.tql_ask_key("escape", window, cx)),
                                ),
                            )
                            .child(
                                button("tql-send", "发送", true, p)
                                    .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("enter", window, cx))),
                            ),
                    )
            }
            Stage::Waiting => div().text_color(p.muted).child(format!("正在生成查询：{}", vm.asked)),
            Stage::Failed => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(div().text_color(p.bad).whitespace_normal().child(vm.failed.clone().unwrap_or_default())),
        };
        let card = div()
            .w(px(600.))
            .bg(p.bg)
            .rounded(px(12.))
            .border_1()
            .border_color(p.line)
            .p(px(28.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title))
            .when(vm.stage != Stage::Typing, |d| d.child(div().child(format!("你问：{}", vm.asked))))
            .child(body)
            .child(div().text_size(px(13.5)).text_color(p.faint).child(vm.help));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0., 0., 0., 0.28))
            .occlude()
            .child(card)
    }
}
