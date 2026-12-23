//! 判定列 (05 M5-7, board Data-judge): the service's [`JudgePage`] drawn as the board has
//! it: the answers beside people's labels on the left (全部 / 试跑的 N 条 / 不一致), the three
//! steps on the right (问题, 试跑, 对全部运行). Enter takes the next step: it is planned off
//! the main thread, shown in the send box, and only sent from there.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::judge::{JudgePage, JudgeVm, NewStep, NewVm, Stage, Tab};
use tscope_service::llm::Settings;

use super::{AppView, Screen, button, kbd};
use crate::theme::Palette;

impl AppView {
    /// The 判定列 page; what can be sent depends on the settings at the time.
    pub fn enter_judges(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A plan, a send box or a run going on stays (a click on 判定列 must not start another).
        if self.judges.as_ref().is_some_and(|p| p.stage != Stage::Idle) {
            self.screen = Screen::Judges;
            self.judge_focus(window, cx);
            cx.notify();
            return;
        }
        window.focus(&self.focus, cx);
        let settings = self.o.llm.as_ref().and_then(|e| Settings::load(&e.config).ok()).filter(Settings::ready);
        let at = self.judges.as_ref().map_or(0, |j| j.at);
        self.judges = Some(JudgePage::open(&self.o.data, settings, self.o.tz_offset_min, at));
        self.screen = Screen::Judges;
        self.notice = None;
        // What the open judge's next step would send is worked out now, off the main thread.
        self.pump_judges(cx);
        cx.notify();
    }

    /// A key for the page: true when it took it (the send box takes every key).
    pub(super) fn judge_key(&mut self, k: &str, cx: &mut Context<Self>) -> bool {
        let Some(page) = &mut self.judges else { return false };
        let used = page.key(k) || page.stage != Stage::Idle;
        if page.focus == tscope_service::judge::Focus::Rows {
            self.judge_rows_scroll.scroll_to_item(page.row);
        }
        self.pump_judges(cx);
        if used {
            cx.notify();
        }
        used
    }

