//! 用一句话问 (06 M6-6): on the 统计 page and the 审查 queue, `a` opens a box over the page; the
//! sentence goes to the model (after the send box, unless turned off) and the query that comes
//! back is put into the page's query box, focused, not run. Enter there runs it.

use gpui_kit::component::input::Input;
use gpui_kit::*;
use tscope_service::tql_ask::{Generated, KeyOut, Stage, Target, TqlAsk};

use super::{AppView, Screen};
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
        if let Some(a) = &mut self.tql_ask {
            let target = a.target;
            match a.key(k) {
                KeyOut::Close => self.tql_ask = None,
                KeyOut::Put(g) => {
                    self.tql_ask = None;
                    self.tql_fill(target, g, window, cx);
                }
                _ => {}
            }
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
                a.work_done(d);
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

    /// The box over the page (design/v4 b3-dialogs 用一句话问): the sentence; before it goes, 发给
    /// 模型之前; then the query the model wrote, to put in the page's box (not run).
    pub(super) fn tql_ask_box(&self, a: &TqlAsk, p: Palette, cx: &mut Context<Self>) -> Div {
        use super::dialogs::{buttons, card, main_button, modal, remember_box, send_card_body, word_button};
        let vm = a.vm();
        let t = &self.o.theme;
        let key =
            |action: &str| tscope_service::keymap::label(self.keymap.keys(action).first().map_or("", |k| k.as_str()));
        let asked = |text: String| {
            div()
                .h(px(44.))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded(px(10.))
                .border_1()
                .border_color(p.line2)
                .text_color(p.muted)
                .truncate()
                .child(text)
        };
        let body = match vm.stage {
            Stage::Typing => card(760., "用一句话问", p)
                .child(
                    div()
                        .h(px(44.))
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(p.ink)
                        .child(Input::new(&self.tql_input).appearance(false)),
                )
                .child(div().text_size(px(14.)).text_color(p.faint).child(match a.target {
                    Target::Stats => "说要统计哪些会话。模型写出查询，放进统计页的查询框，你看过再运行。",
                    Target::Review => "说要审查哪些轨迹。模型写出查询，放进审查页的查询框，你看过再运行。",
                }))
                .child(
                    buttons()
                        .child(
                            main_button("tql-go", "让模型写", &key("tql.ask"), p)
                                .on_click(cx.listener(|this, _, window, cx| this.tql_sentence_done(window, cx))),
                        )
                        .child(
                            word_button("tql-close", "关掉", &key("tql.close"), p, t)
                                .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("escape", window, cx))),
                        ),
                ),
            Stage::Confirm => {
                let c = vm.card.clone().unwrap_or_default();
                card(760., "发给模型之前", p)
                    .child(send_card_body(&c, p, t))
                    .child(
                        remember_box(
                            "tql-never",
                            vm.never_again,
                            "这里以后不用再问",
                            &key("tql.confirm.never_again"),
                            p,
                            t,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("x", window, cx))),
                    )
                    .child(
                        buttons()
                            .child(
                                main_button("tql-send", "发送", &key("tql.confirm.send"), p)
                                    .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("enter", window, cx))),
                            )
                            .child(
                                word_button("tql-back", "返回", &key("tql.confirm.back"), p, t).on_click(
                                    cx.listener(|this, _, window, cx| this.tql_ask_key("escape", window, cx)),
                                ),
                            ),
                    )
            }
            Stage::Waiting => card(760., "用一句话问", p)
                .child(asked(vm.asked.clone()))
                .child(div().text_color(p.muted).child("模型正在写查询……"))
                .child(
                    buttons().child(
                        word_button("tql-close", "不等了", &key("tql.waiting.close"), p, t)
                            .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("escape", window, cx))),
                    ),
                ),
            Stage::Answered => card(760., "用一句话问", p)
                .child(asked(vm.asked.clone()))
                .child(div().text_size(px(14.)).text_color(p.muted).whitespace_normal().child(vm.answer_note.clone()))
                .child(
                    div()
                        .px(px(14.))
                        .py(px(12.))
                        .rounded(px(8.))
                        .bg(p.code)
                        .font_family(t.mono.clone())
                        .text_size(px(14.))
                        .whitespace_normal()
                        .child(vm.tql.clone()),
                )
                .child(
                    buttons()
                        .child(
                            main_button("tql-put", "放进查询框", &key("tql.answered.put"), p)
                                .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("enter", window, cx))),
                        )
                        .child(
                            word_button("tql-again", "再问一句", &key("tql.answered.again"), p, t)
                                .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("tab", window, cx))),
                        )
                        .child(
                            word_button("tql-close", "关掉", &key("tql.answered.close"), p, t)
                                .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("escape", window, cx))),
                        ),
                ),
            Stage::Failed => card(760., "用一句话问", p)
                .child(asked(vm.asked.clone()))
                .child(div().text_color(p.bad).whitespace_normal().child(vm.failed.clone().unwrap_or_default()))
                .child(
                    buttons()
                        .child(
                            main_button("tql-again", "改一改再问", &key("tql.failed.again"), p)
                                .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("enter", window, cx))),
                        )
                        .child(
                            word_button("tql-close", "关掉", &key("tql.failed.close"), p, t)
                                .on_click(cx.listener(|this, _, window, cx| this.tql_ask_key("escape", window, cx))),
                        ),
                ),
        };
        modal(body)
    }
}
