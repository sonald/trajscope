//! The session strip on every reader page (design/v4 §v4.1): one track under the title bar.
//! The rounds are painted on one canvas (a 6000-step session is a few thousand quads); the turn
//! numbers, the clock times and the absences are a handful of elements over it.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::strip::{Kind, Layout, Strip};

use crate::theme::Palette;

/// Height of the strip, from the turn labels to the clock times.
pub const HEIGHT: f32 = 88.0;
const PAD: f32 = 24.0;
const Y_LABEL: f32 = 2.0;
const Y_FAIL: f32 = 22.0;
const Y_TRACK: f32 = 40.0;
const H_TRACK: f32 = 14.0;
const Y_AXIS: f32 = 64.0;
/// Rounds of the turns you are not on, on the conversation page.
const DIM: f32 = 0.32;
/// Room the legend takes at the right of the clock-time row.
const LEGEND_W: f64 = 480.0;

pub struct StripView {
    pub layout: Rc<Layout>,
    /// The turn you are on (drawn in ink over it).
    pub focus: Option<usize>,
    /// Other turns faded (the conversation page).
    pub dim_others: bool,
    /// The file is still being written: a breathing dot at the end.
    pub live: bool,
    /// The replay's playhead: what comes after it is faded.
    pub playhead: Option<f64>,
    /// Ink ticks under the track (search hits, a file's edits).
    pub marks: Vec<f64>,
    /// Inside a subagent: its call's stretch (x0, x1), framed in ink; the rest faded.
    pub frame: Option<(f64, f64)>,
    /// Draw it from left to right when it first shows (once per session).
    pub sweep_id: Option<SharedString>,
    /// Clock times; false: one step a cell (a dataset sample), and the legend says steps.
    pub timed: bool,
}

fn kind_bg(kind: Kind, p: &Palette, a: f32) -> Background {
    match kind {
        Kind::Model => p.model.opacity(a).into(),
        Kind::Tool => p.tool.opacity(a).into(),
        Kind::Subagent => pattern_slash(p.tool.opacity(a), 1.5, 3.0),
        Kind::Fail => p.fail.opacity(a).into(),
        Kind::Guess => guess_hatch(p, a),
    }
}

/// A failure read off the output (12-24 1C): red stripes over [`guess_under`].
pub fn guess_hatch(p: &Palette, a: f32) -> Background {
    pattern_slash(p.fail.opacity(0.9 * a), 1.5, 3.5)
}

/// Under [`guess_hatch`]: a light red.
pub fn guess_under(p: &Palette, a: f32) -> Hsla {
    p.fail.opacity(0.22 * a)
}

