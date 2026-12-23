//! 统计 (design/v4 B2, `b2-stats.png`): the week or the month of the sessions a query picks —
//! four numbers, every day's working time and cost, where the time went, by project, and the
//! costliest sessions on their small strips.

use std::path::PathBuf;

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::reader::duration_text;
use tscope_service::stats::{Page, Span, cents_text, dollars_text, hours_text};

use super::home::row_view;
use super::{AppView, kbd};
use crate::theme::Palette;

impl AppView {
    pub(super) fn stats_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = window.viewport_size().width.as_f32();
        let wide = w >= 1600.0;
        let pad = 48.0;
        let gap = 64.0;
        let col = ((w - 2.0 * pad - gap) / 2.0).max(300.0);
        let mut body = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .px(px(pad))
            .pt(px(26.))
            .pb(px(40.))
            .flex()
            .flex_col()
            .child(self.stats_head(p, wide, cx));

        if let Some(n) = &self.notice {
            body = body.child(div().mt(px(12.)).text_color(p.bad).child(n.clone()));
        }
        body = match &self.stats {
            // The costliest sessions take what height is left, scrolled to the selected one.
            Some(page) => body.child(figures(page, wide, p)).child(
                div()
                    .mt(px(36.))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(gap))
                    .child(div().flex_none().w(px(col)).flex().flex_col().child(self.stats_days(page, col, p)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(col))
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(projects(page, col, wide, p))
                            .child(self.stats_top(page, col, wide, cx, p)),
                    ),
            ),
            None => body.child(div().mt(px(30.)).text_color(p.faint).child("正在算……")),
        };
        div().flex_1().min_h_0().flex().flex_col().child(body)
    }

    /// 这一周 · its days · 周/月 on the left; the query and 用一句话问 on the right.
    fn stats_head(&self, p: Palette, wide: bool, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let km = &self.keymap;
        let span = self.stats_span;
        let range = self.stats.as_ref().map(|s| s.range.clone()).unwrap_or_default();
        let seg = div().flex().rounded(px(8.)).border_1().border_color(p.line2).overflow_hidden().children(
            [(Span::Week, "周", "stats.week"), (Span::Month, "月", "stats.month")].into_iter().map(|(s, name, key)| {
                let on = s == span;
                div()
                    .id(if s == Span::Week { "span-week" } else { "span-month" })
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(14.))
                    .h(px(28.))
                    .text_size(px(13.5))
                    .when(on, |d| d.bg(p.ink).text_color(p.bg))
                    .when(!on, |d| d.bg(p.card).text_color(p.ink).hover(|d| d.bg(p.sel)))
                    .on_click(cx.listener(move |this, _, window, cx| this.set_stats_span(s, window, cx)))
                    .child(name)
                    .child(div().text_size(px(12.)).text_color(if on { p.bg } else { p.faint }).child(km.hint(key)))
            }),
        );
        let query = div()
            .flex_none()
            .w(px(if wide { 640. } else { 440. }))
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
                    .text_size(px(13.5))
                    .child(Input::new(&self.stats_query).appearance(false)),
            )
            .child(kbd(km.hint("stats.query"), p, t));
        let ask = self.tql_ask_offered().then(|| {
            div()
                .id("tql-open")
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(13.))
                .text_color(p.muted)
                .hover(|s| s.text_color(p.ink))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_tql_ask(window, cx);
                }))
                .child("用一句话问")
                .child(kbd(km.hint("stats.ask"), p, t))
        });
        div()
            .flex()
            .items_center()
            .gap(px(18.))
            .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(span.title()))
            .child(div().text_size(px(14.)).text_color(p.muted).child(format!("最近 {} 天 · {range}", span.days())))
            // Switching 周 / 月 or a new query: the last page stays while the next is worked out.
            .when(self.loading_stats.is_some() && self.stats.is_some(), |d| {
                d.child(div().text_size(px(14.)).text_color(p.faint).child("正在算……"))
            })
            .child(seg)
            .child(div().flex_1())
            .child(query)
            .children(ask)
    }

    /// 每天 (the working time, today in ink), 每天的花费, 时间花在哪.
    fn stats_days(&self, page: &Page, width: f32, p: Palette) -> Div {
        let work: Vec<(String, f64, String)> =
            page.days.iter().map(|d| (d.label.clone(), d.work_ms as f64, hours_text(d.work_ms))).collect();
        let cost: Vec<(String, f64, String)> =
            page.days.iter().map(|d| (d.label.clone(), d.cost_usd, dollars_text(d.cost_usd))).collect();
        let head = |bold: &'static str, light: Option<&'static str>| {
            div()
                .flex()
                .items_baseline()
                .gap(px(10.))
                .mb(px(10.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(bold))
                .children(light.map(|l| div().text_size(px(13.)).text_color(p.faint).child(l)))
        };
        let segs = page.split().map(|(kind, name, ms)| {
            (
                ms,
                match kind {
                    "model" => p.model,
                    "tool" => p.tool,
                    _ => p.line2,
                },
                name,
            )
        });
        div()
            .flex()
            .flex_col()
            .child(head("每天", Some("干活的时间 · 黑色是今天")))
            .child(bars(&work, width, 170., p))
            .child(div().mt(px(26.)).child(head("每天的花费", None)))
            .child(bars(&cost, width, 130., p))
            .child(div().mt(px(26.)).child(head("时间花在哪", None)))
            .child(split(&segs, width, p))
    }

    /// 花得最多的会话: as the session list shows them; Enter or a click opens one.
    fn stats_top(&self, page: &Page, width: f32, wide: bool, cx: &mut Context<Self>, p: Palette) -> Div {
        let tw = (width * 0.36).clamp(180., 300.);
        // What row_view puts beside the strip: when, the title, ✗, the time, the cost, the gaps.
        let money_w = if wide { 86. } else { 70. };
        let sw = (width - 86. - tw - 40. - 74. - money_w - 5. * 18. - 14.).max(48.);
        let rows = page.top.iter().enumerate().map(|(i, r)| {
            let path = PathBuf::from(&r.path);
            row_view(("stats-top", i), r, i == self.cursor, true, sw, tw, wide, &[], p)
                .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx)))
        });
        div()
            .mt(px(30.))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(div().flex_none().mb(px(6.)).font_weight(FontWeight::SEMIBOLD).child("花得最多的会话"))
            .child(
                div()
                    .id("stats-top")
                    .flex_1()
                    .min_h_0()
                    .px(px(14.))
                    .mx(px(-14.))
                    .overflow_y_scroll()
                    .track_scroll(&self.stats_scroll)
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .when(page.top.is_empty(), |d| d.child(div().text_color(p.faint).child("没有记了花费的会话")))
    }
}

