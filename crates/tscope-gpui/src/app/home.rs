//! 主页 (design/v4 B2, `b2-home.png`): 接着看 with the session's whole strip, the latest
//! sessions each on a small strip (its length is the working time), and this week on the right:
//! three numbers, every day's working time, where the time went, the datasets.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::home::{HomeRow, TRACK_FULL};
use tscope_service::track::Track;

use super::{AppView, kbd};
use crate::theme::Palette;

/// The right column's width.
pub fn side_width(window_w: f32) -> f32 {
    if window_w >= 1600.0 { 520.0 } else { 420.0 }
}

/// "22 小时 33 分" → "22时33分" for a big number.
fn compact(d: &str) -> String {
    d.replace(" 小时 ", "时").replace(" 分", "分").replace(" 秒", "秒")
}

impl AppView {
    /// Read the 接着看 session's strip off the main thread, once per place.
    pub(super) fn fetch_resume_strip(&mut self, cx: &mut Context<Self>) {
        let Some((place, _)) = self.home.resume.clone() else {
            self.resume_strip = None;
            return;
        };
        let kept = self.resume_strip.as_ref().is_some_and(|r| {
            r.path == place.path && r.turn == place.turn && r.at == place.seq.and_then(|s| r.strip.time_of(s))
        });
        if kept || self.resume_job.is_some() {
            return;
        }
        let tz = self.o.tz_offset_min;
        let work = cx.background_spawn(async move { tscope_service::home::resume_strip(&place, tz) });
        self.resume_job = Some(cx.spawn(async move |this, cx| {
            let s = work.await;
            let _ = this.update(cx, |v, cx| {
                v.resume_strip = s;
                v.resume_job = None;
                cx.notify();
            });
        }));
    }

    /// Whether the 接着看 strip is still being read (tests wait for it).
    pub fn is_reading_resume(&self) -> bool {
        self.resume_job.is_some()
    }

