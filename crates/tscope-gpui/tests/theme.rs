//! 06 M6-12 in the window: a chosen theme replaces both palettes, fixes light or dark, and the
//! input widgets get its colours when they are its own.

use std::rc::Rc;

use gpui::{TestAppContext, rgb};
use tscope_gpui::AppView;
use tscope_gpui::app::AppOpts;
use tscope_gpui::theme::Theme;
use tscope_service::theme;

#[test]
fn a_chosen_theme_replaces_the_colours_and_fixes_light_or_dark() {
    let (t, forced) = Theme::load(&[]).with_chosen(None);
    assert_eq!((forced, t.custom, t.chosen.as_deref()), (None, false, None));

    let dark = theme::find(None, "dark").unwrap();
    let (t, forced) = Theme::load(&[]).with_chosen(Some(&dark));
    assert_eq!((forced, t.custom, t.chosen.as_deref()), (Some(true), false, Some("深色")));
    assert_eq!(t.light, Theme::load(&[]).dark, "深色 is the built-in dark, both ways");

    let hc = theme::find(None, "高对比").unwrap();
    let (t, forced) = Theme::load(&[]).with_chosen(Some(&hc));
    assert_eq!((forced, t.custom), (Some(true), true));
    assert_eq!(t.palette(false).bg, rgb(0x000000).into());
    assert_eq!(t.palette(true).ink, rgb(0xFFFFFF).into());
}

#[gpui::test]
fn the_input_widgets_take_a_custom_themes_colours(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let hc = theme::find(None, "high-contrast").unwrap();
    let (t, forced) = Theme::load(&[]).with_chosen(Some(&hc));
    let card = t.palette(true).card;
    let o = AppOpts {
        theme: Rc::new(t),
        forced_dark: forced,
        home: Some(dir.path().join("home")),
        config: Some(dir.path().join("config")),
        data: dir.path().join("index"),
        hold_at: None,
        tz_offset_min: 0,
        start_search: None,
        start_dataset: None,
        start_open: None,
        start_drop: None,
        start_task: None,
        report: None,
        llm: None,
    };
    cx.update(gpui_kit::init);
    let (_app, cx) = cx.add_window_view(|window, cx| AppView::new(o, window, cx));
    cx.update(|_, cx| {
        let c = gpui_kit::component::Theme::global(cx);
        assert!(c.mode.is_dark());
        assert_eq!(c.colors.background, card);
    });
}
