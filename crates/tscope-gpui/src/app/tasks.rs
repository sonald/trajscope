//! 题目表 (design/v4 B3, `b3-tasks.png`): one dataset's tasks on the left — four figures, the
//! tasks by kind as a bar over the tabs, a row a task (its samples as bars as long as their
//! steps, how many passed, the average, the judge columns' answers, how they ended); the chosen
//! task on the right — its text, its samples one step a cell with a line where they part, and
//! what each did there. Worked out by `tscope_service::task_view`, off the main thread.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::task_view::{Bar, Page, Row};
use tscope_service::tasks::Verdict;

use super::{AppView, Screen, button, kbd};
use crate::theme::Palette;

/// A sample's bar colour: passed ink, failed red, not evaluated outlined, the environment hatched.
fn bar_fill(d: Div, kind: &str, p: Palette) -> Div {
    match kind {
        "pass" => d.bg(p.ink),
        "fail" => d.bg(p.bad),
        "infra" => d.bg(pattern_slash(p.muted, 1.5, 4.0)),
        _ => d.border_1().border_color(p.line2),
    }
}

/// A kind's colour in the bar over the tabs (as on the 数据集 page).
fn kind_fill(d: Div, kind: &str, p: Palette) -> Div {
    match kind {
        "mixed" => d.bg(p.line2),
        "passed" => d.bg(p.ink),
        "failed" => d.bg(p.bad),
        "unevaluated" => d.border_1().border_color(p.line2).bg(p.bg),
        _ => d.bg(pattern_slash(p.muted, 1.5, 4.0)),
    }
}

/// Column widths of the table, from the room the left side has.
struct Cols {
    bars: f32,
    passed: f32,
    avg: f32,
    judge: f32,
    judges: usize,
    ending: f32,
}

impl Cols {
    fn of(inner: f32, page: &Page) -> Cols {
        // A judge column only where there is room for it (the 1440 mock has none).
        let judges = if inner >= 1000.0 { page.judges.len().min(2) } else { 0 };
        Cols {
            bars: (inner * 0.17).clamp(130.0, 200.0),
            passed: 96.0,
            avg: 62.0,
            judge: 118.0,
            judges,
            ending: (inner * 0.16).clamp(96.0, 190.0),
        }
    }
}

impl AppView {
    /// A dataset's task table, worked out off the main thread.
    pub fn show_tasks(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.dataset.as_deref() != Some(name) {
            (self.task_table, self.task_page, self.task_preview) = (None, None, None);
            self.task_tab = Verdict::All;
        }
        self.dataset = Some(name.to_string());
        self.screen = Screen::Tasks;
        self.cursor = 0;
        self.read_tasks(false, cx);
        cx.notify();
    }