/// The four numbers: what it cost, the working time, the sessions, the checks that did not pass.
fn figures(page: &Page, wide: bool, p: Palette) -> Div {
    div().mt(px(30.)).flex().gap(px(if wide { 72. } else { 52. })).children(page.figures().into_iter().map(|f| {
        div()
            .flex()
            .flex_col()
            .child(div().text_size(px(32.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.25)).child(f.big))
            .child(div().text_size(px(13.5)).text_color(p.muted).child(f.label))
            .child(div().text_size(px(12.5)).text_color(p.faint).child(f.sub))
    }))
}

/// 按项目: a line each — its cost as a bar and in dollars (+ when some session recorded none),
/// the working time, how many sessions, the checks that did not pass.
fn projects(page: &Page, width: f32, wide: bool, p: Palette) -> Div {
    let most = page.by_project.iter().map(|x| x.cost_usd).fold(0.0, f64::max).max(1e-9);
    let name_w = if wide { 136. } else { 112. };
    let tail = 80. + 20. + 110. + 54. + 54. + 5. * 14.;
    let bar_w = (width - name_w - tail - 14.).clamp(60., 320.);
    let right = |w: f32| div().flex_none().w(px(w)).flex().justify_end().text_size(px(13.5));
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(10.))
                .mb(px(8.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child("按项目"))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child("花费（+ 有会话没记花费）· 用时 · 会话 · 没通过"),
                ),
        )
        .children(page.by_project.iter().map(|x| {
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .h(px(48.))
                .child(div().flex_none().w(px(name_w)).truncate().text_size(px(15.)).child(x.name.clone()))
                .child(
                    div().flex_none().w(px(bar_w)).h(px(10.)).child(
                        div()
                            .h_full()
                            .rounded_r(px(3.))
                            .bg(p.ink)
                            .w(px(((x.cost_usd / most) as f32 * bar_w).max(if x.cost_usd > 0.0 { 3. } else { 0. }))),
                    ),
                )
                .child(right(80.).child(cents_text(x.cost_usd)))
                .child(
                    div()
                        .flex_none()
                        .w(px(20.))
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .when(x.without_cost > 0, |d| d.child("+")),
                )
                .child(right(110.).text_color(p.muted).child(duration_text(x.work_ms)))
                .child(right(54.).text_color(p.muted).child(format!("{} 个", x.sessions)))
                .child(right(54.).text_color(p.fail).when(x.fails > 0, |d| d.child(format!("✗ {}", x.fails))))
        }))
}