    pub(super) fn home_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = window.viewport_size().width.as_f32();
        let side_w = side_width(w);
        let wide = w >= 1600.0;
        let main_w = w - side_w;
        let pad = 48.0;
        let mut main = div()
            .id("home-main")
            .flex_none()
            .w(px(main_w))
            .h_full()
            .px(px(pad))
            .py(px(28.))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.home_scroll)
            .when_some(self.notice.clone().or(self.job_state.error.clone()), |d, n| {
                d.child(div().pb(px(12.)).text_color(p.bad).child(n))
            });
        let mut row0 = usize::from(self.notice.is_some() || self.job_state.error.is_some());
        if let Some(card) = self.resume_card(p, main_w - 2.0 * pad, cx) {
            main = main.child(card);
            row0 += 1;
        }
        main = main.child(self.recent_head(p, cx));
        self.home_row0.set(row0 + 1);
        let sw = if wide { 360.0 } else { 150.0 };
        let tw = if wide { 380.0 } else { 230.0 };
        let rows: Vec<Stateful<Div>> = self
            .home
            .recent
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let path = PathBuf::from(&r.path);
                row_view(("recent", i), r, self.keyed && i == self.cursor, true, sw, tw, wide, &[], p)
                    .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx)))
            })
            .collect();
        let indexing = self.indexing().is_some();
        if rows.is_empty() {
            main = main.child(div().py(px(12.)).text_color(p.muted).child(if indexing {
                "索引还没建好，会话会陆续出现。"
            } else {
                tscope_service::sessions::NO_SESSIONS
            }));
        }
        let main = main.children(rows).when(indexing, |d| {
            // More are coming (b3-states 主页 · 索引还在建): a row not filled in yet.
            let pill = |w: f32| div().flex_none().w(px(w)).h(px(10.)).rounded(px(5.)).bg(p.line);
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(28.))
                    .py(px(22.))
                    .child(pill(46.))
                    .child(pill(300.))
                    .child(pill(200.))
                    .child(pill(60.)),
            )
        });
        div().flex_1().min_h_0().flex().child(main).child(self.week_side(p, side_w, wide, cx))
    }

    fn resume_card(&self, p: Palette, width: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let t = &self.o.theme;
        let (place, line) = self.home.resume.clone()?;
        let km = &self.keymap;
        let head = div()
            .flex()
            .items_baseline()
            .gap(px(14.))
            .text_size(px(13.))
            .child(div().text_color(p.faint).child("接着看"))
            .child(div().min_w_0().truncate().text_color(p.faint).child(line))
            .child(div().flex_1())
            .child(div().flex_none().flex().items_center().gap(px(6.)).child("继续").child(kbd(
                km.hint("home.resume"),
                p,
                t,
            )))
            .child(div().flex_none().flex().items_center().gap(px(6.)).text_color(p.faint).child("到列表").child(kbd(
                km.hint("list.down"),
                p,
                t,
            )));
        let title = div()
            .flex()
            .items_baseline()
            .gap(px(14.))
            .mt(px(6.))
            .child(div().min_w_0().truncate().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(place.title))
            .child(div().flex_none().text_color(p.muted).child(self.home.resume_meta.clone()));
        let pad = 28.0;
        let strip = self.resume_strip.as_ref().filter(|s| s.path == place.path).map(|s| {
            // The strip draws its own 24 px margins: it sits 24 px out so its track lines up.
            let track_w = (width - 2.0 * pad) as f64;
            let layout = Rc::new(s.strip.layout(track_w, self.o.tz_offset_min));
            let view = crate::strip::StripView {
                layout: layout.clone(),
                focus: Some(s.turn),
                dim_others: true,
                live: false,
                playhead: None,
                marks: s.at.map(|a| layout.x(a)).into_iter().collect(),
                frame: None,
                sweep_id: None,
                timed: s.strip.timed,
            };
            div().mx(px(-24.)).mt(px(4.)).child(view.render(p, 13.))
        });
        Some(
            div()
                .id("resume")
                .flex_none()
                .cursor_pointer()
                .px(px(pad))
                .pt(px(22.))
                .pb(px(if strip.is_some() { 6. } else { 22. }))
                .rounded(px(14.))
                .bg(p.card)
                .border_1()
                .border_color(p.line)
                .hover(|s| s.border_color(p.line2))
                .on_click(cx.listener(|this, _, window, cx| this.resume(window, cx)))
                .child(head)
                .child(title)
                .children(strip),
        )
    }

    /// The index being built: (files done, files in all).
    pub(super) fn indexing(&self) -> Option<(usize, usize)> {
        let done: usize = self.job_state.sources.iter().map(|s| s.done).sum();
        let total: usize = self.job_state.sources.iter().map(|s| s.total).sum();
        (!self.job_state.finished && total > 0).then_some((done, total))
    }

    fn recent_head(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let sw = |c: Hsla, w: f32, h: f32| {
            div().flex_none().w(px(w)).h(px(h)).rounded(px(if w > 4. { 3. } else { 1. })).bg(c)
        };
        let item = |s: Div, name: &'static str| div().flex().items_center().gap(px(5.)).child(s).child(name);
        let indexing = self.indexing();
        div()
            .flex()
            .items_center()
            .mt(px(30.))
            .mb(px(4.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("最近的会话"))
            .child(
                div()
                    .ml(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_size(px(13.))
                    .text_color(p.faint)
                    .child("条的长度是用时")
                    .child(item(sw(p.model, 10., 10.), "模型在想"))
                    .child(item(sw(p.tool, 10., 10.), "跑工具"))
                    .child(item(sw(p.fail, 3., 12.), "没通过")),
            )
            .when_some(indexing, |d, (done, total)| {
                d.child(
                    div()
                        .ml(px(18.))
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child(format!("正在建索引 {done} / {total} · 新的会一条条加进来")),
                )
                .child(
                    div()
                        .ml(px(14.))
                        .flex_none()
                        .w(px(200.))
                        .h(px(5.))
                        .rounded(px(3.))
                        .bg(p.line)
                        .overflow_hidden()
                        .child(div().h_full().w(relative(done as f32 / total as f32)).rounded(px(3.)).bg(p.ink)),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .id("all")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .hover(|s| s.text_color(p.ink))
                    .on_click(cx.listener(|this, _, window, cx| this.enter_sessions(window, cx)))
                    .child("全部")
                    .child(kbd(self.keymap.hint("global.sessions"), p, t)),
            )
    }

    fn week_side(&self, p: Palette, side_w: f32, wide: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = &self.o.theme;
        let km = &self.keymap;
        let wk = &self.home.week;
        let inner = side_w - 72.0;
        let still = self.indexing().is_some();
        let big = |n: String, label: &'static str, sub: Option<String>| {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(30.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_height(relative(1.2))
                                .child(n),
                        )
                        // The index is still being built: these will grow.
                        .when(still, |d| d.child(div().text_size(px(12.)).text_color(p.faint).child("还在算"))),
                )
                .child(div().text_size(px(13.)).text_color(p.muted).child(label))
                .children(sub.map(|s| div().text_size(px(12.)).text_color(p.faint).child(s)))
        };
        let small_head =
            |text: &'static str| div().mt(px(26.)).mb(px(8.)).text_size(px(13.)).text_color(p.faint).child(text);
        let link = |id: &'static str, text: &'static str, key: String| {
            div()
                .id(id)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(13.))
                .text_color(p.muted)
                .hover(|s| s.text_color(p.ink))
                .child(text)
                .child(kbd(key, p, t))
        };
        let head = div()
            .flex()
            .items_baseline()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("这一周"))
            .child(div().ml(px(10.)).text_size(px(13.)).text_color(p.faint).child(format!("最近 7 天 · {}", wk.range)))
            .child(div().flex_1())
            .child(
                link("home-stats", "统计", km.hint("global.stats"))
                    .on_click(cx.listener(|this, _, window, cx| this.enter_stats(window, cx))),
            );
        let work = tscope_service::reader::duration_text(wk.work_ms());
        let numbers = div()
            .flex()
            .gap(px(if wide { 40. } else { 26. }))
            .mt(px(16.))
            .child(big(wk.sessions.to_string(), "个会话", None))
            .child(big(compact(&work), "在干活", None))
            .child(big(
                tscope_service::home::money_text(wk.cost_usd),
                "花费",
                (wk.without_cost > 0).then(|| format!("{} 个没记花费", wk.without_cost)),
            ));
        let datasets = self.home.datasets.iter().enumerate().map(|(i, d)| {
            let name = d.name.clone();
            let pct = d.passed.unwrap_or(0.0) as f32;
            let text = match d.passed {
                Some(x) => format!("{} 题 · {:.0}%", d.tasks, x * 100.0),
                None => format!("{} 题 · 没有评测", d.tasks),
            };
            div()
                .id(("home-ds", i))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(12.))
                .min_h(px(44.))
                .hover(|s| s.text_color(p.accent))
                .on_click(cx.listener(move |this, _, _, cx| this.show_tasks(&name, cx)))
                .child(div().flex_1().min_w_0().truncate().child(d.name.clone()))
                .child(
                    div()
                        .flex_none()
                        .w(px(120.))
                        .h(px(7.))
                        .rounded(px(2.))
                        .overflow_hidden()
                        .flex()
                        .bg(p.line2)
                        .child(div().h_full().w(px(120. * pct)).bg(p.ink)),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(96.))
                        .flex()
                        .justify_end()
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child(text),
                )
        });
        div()
            .id("home-side")
            .flex_none()
            .w(px(side_w))
            .h_full()
            .px(px(36.))
            .py(px(28.))
            .bg(p.side)
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(head)
            .child(numbers)
            .child(small_head("每天干了多久"))
            .child(day_bars(&wk.days, inner, 150.0, p))
            .child(small_head("时间花在哪"))
            .child(split_bar(wk, inner, p))
            .child(
                div()
                    .mt(px(26.))
                    .mb(px(6.))
                    .flex()
                    .items_baseline()
                    .child(div().text_size(px(13.)).text_color(p.faint).child("数据集"))
                    .child(div().flex_1())
                    .child(link("home-hub", "打开 HuggingFace 数据集", km.hint("home.open_hub")).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.enter_datasets(window, cx);
                            this.open_dialog(window, cx);
                        }),
                    )),
            )
            .children(datasets)
    }

    /// Enter on the home page: 接着看 until j put the cursor in the list.
    pub(super) fn home_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keyed && self.home.resume.is_some() {
            self.resume(window, cx);
            return;
        }
        if let Some(r) = self.home.recent.get(self.cursor) {
            let path = PathBuf::from(&r.path);
            self.open_session(&path, window, cx);
        }
    }
}