impl StripView {
    /// The strip, `width` px wide (the track is `width - 2 × PAD`).
    pub fn render(self, p: Palette, small: f32) -> Stateful<Div> {
        let l = self.layout.clone();
        let focus = self.focus;
        let dim_others = self.dim_others;
        let playhead = self.playhead;
        let frame = self.frame;
        // Turns on a route the session went back from: grey, hatched (回头重来).
        let left: std::collections::HashSet<usize> =
            self.layout.turns.iter().filter(|t| t.left).map(|t| t.index).collect();
        let pp = p;
        let track = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let (x0, y0) = (b.origin.x.as_f32(), b.origin.y.as_f32());
                for r in &l.rounds {
                    let dim = dim_others && focus.is_some_and(|f| f != r.turn);
                    let w = ((r.x1 - r.x0) as f32 - 2.0).max(2.0);
                    let bx = x0 + r.x0 as f32;
                    // A capsule per round: its parts side by side, rounded at the ends.
                    let n = r.parts.len();
                    for (i, &(kind, a, z)) in r.parts.iter().enumerate() {
                        let px0 = x0 + a as f32;
                        let px1 = (x0 + z as f32).min(bx + w);
                        if px1 <= px0 {
                            continue;
                        }
                        let ahead = playhead.is_some_and(|h| a > h);
                        let outside = frame.is_some_and(|(f0, f1)| z <= f0 || a >= f1);
                        let alpha = if dim || ahead || outside { DIM } else { 1.0 };
                        let bounds = Bounds::new(point(px(px0), px(y0 + Y_TRACK)), size(px(px1 - px0), px(H_TRACK)));
                        let gone = left.contains(&r.turn);
                        let bg = if gone {
                            pattern_slash(pp.muted.opacity(0.6 * alpha), 1.5, 3.0)
                        } else {
                            kind_bg(kind, &pp, alpha)
                        };
                        let left = if i == 0 { px(4.) } else { px(0.) };
                        let right = if i + 1 == n || px1 >= bx + w - 0.5 { px(4.) } else { px(0.) };
                        let corners =
                            Corners { top_left: left, bottom_left: left, top_right: right, bottom_right: right };
                        if kind == Kind::Guess && !gone {
                            let mut u = fill(bounds, guess_under(&pp, alpha));
                            u.corner_radii = corners;
                            window.paint_quad(u);
                        }
                        let mut q = fill(bounds, bg);
                        q.corner_radii = corners;
                        window.paint_quad(q);
                    }
                }
                if let Some(h) = playhead {
                    let bounds = Bounds::new(
                        point(px(x0 + h as f32 - 1.0), px(y0 + Y_TRACK - 6.)),
                        size(px(2.), px(H_TRACK + 12.)),
                    );
                    window.paint_quad(fill(bounds, pp.ink));
                }
            },
        )
        .absolute()
        .top_0()
        .left(px(PAD))
        .w(px(self.layout.width as f32))
        .h(px(HEIGHT));

        let mut d = div().id("strip").flex_none().relative().h(px(HEIGHT)).w_full().child(track);
        let l = &self.layout;
        for t in &l.turns {
            if !t.number {
                continue;
            }
            let on = self.focus == Some(t.index);
            let room = (t.x1 - t.x0) as f32;
            let badge = div()
                .flex_none()
                .min_w(px(18.))
                .h(px(18.))
                .px(px(4.))
                .rounded(px(9.))
                .flex()
                .items_center()
                .justify_center()
                .bg(if on { p.ink } else { p.line })
                .text_color(if on { p.bg } else { p.ink })
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t.n.to_string());
            let mut label = div()
                .absolute()
                .top(px(Y_LABEL))
                .left(px(PAD + t.x0 as f32))
                .max_w(px(room))
                .h(px(20.))
                .flex()
                .items_center()
                .gap(px(6.))
                .overflow_hidden()
                .text_size(px(13.))
                .text_color(if on { p.ink } else { p.muted })
                .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(badge);
            if let Some(tag) = t.tag {
                // 你纠正 in red; 回头重来 in ink; 没接着走 faint like the route it names.
                let (color, bold) = match tag {
                    "你纠正" => (p.fail, false),
                    "回头重来" => (p.ink, true),
                    _ => (p.faint, false),
                };
                label = label.child(
                    div().flex_none().text_color(color).when(bold, |d| d.font_weight(FontWeight::SEMIBOLD)).child(tag),
                );
            }
            if let Some(title) = &t.title {
                label = label.child(div().min_w_0().truncate().child(title.clone()));
            }
            d = d.child(label);
        }
        // ✗ over each round with a check that did not pass.
        for r in &l.rounds {
            let Some(x) = r.fail_x else { continue };
            let dim = self.dim_others && self.focus.is_some_and(|f| f != r.turn);
            d = d.child(
                div()
                    .absolute()
                    .top(px(Y_FAIL))
                    .left(px(PAD + x as f32 - 7.))
                    .w(px(14.))
                    .h(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fail.opacity(if dim { 0.5 } else { 1.0 }))
                    .child("✗"),
            );
        }
        // Absences: a dotted line and how long.
        for g in &l.gaps {
            let (x, w) = (PAD + g.x as f32, g.w as f32);
            d = d
                .child(
                    div()
                        .absolute()
                        .top(px(Y_TRACK + H_TRACK / 2.))
                        .left(px(x + 8.))
                        .w(px((w - 16.).max(0.)))
                        .border_t_1()
                        .border_dashed()
                        .border_color(p.line2),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(Y_TRACK - 3.))
                        .left(px(x))
                        .w(px(w))
                        .flex()
                        .justify_center()
                        .child(div().px(px(4.)).bg(p.bg).text_size(px(12.)).text_color(p.faint).child(g.text.clone())),
                );
        }
        if let Some((f0, f1)) = self.frame {
            d = d.child(
                div()
                    .absolute()
                    .top(px(Y_TRACK - 4.))
                    .left(px(PAD + f0 as f32 - 4.))
                    .w(px((f1 - f0) as f32 + 8.))
                    .h(px(H_TRACK + 8.))
                    .border_2()
                    .border_color(p.ink)
                    .rounded(px(5.)),
            );
        }
        for &x in &self.marks {
            d = d.child(
                div()
                    .absolute()
                    .top(px(Y_TRACK + H_TRACK + 2.))
                    .left(px(PAD + x as f32 - 1.))
                    .w(px(3.))
                    .h(px(9.))
                    .rounded(px(1.))
                    .bg(p.ink),
            );
        }
        // Clock times stop short of the legend.
        for (x, text) in l.ticks.iter().filter(|t| t.0 < l.width - LEGEND_W) {
            d = d.child(
                div()
                    .absolute()
                    .top(px(Y_AXIS))
                    .left(px(PAD + *x as f32))
                    .text_size(px(small))
                    .text_color(p.faint)
                    .child(text.clone()),
            );
        }
        if self.live
            && let Some(last) = l.turns.last()
        {
            d = d.child(
                div()
                    .absolute()
                    .top(px(Y_TRACK + 1.))
                    .left(px(PAD + last.x1 as f32 + 2.))
                    .size(px(12.))
                    .rounded_full()
                    .bg(p.model)
                    .with_animation("live", Animation::new(Duration::from_millis(1600)).repeat(), |this, t| {
                        this.opacity(0.35 + 0.65 * (1.0 - (t * 2.0 - 1.0).abs()))
                    }),
            );
        }
        let guess = l.rounds.iter().any(|r| r.parts.iter().any(|x| x.0 == Kind::Guess));
        d = d.child(legend(p, small, self.timed, guess));
        match self.sweep_id {
            // Drawn from left to right once, in 0.8 s (design/v4 motion).
            Some(id) => d.child(div().absolute().top_0().right_0().h(px(HEIGHT - 26.)).bg(p.bg).with_animation(
                ElementId::Name(id),
                Animation::new(Duration::from_millis(800)).with_easing(ease_in_out),
                move |this, t| this.w(relative(1.0 - t)),
            )),
            None => d,
        }
    }
}