    /// Start what the page asked to run.
    fn pump_judges(&mut self, cx: &mut Context<Self>) {
        let Some(env) = self.o.llm.clone() else { return };
        let Some(w) = self.judges.as_mut().and_then(JudgePage::take_work) else { return };
        let work = cx.background_spawn(async move { w.run(env.http.as_ref(), env.keys.as_ref()) });
        self.judge_work = Some(cx.spawn(async move |this, cx| {
            let d = work.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(p) = &mut v.judges {
                    p.work_done(d);
                }
                v.pump_judges(cx);
                cx.notify();
            });
        }));
        // While it runs, the count moves.
        self.judge_tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let going = this
                    .update(cx, |v, cx| {
                        cx.notify();
                        v.judges.as_ref().is_some_and(JudgePage::busy)
                    })
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        }));
    }

    /// The question box has the keys.
    pub(super) fn judge_typing(&self, window: &Window, cx: &App) -> bool {
        self.judge_input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// While a question is being written its box has the keys; else the page has them.
    pub(super) fn judge_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typing = self.judges.as_ref().is_some_and(JudgePage::typing);
        if typing && !self.judge_typing(window, cx) {
            let draft = self.judges.as_ref().and_then(|p| p.new.as_ref()).map(|n| n.draft.clone()).unwrap_or_default();
            self.judge_input.update(cx, |s, cx| {
                s.set_value(draft, window, cx);
                s.focus(window, cx);
            });
        } else if !typing && self.judge_typing(window, cx) {
            window.focus(&self.focus, cx);
        }
    }

    /// Enter in the question box: on to the labels.
    pub(super) fn judge_question_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.judge_input.read(cx).value().to_string();
        if let Some(p) = &mut self.judges {
            p.set_draft(&q);
        }
        self.judge_key("enter", cx);
        self.judge_focus(window, cx);
    }

    /// A plan or a run is going (tests wait for it).
    pub fn is_judging(&self) -> bool {
        self.judges.as_ref().is_some_and(JudgePage::busy)
    }

    pub(super) fn judges_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let vm = self.judges.as_ref().map(JudgePage::vm).unwrap_or_default();
        if let Some(e) = self.judges.as_ref().and_then(JudgePage::empty) {
            return self.judges_empty(e, vm.failed.clone(), p, cx);
        }
        let w = window.viewport_size().width.as_f32();
        let left_w = (w * 0.23).clamp(360.0, 460.0);
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .relative()
            .child(self.judge_left(&vm, left_w, p, cx))
            .child(self.judge_right(&vm, w - left_w, p, cx));
        if let Some(n) = vm.new.clone() {
            return body.child(self.new_judge(n, vm.failed.clone(), p, cx));
        }
        match self.judge_send_box(&vm, p, cx) {
            Some(b) => body.child(b),
            None => body,
        }
    }

    /// No column yet (design/v4 b3-states 判定列 · 一列都还没有): what a column is, whether
    /// the two things it needs are there, and the button — grey while the model is off.
    fn judges_empty(
        &self,
        e: tscope_service::judge::Empty,
        failed: Option<String>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let km = &self.keymap;
        let ok = |text: String, on: bool| div().text_color(if on { p.ink } else { p.muted }).child(text);
        let now = div()
            .flex_none()
            .w(px(300.))
            .bg(p.side)
            .rounded(px(8.))
            .px(px(20.))
            .py(px(16.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_size(px(14.))
            .child(div().text_size(px(13.)).text_color(p.faint).child("现在"))
            .child(ok(e.labelled, e.labelled_ok))
            .child(ok(e.model, e.model_on));
        let about = div()
            .flex_1()
            .min_w_0()
            .max_w(px(760.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_size(px(15.))
            .line_height(relative(1.7))
            .text_color(p.muted)
            .children(e.lines.into_iter().map(|l| div().child(l)));
        let label = format!("加一列判定 {}", km.hint("judges.new"));
        let mut new = button("judge-new", label, e.model_on, p);
        if e.model_on {
            new = new.on_click(cx.listener(|this, _, window, cx| {
                this.judge_key("n", cx);
                this.judge_focus(window, cx);
            }));
        } else {
            new = new.text_color(p.faint).cursor_default();
        }
        div()
            .flex_1()
            .min_h_0()
            .px(px(64.))
            .pt(px(40.))
            .flex()
            .flex_col()
            .child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child("判定列"))
            .child(div().mt(px(20.)).flex().items_start().gap(px(56.)).child(about).child(now))
            .child(
                div()
                    .mt(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(18.))
                    .child(new)
                    .when_some(e.off_hint, |d, h| d.child(div().text_color(p.muted).child(h))),
            )
            .when_some(failed, |d, f| d.child(div().mt(px(14.)).text_color(p.bad).child(f)))
    }

    /// The judges, each with where it is used and how far it got.
    fn judge_left(&self, vm: &JudgeVm, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let (t, km) = (&self.o.theme, &self.keymap);
        let head = div()
            .flex()
            .items_baseline()
            .gap(px(14.))
            .child(
                div().text_size(px(30.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child("判定列"),
            )
            .when(!vm.judges.is_empty(), |d| {
                d.child(div().text_size(px(15.)).text_color(p.muted).child(vm.count.clone()))
            });
        let items = div()
            .id("judge-list")
            .mt(px(22.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .ml(px(-18.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(vm.judges.iter().enumerate().map(|(i, j)| {
                let on = i == vm.at;
                div()
                    .id(("judge", i))
                    .cursor_pointer()
                    .relative()
                    .px(px(18.))
                    .py(px(13.))
                    .rounded(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .when(on, |d| {
                        d.bg(p.sel).child(
                            div().absolute().left_0().top(px(8.)).bottom(px(8.)).w(px(3.)).rounded(px(2.)).bg(p.ink),
                        )
                    })
                    .when(!on, |d| d.hover(|s| s.bg(p.side)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(pg) = &mut this.judges {
                            pg.select(i);
                        }
                        this.pump_judges(cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(16.5))
                            .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(j.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(if j.failed { p.bad } else { p.muted })
                            .child(j.sub.clone()),
                    )
            }))
            .child(
                div()
                    .id("judge-add")
                    .cursor_pointer()
                    .mt(px(16.))
                    .ml(px(18.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(15.))
                    .text_color(p.muted)
                    .hover(|s| s.text_color(p.ink))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.judge_key("n", cx);
                        this.judge_focus(window, cx);
                    }))
                    .child("+ 加一列")
                    .child(kbd(km.hint("judges.new"), p, t)),
            );
        let hint = |keys: Vec<String>, what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .children(keys.into_iter().map(|k| kbd(k, p, t)))
                .child(div().ml(px(2.)).child(what))
        };
        let foot = div()
            .flex_none()
            .pt(px(14.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .flex_wrap()
            .gap_x(px(18.))
            .gap_y(px(6.))
            .text_size(px(13.))
            .text_color(p.muted)
            .child(hint(vec![km.hint("judges.down"), km.hint("judges.up")], "选"))
            .child(hint(vec![km.hint("judges.new")], "加一列"))
            .child(hint(vec![km.hint("judges.back")], "回主页"));
        div()
            .flex_none()
            .w(px(width))
            .h_full()
            .px(px(48.))
            .pt(px(34.))
            .pb(px(18.))
            .border_r_1()
            .border_color(p.line)
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .mt(px(12.))
                    .text_size(px(14.))
                    .line_height(relative(1.6))
                    .text_color(p.muted)
                    .child(vm.about.clone()),
            )
            .child(items)
            .child(foot)
    }

    /// The open judge: its question, the three steps, the trial, what the next step sends, the
    /// answers that disagree with you.
    fn judge_right(&self, vm: &JudgeVm, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let (t, km) = (&self.o.theme, &self.keymap);
        let (pl, pr) = (46.0, 48.0);
        let inner = width - pl - pr;
        let col = div().flex_1().min_w_0().h_full().pl(px(pl)).pr(px(pr)).pt(px(34.)).pb(px(18.)).flex().flex_col();
        if vm.judges.is_empty() {
            return col.child(div().text_color(p.muted).child("还没有判定列。")).child(div().mt(px(16.)).flex().child(
                button("judge-new", format!("加一列 {}", km.hint("judges.new")), true, p).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.judge_key("n", cx);
                        this.judge_focus(window, cx);
                    },
                )),
            ));
        }
        let steps =
            div().mt(px(18.)).flex().items_center().gap(px(28.)).children(vm.steps.iter().enumerate().map(|(i, s)| {
                let current = !s.done && vm.steps[..i].iter().all(|x| x.done);
                let mark = div()
                    .flex_none()
                    .size(px(22.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.));
                let mark = if s.done {
                    mark.bg(p.ink).text_color(p.bg).child("✓")
                } else {
                    mark.border_1().border_color(if current { p.ink } else { p.line2 }).child((i + 1).to_string())
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .text_size(px(15.))
                    .when(current, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(!s.done && !current, |d| d.text_color(p.muted))
                    .child(mark)
                    .child(s.text.clone())
            }));
        let mut top = div().mt(px(24.)).flex().gap(px(40.)).items_start();
        if let Some(tr) = &vm.trial {
            let figure = |f: &tscope_service::judge::Figure| {
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(28.))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(relative(1.15))
                            .child(f.big.clone()),
                    )
                    .child(div().mt(px(2.)).text_size(px(13.)).child(f.label.clone()))
                    .child(div().text_size(px(12.5)).text_color(p.muted).child(f.sub.clone()))
            };
            let cell_w = ((inner - 820.0) / 2.0).clamp(118.0, 170.0);
            let cell = |c: &tscope_service::judge::GridCell| {
                let d = div()
                    .w(px(cell_w))
                    .h(px(cell_w * 0.55))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(2.))
                    .text_size(px(26.));
                if c.agree {
                    d.bg(p.ink).text_color(p.bg).child(c.n.to_string())
                } else {
                    d.bg(p.bad_soft)
                        .text_color(p.ink)
                        .child(c.n.to_string())
                        .child(div().text_size(px(15.)).text_color(p.bad).child("✗"))
                }
            };
            let label = |s: &'static str| div().text_size(px(13.)).text_color(p.muted).child(s);
            let grid = div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .pl(px(76.))
                        .child(div().w(px(cell_w)).flex().justify_center().child(label("模型 是")))
                        .child(div().w(px(cell_w)).flex().justify_center().child(label("模型 否"))),
                )
                .children(tr.grid.iter().zip(["人工 是", "人工 否"]).map(|(row, name)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().w(px(70.)).child(label(name)))
                        .child(cell(&row[0]))
                        .child(cell(&row[1]))
                }))
                .child(div().mt(px(6.)).pl(px(76.)).text_size(px(13.)).text_color(p.muted).child(tr.note.clone()))
                .when(!tr.by.is_empty(), |d| {
                    d.child(div().pl(px(76.)).text_size(px(13.)).text_color(p.muted).child(tr.by.clone()))
                });
            top = top
                .child(
                    div()
                        .flex_none()
                        .w(px(190.))
                        .flex()
                        .flex_col()
                        .gap(px(18.))
                        .children(tr.figures.iter().map(figure)),
                )
                .child(grid);
        }
        if let Some(c) = &vm.card {
            let card = div()
                .flex_1()
                .min_w(px(260.))
                .p(px(20.))
                .rounded(px(10.))
                .border_1()
                .border_color(p.line)
                .bg(p.card)
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().text_size(px(15.5)).font_weight(FontWeight::SEMIBOLD).child(c.title.clone()))
                .children(c.lines.iter().map(|l| {
                    div()
                        .text_size(px(13.5))
                        .line_height(relative(1.55))
                        .text_color(if c.warn { p.bad } else { p.muted })
                        .child(l.clone())
                }))
                .when(vm.stage == Stage::Running, |d| {
                    let (done, total) = vm.progress.unwrap_or((0, 0));
                    let fill = if total == 0 { 0.0 } else { done as f32 / total as f32 };
                    d.child(
                        div()
                            .mt(px(8.))
                            .h(px(6.))
                            .w_full()
                            .rounded(px(3.))
                            .bg(p.line)
                            .child(div().h_full().w(relative(fill)).rounded(px(3.)).bg(p.ink)),
                    )
                    .child(div().mt(px(10.)).flex().child(
                        button("judge-stop", format!("停下 {}", km.hint("judges.running.stop")), false, p).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.judge_key("escape", cx);
                            }),
                        ),
                    ))
                })
                .when(c.go.is_some() || c.edit, |d| {
                    d.child(
                        div()
                            .mt(px(14.))
                            .flex()
                            .items_center()
                            .gap(px(16.))
                            .when_some(c.go.clone(), |d, go| {
                                d.child(
                                    button("judge-go-plan", format!("{go} {}", km.hint("judges.start")), true, p)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.judge_key("enter", cx);
                                        })),
                                )
                            })
                            .when(c.edit, |d| {
                                d.child(
                                    div()
                                        .id("judge-edit")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(px(14.))
                                        .text_color(p.muted)
                                        .hover(|s| s.text_color(p.ink))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.judge_key("e", cx);
                                            this.judge_focus(window, cx);
                                        }))
                                        .child("改问题")
                                        .child(kbd(km.hint("judges.edit"), p, t)),
                                )
                            }),
                    )
                });
            top = top.child(card);
        }
        let tabs = div()
            .mt(px(30.))
            .flex()
            .items_center()
            .gap(px(20.))
            .children(vm.tabs.iter().zip(Tab::TABS).enumerate().map(|(i, (tab, which))| {
                div()
                    .id(("judge-tab", i))
                    .cursor_pointer()
                    .pb(px(6.))
                    .border_b_2()
                    .text_size(px(15.))
                    .when(tab.on, |d| d.border_color(p.ink).font_weight(FontWeight::SEMIBOLD))
                    .when(!tab.on, |d| {
                        d.border_color(gpui_kit::transparent_black()).text_color(p.muted).hover(|s| s.text_color(p.ink))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(pg) = &mut this.judges {
                            while pg.tab != which {
                                pg.key("tab");
                            }
                        }
                        cx.notify();
                    }))
                    .child(tab.label.clone())
            }))
            .child(
                div()
                    .pb(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child(kbd(km.hint("judges.next_tab"), p, t))
                    .child("换"),
            )
            .child(div().flex_1())
            .child(div().pb(px(6.)).text_size(px(13.)).text_color(p.muted).child(vm.rows_note.clone()));
        let rows_focus = vm.focus == tscope_service::judge::Focus::Rows;
        let rows = div()
            .id("judge-rows")
            .mt(px(10.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.judge_rows_scroll)
            .mx(px(-14.))
            .flex()
            .flex_col()
            .children(vm.rows.iter().enumerate().map(|(i, r)| {
                let on = i == vm.row;
                let answer = div()
                    .flex_none()
                    .w(px(150.))
                    .flex()
                    .gap(px(4.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .when(!r.you.is_empty(), |d| d.child(format!("你 {} ·", r.you)))
                    .child("模型")
                    .child(div().when(r.agree == Some(false), |d| d.text_color(p.bad)).child(r.model.clone()))
                    .when(r.agree == Some(false), |d| d.child(div().text_color(p.bad).child("✗")));
                div()
                    .id(("judge-row", i))
                    .cursor_pointer()
                    .flex_none()
                    .min_h(px(56.))
                    .px(px(14.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .when(on && rows_focus, |d| d.bg(p.sel))
                    .when(on && !rows_focus, |d| d.bg(p.side))
                    .when(!on, |d| d.hover(|s| s.bg(p.side)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(pg) = &mut this.judges {
                            pg.open_row(i);
                        }
                        this.judge_open(window, cx);
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(px((inner * 0.22).clamp(240.0, 320.0)))
                            .flex()
                            .flex_col()
                            .child(
                                div().truncate().font_family(t.mono.clone()).text_size(px(15.)).child(r.title.clone()),
                            )
                            .child(div().text_size(px(13.)).text_color(p.muted).child(r.sub.clone())),
                    )
                    .child(answer)
                    .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).child(r.why.clone()))
                    .child(div().flex_none().text_size(px(13.)).text_color(p.muted).child(if r.step.is_empty() {
                        "›".to_string()
                    } else {
                        format!("{} ›", r.step)
                    }))
            }))
            .when(vm.rows.is_empty(), |d| {
                d.child(div().px(px(14.)).py(px(16.)).text_color(p.muted).child(vm.rows_empty.clone()))
            });
        let hint = |keys: Vec<String>, what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .children(keys.into_iter().map(|k| kbd(k, p, t)))
                .child(div().ml(px(2.)).child(what))
        };
        let foot = div()
            .flex_none()
            .pt(px(14.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .flex_wrap()
            .gap_x(px(22.))
            .gap_y(px(6.))
            .text_size(px(13.))
            .text_color(p.muted)
            .when_some(vm.failed.clone(), |d, f| d.child(div().w_full().text_color(p.bad).child(f)))
            .when_some(vm.last.clone(), |d, l| d.child(div().w_full().text_color(p.ink).child(l)))
            .when(rows_focus, |d| {
                d.child(hint(vec![km.hint("judges.rows.down"), km.hint("judges.rows.up")], "选"))
                    .child(hint(vec![km.hint("judges.rows.open")], "在对话里看那一步"))
                    .child(hint(vec![km.hint("judges.rows.back")], "回到判定列"))
            })
            .when(!rows_focus, |d| {
                d.when(vm.card.as_ref().is_some_and(|c| c.go.is_some()), |d| {
                    d.child(hint(vec![km.hint("judges.start")], "先看要发什么"))
                })
                .child(hint(vec![km.hint("judges.rows")], "到不一致的列表，Enter 在对话里看那一步"))
                .child(hint(vec![km.hint("judges.edit")], "改问题"))
            });
        col.child(
            div()
                .text_size(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .line_height(relative(1.3))
                .child(vm.name.clone()),
        )
        .child(div().mt(px(10.)).text_size(px(15.)).line_height(relative(1.6)).child(vm.question.clone()))
        .child(steps)
        .child(top)
        .child(tabs)
        .child(rows)
        .child(foot)
    }

    /// Enter (or a click) on a row: the conversation at the step its answer cites.
    pub(super) fn judge_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, seq)) = self.judges.as_mut().and_then(JudgePage::take_open) else { return };
        self.open_session(std::path::Path::new(&path), window, cx);
        if let (Some(seq), Some(r)) = (seq, &self.reader) {
            r.update(cx, |r, cx| {
                r.show_page(tscope_service::nav::Page::Convo, cx);
                r.go_to(seq, "", window, cx);
            });
        }
    }

    /// 加一列 (design/v4 b3-dialogs): 1 / 3 the question in its box; 2 / 3 which label means 是;
    /// 3 / 3 which means 否 — the labels with their keys and how many carry each.
    fn new_judge(&self, n: NewVm, failed: Option<String>, p: Palette, cx: &mut Context<Self>) -> Div {
        use super::dialogs::{buttons, card, main_button, modal, word_button};
        let t = &self.o.theme;
        let key =
            |action: &str| tscope_service::keymap::label(self.keymap.keys(action).first().map_or("", |k| k.as_str()));
        let mut c = card(if n.step == NewStep::Question { 640. } else { 560. }, n.title.clone(), p);
        if n.step == NewStep::Question {
            c = c
                .child(div().text_size(px(14.)).text_color(p.muted).child(if n.editing {
                    "问一个是非题，模型对每条轨迹回答是或否"
                } else {
                    "问一个是非题，模型对每条轨迹回答是或否，并写出依据的步骤"
                }))
                .child(
                    div()
                        .h(px(44.))
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(p.ink)
                        .child(Input::new(&self.judge_input).appearance(false)),
                )
                .child(div().text_size(px(14.)).text_color(p.faint).whitespace_normal().child(if n.editing {
                    n.note.clone()
                } else {
                    "下一步选你标的哪个标注算“是”、哪个算“否”，用来试跑对比".into()
                }));
        } else {
            let rows = div().flex().flex_col().gap(px(2.)).children(n.items.iter().enumerate().map(|(i, c)| {
                let on = i == n.pick;
                div()
                    .id(("judge-code", i))
                    .h(px(44.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.sel).font_weight(FontWeight::MEDIUM))
                    .when(c.taken, |d| d.text_color(p.faint))
                    .hover(|s| s.bg(p.sel))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(pg) = &mut this.judges
                            && let Some(nj) = &mut pg.new
                        {
                            nj.pick = i;
                        }
                        this.judge_key("enter", cx);
                    }))
                    .child(super::kbd(c.key.clone(), p, t))
                    .child(div().flex_1().child(if c.taken {
                        format!("{}（已经算“是”）", c.name)
                    } else {
                        c.name.clone()
                    }))
                    .child(div().text_size(px(13.)).text_color(p.faint).child(c.count.clone()))
            }));
            c = c
                .when_some(n.yes.clone().filter(|_| n.step == NewStep::No), |d, y| {
                    d.child(div().text_size(px(14.)).text_color(p.muted).child(format!("“是”= {y}")))
                })
                .child(rows)
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child("至少要有两种标注；“是”和“否”不能是同一个。试跑用标了这两个的轨迹，各至少 5 条。"),
                );
        }
        if let Some(f) = failed {
            c = c.child(div().text_size(px(14.)).text_color(p.bad).child(f));
        }
        let (go, back) = match (n.editing, n.step) {
            (true, _) => (("改好了", "judges.question.next"), ("不改", "judges.question.back")),
            (false, NewStep::Question) => (("下一步", "judges.question.next"), ("取消", "judges.question.back")),
            (false, _) => (("选这个", "judges.pick.pick"), ("上一步", "judges.pick.back")),
        };
        let question = n.step == NewStep::Question;
        c = c.child(
            buttons()
                .child(main_button("judge-next", go.0, &key(go.1), p).on_click(cx.listener(
                    move |this, _, window, cx| {
                        if question {
                            this.judge_question_done(window, cx);
                        } else {
                            this.judge_key("enter", cx);
                        }
                    },
                )))
                .child(word_button("judge-back", back.0, &key(back.1), p, t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.judge_key("escape", cx);
                    },
                ))),
        );
        modal(c)
    }

    fn judge_send_box(&self, vm: &JudgeVm, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        use super::dialogs::{buttons, card, main_button, modal, send_card_body, word_button};
        if vm.stage != Stage::Confirm {
            return None;
        }
        let c = vm.send_card.clone()?;
        let t = &self.o.theme;
        let key =
            |action: &str| tscope_service::keymap::label(self.keymap.keys(action).first().map_or("", |k| k.as_str()));
        Some(modal(
            card(760., "发给模型之前", p).child(send_card_body(&c, p, t)).child(
                buttons()
                    .child(main_button("judge-go", "发送", &key("judges.confirm.send"), p).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.judge_key("enter", cx);
                        },
                    )))
                    .child(word_button("judge-cancel", "返回", &key("judges.confirm.cancel"), p, t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.judge_key("escape", cx);
                        }),
                    )),
            ),
        ))
    }
}