/// A session's row (主页, 会话): when, title and what it is, its small strip `sw` wide at 90
/// minutes, checks that did not pass, time, cost. `on`: the selected one. `day`: the day
/// before the clock (主页; 会话 has it on its day's header).
#[allow(clippy::too_many_arguments)]
pub(super) fn row_view(
    id: (&'static str, usize),
    r: &HomeRow,
    on: bool,
    day: bool,
    sw: f32,
    tw: f32,
    wide: bool,
    ticks: &[i64],
    p: Palette,
) -> Stateful<Div> {
    let len = (r.track.ms.min(TRACK_FULL) as f32 / TRACK_FULL as f32 * sw).max(18.);
    let over = r.track.ms > TRACK_FULL;
    // "昨天 21:00" on one line; "12月10日 周四" over "20:30".
    let when = div().flex_none().w(px(86.)).text_size(px(13.)).text_color(p.faint);
    let when = if !day || r.day.is_empty() {
        when.child(r.clock.clone())
    } else if r.day.contains('月') {
        when.child(div().whitespace_nowrap().child(r.day.clone())).child(div().child(r.clock.clone()))
    } else {
        when.child(format!("{} {}", r.day, r.clock))
    };
    let mut title = div()
        .flex()
        .items_baseline()
        .gap(px(8.))
        .min_w_0()
        .child(div().min_w_0().truncate().when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(r.title.clone()));
    if r.corrected {
        title = title.child(div().flex_none().text_size(px(13.)).text_color(p.fail).child("你纠正"));
    }
    let meta = div()
        .flex()
        .text_size(px(13.))
        .text_color(p.faint)
        .child(div().min_w_0().truncate().child(r.meta.clone()))
        .when(r.live, |d| d.child(div().flex_none().text_color(p.model).child(" · 正在写入")));
    let track = div()
        .flex_1()
        .min_w(px(sw + 14.))
        .flex()
        .items_center()
        .gap(px(4.))
        .child(mini_track(&r.track, len, r.live, ticks, p))
        .when(over, |d| d.child(div().text_size(px(13.)).text_color(p.faint).child("›")));
    let fails = r.track.failed();
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(18.))
        .min_h(px(60.))
        .px(px(14.))
        .mx(px(-14.))
        .rounded(px(10.))
        .relative()
        .when(on, |d| {
            d.bg(p.sel).child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).rounded_l(px(10.)).bg(p.ink))
        })
        .hover(|d| d.bg(p.sel))
        .child(when)
        .child(div().flex_none().w(px(tw)).min_w_0().flex().flex_col().child(title).child(meta))
        .child(track)
        .child(
            div()
                .flex_none()
                .w(px(40.))
                .flex()
                .justify_end()
                .text_size(px(13.))
                .text_color(p.fail)
                .when(fails > 0, |d| d.child(format!("✗ {fails}"))),
        )
        .child(
            div()
                .flex_none()
                .w(px(74.))
                .flex()
                .justify_end()
                .text_size(px(13.))
                .text_color(p.faint)
                .child(r.active.clone()),
        )
        .child(
            div()
                .flex_none()
                .w(px(if wide { 86. } else { 70. }))
                .flex()
                .justify_end()
                .text_size(px(13.))
                .text_color(if r.has_cost { p.ink } else { p.faint })
                .child(r.money.clone()),
        )
}

