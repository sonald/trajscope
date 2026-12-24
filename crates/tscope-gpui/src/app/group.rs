//! 一道题的采样 and 两条对比 (design/v4 B3, `b3-group.png`, `b3-compare.png`). The group page:
//! the task, its samples one step a cell with a line where they part, how many steps, how each
//! ended, the judge column's answer (or the reward and its parts), the three steps after they
//! part, and the chosen sample's every step beside them. The pair page: two samples' steps lined
//! up on the commands they share, the same first steps folded, a sentence on where they differ.
//! Every word comes from `tscope_service::group_view`.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::compare::{Mark, Side};
use tscope_service::group::StepLine;
use tscope_service::group_view::GroupPage;

use super::{AppView, Screen, button, kbd};
use crate::theme::Palette;

/// A step's cell ([`tscope_service::group::cell`]): a tool call teal, one that failed red, one
/// whose output says it failed light red and hatched (12-24 1C); the ones all share lighter.
pub(super) fn step_cell(c: char, shared: bool, w: f32, h: f32, radius: f32, p: Palette) -> Div {
    let d = div().flex_none().w(px(w)).h(px(h)).rounded(px(radius));
    match c {
        'x' => d.bg(if shared { p.bad.opacity(0.45) } else { p.bad }),
        '~' => d
            .overflow_hidden()
            .bg(p.bad.opacity(if shared { 0.1 } else { 0.2 }))
            .child(div().size_full().bg(pattern_slash(p.bad.opacity(if shared { 0.45 } else { 0.9 }), 1.5, 3.5))),
        _ => d.bg(if shared { p.tool2 } else { p.tool }),
    }
}

/// A sample's steps, a cell each ([`step_cell`]); `ring` (the chosen sample's first step after
/// they part) outlined.
fn cells_row(cells: &str, same: usize, ring: Option<usize>, cell: f32, gap: f32, h: f32, p: Palette) -> Div {
    div().flex().flex_none().items_center().gap(px(gap)).children(cells.chars().enumerate().map(|(i, c)| {
        let fill = step_cell(c, i < same, cell, h, 2.0, p);
        if ring == Some(i) {
            div().flex_none().m(px(-3.)).p(px(1.)).border_2().border_color(p.ink).rounded(px(4.)).child(fill)
        } else {
            fill
        }
    }))
}

/// Cell width and gap so `steps` fit in `room`.
fn cell_size(room: f32, steps: usize) -> (f32, f32) {
    let steps = steps.max(1) as f32;
    let c = ((room + 3.0) / steps - 3.0).clamp(4.0, 22.0);
    (c, if c < 8.0 { 1.5 } else { 3.0 })
}

/// "✓通过", "✗ 没通过", "未评测" in its colour.
fn verdict(passed: Option<bool>, result: &str, p: Palette) -> Div {
    match passed {
        Some(true) => div().child(format!("✓{result}")),
        Some(false) => div().text_color(p.bad).child(format!("✗ {result}")),
        None => div().text_color(p.muted).child(result.to_string()),
    }
}

/// Keys and what they do, in a line at the foot of a page.
fn hint(keys: Vec<String>, what: impl Into<SharedString>, p: Palette, t: &crate::theme::Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .children(keys.into_iter().map(|k| kbd(k, p, t)))
        .child(div().ml(px(2.)).child(what.into()))
}

