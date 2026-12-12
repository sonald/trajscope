//! P0-2: can GPUI (via gpui-kit 0.13) run here? Opens one window with Chinese text, a 6000-row
//! variable-height list and the v0.3 light/dark tokens, scrolls by itself for SECONDS (default 20),
//! switches theme halfway, then writes measurements to result.txt and quits.
//! Synthetic rows only.
use std::time::{Duration, Instant};

use gpui_kit::*;

const ROWS: usize = 6000;

#[derive(Clone, Copy)]
struct Tokens { bg: u32, side: u32, ink: u32, muted: u32, line: u32, sel: u32, bad: u32 }
const LIGHT: Tokens = Tokens { bg: 0xFAF9F7, side: 0xF2F0EC, ink: 0x1D1C1A, muted: 0x57534C, line: 0xE6E2DB, sel: 0xE9EEF8, bad: 0xB23A25 };
const DARK: Tokens = Tokens { bg: 0x17181B, side: 0x1E1F23, ink: 0xE8E6E1, muted: 0xADA9A1, line: 0x2E3036, sel: 0x24304A, bad: 0xF08A73 };

const WORDS: [&str; 8] = ["读 src/import/csv.rs", "改 jobs/queue.rs", "运行测试 ✗ 2 项失败", "查看和运行命令",
    "cargo test -p ledger-api import::", "子代理 · 检查 importers/", "第 3 回合 · 第 38 步", "导入改成后台任务队列"];

struct Check {
    list: ListState,
    dark: bool,
    started: Instant,
    first_frame: Option<Duration>,
    frames: u32,
    last: Option<Instant>,
    worst: Duration,
    over_16ms: u32,
    over_33ms: u32,
    seconds: u64,
    done: bool,
    inactive: u32,
}

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status").ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).map(|l| l.split_whitespace().nth(1).unwrap_or("0").parse().unwrap_or(0)))
        .unwrap_or(0)
}

impl Check {
    fn tokens(&self) -> Tokens { if self.dark { DARK } else { LIGHT } }
}

impl Render for Check {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if self.first_frame.is_none() { self.first_frame = Some(self.started.elapsed()); }
        if let Some(last) = self.last {
            let d = now - last;
            self.worst = self.worst.max(d);
            if d > Duration::from_millis(17) { self.over_16ms += 1; }
            if d > Duration::from_millis(34) { self.over_33ms += 1; }
        }
        self.last = Some(now);
        self.frames += 1;
        if !window.is_window_active() { self.inactive += 1; }
        let elapsed = self.started.elapsed();
        if !self.dark && elapsed > Duration::from_secs(self.seconds / 2) { self.dark = true; }
        if elapsed < Duration::from_secs(self.seconds) {
            self.list.scroll_by(px(9.));
            window.request_animation_frame();
        } else if !self.done {
            self.done = true;
            let secs = elapsed.as_secs_f64() - self.first_frame.unwrap().as_secs_f64();
            let report = format!(
                "frames={} seconds={:.2} fps={:.1} worst_frame_ms={:.1} frames_over_16.7ms={} frames_over_33ms={} first_frame_ms={:.0} rss_mb={:.0} inactive_frames={}\n",
                self.frames, secs, self.frames as f64 / secs, self.worst.as_secs_f64() * 1000.0,
                self.over_16ms, self.over_33ms, self.first_frame.unwrap().as_secs_f64() * 1000.0, rss_kb() as f64 / 1024.0, self.inactive);
            print!("{report}");
            std::fs::write("result.txt", report).ok();
            cx.quit();
        }
        let t = self.tokens();
        div().size_full().flex().flex_col().bg(rgb(t.bg)).text_color(rgb(t.ink))
            .font_family("Source Han Sans SC").text_size(px(15.))
            .child(div().flex_none().h(px(52.)).px(px(24.)).flex().items_center().gap(px(16.))
                .border_b_1().border_color(rgb(t.line))
                .child(div().text_color(rgb(t.muted)).child("ledger-api"))
                .child(div().font_weight(FontWeight::SEMIBOLD).child("导入改成后台任务队列"))
                .child(div().text_color(rgb(t.muted)).child(if self.dark { "深色" } else { "浅色" })))
            .child(div().flex_1().flex().min_h_0()
                .child(div().w(px(264.)).h_full().bg(rgb(t.side)).p(px(16.)).flex().flex_col().gap(px(8.))
                    .children((1..=5).map(|i| div().child(format!("{i}  第 {i} 回合 · 中文目录项")))))
                .child(div().flex_1().h_full().px(px(48.))
                    .child(list(self.list.clone(), move |ix, _window, _cx| {
                        let lines = 1 + (ix * 7 + ix / 3) % 4;
                        let failed = ix % 37 == 0;
                        let mut row = div().w_full().py(px(10.)).border_b_1().border_color(rgb(t.line))
                            .flex().flex_col().gap(px(4.));
                        if ix % 50 == 0 { row = row.bg(rgb(t.sel)); }
                        row = row.child(div().flex().gap(px(12.))
                            .child(div().w(px(40.)).text_color(rgb(t.muted)).child(format!("{}", ix + 1)))
                            .child(div().flex_1().text_color(if failed { rgb(t.bad) } else { rgb(t.ink) })
                                .child(WORDS[ix % WORDS.len()].to_string())));
                        for l in 1..lines {
                            row = row.child(div().pl(px(52.)).text_color(rgb(t.muted))
                                .child(format!("{} · 第 {} 行说明文字，长度不同，用来测变高的行", WORDS[(ix + l) % WORDS.len()], l)));
                        }
                        row.into_any_element()
                    }).size_full())))
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,wgpu_hal=warn,gpui=info")).init();
    let seconds = std::env::var("SECONDS_TO_RUN").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    let started = Instant::now();
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        // GPUI caps an unfocused window at 30 fps; a window started over SSH never gets focus.
        // FULL_RATE=0 keeps that cap, to see what an unfocused window gets.
        let full_rate = std::env::var("FULL_RATE").map_or(true, |v| v != "0");
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            inactive_frame_interval: if full_rate { None } else { WindowOptions::default().inactive_frame_interval },
            ..Default::default()
        };
        gpui_kit::open_window(opts, cx, move |_, cx| {
            cx.new(|_| Check {
                list: ListState::new(ROWS, ListAlignment::Top, px(400.)),
                dark: false, started, first_frame: None, frames: 0, last: None,
                worst: Duration::ZERO, over_16ms: 0, over_33ms: 0, seconds, done: false, inactive: 0,
            })
        }).detach();
    });
}
