//! 第一次打开 (design/v4 B2, `b2-first.png`): the folders found, each with its sessions by
//! month and how far the index is; the sessions ready to look at, newest first; then 进入主页.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::index::SourceState;
use tscope_service::sources;

use super::home::row_view;
use super::{AppView, button, kbd};
use crate::theme::Palette;

/// Months shown at most: the last three years.
const MONTHS: i64 = 36;
/// A month's bar and the gap after it.
const BAR: f32 = 16.0;
const GAP: f32 = 4.0;

impl AppView {
    pub(super) fn first_open(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let km = &self.keymap;
        let w = window.viewport_size().width.as_f32();
        let pad = if w >= 1600.0 { 120.0 } else { 56.0 };
        let inner = (w - 2.0 * pad).max(600.0);
        let lead = match &self.job_state.error {
            Some(e) => e.clone(),
            None => "只读取，不改动原文件。索引在后台继续，现在就可以进去看。".to_string(),
        };
        // Every source's bars stand on the same months: the oldest any has, to this one.
        let now = tscope_service::index::month_of(tscope_service::home::now_ms());
        let oldest = self
            .job_state
            .sources
            .iter()
            .filter_map(|s| s.months.first().map(|m| m.0))
            .min()
            .unwrap_or(now)
            .max(now - MONTHS + 1);
        let name_w = (inner * 0.17).max(200.0);
        let count_w = 178.0;
        let room = (inner - name_w - count_w - 380.0).max(160.0);
        // When the months don't fit, the oldest go: this month always has its bar.
        let fit = (((room - 80.0 + GAP) / (BAR + GAP)).floor() as i64).max(1);
        let oldest = oldest.max(now - fit + 1);
        let months = (now - oldest + 1).max(1);
        let most = self
            .job_state
            .sources
            .iter()
            .flat_map(|s| s.months.iter().filter(|m| (oldest..=now).contains(&m.0)).map(|m| m.1))
            .max()
            .unwrap_or(1)
            .max(1);
        let hist_w = (months as f32 * (BAR + GAP) + 80.0).min(room);
        let axis = months as f32 * (BAR + GAP) - GAP;
        let head = |text: String| div().text_size(px(13.)).text_color(p.faint).child(text);
        let header = div()
            .flex()
            .items_center()
            .h(px(40.))
            .border_b_1()
            .border_color(p.line)
            .child(head("来源".into()).flex_none().w(px(name_w)))
            .child(head("会话".into()).flex_none().w(px(count_w)))
            .child(
                div()
                    .flex_none()
                    .w(px(hist_w))
                    .relative()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(head(format!("每个月 · {}", month_label(oldest))))
                    // This month's name over its bar, when the two names do not meet.
                    .when(months >= 10, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .w(px(axis.min(hist_w)))
                                .flex()
                                .justify_end()
                                .child(head(month_label(now))),
                        )
                    }),
            )
            .child(div().flex_1())
            .child(head("索引".into()).flex_none().w(px(360.)));
        let n = self.job_state.sources.len();
        let add_key = km.hint("first.add_folder");
        let rows = self.job_state.sources.iter().enumerate().map(|(i, s)| {
            source_line(i, s, self.o.home.as_deref(), (oldest, months, most), (name_w, count_w, hist_w), t, p, &add_key)
                .when(i + 1 < n, |d| d.border_b_1().border_color(p.line))
        });
        let recent = (!self.first_recent.is_empty()).then(|| {
            let tw = (inner * 0.3).clamp(240., 420.);
            let sw = (inner - 86. - tw - 40. - 74. - 86. - 5. * 18. - 14.).clamp(80., 360.);
            div()
                .mt(px(40.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("已经可以看了"))
                        .child(div().text_size(px(13.)).text_color(p.faint).child("最新的在前，建好一条多一条")),
                )
                .children(self.first_recent.iter().enumerate().map(|(i, r)| {
                    let path = std::path::PathBuf::from(&r.path);
                    row_view(("first-recent", i), r, false, true, sw, tw, true, &[], p)
                        .on_click(cx.listener(move |this, _, window, cx| this.open_session(&path, window, cx)))
                }))
        });
        let link = |id: &'static str, text: &'static str, key: String| {
            div()
                .id(id)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(15.))
                .text_color(p.muted)
                .hover(|s| s.text_color(p.ink))
                .child(text)
                .child(kbd(key, p, t))
        };
        let actions = div()
            .mt(px(20.))
            .pt(px(24.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .items_center()
            .gap(px(26.))
            .child(
                button("enter", format!("进入主页 {}", km.hint("first.go_home")), true, p)
                    .on_click(cx.listener(|this, _, window, cx| this.enter_home(window, cx))),
            )
            .child(
                link("add", "+ 添加目录", km.hint("first.add_folder"))
                    .on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx))),
            )
            .child(link("first-open-ds", "打开 HuggingFace 数据集", km.hint("first.open_hub")).on_click(cx.listener(
                |this, _, window, cx| {
                    this.enter_datasets(window, cx);
                    this.open_dialog(window, cx);
                },
            )));
        div().flex_1().flex().flex_col().min_h_0().child(self.brand(p)).child(
            div()
                .id("first-page")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(pad))
                .pt(px(34.))
                .pb(px(40.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(30.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(relative(1.3))
                        .child("找到了这些会话"),
                )
                .child(div().mt(px(10.)).mb(px(30.)).text_color(p.muted).child(lead))
                .child(header)
                .children(rows)
                .when_some(self.notice.clone(), |d, n| d.child(div().mt(px(12.)).text_color(p.bad).child(n)))
                .children(recent)
                .child(actions),
        )
    }
}