    /// Read the table of the shown dataset again under its tab (`keep`: where the cursor is).
    pub(super) fn read_tasks(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(name) = self.dataset.clone() else { return };
        let (data, config, tab, tz) = (self.o.data.clone(), self.o.config.clone(), self.task_tab, self.o.tz_offset_min);
        let work = cx.background_spawn(async move {
            tscope_service::task_view::page(&data, &name, tab, config.as_deref(), super::now_ms(), tz)
        });
        self.loading_tasks = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                match r {
                    Ok((page, t)) => {
                        let n = t.rows.len();
                        (v.task_page, v.task_table) = (Some(page), Some(t));
                        if v.screen == Screen::Tasks {
                            v.cursor = if keep { v.cursor.min(n.saturating_sub(1)) } else { 0 };
                        }
                        v.task_preview = None;
                        v.load_task_preview(cx);
                    }
                    Err(e) => v.notice = Some(format!("读不了题目表：{e:#}")),
                }
                v.loading_tasks = None;
                cx.notify();
            });
        }));
    }

    /// The chosen task beside the table, unless it is the one shown (reads its samples' files).
    pub(super) fn load_task_preview(&mut self, cx: &mut Context<Self>) {
        let (Some(name), Some(row)) =
            (self.dataset.clone(), self.task_page.as_ref().and_then(|p| p.rows.get(self.cursor)).cloned())
        else {
            self.task_preview = None;
            return;
        };
        if self.task_preview.as_ref().is_some_and(|p| p.task == row.task) {
            return;
        }
        let data = self.o.data.clone();
        let work =
            cx.background_spawn(async move { tscope_service::task_view::preview(&data, &name, &row.task, row.n) });
        self.task_preview_work = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                // Only the one still chosen.
                if let Ok(p) = r
                    && v.task_page.as_ref().and_then(|t| t.rows.get(v.cursor)).is_some_and(|r| r.task == p.task)
                {
                    v.task_preview = Some(p);
                }
                v.task_preview_work = None;
                cx.notify();
            });
        }));
    }

    /// Whether the chosen task's preview is still being read (tests wait for it).
    pub fn is_loading_task_preview(&self) -> bool {
        self.task_preview_work.is_some()
    }

    /// A click on a row: the first chooses it, a second opens its samples.
    fn click_task(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.cursor == i {
            if let Some(t) = self.task_page.as_ref().and_then(|p| p.rows.get(i)).map(|r| r.task.clone()) {
                self.show_group(&t, cx);
            }
            return;
        }
        self.cursor = i;
        self.load_task_preview(cx);
        cx.notify();
    }

    pub(super) fn tasks_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = window.viewport_size().width.as_f32();
        let right_w = (w * 0.37).clamp(520.0, 720.0);
        let left_w = w - right_w;
        div().flex_1().min_h_0().flex().child(self.tasks_left(left_w, p, cx)).child(self.task_right(right_w, p, cx))
    }

    fn tasks_left(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let km = &self.keymap;
        let pad = 48.0;
        let inner = width - 2.0 * pad;
        let name = self.dataset.clone().unwrap_or_default();
        let crumb = div()
            .id("tasks-crumb")
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(p.muted)
            .hover(|s| s.text_color(p.ink))
            .child("数据集 ›")
            .on_click(cx.listener(|this, _, window, cx| this.enter_datasets(window, cx)));
        let link = |id: &'static str, text: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(13.5))
                .text_color(p.muted)
                .hover(|s| s.text_color(p.ink))
                .child(text)
        };
        let head = div()
            .flex()
            .items_baseline()
            .gap(px(16.))
            .child(div().flex_none().text_size(px(28.)).font_weight(FontWeight::SEMIBOLD).child(name))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child(self.task_page.as_ref().map_or(String::new(), |pg| pg.meta.clone())),
            )
            .child(
                link("tasks-judge", "+ 加一列判定")
                    .on_click(cx.listener(|this, _, window, cx| this.enter_judges(window, cx))),
            )
            .child(
                link("tasks-export", "导出")
                    .child(kbd(km.hint("tasks.export"), p, t))
                    .on_click(cx.listener(|this, _, _, cx| this.open_export(cx))),
            );
        let Some(page) = &self.task_page else {
            return div()
                .flex_none()
                .w(px(width))
                .h_full()
                .px(px(pad))
                .pt(px(30.))
                .border_r_1()
                .border_color(p.line)
                .flex()
                .flex_col()
                .child(crumb)
                .child(head)
                .child(div().mt(px(30.)).text_color(p.faint).child("正在整理题目……"));
        };
        let n_fig = page.figures.len();
        let figures = div().mt(px(26.)).flex().gap(px(if inner < 1000.0 { 36. } else { 56. })).children(
            page.figures.iter().enumerate().map(|(i, f)| {
                div()
                    .when(i + 1 < n_fig, |d| d.flex_none())
                    .when(i + 1 == n_fig, |d| d.flex_1().min_w_0().overflow_hidden())
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(32.))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(px(40.))
                            .child(f.big.clone()),
                    )
                    .child(div().text_size(px(13.)).child(f.label))
                    .child(div().truncate().text_size(px(12.5)).text_color(p.muted).child(f.sub.clone()))
            }),
        );
        // The tasks by kind as one bar; the tabs under it.
        let total: usize = page.kinds.iter().map(|k| k.n).sum();
        let shown: Vec<_> = page.kinds.iter().filter(|k| k.n > 0).collect();
        let room = inner - 4.0 * shown.len().saturating_sub(1) as f32;
        let bar = div().mt(px(28.)).w(px(inner)).h(px(11.)).flex().gap(px(4.)).children(shown.iter().map(|k| {
            let w = (k.n as f32 / total.max(1) as f32 * room).max(6.0);
            kind_fill(div().flex_none().w(px(w)).h_full().rounded(px(2.)), k.kind, p)
        }));
        let tabs = div()
            .mt(px(14.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(24.))
            .children(page.tabs.iter().enumerate().map(|(i, tab)| {
                let v = Verdict::TABS.iter().copied().find(|v| v.text() == tab.name).unwrap_or_default();
                div()
                    .id(("task-tab", i))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .pb(px(6.))
                    .text_size(px(15.))
                    .when(tab.on, |d| d.border_b_2().border_color(p.ink).font_weight(FontWeight::MEDIUM))
                    .when(!tab.on, |d| d.text_color(p.muted).hover(|s| s.text_color(p.ink)))
                    .when(tab.kind != "all", |d| {
                        d.child(kind_fill(div().flex_none().size(px(9.)).rounded(px(2.)), tab.kind, p))
                    })
                    .child(tab.name)
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(if tab.on { p.ink } else { p.faint })
                            .child(tab.n.to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.set_task_tab(v, cx)))
            }))
            .child(
                div()
                    .pb(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child(kbd(km.hint("tasks.next_tab"), p, t))
                    .child("换一类"),
            );
        let cols = Cols::of(inner, page);
        let longest = page.rows.iter().flat_map(|r| r.bars.iter().map(|b| b.steps)).max().unwrap_or(0);
        let cell = |w: f32| div().flex_none().w(px(w));
        let table_head = div()
            .mt(px(16.))
            .h(px(40.))
            .flex()
            .items_center()
            .gap(px(14.))
            .border_b_1()
            .border_color(p.line)
            .text_size(px(13.))
            .text_color(p.muted)
            .child(div().flex_1().min_w_0().child("题目"))
            .child(cell(cols.bars).child(page.samples_head.clone()))
            .child(cell(cols.passed).child(page.passed_head.clone()))
            .child(cell(cols.avg).flex().justify_end().child("平均"))
            .children(page.judges.iter().take(cols.judges).map(|j| cell(cols.judge).truncate().child(j.clone())))
            .child(cell(cols.ending).child("结束方式"));
        let rows = div()
            .id("tasks-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.tasks_scroll)
            .ml(px(-16.))
            .mr(px(-16.))
            .flex()
            .flex_col()
            .children(page.rows.iter().enumerate().map(|(i, r)| {
                task_row(i, r, i == self.cursor, &cols, (page.per_task, longest), p, t)
                    .on_click(cx.listener(move |this, _, _, cx| this.click_task(i, cx)))
            }))
            .when(page.rows.is_empty(), |d| {
                // In the middle: which tab is empty, why, and where to go (design/v4 b3-states).
                d.child(
                    div()
                        .pt(px(56.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.))
                        .child(div().text_size(px(18.)).child(page.empty.clone()))
                        .when(!page.empty_why.is_empty(), |d| {
                            d.child(div().text_size(px(13.5)).text_color(p.muted).child(page.empty_why.clone()))
                        })
                        .child(
                            div()
                                .pt(px(4.))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(13.))
                                .text_color(p.muted)
                                .child(kbd(km.hint("tasks.next_tab"), p, t))
                                .child("换一类"),
                        ),
                )
            });
        let hint = |keys: Vec<String>, what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .children(keys.into_iter().map(|k| kbd(k, p, t)))
                .child(div().ml(px(2.)).child(what))
        };
        let legend_item = |kind: &'static str, what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(bar_fill(div().flex_none().w(px(16.)).h(px(4.)).rounded(px(2.)), kind, p))
                .child(what)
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
            .child(hint(vec![km.hint("list.down"), km.hint("list.up")], "选"))
            .child(hint(vec![km.hint("list.open")], "看这道题的采样"))
            .child(hint(vec![km.hint("tasks.back")], "回数据集"))
            .child(div().flex_1())
            .child(legend_item("pass", "通过"))
            .child(legend_item("fail", "没通过"))
            .child(legend_item("none", "没评测"))
            .child(legend_item("infra", "环境出错"));
        div()
            .flex_none()
            .w(px(width))
            .h_full()
            .px(px(pad))
            .pt(px(30.))
            .pb(px(18.))
            .border_r_1()
            .border_color(p.line)
            .flex()
            .flex_col()
            .child(crumb)
            .child(head)
            .child(figures)
            .child(bar)
            .child(tabs)
            .child(table_head)
            .child(rows)
            .when_some(self.notice.clone(), |d, n| {
                d.child(div().pt(px(8.)).text_size(px(13.5)).text_color(p.bad).child(n))
            })
            .child(foot)
    }

    fn task_right(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = &self.o.theme;
        let km = &self.keymap;
        let (pl, pr) = (32.0, 40.0);
        let inner = width - pl - pr;
        let body = div()
            .id("task-preview")
            .flex_none()
            .w(px(width))
            .h_full()
            .bg(p.side)
            .overflow_y_scroll()
            .pl(px(pl))
            .pr(px(pr))
            .pt(px(32.))
            .pb(px(24.))
            .flex()
            .flex_col();
        let Some(pv) = &self.task_preview else {
            let say =
                if self.task_page.as_ref().is_some_and(|pg| !pg.rows.is_empty()) { "正在读……" } else { "" };
            return body.child(div().text_color(p.faint).child(say));
        };
        let label_w = 60.0;
        let result_w = 82.0;
        let rewards = pv.samples.iter().any(|s| !s.reward.is_empty());
        let cell_room = inner - label_w - result_w - if rewards { 56.0 } else { 0.0 };
        let most = pv.samples.iter().map(|s| s.cells.chars().count()).max().unwrap_or(1).max(1);
        let (cell, gap) = {
            let c = ((cell_room + 2.0) / most as f32 - 2.0).clamp(4.0, 12.0);
            (c, if c < 6.0 { 1.0 } else { 2.0 })
        };
        let line_x = pv.same as f32 * (cell + gap) - gap / 2.0;
        let rows = pv.samples.iter().map(|s| {
            let cells =
                s.cells.chars().enumerate().map(|(i, c)| super::group::step_cell(c, i < pv.same, cell, 13.0, 1.5, p));
            div()
                .h(px(40.))
                .flex()
                .items_center()
                .text_size(px(13.5))
                .child(div().flex_none().w(px(label_w)).child(s.label.clone()))
                .child(
                    div()
                        .flex_none()
                        .w(px(result_w))
                        .when(s.passed == Some(false), |d| d.text_color(p.bad).child(format!("✗ {}", s.result)))
                        .when(s.passed != Some(false), |d| d.child(s.result.clone())),
                )
                .when(rewards, |d| d.child(div().flex_none().w(px(56.)).text_color(p.muted).child(s.reward.clone())))
                .child(div().flex().gap(px(gap)).children(cells))
        });
        let strip =
            div().relative().mt(px(10.)).flex().flex_col().children(rows).when(pv.same > 0 && !pv.at.is_empty(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(label_w + result_w + if rewards { 56.0 } else { 0.0 } + line_x))
                        .top(px(-6.))
                        .bottom(px(-6.))
                        .w(px(1.5))
                        .bg(p.ink),
                )
            });
        let legend = |color: Hsla, what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_none().size(px(9.)).rounded(px(1.5)).bg(color))
                .child(what)
        };
        let legends = div()
            .mt(px(8.))
            .flex()
            .gap(px(20.))
            .text_size(px(13.))
            .text_color(p.muted)
            .child(legend(p.tool, "一步（一次工具调用）"))
            .child(legend(p.bad, "这一步报错"))
            .when(pv.samples.iter().any(|s| s.cells.contains('~')), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(super::group::step_cell('~', false, 9.0, 9.0, 1.5, p))
                        .child("按输出认出来的报错"),
                )
            })
            .child(legend(p.tool2, "几条都一样的步"));
        let at = (!pv.at.is_empty()).then(|| {
            div()
                .mt(px(26.))
                .flex()
                .flex_col()
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).mb(px(6.)).child(pv.at_title.clone()))
                .children(pv.at.iter().map(|(label, what)| {
                    div()
                        .h(px(34.))
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_none()
                                .w(px(label_w))
                                .text_size(px(13.))
                                .text_color(p.muted)
                                .child(label.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(t.mono.clone())
                                .text_size(px(14.))
                                .child(what.clone()),
                        )
                }))
        });
        let task = pv.task.clone();
        body.child(div().text_size(px(13.)).text_color(p.muted).child(pv.head.clone()))
            .child(
                div()
                    .mt(px(8.))
                    .font_family(t.mono.clone())
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(pv.task.clone()),
            )
            .child(div().mt(px(20.)).text_size(px(15.)).line_height(px(26.)).child(pv.prompt.clone()))
            .when(!pv.split.is_empty(), |d| {
                d.child(div().mt(px(24.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(pv.split.clone()))
            })
            .child(strip)
            .when(pv.samples.iter().any(|s| !s.cells.is_empty()), |d| d.child(legends))
            .children(at)
            .child(
                div().mt(px(30.)).flex().child(
                    button("task-open", format!("{} {}", pv.open, km.hint("list.open")), true, p)
                        .on_click(cx.listener(move |this, _, _, cx| this.show_group(&task, cx))),
                ),
            )
    }
}