/// A session's small strip, `width` px: a capsule per turn (the model's share blue, the tools'
/// teal, a subagent's hatched), 3 px between turns and 6 px with a short line after you were
/// away; a red line where a check did not pass. Too many turns for the width: one bar.
pub fn mini_track(t: &Track, width: f32, live: bool, ticks: &[i64], p: Palette) -> Div {
    const H: f32 = 8.0;
    const TOP: f32 = 3.0;
    // Search hits: ink ticks under the bar.
    const TICK: f32 = 6.0;
    let below = if ticks.is_empty() { 0.0 } else { TICK + 2.0 };
    let ticks = ticks.to_vec();
    let t = t.clone();
    let total = t.ms.max(1) as f32;
    let one_bar = t.turns.len() as f32 * 7.0 > width;
    let gaps: f32 =
        t.turns.iter().skip(1).map(|x| if x.after_away { 6.0 } else { 3.0 }).sum::<f32>() * f32::from(!one_bar);
    let k = ((width - gaps).max(1.0)) / total;
    let end_x = if one_bar { width } else { (total * k + gaps).min(width) };
    let paint = canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (x0, y0) = (b.origin.x.as_f32(), b.origin.y.as_f32() + TOP);
            let quad = |window: &mut Window, x: f32, w: f32, bg: Background, l: bool, r: bool| {
                if w <= 0.0 {
                    return;
                }
                let mut q = fill(Bounds::new(point(px(x0 + x), px(y0)), size(px(w), px(H))), bg);
                let (lr, rr) = (if l { px(3.) } else { px(0.) }, if r { px(3.) } else { px(0.) });
                q.corner_radii = Corners { top_left: lr, bottom_left: lr, top_right: rr, bottom_right: rr };
                window.paint_quad(q);
            };
            let mut fail_x: Vec<f32> = Vec::new();
            let mut tick_x: Vec<f32> = Vec::new();
            if one_bar {
                let m = t.model_ms as f32 / (t.model_ms + t.tool_ms).max(1) as f32 * width;
                quad(window, 0.0, m, p.model.into(), true, false);
                quad(window, m, width - m, p.tool.into(), false, true);
                fail_x.extend(t.fails.iter().map(|f| *f as f32 * width / total));
                tick_x.extend(ticks.iter().map(|f| *f as f32 * width / total));
            } else {
                let mut x = 0.0;
                for (i, turn) in t.turns.iter().enumerate() {
                    if i > 0 {
                        if turn.after_away {
                            let line = fill(
                                Bounds::new(point(px(x0 + x + 1.0), px(y0 + H / 2.0 - 0.5)), size(px(4.), px(1.))),
                                p.line2,
                            );
                            window.paint_quad(line);
                            x += 6.0;
                        } else {
                            x += 3.0;
                        }
                    }
                    let tw = ((turn.b - turn.a) as f32 * k).max(3.0);
                    let span = (turn.model + turn.tool).max(1) as f32;
                    let mw = turn.model as f32 / span * tw;
                    let sub = turn.sub as f32 / span * tw;
                    let tool = tw - mw - sub;
                    quad(window, x, mw, p.model.into(), true, tool + sub <= 0.0);
                    quad(window, x + mw, tool, p.tool.into(), mw <= 0.0, sub <= 0.0);
                    quad(window, x + mw + tool, sub, pattern_slash(p.tool, 1.5, 3.0), mw + tool <= 0.0, true);
                    for f in t.fails.iter().filter(|f| turn.a <= **f && **f <= turn.b) {
                        fail_x.push(x + (*f - turn.a) as f32 * k);
                    }
                    // A hit between turns (your prompt) sits at the next one's start.
                    let last = i + 1 == t.turns.len();
                    let next_a = t.turns.get(i + 1).map_or(i64::MAX, |n| n.a);
                    for f in ticks.iter().filter(|f| (turn.a <= **f || i == 0) && (**f < next_a || last)) {
                        tick_x.push(x + ((*f - turn.a).max(0) as f32 * k).min(tw));
                    }
                    x += tw;
                }
            }
            for tx in tick_x {
                let tx = tx.clamp(1.0, width - 1.0);
                let q = fill(Bounds::new(point(px(x0 + tx - 0.75), px(y0 + H + 3.0)), size(px(1.5), px(TICK))), p.ink);
                window.paint_quad(q);
            }
            for fx in fail_x {
                let fx = fx.clamp(3.0, width);
                let ring = fill(Bounds::new(point(px(x0 + fx - 4.0), px(y0 - 3.0)), size(px(5.), px(H + 6.))), p.bg);
                window.paint_quad(ring);
                let mut q = fill(Bounds::new(point(px(x0 + fx - 3.0), px(y0 - 2.0)), size(px(3.), px(H + 4.))), p.fail);
                q.corner_radii = Corners::all(px(1.));
                window.paint_quad(q);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .w(px(width))
    .h(px(H + 2.0 * TOP + below));
    div()
        .flex_none()
        .relative()
        .w(px(width + if live { 18. } else { 0. }))
        .h(px(H + 2.0 * TOP + below))
        .child(paint)
        .when(live, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(TOP + H / 2.0 - 4.0))
                    .left(px(end_x + 5.0))
                    .size(px(8.))
                    .rounded_full()
                    .bg(p.model)
                    .border_4()
                    .border_color(p.model.opacity(0.2)),
            )
        })
}

