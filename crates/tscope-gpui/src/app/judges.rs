//! 判定列 (05 M5-7, board Data-judge): the service's [`JudgePage`] drawn as the board has
//! it: the answers beside people's labels on the left (全部 / 试跑的 N 条 / 不一致), the three
//! steps on the right (问题, 试跑, 对全部运行). Enter takes the next step: it is planned off
//! the main thread, shown in the send box, and only sent from there.

use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::judge::{JudgePage, JudgeVm, NewStep, NewVm, Stage, Tab};
use tscope_service::llm::Settings;

use super::{AppView, Screen};
use crate::theme::Palette;

impl AppView {
    /// The 判定列 page; what can be sent depends on the settings at the time.
    pub fn enter_judges(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        // A plan, a send box or a run going on stays (a click on 判定列 must not start another).
        if self.judges.as_ref().is_some_and(|p| p.stage != Stage::Idle) {
            self.screen = Screen::Judges;
            cx.notify();
            return;
        }
        let settings = self.o.llm.as_ref().and_then(|e| Settings::load(&e.config).ok()).filter(Settings::ready);
        let at = self.judges.as_ref().map_or(0, |j| j.at);
        let mut page = JudgePage::open(&self.o.data, settings);
        page.at = at.min(page.judges.len().saturating_sub(1));
        self.judges = Some(page);
        self.screen = Screen::Judges;
        self.notice = None;
        cx.notify();
    }

    /// A key for the page: true when it took it (the send box takes every key).
    pub(super) fn judge_key(&mut self, k: &str, cx: &mut Context<Self>) -> bool {
        let Some(page) = &mut self.judges else { return false };
        let used = page.key(k) || page.stage != Stage::Idle;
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

    pub(super) fn judges_page(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let vm = self.judges.as_ref().map(JudgePage::vm).unwrap_or_default();
        if let Some(n) = vm.new.clone() {
            return self.new_judge(n, vm.failed.clone(), p, cx);
        }
        let title =
            |s: String| div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child(s);
        if vm.judges.is_empty() {
            let col = Self::column(880.)
                .gap(px(16.))
                .child(title("判定列".into()))
                .child(div().text_color(p.muted).child(
                    "一列是一个是非问题，例如“它有没有改测试文件让测试通过”。先在人工标过的轨迹上试跑，和人工比一致率过线了，才能对全部运行；结果是查询里的一列（judged）。",
                ))
                .child(
                    div().flex().child(
                        div()
                            .id("judge-new")
                            .h(px(40.))
                            .px(px(18.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .font_weight(FontWeight::MEDIUM)
                            .bg(p.ink)
                            .text_color(p.bg)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.judge_key("n", cx);
                                this.judge_focus(window, cx);
                            }))
                            .child("加一列判定"),
                    ),
                );
            return div().flex_1().min_h_0().flex().justify_center().child(col);
        }
        let left = div()
            .id("judge-left")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .px(px(48.))
            .py(px(40.))
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(title(format!("判定列：{}", vm.name)))
            .child(self.judge_chips(&vm, p, cx))
            .child(self.judge_tabs(&vm, p, cx))
            .child(judge_table(&vm, p));
        let body = div().flex_1().min_h_0().flex().relative().child(left).child(self.judge_panel(&vm, p, cx));
        match self.judge_send_box(&vm, p, cx) {
            Some(b) => body.child(b),
            None => body,
        }
    }