impl AppView {
    /// `c`: the cursor's sample beside the one that passed (or did not, or took fewest steps).
    pub(super) fn compare_samples(&mut self, cx: &mut Context<Self>) {
        let Some(g) = &self.group else { return };
        let Some(other) = tscope_service::group_view::compare_with(g, self.cursor) else { return };
        match tscope_service::group_view::pair_page(g, self.cursor, other) {
            Ok(c) => {
                self.cursor = c.start();
                self.compare = Some(c);
                self.screen = Screen::Compare;
                self.pair_scroll.scroll_to_item(self.cursor);
            }
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
        cx.notify();
    }

    /// `x` on 两条对比: another sample on the right.
    pub(super) fn swap_right(&mut self, cx: &mut Context<Self>) {
        let (Some(g), Some(c)) = (&self.group, &self.compare) else { return };
        let Some(next) = tscope_service::group_view::next_right(g, c.left.i, c.right.i) else { return };
        match tscope_service::group_view::pair_page(g, c.left.i, next) {
            Ok(c) => {
                self.cursor = c.start();
                self.compare = Some(c);
                self.pair_scroll.scroll_to_item(self.cursor);
            }
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
        cx.notify();
    }

    /// `←` `→`: the task before or after this one, as the table has them now.
    pub(super) fn step_task(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(t) = &self.task_table else { return };
        let Some(now) = self.group.as_ref().map(|g| g.task_id.clone()) else { return };
        let ids: Vec<String> = t.rows.iter().map(|r| r.task_id.clone()).collect();
        let Some(i) = ids.iter().position(|id| *id == now) else { return };
        let next = if forward { i + 1 } else { i.wrapping_sub(1) };
        if let Some(id) = ids.get(next) {
            self.show_group(id, cx);
        }
    }

    /// Back to the table, on this task.
    pub(super) fn leave_group(&mut self, cx: &mut Context<Self>) {
        let task = self.group.as_ref().map(|g| g.task_id.clone());
        self.screen = Screen::Tasks;
        if let Some(i) = task.and_then(|id| self.task_table.as_ref()?.rows.iter().position(|r| r.task_id == id)) {
            self.cursor = i;
            self.tasks_scroll.scroll_to_item(i);
            self.load_task_preview(cx);
        }
        cx.notify();
    }

    /// Enter on 两条对比: the conversation, at that row's step.
    pub(super) fn open_pair_row(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, seq)) = self.compare.as_ref().and_then(|c| c.open_at(i)) else { return };
        self.open_session(&path, window, cx);
        if let Some(r) = &self.reader {
            r.update(cx, |r, cx| {
                r.show_page(tscope_service::nav::Page::Convo, cx);
                r.go_to(seq, "", window, cx);
            });
        }
    }