/// What the colours mean, at the right end of the clock-time row. Without clock times each
/// cell is a step: the model's, a tool's, a tool that reported an error (and one whose output
/// says it failed, `guess`).
fn legend(p: Palette, small: f32, timed: bool, guess: bool) -> Div {
    let sw = |bg: Background| div().flex_none().size(px(12.)).rounded(px(3.)).bg(bg);
    let item = |sw: Div, name: &'static str| div().flex().items_center().gap(px(6.)).child(sw).child(name);
    div()
        .absolute()
        .top(px(Y_AXIS))
        .right(px(PAD))
        .pl(px(16.))
        .bg(p.bg)
        .flex()
        .items_center()
        .gap(px(18.))
        .text_size(px(small))
        .text_color(p.muted)
        .when(timed, |d| {
            d.child(item(sw(p.model.into()), "模型在想"))
                .child(item(sw(p.tool.into()), "跑工具"))
                .child(item(sw(pattern_slash(p.tool, 1.5, 3.0)), "子代理"))
                .child(item(sw(p.fail.into()), "没通过"))
        })
        .when(!timed, |d| {
            d.child(item(sw(p.model.into()), "模型的一步"))
                .child(item(sw(p.tool.into()), "工具的一步"))
                .child(item(sw(p.fail.into()), "工具报错"))
                .when(guess, |d| {
                    let hatched = div()
                        .flex_none()
                        .size(px(12.))
                        .rounded(px(3.))
                        .overflow_hidden()
                        .bg(guess_under(&p, 1.0))
                        .child(div().size_full().bg(guess_hatch(&p, 1.0)));
                    d.child(item(hatched, "按输出认出来的报错"))
                })
        })
}

/// The track's width in a window `window_w` px wide.
pub fn track_width(window_w: f32) -> f64 {
    ((window_w - 2.0 * PAD).max(200.0)) as f64
}

/// Which round is under x (px from the strip's left edge): its first event.
pub fn hit(l: &Layout, x: f32) -> Option<u32> {
    let x = (x - PAD) as f64;
    l.rounds.iter().find(|r| r.x0 - 2.0 <= x && x <= r.x1 + 2.0).map(|r| r.seq)
}

/// The strip of a session, cached by what it is built from.
pub fn build(nav: &tscope_service::nav::ReaderNav) -> Strip {
    tscope_service::strip::build(&nav.model, &nav.traj)
}
