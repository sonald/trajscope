//! v4 capability check (design/v4/IMPLEMENT.md step 0): can GPUI draw the v4 marks, and how fast?
//! A 1000-turn session strip (rounded segments, 2px gaps, two colours per segment, hatched
//! subagent turns, red ends with ✗), a sweep-in and a breathing dot, big numbers, 117 task rows
//! of 4 sample bars, 8 samples × 40 step cells. Synthetic numbers only. Prints frame timings.
//!
//! `cargo run --release -p tscope-gpui --example v4_check` (TSCOPE_DARK=1 for dark, V4_SECS=6).

use std::time::{Duration, Instant};

use gpui_kit::*;
use tscope_gpui::theme::Theme;

fn cpu_time() -> Duration {
    // SAFETY: getrusage fills the struct we pass.
    let ru = unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut ru);
        ru
    };
    let us = |t: libc::timeval| Duration::from_micros(t.tv_sec as u64 * 1_000_000 + t.tv_usec as u64);
    us(ru.ru_utime) + us(ru.ru_stime)
}

struct Check {
    started: Instant,
    last: Option<Instant>,
    frames: u32,
    worst: Duration,
    over_16: u32,
    dark: bool,
    sans: SharedString,
    mono: SharedString,
    secs: f64,
    done: bool,
    canvas: bool,
    inactive: u32,
    cpu_from: Duration,
}

fn rgb(c: u32) -> Hsla {
    gpui_kit::rgb(c).into()
}

/// A tiny LCG so the picture is the same every run.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f32) / (u32::MAX >> 1) as f32
    }
}

impl Check {
    fn colors(&self) -> (Hsla, Hsla, Hsla, Hsla, Hsla, Hsla, Hsla) {
        if self.dark {
            (rgb(0x17181B), rgb(0xE8E6E1), rgb(0x4a90ee), rgb(0x1aa88c), rgb(0xf0705e), rgb(0x8a8a8a), rgb(0x2a2b30))
        } else {
            (rgb(0xFAF9F7), rgb(0x1d1d1f), rgb(0x2f6fd6), rgb(0x00917a), rgb(0xc8402a), rgb(0x9a9a9a), rgb(0xECEAE5))
        }
    }

    fn strip(&self, width: f32) -> Div {
        let (_, ink, model, tool, fail, _, _) = self.colors();
        let mut r = Lcg(7);
        let n = 1000;
        let gap = 2.0;
        let w = (width - gap * n as f32) / n as f32;
        let w = w.max(0.6);
        let mut row = div().flex().items_end().h(px(40.)).gap(px(if w < 2.0 { 0.5 } else { gap }));
        for i in 0..n {
            let share = 0.3 + r.next() * 0.5;
            let failed = r.next() < 0.03;
            let sub = r.next() < 0.05;
            let dim = !(400..520).contains(&i);
            let a = if dim { 0.32 } else { 1.0 };
            let mut seg = div().flex().h(px(14.)).w(px(w)).rounded(px(2.)).overflow_hidden();
            seg = seg.child(div().h_full().w(relative(share)).bg(model.opacity(a))).child(if sub {
                div().h_full().flex_1().bg(pattern_slash(tool.opacity(a), 1.5, 3.0))
            } else {
                div().h_full().flex_1().bg(tool.opacity(a))
            });
            if failed {
                seg = seg.child(div().h_full().w(px(3.)).bg(fail));
            }
            let col = div()
                .flex()
                .flex_col()
                .items_center()
                .child(div().h(px(14.)).text_size(px(10.)).text_color(fail).child(if failed { "✗" } else { "" }))
                .child(seg);
            row = row.child(col);
        }
        let _ = ink;
        row
    }

    fn sweep(&self) -> impl IntoElement {
        let (_, _, model, tool, _, _, _) = self.colors();
        div()
            .flex()
            .gap(px(2.))
            .children(
                (0..60).map(move |i| {
                    div().h(px(14.)).w(px(18.)).rounded(px(2.)).bg(if i % 3 == 0 { model } else { tool })
                }),
            )
            .with_animation(
                "sweep",
                Animation::new(Duration::from_millis(800)).repeat().with_easing(ease_in_out),
                |this, t| this.w(px(1200. * t)).overflow_hidden(),
            )
    }

    fn breathing(&self) -> impl IntoElement {
        let (_, _, model, ..) = self.colors();
        div().size(px(10.)).rounded_full().bg(model).with_animation(
            "breath",
            Animation::new(Duration::from_millis(1600)).repeat(),
            |this, t| this.opacity(0.35 + 0.65 * (1.0 - (t * 2.0 - 1.0).abs())),
        )
    }