/// Bars from the bottom, a value over each and its day under it, the last (today) in ink. A
/// month's 30 are thin: a value only over the highest and today, a day every 5.
fn bars(days: &[(String, f64, String)], width: f32, height: f32, p: Palette) -> Div {
    let n = days.len().max(1) as f32;
    let many = days.len() > 10;
    let bw = if many { ((width - (n - 1.0) * 4.0) / n).max(4.0) } else { ((width - (n - 1.0) * 24.0) / n).min(64.0) };
    let step = if n > 1.0 { (width - bw) / (n - 1.0) } else { 0.0 };
    let max = days.iter().map(|d| d.1).fold(0.0, f64::max).max(1e-9);
    let top_at = days.iter().enumerate().max_by(|a, b| a.1.1.total_cmp(&b.1.1)).map(|(i, _)| i);
    let room = height - 44.0;
    let mut d = div().relative().w(px(width)).h(px(height));
    for (i, (label, v, text)) in days.iter().enumerate() {
        let today = i + 1 == days.len();
        let h = (*v / max) as f32 * room;
        let h = if *v > 0.0 { h.max(3.0) } else { 0.0 };
        let x = i as f32 * step;
        let say = !many || today || Some(i) == top_at;
        let show_day = !many || today || i % 5 == 0;
        d = d.child(div().absolute().left(px(x)).bottom(px(22.)).w(px(bw)).h(px(h)).rounded_t(px(3.)).bg(if today {
            p.ink
        } else {
            p.line2
        }));
        if say && !text.is_empty() {
            d = d.child(
                div()
                    .absolute()
                    .left(px(x - 20.))
                    .bottom(px(22. + h + 4.))
                    .w(px(bw + 40.))
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(text.clone()),
            );
        }
        if show_day {
            d = d.child(
                div()
                    .absolute()
                    .left(px(x - 20.))
                    .bottom_0()
                    .w(px(bw + 40.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(if today { p.ink } else { p.faint })
                    .when(today, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(label.clone()),
            );
        }
    }
    d
}

/// One bar of where the time went and a line each, the time on the right.
fn split(segs: &[(i64, Hsla, &'static str)], width: f32, p: Palette) -> Div {
    let total = segs.iter().map(|s| s.0).sum::<i64>().max(1) as f32;
    let room = width - 2.0 * (segs.len() as f32 - 1.0);
    let bar =
        segs.iter().fold(div().flex().gap(px(2.)).w(px(width)).h(px(12.)).rounded(px(3.)).overflow_hidden(), |d, s| {
            d.child(div().flex_none().h_full().w(px(s.0 as f32 / total * room)).bg(s.1))
        });
    let legend = segs.iter().map(|s| {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(30.))
            .child(div().flex_none().size(px(10.)).rounded(px(3.)).bg(s.1))
            .child(div().flex_1().text_size(px(13.5)).child(s.2))
            .child(div().text_size(px(13.5)).text_color(p.muted).child(duration_text(s.0)))
    });
    div().flex().flex_col().child(bar).child(div().mt(px(12.)).children(legend))
}