    /// 加一列: the question in its box, then which label means 是 and which 否.
    fn new_judge(&self, n: NewVm, failed: Option<String>, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut col = Self::column(720.)
            .gap(px(20.))
            .child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child("加一列判定"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("问题"))
                    .child(if n.step == NewStep::Question {
                        div().child(Input::new(&self.judge_input)).into_any_element()
                    } else {
                        div().child(n.draft.clone()).into_any_element()
                    })
                    .child(
                        div().text_size(px(14.)).text_color(p.muted).child("回答是、否或说不清，并写出依据的步骤。"),
                    ),
            );
        if n.step != NewStep::Question {
            let head = match (&n.step, &n.yes) {
                (NewStep::No, Some(y)) => format!("“是”= {y}；哪个标注算“否”"),
                _ => "人工标了哪个标注，算“是”".into(),
            };
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(head))
                    .children(n.codes.iter().enumerate().map(|(i, c)| {
                        let on = i == n.pick;
                        div()
                            .id(("judge-code", i))
                            .h(px(40.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .when(on, |d| d.bg(p.sel).font_weight(FontWeight::MEDIUM))
                            .hover(|s| s.bg(p.sel))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(pg) = &mut this.judges
                                    && let Some(nj) = &mut pg.new
                                {
                                    nj.pick = i;
                                }
                                this.judge_key("enter", cx);
                            }))
                            .child(c.clone())
                    }))
                    .child(
                        div()
                            .pt(px(8.))
                            .text_size(px(14.))
                            .text_color(p.faint)
                            .child("试跑用整条轨迹上标了这两个标注的会话，“是”“否”各至少 5 条。"),
                    ),
            );
        }
        if let Some(f) = failed {
            col = col.child(div().text_color(p.bad).child(f));
        }
        col = col.child(div().text_size(px(13.)).text_color(p.faint).child(if n.step == NewStep::Question {
            "Enter 下一步 · Esc 不加了"
        } else {
            "j/k 选标注 · Enter 选定 · Esc 上一步"
        }));
        div().flex_1().min_h_0().flex().justify_center().child(col)
    }

    fn judge_chips(&self, vm: &JudgeVm, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(vm.judges.iter().enumerate().map(|(i, j)| {
                let on = i == vm.at;
                div()
                    .id(("judge", i))
                    .cursor_pointer()
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(8.))
                    .when(on, |d| d.bg(p.sel).font_weight(FontWeight::MEDIUM))
                    .when(!on, |d| d.text_color(p.muted).hover(|s| s.text_color(p.ink)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(pg) = &mut this.judges {
                            pg.select(i);
                            cx.notify();
                        }
                    }))
                    .child(j.name.clone())
                    .child(div().text_size(px(13.)).text_color(p.faint).child(j.state.clone()))
            }))
            .child(
                div()
                    .id("judge-add")
                    .cursor_pointer()
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .text_color(p.muted)
                    .hover(|s| s.text_color(p.ink).bg(p.sel))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.judge_key("n", cx);
                        this.judge_focus(window, cx);
                    }))
                    .child("+ 加一列"),
            )
    }

    fn judge_tabs(&self, vm: &JudgeVm, p: Palette, cx: &mut Context<Self>) -> Div {
        div().flex().gap(px(4.)).children(Tab::TABS.iter().zip(&vm.tabs).enumerate().map(|(i, (tab, (name, n)))| {
            let (tab, on) = (*tab, *tab == vm.tab);
            div()
                .id(("judge-tab", i))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(36.))
                .px(px(14.))
                .rounded(px(8.))
                .text_size(px(14.5))
                .when(on, |d| d.bg(p.sel).text_color(p.ink).font_weight(FontWeight::MEDIUM))
                .when(!on, |d| d.text_color(p.muted).hover(|s| s.text_color(p.ink)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(pg) = &mut this.judges {
                        pg.tab = tab;
                        cx.notify();
                    }
                }))
                .child(name.clone())
                .when(tab != Tab::Trial, |d| d.child(div().text_color(p.faint).child(n.to_string())))
        }))
    }

    /// The three steps (board: the 400 px panel on the right).
    fn judge_panel(&self, vm: &JudgeVm, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let stage = |title: &'static str, done: bool, inner: Div| {
            let mark = if done {
                Icon::new(IconName::Check).size(px(16.)).text_color(p.ink).into_any_element()
            } else {
                div().size(px(16.)).rounded_full().border_1().border_color(p.accent).into_any_element()
            };
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .py(px(20.))
                .border_t_1()
                .border_color(p.line)
                .child(
                    div().flex().items_center().gap(px(10.)).font_weight(FontWeight::SEMIBOLD).child(mark).child(title),
                )
                .child(inner.pl(px(26.)).flex().flex_col().gap(px(8.)))
        };
        let metric = |k: String, v: String, note: String| {
            div()
                .flex()
                .items_baseline()
                .gap(px(10.))
                .child(div().flex_1().text_color(p.muted).child(k))
                .when(!note.is_empty(), |d| d.child(div().text_size(px(13.)).text_color(p.faint).child(note)))
                .child(div().font_weight(FontWeight::MEDIUM).child(v))
        };
        let question = div()
            .child(div().child(vm.question.clone()))
            .child(div().text_size(px(14.)).text_color(p.muted).child("回答是、否或说不清，并写出依据的步骤。"))
            .child(div().text_size(px(13.)).text_color(p.faint).child(vm.codes.clone()));
        let trial = match &vm.trial {
            Some(t) => div()
                .child(metric("一致".into(), t.agree.clone(), String::new()))
                .child(metric("判“是”的准确率".into(), t.precision.clone(), t.precision_bar.clone()))
                .child(metric("“是”的召回率".into(), t.recall.clone(), t.recall_bar.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .font_weight(FontWeight::MEDIUM)
                        .when(t.passed, |d| d.child(Icon::new(IconName::Check).size(px(16.)).text_color(p.ink)))
                        .when(!t.passed, |d| d.text_color(p.bad))
                        .child(t.why.clone()),
                )
                .child(div().text_size(px(13.)).text_color(p.faint).child(format!("模型 {}", t.by))),
            None => div().child(div().text_color(p.faint).child("还没试跑")),
        };
        let mut run = div();
        if vm.counts.iter().any(|c| c.1 > 0) {
            run = run.child(
                div()
                    .text_color(p.muted)
                    .child(vm.counts.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(" · ")),
            );
        }
        if !vm.model.is_empty() {
            run = run.child(metric("模型".into(), vm.model.clone(), String::new()));
        }
        run = match (vm.stage, vm.progress, vm.next.clone()) {
            (Stage::Running, Some((a, b)), _) => {
                run.child(div().text_color(p.accent).child(format!("正在运行 {a} / {b} · Esc 停下")))
            }
            (Stage::Planning, _, _) => run.child(div().text_color(p.faint).child("正在算要发多少……")),
            _ if !vm.llm => {
                run.child(div().text_color(p.faint).child("LLM 功能没打开，或还没有 key：只能看（在设置里打开）"))
            }
            (_, _, Some(next)) => run.child(
                div().pt(px(6.)).child(
                    div()
                        .id("judge-next")
                        .flex_none()
                        .h(px(40.))
                        .px(px(18.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .font_weight(FontWeight::MEDIUM)
                        .bg(p.ink)
                        .text_color(p.bg)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.judge_key("enter", cx);
                        }))
                        .child(next),
                ),
            ),
            _ => run,
        };
        if let Some(l) = &vm.last {
            run = run.child(div().text_size(px(14.)).text_color(p.muted).child(l.clone()));
        }
        if let Some(f) = &vm.failed {
            run = run.child(div().text_size(px(14.)).text_color(p.bad).child(f.clone()));
        }
        let passed = vm.trial.as_ref().is_some_and(|t| t.passed);
        div()
            .id("judge-panel")
            .flex_none()
            .w(px(400.))
            .border_l_1()
            .border_color(p.line)
            .bg(p.card)
            .px(px(28.))
            .py(px(24.))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(div().pb(px(16.)).text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child("加一列判定"))
            .child(stage("问题", true, question))
            .child(stage("在人工标过的轨迹上试跑", vm.trial.is_some(), trial))
            .child(stage(
                "对全部运行",
                passed && vm.counts.iter().map(|c| c.1).sum::<usize>() > vm.tabs.get(1).map_or(0, |t| t.1),
                run,
            ))
    }

    fn judge_send_box(&self, vm: &JudgeVm, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        if vm.stage != Stage::Confirm {
            return None;
        }
        let s = vm.send.clone()?;
        let fact = |k: &'static str, v: String| {
            div().flex().gap(px(12.)).child(div().flex_none().w(px(72.)).text_color(p.faint).child(k)).child(v)
        };
        let button = |id: &'static str, text: &'static str, primary: bool| {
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
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("发送给模型之前"))
                    .child(
                        div()
                            .text_color(p.muted)
                            .child("每条轨迹整条发出去，问同一个问题。按发送之前，什么都不会发出去。"),
                    ),
            )
            .child(div().text_size(px(16.)).child(s.what))
            .child(div().flex().flex_col().gap(px(6.)).child(fact("大小", s.size)).child(fact("发给", s.to)))
            .when(!s.note.is_empty(), |d| d.child(div().text_size(px(14.)).text_color(p.faint).child(s.note)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(12.))
                    .child(button("judge-cancel", "取消", false).on_click(cx.listener(|this, _, _, cx| {
                        this.judge_key("escape", cx);
                    })))
                    .child(button("judge-go", "发送", true).on_click(cx.listener(|this, _, _, cx| {
                        this.judge_key("enter", cx);
                    }))),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(hsla(0., 0., 0., 0.28))
                .occlude()
                .child(card),
        )
    }
}

