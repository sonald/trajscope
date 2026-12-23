//! `tscope-gpui`: the app (first open, home page, reader). `tscope-gpui <session.jsonl>`: open
//! one session straight in the reader.
//!
//! Environment, for scripted runs and screenshots:
//! - `TSCOPE_HOME=dir` looks for the harness folders under this folder instead of `$HOME`;
//!   `TSCOPE_DATA_DIR` and `TSCOPE_CONFIG_DIR` put the index and the added folders elsewhere;
//! - `TSCOPE_INDEX_HOLD=N` stops indexing after N files (a screenshot of the progress);
//! - `TSCOPE_THEME=dark|light|<name>` uses that theme (06 M6-12; default: `tscope theme use`, else
//!   follow the system, light if unknown);
//! - `TSCOPE_SEARCH="cargo test"` searches the session after opening, before the keys;
//! - `TSCOPE_DATASET=name` starts the app shell on that dataset's task table, `TSCOPE_OPEN=org/name`
//!   with the 打开 HuggingFace 数据集 dialog showing that name;
//! - `TSCOPE_KEYS="enter j enter"` presses these keys after opening (the app shell too, through
//!   the key table);
//! - `TSCOPE_QUIT_AFTER=3` quits after this many seconds;
//! - `TSCOPE_UTC_OFFSET=+08:00` shows clock times at this offset (default: the system's);
//! - `TSCOPE_FOLLOW=0` does not jump to the latest turn of a file written in the last two
//!   minutes (scripts open freshly written fixtures); growth is still shown;
//! - `TSCOPE_REPORT=file` writes the time to the first frame there (the app shell: to its first
//!   render); with
//!   `TSCOPE_SCROLL_SECS=N` it also scrolls the conversation for N seconds, writes frame counts and
//!   quits (`scripts/bench.sh`).

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use tscope_gpui::ReaderView;
use tscope_gpui::theme::Theme;
use tscope_service::nav::ReaderNav;

fn offset_minutes(s: &str) -> i32 {
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, s.trim_start_matches('+')),
    };
    let (h, m) = rest.split_once(':').unwrap_or((rest, "0"));
    sign * (h.parse::<i32>().unwrap_or(0) * 60 + m.parse::<i32>().unwrap_or(0))
}

/// The system's current offset from UTC, in minutes (0 if unknown).
fn local_offset_minutes() -> i32 {
    // SAFETY: localtime_r writes into the tm we pass and reads the process time zone.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return 0;
        }
        (tm.tm_gmtoff / 60) as i32
    }
}

/// The theme chosen (`TSCOPE_THEME`, else `tscope theme use`), and the light or dark it fixes.
fn themed(installed: &[String]) -> (Theme, Option<bool>) {
    let config = tscope_service::sources::config_root();
    let (t, missing) = tscope_service::theme::chosen(config.as_deref());
    if let Some(m) = missing {
        eprintln!("{m}");
    }
    let (mut theme, dark) = Theme::load(installed).with_chosen(t.as_ref());
    // 设置 › 外观 › 字号.
    if let Some(n) = tscope_service::theme::font_size(config.as_deref()) {
        theme.body = n as f32;
    }
    (theme, dark)
}

/// No file given: the app shell.
fn run_app(started: std::time::Instant) -> anyhow::Result<()> {
    let data = tscope_service::index::default_root().ok_or_else(|| anyhow::anyhow!("找不到放索引的目录"))?;
    let home = std::env::var_os("TSCOPE_HOME").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    let config = tscope_service::sources::config_root();
    let hold_at = std::env::var("TSCOPE_INDEX_HOLD").ok().and_then(|s| s.parse().ok());
    let tz = std::env::var("TSCOPE_UTC_OFFSET").map(|s| offset_minutes(&s)).unwrap_or_else(|_| local_offset_minutes());
    let quit_after = std::env::var("TSCOPE_QUIT_AFTER").ok().and_then(|s| s.parse::<f64>().ok());
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        tscope_gpui::init_keys(cx);
        let installed = cx.text_system().all_font_names();
        let (theme, forced_dark) = themed(&installed);
        let theme = Rc::new(theme);
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("TrajScope".into()), ..Default::default() }),
            ..Default::default()
        };
        let o = tscope_gpui::app::AppOpts {
            theme,
            forced_dark,
            home,
            config,
            data,
            hold_at,
            tz_offset_min: tz,
            start_search: std::env::var("TSCOPE_SEARCH").ok(),
            start_dataset: std::env::var("TSCOPE_DATASET").ok(),
            start_open: std::env::var("TSCOPE_OPEN").ok(),
            start_drop: std::env::var_os("TSCOPE_DROP").map(PathBuf::from),
            start_task: std::env::var("TSCOPE_TASK").ok(),
            report: std::env::var_os("TSCOPE_REPORT").map(|r| (started, PathBuf::from(r))),
            llm: llm_env(),
        };
        let keys: Vec<String> = std::env::var("TSCOPE_KEYS")
            .map(|s| s.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default();
        gpui_kit::open_window(opts, cx, move |window, cx| {
            cx.new(|cx| {
                let mut v = tscope_gpui::AppView::new(o, window, cx);
                for k in &keys {
                    v.script_key(k, window, cx);
                }
                v
            })
        })
        .detach();
        if let Some(secs) = quit_after {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs_f64(secs)).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
    Ok(())
}