/// A task: its id and first words, its samples as bars, passed, the average, the judge columns'
/// answers (a dot a sample: filled yes, hollow no), how they ended.
#[allow(clippy::too_many_arguments)]
fn task_row(
    i: usize,
    r: &Row,
    on: bool,
    cols: &Cols,
    (per_task, longest): (usize, u32),
    p: Palette,
    t: &crate::theme::Theme,
) -> Stateful<Div> {
    // One scale for the whole table: the longest sample fills the column.
    let scale = |b: &Bar| b.steps as f32 / longest.max(1) as f32 * cols.bars;
    let thick = if per_task > 4 { 2.5 } else { 4.0 };
    let bars = if longest == 0 {
        // No steps to measure: a square a sample, by its result.
        div()
            .flex_none()
            .w(px(cols.bars))
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .children(r.bars.iter().map(|b| bar_fill(div().flex_none().size(px(10.)).rounded(px(2.)), b.kind, p)))
    } else {
        div().flex_none().w(px(cols.bars)).flex().flex_col().gap(px(if per_task > 4 { 2. } else { 3. })).children(
            r.bars.iter().map(|b| bar_fill(div().w(px(scale(b).max(4.0))).h(px(thick)).rounded(px(1.)), b.kind, p)),
        )
    };
    let passed = div()
        .flex_none()
        .w(px(cols.passed))
        .flex()
        .gap(px(6.))
        .text_size(px(14.))
        .when(r.passed == "没评测" || r.passed == "环境问题", |d| d.text_color(p.muted))
        .child(r.passed.clone())
        .when(r.failed > 0, |d| d.child(div().text_color(p.bad).child(format!("✗ {}", r.failed))));
    let dots = |answers: &Vec<Option<bool>>| {
        div().flex_none().w(px(cols.judge)).flex().gap(px(5.)).children(answers.iter().map(|a| {
            let d = div().flex_none().size(px(9.)).rounded_full();
            match a {
                Some(true) => d.bg(p.ink),
                Some(false) => d.border_1().border_color(p.muted),
                None => d,
            }
        }))
    };
    div()
        .id(("task", i))
        .flex_none()
        .cursor_pointer()
        .relative()
        .h(px(58.))
        .px(px(16.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .gap(px(14.))
        .when(on, |d| {
            d.bg(p.sel).child(div().absolute().left_0().top(px(6.)).bottom(px(6.)).w(px(3.)).rounded(px(2.)).bg(p.ink))
        })
        .when(!on, |d| d.hover(|s| s.bg(p.side)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .font_family(t.mono.clone())
                        .text_size(px(15.))
                        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(r.task.clone()),
                )
                .child(div().truncate().text_size(px(13.)).text_color(p.muted).child(r.title.clone())),
        )
        .child(bars)
        .child(passed)
        .child(div().flex_none().w(px(cols.avg)).flex().justify_end().text_size(px(14.)).child(r.steps.clone()))
        .children(r.judged.iter().take(cols.judges).map(dots))
        .child(div().flex_none().w(px(cols.ending)).truncate().text_size(px(13.5)).child(r.ending.clone()))
}