    /// The strip painted as quads on a canvas: one element, 1000 turns × 2–3 quads.
    fn strip_canvas(&self) -> impl IntoElement {
        let (_, _, model, tool, fail, _, _) = self.colors();
        canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let mut r = Lcg(7);
                let n = 1000usize;
                let w = b.size.width.as_f32() / n as f32;
                let (x0, y0) = (b.origin.x.as_f32(), b.origin.y.as_f32());
                for i in 0..n {
                    let share = 0.3 + r.next() * 0.5;
                    let failed = r.next() < 0.03;
                    let sub = r.next() < 0.05;
                    let a = if (400..520).contains(&i) { 1.0 } else { 0.32 };
                    let x = x0 + i as f32 * w;
                    let sw = (w - 0.5).max(0.5);
                    let at = |x: f32, ww: f32| Bounds::new(point(px(x), px(y0 + 14.)), size(px(ww), px(14.)));
                    window.paint_quad(fill(at(x, sw * share), model.opacity(a)));
                    let bg: Background =
                        if sub { pattern_slash(tool.opacity(a), 1.5, 3.0) } else { tool.opacity(a).into() };
                    window.paint_quad(fill(at(x + sw * share, sw * (1.0 - share)), bg));
                    if failed {
                        window.paint_quad(fill(at(x + sw - 1.5, 1.5), fail));
                        window.paint_quad(fill(
                            Bounds::new(point(px(x), px(y0 + 4.)), size(px(sw.max(2.)), px(6.))),
                            fail,
                        ));
                    }
                }
            },
        )
        .w_full()
        .h(px(30.))
    }

    fn hatches(&self) -> Div {
        let (_, _, _, tool, fail, muted, _) = self.colors();
        let block = |bg: Background, w: f32| div().h(px(14.)).w(px(w)).rounded(px(3.)).bg(bg);
        div()
            .flex()
            .gap(px(12.))
            .items_center()
            .child(block(pattern_slash(tool, 1.5, 3.0), 120.))
            .child(block(pattern_slash(tool, 2.0, 4.0), 120.))
            .child(block(pattern_slash(muted, 1.5, 3.0), 120.))
            .child(block(pattern_slash(fail, 1.0, 4.0), 120.))
            .child(div().h(px(44.)).w(px(200.)).rounded(px(8.)).bg(pattern_slash(muted.opacity(0.5), 1.0, 6.0)))
    }

    fn big(&self, n: &'static str, label: &'static str) -> Div {
        let (_, ink, _, _, _, muted, _) = self.colors();
        div()
            .flex()
            .flex_col()
            .child(div().text_size(px(32.)).font_weight(FontWeight::SEMIBOLD).text_color(ink).child(n))
            .child(div().text_size(px(13.)).text_color(muted).child(label))
    }

    fn task_rows(&self) -> Div {
        let (_, ink, _, _, fail, muted, line) = self.colors();
        let mut r = Lcg(3);
        let mono = self.mono.clone();
        let mut col = div().flex().flex_col();
        for i in 0..117 {
            let mut bars = div().flex().flex_col().gap(px(3.)).w(px(180.));
            for _ in 0..4 {
                let len = 0.2 + r.next() * 0.8;
                let x = r.next();
                let bg: Background = if x < 0.05 {
                    pattern_slash(muted, 1.5, 3.0)
                } else if x < 0.45 {
                    ink.into()
                } else {
                    fail.into()
                };
                bars = bars.child(div().h(px(4.)).w(relative(len)).rounded(px(2.)).bg(bg));
            }
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(24.))
                    .h(px(58.))
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .w(px(300.))
                            .font_family(mono.clone())
                            .text_size(px(15.))
                            .text_color(ink)
                            .child(format!("jinja__loop-depth-{:04}", 1000 + i)),
                    )
                    .child(bars)
                    .child(div().text_size(px(14.)).text_color(ink).child("2 / 4"))
                    .child(div().text_size(px(14.)).text_color(fail).child("✗ 2")),
            );
        }
        col
    }

    fn cells(&self) -> Div {
        let (_, _, _, tool, fail, _, _) = self.colors();
        let mut r = Lcg(11);
        let mut col = div().flex().flex_col().gap(px(10.));
        for s in 0..8 {
            let n = 8 + (r.next() * 32.0) as usize;
            let mut row = div().flex().gap(px(2.));
            for k in 0..n {
                let c = if r.next() < 0.12 { fail } else { tool };
                let c = if k < 3 { c.opacity(0.45) } else { c };
                row = row.child(div().size(px(14.)).rounded(px(2.)).bg(c));
            }
            col = col
                .child(div().flex().gap(px(12.)).child(div().w(px(60.)).child(format!("采样 {}", s + 1))).child(row));
        }
        col
    }
}