/// Every day's working time: a bar a day, today in ink, the day under it.
fn day_bars(days: &[(String, i64)], width: f32, height: f32, p: Palette) -> Div {
    let max = days.iter().map(|d| d.1).max().unwrap_or(0).max(1) as f32;
    let n = days.len().max(1) as f32;
    let bw = ((width - 6.0 * 14.0) / n).min(30.0);
    let gap = (width - n * bw) / (n - 1.0).max(1.0);
    let mut d = div().relative().w(px(width)).h(px(height));
    for (i, (label, ms)) in days.iter().enumerate() {
        let today = i + 1 == days.len();
        let h = *ms as f32 / max * (height - 40.0);
        let x = i as f32 * (bw + gap);
        d = d
            .child(div().absolute().left(px(x)).bottom(px(22.)).w(px(bw)).h(px(h)).rounded_t(px(4.)).bg(if today {
                p.ink
            } else {
                p.line2
            }))
            .child(
                div()
                    .absolute()
                    .left(px(x - 10.))
                    .bottom_0()
                    .w(px(bw + 20.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(if today { p.ink } else { p.faint })
                    .when(today, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(label.clone()),
            );
    }
    d
}

/// Where the week's time went: one bar (the model, the tools, you away) and a line each.
fn split_bar(w: &tscope_service::home::Week, width: f32, p: Palette) -> Div {
    let segs = [(w.model_ms, p.model, "模型在想"), (w.tool_ms, p.tool, "跑工具"), (w.away_ms, p.line2, "你离开")];
    let total = segs.iter().map(|s| s.0).sum::<i64>().max(1) as f32;
    let room = width - 4.0;
    let bar =
        segs.iter().fold(div().flex().gap(px(2.)).w(px(width)).h(px(12.)).rounded(px(4.)).overflow_hidden(), |d, s| {
            d.child(div().flex_none().h_full().w(px(s.0 as f32 / total * room)).bg(s.1))
        });
    let legend = segs.iter().map(|s| {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(30.))
            .child(div().flex_none().size(px(10.)).rounded(px(3.)).bg(s.1))
            .child(div().flex_1().text_size(px(13.)).child(s.2))
            .child(div().text_size(px(13.)).text_color(p.muted).child(tscope_service::reader::duration_text(s.0)))
    });
    div().flex().flex_col().child(bar).child(div().mt(px(10.)).children(legend))
}