/// 题目 · 人工标的 · 模型写的 (with its steps) · 和人工比.
fn judge_table(vm: &JudgeVm, p: Palette) -> Div {
    let cell = |w: f32| div().flex_none().w(relative(w)).min_w_0().overflow_hidden();
    let head = div()
        .flex()
        .h(px(40.))
        .items_center()
        .border_b_1()
        .border_color(p.line)
        .text_size(px(13.5))
        .text_color(p.faint)
        .child(cell(0.40).child("轨迹"))
        .child(cell(0.14).child("人工标的"))
        .child(
            cell(0.28).child(
                div()
                    .flex()
                    .flex_col()
                    .line_height(relative(1.4))
                    .child(div().text_color(p.ink).child(vm.name.clone()))
                    .child("模型写的"),
            ),
        )
        .child(cell(0.18).child("和人工比"));
    let rows = vm.rows.iter().map(|r| {
        div()
            .flex()
            .min_h(px(48.))
            .items_center()
            .border_b_1()
            .border_color(p.line)
            .child(cell(0.40).pr(px(12.)).child(div().truncate().child(r.title.clone())))
            .child(cell(0.14).child(r.human.clone()))
            .child(cell(0.28).flex().gap(px(6.)).child(r.answer.clone()).when(!r.steps.is_empty(), |d| {
                d.child(div().text_size(px(13.5)).text_color(p.accent).child(r.steps.clone()))
            }))
            .child(cell(0.18).child(match r.agree.as_str() {
                "不一致" => div().text_color(p.bad).child("不一致"),
                s => div().text_color(p.muted).child(s.to_string()),
            }))
    });
    let empty = vm.rows.is_empty();
    div().flex().flex_col().child(head).children(rows).when(empty, |d| {
        d.child(div().py(px(16.)).text_color(p.faint).child(if vm.tab == Tab::All {
            "还没有回答"
        } else {
            "没有"
        }))
    })
}