impl Render for Check {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if let Some(last) = self.last {
            let d = now - last;
            self.frames += 1;
            self.worst = self.worst.max(d);
            if d > Duration::from_millis(17) {
                self.over_16 += 1;
            }
        }
        self.last = Some(now);
        if !self.done && now.duration_since(self.started).as_secs_f64() > self.secs {
            self.done = true;
            let secs = now.duration_since(self.started).as_secs_f64() - 1.0;
            println!(
                "frames {} in {:.1}s ({:.0} fps), worst {:.1} ms, over 16 ms {}",
                self.frames,
                secs,
                self.frames as f64 / secs,
                self.worst.as_secs_f64() * 1000.0,
                self.over_16
            );
            println!("inactive frames {}", self.inactive);
            let cpu = cpu_time() - self.cpu_from;
            println!("cpu per frame {:.1} ms", cpu.as_secs_f64() * 1000.0 / self.frames.max(1) as f64);
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
        if now.duration_since(self.started) < Duration::from_secs(1) {
            // the first second is the window settling: not counted
            self.frames = 0;
            self.worst = Duration::ZERO;
            self.over_16 = 0;
            self.cpu_from = cpu_time();
        }
        window.request_animation_frame();
        if !window.is_window_active() {
            self.inactive += 1;
        }
        let (bg, ink, _, _, _, muted, _) = self.colors();
        if std::env::var_os("V4_EMPTY").is_some() {
            return div().size_full().bg(bg).text_color(ink).child(format!("{}", self.frames)).into_any_element();
        }
        let width = window.viewport_size().width.as_f32() - 96.0;
        div()
            .size_full()
            .bg(bg)
            .text_color(ink)
            .font_family(self.sans.clone())
            .p(px(48.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div().flex().items_center().gap(px(12.)).child(self.breathing()).child(
                    div()
                        .text_size(px(13.))
                        .text_color(muted)
                        .child("1000 轮的会话条 · 一段两色 · 斜纹 = 子代理 · ✗ = 没通过"),
                ),
            )
            .child(if self.canvas { div().w_full().child(self.strip_canvas()) } else { self.strip(width) })
            .child(self.hatches())
            .child(self.sweep())
            .child(
                div()
                    .flex()
                    .gap(px(64.))
                    .child(self.big("59 分钟", "其中离开 35 分"))
                    .child(self.big("56", "步"))
                    .child(self.big("$1.84", "1.2 M token"))
                    .child(self.big("+193 −33", "6 个文件")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(48.))
                    .flex_1()
                    .min_h_0()
                    .child(if self.canvas {
                        let (ink, fail, mono) = (self.colors().1, self.colors().4, self.mono.clone());
                        div()
                            .w(px(700.))
                            .h_full()
                            .child(
                                uniform_list("rows", 117, move |range, _, _| {
                                    range
                                        .map(|i| {
                                            div()
                                                .h(px(58.))
                                                .flex()
                                                .items_center()
                                                .gap(px(24.))
                                                .child(
                                                    div()
                                                        .w(px(300.))
                                                        .font_family(mono.clone())
                                                        .child(format!("jinja__loop-depth-{:04}", 1000 + i)),
                                                )
                                                .child(div().flex().flex_col().gap(px(3.)).w(px(180.)).children(
                                                    (0..4).map(|k| {
                                                        div()
                                                            .h(px(4.))
                                                            .w(relative(0.3 + 0.17 * ((i + k) % 5) as f32))
                                                            .rounded(px(2.))
                                                            .bg(if (i + k) % 3 == 0 { ink } else { fail })
                                                    }),
                                                ))
                                        })
                                        .collect()
                                })
                                .h_full(),
                            )
                            .into_any_element()
                    } else {
                        div().id("rows").overflow_y_scroll().w(px(700.)).child(self.task_rows()).into_any_element()
                    })
                    .child(self.cells()),
            )
            .into_any_element()
    }
}

fn main() {
    let dark = std::env::var_os("TSCOPE_DARK").is_some();
    let secs = std::env::var("V4_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(6.0);
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let installed = cx.text_system().all_font_names();
        let theme = Theme::load(&installed);
        let bounds = Bounds::centered(None, size(px(1920.), px(1003.)), cx);
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("v4 check".into()), ..Default::default() }),
            ..Default::default()
        };
        let c = Check {
            started: Instant::now(),
            last: None,
            frames: 0,
            worst: Duration::ZERO,
            over_16: 0,
            dark,
            sans: theme.sans.clone(),
            mono: theme.mono.clone(),
            secs,
            done: false,
            canvas: std::env::var_os("V4_CANVAS").is_some(),
            inactive: 0,
            cpu_from: Duration::ZERO,
        };
        gpui_kit::open_window(opts, cx, move |_, cx| cx.new(|_| c)).detach();
    });
}