    pub(super) fn group_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(g) = self.group_page.clone() else { return div() };
        let w = window.viewport_size().width.as_f32();
        let right_w = (w * 0.355).clamp(500.0, 700.0);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(self.group_left(&g, w - right_w, window.viewport_size().height.as_f32() < 950.0, p, cx))
            .child(self.group_right(&g, right_w, p, cx))
    }

    fn group_left(&self, g: &GroupPage, width: f32, short: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let km = &self.keymap;
        let pad = 48.0;
        let inner = width - 2.0 * pad;
        let arrow =
            |id: &'static str, k: String| div().id(id).cursor_pointer().hover(|s| s.opacity(0.7)).child(kbd(k, p, t));
        let crumb = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .text_size(px(13.))
            .text_color(p.muted)
            .child(
                div()
                    .id("group-back")
                    .cursor_pointer()
                    .hover(|s| s.text_color(p.ink))
                    .child(format!("‹ {}", g.back))
                    .on_click(cx.listener(|this, _, _, cx| this.leave_group(cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(g.place.clone())
                    .child(
                        arrow("group-prev", km.hint("group.prev_task"))
                            .on_click(cx.listener(|this, _, _, cx| this.step_task(false, cx))),
                    )
                    .child(
                        arrow("group-next", km.hint("group.next_task"))
                            .on_click(cx.listener(|this, _, _, cx| this.step_task(true, cx))),
                    ),
            );
        let title = div()
            .mt(px(if short { 8. } else { 12. }))
            .font_family(t.mono.clone())
            .text_size(px(26.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(g.title.clone());
        let prompt =
            div().mt(px(if short { 8. } else { 12. })).text_size(px(16.)).line_height(px(27.)).child(g.prompt.clone());
        let head = div()
            .mt(px(if short { 18. } else { 26. }))
            .flex()
            .items_baseline()
            .gap(px(14.))
            .child(div().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(g.count.clone()))
            .child(div().text_size(px(14.)).text_color(p.muted).child(g.split.clone()));

        // The cells, a sample a row: label, cells, steps, ending, the judge's answer or the reward.
        let rewarded = !g.reward_head.is_empty();
        let label_w = 112.0;
        let steps_w = 64.0;
        let end_w = 112.0;
        // Too narrow for the judge column beside the cells (b3-group-1440.png): the cells keep it.
        let judge_w = if g.judge.is_empty() || inner < 900.0 { 0.0 } else { 130.0 };
        let reward_w = if rewarded { 56.0 + g.parts.len() as f32 * 50.0 } else { 0.0 };
        let room = (inner - label_w - steps_w - end_w - judge_w - reward_w - 40.0).max(120.0);
        let (cell, gap) = cell_size(room, g.longest);
        let step_x = |n: usize| (n as f32 - 1.0) * (cell + gap);
        let split_x = g.same as f32 * (cell + gap) - gap / 2.0;
        let parted = g.same > 0 && g.split_at.is_some();
        let ticks = div().relative().h(px(22.)).ml(px(label_w)).text_size(px(12.)).text_color(p.muted).children(
            g.ticks
                .iter()
                .map(|n| div().absolute().left(px(step_x(*n) + cell / 2.0 - 4.0)).top_0().child(n.to_string())),
        );
        let above = parted.then(|| {
            div().relative().h(px(22.)).ml(px(label_w)).child(
                div()
                    .absolute()
                    .left(px(split_x + 6.0))
                    .top_0()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child("从这里走岔 ↓"),
            )
        });
        let n = g.samples.len();
        let row_h = if n > 5 { 50.0 } else { 64.0 };
        let rows = g.samples.iter().enumerate().map(|(i, s)| {
            let on = i == self.cursor;
            let info = |w: f32, d: Div| d.flex_none().w(px(w));
            let parts = rewarded.then(|| {
                div()
                    .flex_none()
                    .w(px(reward_w))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(46.))
                            .text_right()
                            .text_size(px(18.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(s.reward.clone()),
                    )
                    .children(s.parts.iter().map(|v| {
                        div()
                            .flex_none()
                            .w(px(44.))
                            .h(px(7.))
                            .rounded(px(3.5))
                            .border_1()
                            .border_color(p.line2)
                            .child(div().h_full().w(relative(*v as f32)).rounded(px(3.5)).bg(p.ink))
                    }))
            });
            div()
                .id(("group-row", i))
                .cursor_pointer()
                .flex_none()
                .h(px(row_h))
                .flex()
                .items_center()
                .ml(px(-16.))
                .pl(px(16.))
                .pr(px(16.))
                .rounded(px(8.))
                .border_l_2()
                .border_color(if on { p.ink } else { transparent_black() })
                .when(on, |d| d.bg(p.sel))
                .child(
                    div()
                        .flex_none()
                        .w(px(label_w))
                        .flex()
                        .flex_col()
                        .text_size(px(14.))
                        .child(div().font_weight(FontWeight::MEDIUM).child(s.label.clone()))
                        .child(verdict(s.passed, &s.result, p).text_size(px(13.))),
                )
                .child(div().flex_none().w(px(room)).child(cells_row(
                    &s.cells,
                    g.same,
                    g.split_at.filter(|_| on && g.same > 0).map(|k| k - 1),
                    cell,
                    gap,
                    18.0,
                    p,
                )))
                .child(info(steps_w, div().text_right().text_size(px(13.5)).text_color(p.muted)).child(s.steps.clone()))
                .child(info(end_w, div().pl(px(18.)).truncate().text_size(px(13.5))).child(s.ending.clone()))
                .when(judge_w > 0.0, |d| {
                    d.child(
                        info(judge_w, div().text_right().truncate().text_size(px(13.5)))
                            .child(format!("{} {}", g.judge, s.judged)),
                    )
                })
                .children(parts)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.cursor = i;
                    cx.notify();
                }))
        });
        let strip = div()
            .relative()
            .mt(px(if short { 10. } else { 16. }))
            .flex()
            .flex_col()
            .children(above)
            .child(ticks)
            .children(rows)
            .when(parted, |d| {
                d.child(div().absolute().left(px(label_w + split_x)).top(px(22.)).bottom(px(0.)).w(px(2.)).bg(p.ink))
            });
        let reward_note = rewarded.then(|| {
            div()
                .mt(px(4.))
                .flex()
                .gap(px(16.))
                .text_size(px(13.))
                .text_color(p.muted)
                .child(g.reward_head.clone())
                .when(!g.parts.is_empty(), |d| d.child(format!("右边几格：{}", g.parts.join("、"))))
        });

        // What each did in the three steps after they part: a card a sample.
        let cards = n.clamp(1, 4) as f32;
        let card_w = (((inner - 14.0 * (cards - 1.0)) / cards).floor() - 1.0).max(150.0);
        // Under this a card has room for one step's command, not three.
        let one = card_w < 240.0;
        let after = (!g.after_title.is_empty()).then(|| {
            let mono = t.mono.clone();
            div()
                .mt(px(if short { 16. } else { 24. }))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(if one {
                    g.after_first.clone()
                } else {
                    g.after_title.clone()
                }))
                .child(div().flex().flex_wrap().gap(px(14.)).children(g.samples.iter().enumerate().map(|(i, s)| {
                    let on = i == self.cursor;
                    let mark = match s.passed {
                        Some(true) => div().child("✓"),
                        Some(false) => div().text_color(p.bad).child("✗"),
                        None => div(),
                    };
                    div()
                        .flex_none()
                        .w(px(card_w))
                        .p(px(16.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(if on { p.ink } else { p.line })
                        .when(on, |d| d.border_2())
                        .bg(p.card)
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .child(s.label.clone())
                                .child(mark),
                        )
                        .children(
                            s.after
                                .iter()
                                .take(if one { 1 } else { 3 })
                                .map(|l| after_step(l, mono.clone(), if one { 13.5 } else { 14.5 }, p)),
                        )
                        .when(s.after.is_empty(), |d| {
                            d.child(div().text_size(px(13.)).text_color(p.faint).child(g.after_none.clone()))
                        })
                })))
        });
        let foot = div()
            .flex_none()
            .pt(px(14.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .items_center()
            .flex_wrap()
            .gap_x(px(18.))
            .gap_y(px(6.))
            .text_size(px(13.))
            .text_color(p.muted)
            .child(hint(vec![km.hint("list.down"), km.hint("list.up")], "换一条", p, t))
            .child(hint(vec![km.hint("list.open")], "打开这条", p, t))
            .child(hint(vec![km.hint("group.compare")], "和通过的那条对比（全对、全错的题：和步数最少的那条）", p, t))
            .child(hint(vec![km.hint("group.prev_task"), km.hint("group.next_task")], "上一题 / 下一题", p, t))
            .child(hint(vec![km.hint("group.back")], "回题目表", p, t));
        div()
            .flex_none()
            .w(px(width))
            .h_full()
            .px(px(pad))
            .pt(px(if short { 22. } else { 30. }))
            .pb(px(18.))
            .border_r_1()
            .border_color(p.line)
            .flex()
            .flex_col()
            .child(
                div()
                    .id("group-body")
                    .flex_1()
                    .min_h_0()
                    // room for the chosen row's band to reach past the text on both sides
                    .mx(px(-20.))
                    .px(px(20.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(crumb)
                    .child(title)
                    .child(prompt)
                    .child(head)
                    .child(strip)
                    .children(reward_note)
                    .children(after)
                    .when_some(self.notice.clone(), |d, n| {
                        d.child(div().pt(px(8.)).text_size(px(13.5)).text_color(p.bad).child(n))
                    }),
            )
            .child(foot)
    }

    fn group_right(&self, g: &GroupPage, width: f32, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = &self.o.theme;
        let km = &self.keymap;
        let body = div()
            .id("group-right")
            .flex_none()
            .w(px(width))
            .h_full()
            .bg(p.side)
            .overflow_y_scroll()
            .pl(px(30.))
            .pr(px(30.))
            .pt(px(30.))
            .pb(px(24.))
            .flex()
            .flex_col();
        let Some(s) = g.samples.get(self.cursor) else { return body };
        let head = div()
            .flex()
            .items_baseline()
            .gap(px(10.))
            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(s.label.clone()))
            .child(verdict(s.passed, &s.result, p).text_size(px(13.5)))
            .child(div().text_size(px(13.5)).text_color(p.muted).child(s.head.clone()));
        let at = g.split_at;
        let lines = s.lines.iter().map(|l| {
            let on = Some(l.n) == at && g.same > 0;
            let shared = l.n <= g.same;
            div()
                .h(px(36.))
                .flex()
                .items_center()
                .gap(px(14.))
                .px(px(10.))
                .ml(px(-10.))
                .mr(px(-10.))
                .rounded(px(6.))
                .when(on, |d| d.bg(p.sel))
                .child(
                    div()
                        .flex_none()
                        .w(px(24.))
                        .text_right()
                        .text_size(px(13.))
                        .text_color(p.muted)
                        .child(l.n.to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(t.mono.clone())
                        .text_size(px(14.5))
                        .when(shared, |d| d.text_color(p.muted))
                        .child(l.command.clone()),
                )
                .child(result_text(l, p).flex_none().max_w(px(width * 0.32)).truncate().text_size(px(13.)))
        });
        let path = std::path::PathBuf::from(&s.path);
        let vs = s.vs_text.clone();
        body.child(head).child(div().mt(px(14.)).flex().flex_col().children(lines)).child(
            div()
                .mt(px(26.))
                .flex()
                .items_center()
                .gap(px(20.))
                .child(
                    button("group-open", format!("打开这条 {}", km.hint("list.open")), true, p)
                        .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx))),
                )
                .when(!vs.is_empty(), |d| {
                    d.child(
                        div()
                            .id("group-compare")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(14.))
                            .text_color(p.muted)
                            .hover(|s| s.text_color(p.ink))
                            .child(vs)
                            .child(kbd(km.hint("group.compare"), p, t))
                            .on_click(cx.listener(|this, _, _, cx| this.compare_samples(cx))),
                    )
                }),
        )
    }

    pub(super) fn compare_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(c) = self.compare.clone() else { return div() };
        let t = &self.o.theme;
        let km = &self.keymap;
        let w = window.viewport_size().width.as_f32();
        let pad = 48.0;
        let inner = w - 2.0 * pad;
        let crumb = div()
            .id("compare-back")
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(p.muted)
            .hover(|s| s.text_color(p.ink))
            .child(format!("‹ {}", c.back))
            .on_click(cx.listener(|this, _, _, cx| {
                this.cursor = this.compare.as_ref().map_or(0, |c| c.left.i);
                this.screen = Screen::Group;
                cx.notify();
            }));
        let title = div()
            .mt(px(10.))
            .flex()
            .items_baseline()
            .gap(px(14.))
            .child(div().flex_none().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child(c.title.clone()))
            .child(div().flex_1().min_w_0().truncate().text_size(px(15.)).text_color(p.muted).child(c.said.clone()));
        let longest = c.left.cells.chars().count().max(c.right.cells.chars().count());
        let (cell, gap) = cell_size(inner * 0.55, longest);
        let bar = |s: &tscope_service::group_view::PairSide| {
            let mark = match s.passed {
                Some(true) => div().child("✓"),
                Some(false) => div().text_color(p.bad).child("✗"),
                None => div(),
            };
            div()
                .h(px(46.))
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_none()
                        .w(px(138.))
                        .flex()
                        .gap(px(4.))
                        .text_size(px(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(s.label.clone())
                        .child(mark),
                )
                .child(cells_row(&s.cells, c.same, None, cell, gap, 18.0, p))
                .child(div().ml(px(18.)).text_size(px(13.5)).text_color(p.muted).child(s.steps.clone()))
        };
        let mid = 56.0;
        let half = (inner - mid) / 2.0;
        let side_head = |s: &tscope_service::group_view::PairSide| {
            div()
                .flex_none()
                .w(px(half))
                .flex()
                .items_baseline()
                .gap(px(10.))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(s.label.clone()))
                .child(verdict(s.passed, &s.result, p).text_size(px(13.)))
        };
        let table_head = div()
            .mt(px(22.))
            .pb(px(12.))
            .border_b_1()
            .border_color(p.line)
            .flex()
            .items_center()
            .child(side_head(&c.left))
            .child(div().flex_none().w(px(mid)))
            .child(side_head(&c.right).flex_1())
            .child(
                div()
                    .id("compare-swap")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .hover(|s| s.text_color(p.ink))
                    .child(kbd(km.hint("compare.swap"), p, t))
                    .child("换一条")
                    .on_click(cx.listener(|this, _, _, cx| this.swap_right(cx))),
            );
        let mono = t.mono.clone();
        // Rows from 44px down to 34 so as many as can are in view under the bars
        // (b3-compare-1440.png).
        let room_h = window.viewport_size().height.as_f32() - 422.0;
        let row_h = (room_h / c.rows.len().max(1) as f32).floor().clamp(34.0, 44.0);
        let cell_h = row_h - 8.0;
        let folded = (c.same > 0).then(|| {
            div()
                .h(px(44.))
                .flex()
                .items_center()
                .gap(px(14.))
                .text_size(px(13.5))
                .text_color(p.muted)
                .child(div().flex_none().child(c.folded_span.clone()))
                .child(div().flex_1().min_w_0().truncate().font_family(mono.clone()).child(c.folded.clone()))
                .child(div().flex_none().text_color(p.faint).child("两条都一样，收起了 ▸"))
        });
        let side_cell = |s: &Option<Side>, muted: bool| match s {
            Some(s) => div()
                .flex_none()
                .w(px(half))
                .flex()
                .items_center()
                .gap(px(12.))
                .text_color(if muted { p.muted } else { p.ink })
                .child(
                    div()
                        .flex_none()
                        .w(px(28.))
                        .text_right()
                        .text_size(px(13.))
                        .text_color(p.muted)
                        .child(s.step.to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(mono.clone())
                        .text_size(px(15.))
                        .child(s.title.clone()),
                )
                .child(
                    result_text(
                        &StepLine {
                            n: s.step,
                            seq: s.seq,
                            command: String::new(),
                            result: s.result.clone(),
                            failed: s.failed,
                        },
                        p,
                    )
                    .flex_none()
                    .max_w(px(half * 0.4))
                    .truncate()
                    .text_size(px(13.)),
                ),
            None => div().flex_none().w(px(half)).h(px(cell_h)).rounded(px(5.)).bg(pattern_slash(p.line, 1.0, 7.0)),
        };
        let rows = c.rows.iter().enumerate().map(|(i, r)| {
            let on = i == self.cursor;
            let muted = r.mark == Mark::Same;
            div()
                .id(("pair-row", i))
                .cursor_pointer()
                .flex_none()
                .h(px(row_h))
                .flex()
                .items_center()
                .ml(px(-14.))
                .mr(px(-14.))
                .px(px(14.))
                .rounded(px(8.))
                .when(on, |d| d.bg(p.sel))
                .child(side_cell(&r.left, muted))
                .child(div().flex_none().w(px(mid)).text_center().text_size(px(15.)).text_color(p.muted).child(
                    match r.mark {
                        Mark::Same => "=",
                        Mark::Changed => "≠",
                        Mark::OnlyLeft => "‹",
                        Mark::OnlyRight => "›",
                    },
                ))
                .child(side_cell(&r.right, muted))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.cursor = i;
                    cx.notify();
                }))
        });
        let list = div()
            .id("pair-rows")
            .flex_1()
            .min_h_0()
            // room for the chosen row's band to reach past the columns
            .mx(px(-14.))
            .px(px(14.))
            .overflow_y_scroll()
            .track_scroll(&self.pair_scroll)
            .flex()
            .flex_col()
            .children(rows);
        let legend = |m: &'static str, what: &'static str| {
            div().flex().items_center().gap(px(4.)).child(div().text_color(p.ink).child(m)).child(what)
        };
        let foot = div()
            .flex_none()
            .pt(px(14.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .items_center()
            .gap_x(px(18.))
            .text_size(px(13.))
            .text_color(p.muted)
            .child(hint(vec![km.hint("list.down"), km.hint("list.up")], "上下", p, t))
            .child(hint(vec![km.hint("list.open")], "在对话里看这一步", p, t))
            .child(hint(vec![km.hint("compare.swap")], "换一条来比", p, t))
            .child(hint(vec![km.hint("compare.back")], "回这道题", p, t))
            .child(div().flex_1())
            .child(legend("=", "同一件事、同样的结果"))
            .child(legend("≠", "同一条命令、结果不同"))
            .child(legend("‹", "只有左边做了"))
            .child(legend("›", "只有右边做了"));
        div()
            .flex_1()
            .min_h_0()
            .px(px(pad))
            .pt(px(30.))
            .pb(px(18.))
            .flex()
            .flex_col()
            .child(crumb)
            .child(title)
            .child(div().mt(px(16.)).flex().flex_col().child(bar(&c.left)).child(bar(&c.right)))
            .child(table_head)
            .children(folded)
            .child(list)
            .when_some(self.notice.clone(), |d, n| {
                d.child(div().pt(px(8.)).text_size(px(13.5)).text_color(p.bad).child(n))
            })
            .child(foot)
    }
}

/// What a step got back, right of it: red with ✗ when it failed.
fn result_text(l: &StepLine, p: Palette) -> Div {
    if l.failed {
        div().text_color(p.bad).child(if l.result.is_empty() { "✗".to_string() } else { format!("✗ {}", l.result) })
    } else {
        div().text_color(p.muted).child(l.result.clone())
    }
}

/// A step in an 走岔之后 card: its number, the command (wrapping), what came back.
fn after_step(l: &StepLine, mono: SharedString, size: f32, p: Palette) -> Div {
    div()
        .flex()
        .gap(px(10.))
        .child(div().flex_none().w(px(14.)).text_size(px(13.)).text_color(p.muted).child(l.n.to_string()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .font_family(mono)
                        .text_size(px(size))
                        .font_weight(FontWeight::MEDIUM)
                        .child(l.command.clone()),
                )
                .when(!l.result.is_empty() || l.failed, |d| d.child(result_text(l, p).text_size(px(13.)))),
        )
}