/// "2025 年 4 月".
fn month_label(m: i64) -> String {
    format!("{} 年 {} 月", m.div_euclid(12), m.rem_euclid(12) + 1)
}

/// One folder: its name and path, how many sessions since when, a bar a month, the index.
#[allow(clippy::too_many_arguments)]
fn source_line(
    i: usize,
    s: &SourceState,
    home: Option<&std::path::Path>,
    (oldest, months, most): (i64, i64, usize),
    (name_w, count_w, hist_w): (f32, f32, f32),
    t: &crate::theme::Theme,
    p: Palette,
    add_key: &str,
) -> Div {
    let missing = s.scanned && (!s.exists || s.sessions == 0);
    let since = s.months.first().map(|m| format!(" · {}-{:02} 起", m.0.div_euclid(12), m.0.rem_euclid(12) + 1));
    let count = div()
        .flex_none()
        .w(px(count_w))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if missing { p.faint } else { p.ink })
                .child(if s.scanned { s.sessions.to_string() } else { "…".into() }),
        )
        .child(div().text_size(px(13.)).text_color(p.faint).child(match (s.scanned, missing) {
            (false, _) => "正在查找…".to_string(),
            (true, true) => "没找到".to_string(),
            (true, false) => format!("个会话{}", since.unwrap_or_default()),
        }));
    let room = 46.0;
    let mut bars = div().flex_none().w(px(hist_w)).h(px(room)).relative();
    for &(m, n) in &s.months {
        if m < oldest || m >= oldest + months {
            continue;
        }
        let x = (m - oldest) as f32 * (BAR + GAP);
        let h = (n as f32 / most as f32 * room).max(3.0);
        bars = bars.child(div().absolute().left(px(x)).bottom_0().w(px(BAR)).h(px(h)).bg(p.line2));
    }
    let pct = if s.total == 0 { 0.0 } else { s.done as f32 / s.total as f32 };
    let (fill, say) = if !s.scanned || missing {
        (0.0, String::new())
    } else if s.finished {
        (1.0, "已建好".to_string())
    } else {
        (pct, format!("建索引 {} / {}", s.done, s.total))
    };
    let index = div()
        .flex_none()
        .w(px(360.))
        .flex()
        .items_center()
        .gap(px(28.))
        .when(!missing && s.scanned, |d| {
            d.child(
                div()
                    .flex_none()
                    .w(px(220.))
                    .h(px(5.))
                    .rounded(px(3.))
                    .bg(p.line)
                    .overflow_hidden()
                    .child(div().h_full().w(relative(fill)).rounded(px(3.)).bg(p.ink)),
            )
        })
        .child(div().id(("status", i)).text_size(px(14.)).text_color(p.muted).child(say));
    div()
        .flex()
        .items_center()
        .min_h(px(92.))
        .child(
            div()
                .flex_none()
                .w(px(name_w))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(18.))
                        .text_color(if missing { p.muted } else { p.ink })
                        .child(sources::label(s.source.harness)),
                )
                .child(
                    div()
                        .truncate()
                        .font_family(t.mono.clone())
                        .text_size(px(13.5))
                        .text_color(p.faint)
                        .child(s.source.shown_path(home)),
                ),
        )
        .when(!missing, |d| d.child(count).child(bars).child(div().flex_1()).child(index))
        // Not there (b3-states): say so, and where to go from here, instead of counting.
        .when(missing, |d| {
            let l = tscope_service::first::line(s, home);
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_size(px(15.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("没找到这个目录"))
                    .child(div().ml(px(8.)).text_color(p.muted).child("放在别处？"))
                    .child(div().flex().items_center().gap(px(6.)).child("添加目录").child(kbd(
                        add_key.to_string(),
                        p,
                        t,
                    )))
                    .child(div().ml(px(8.)).text_color(p.faint).child(l.missing_note)),
            )
        })
}