/// The model settings in the config folder, the key in the system keychain, the network:
/// what 问这条会话 uses (05 M5-6). Nothing is read or sent until asked.
fn llm_env() -> Option<tscope_service::shell::LlmEnv> {
    Some(tscope_service::shell::LlmEnv {
        config: tscope_service::sources::config_root()?,
        keys: std::sync::Arc::new(tscope_service::llm::SystemKeys),
        http: std::sync::Arc::new(tscope_analysis::llm::UreqHttp::default()),
    })
}

fn main() -> anyhow::Result<()> {
    let started = std::time::Instant::now();
    let Some(arg) = std::env::args().nth(1) else { return run_app(started) };
    let path = PathBuf::from(arg);
    let (traj, follower) =
        tscope_service::follow::Follower::open(&path).map_err(|e| anyhow::anyhow!("读不了 {}：{e}", path.display()))?;
    let follow_now = std::env::var("TSCOPE_FOLLOW").as_deref() != Ok("0");
    let tz = std::env::var("TSCOPE_UTC_OFFSET").map(|s| offset_minutes(&s)).unwrap_or_else(|_| local_offset_minutes());
    let mut nav = ReaderNav::new(traj, tscope_service::is_subagent_path(&path), tz);
    let data = tscope_service::index::default_root();
    if let Some(data) = &data {
        nav.attach_labels(data);
    }
    let llm = data.zip(llm_env());
    let opened = started.elapsed();
    let keys: Vec<String> =
        std::env::var("TSCOPE_KEYS").map(|s| s.split_whitespace().map(str::to_string).collect()).unwrap_or_default();
    let search = std::env::var("TSCOPE_SEARCH").ok();
    let quit_after = std::env::var("TSCOPE_QUIT_AFTER").ok().and_then(|s| s.parse::<f64>().ok());
    let title = nav.model.title.clone();
    let measuring = std::env::var_os("TSCOPE_REPORT").is_some();
    let measure = std::env::var_os("TSCOPE_REPORT").map(|r| {
        let scroll =
            std::env::var("TSCOPE_SCROLL_SECS").ok().and_then(|s| s.parse::<f64>().ok()).map(Duration::from_secs_f64);
        tscope_gpui::view::Measure::new(started, opened, r.into(), scroll)
    });

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        tscope_gpui::init_keys(cx);
        let installed = cx.text_system().all_font_names();
        let (theme, forced_dark) = themed(&installed);
        let theme = Rc::new(theme);
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("{title} · TrajScope").into()),
                ..Default::default()
            }),
            // GPUI draws an unfocused window at 30 fps at most. A window started over SSH never gets
            // focus, so when measuring, draw at full rate as the focused window at the desk would.
            inactive_frame_interval: if measuring { None } else { WindowOptions::default().inactive_frame_interval },
            ..Default::default()
        };
        gpui_kit::open_window(opts, cx, move |window, cx| {
            cx.new(|cx| {
                let mut v = ReaderView::new(nav, theme, forced_dark, window, cx);
                if let Some((data, env)) = llm {
                    v.set_llm(env, data, cx);
                }
                // Measuring scrolls by itself: no jumping to the latest turn then.
                v.follow(follower, follow_now && measure.is_none(), window, cx);
                if let Some(q) = &search {
                    v.set_search(q, window, cx);
                }
                for k in &keys {
                    v.press(k, cx);
                }
                if let Some(m) = measure {
                    v.set_measure(m);
                }
                v
            })
        })
        .detach();
        if let Some(secs) = quit_after {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs_f64(secs)).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
    Ok(())
}
