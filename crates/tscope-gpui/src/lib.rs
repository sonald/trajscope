//! TrajScope desktop front end. It draws what `tscope-service` gives it and forwards keys; the
//! reading state lives in `tscope_service::nav::ReaderNav`, shared with the terminal front end.

pub mod app;
pub mod drop;
pub mod strip;
pub mod theme;
pub mod view;

pub use app::AppView;
pub use view::ReaderView;

/// After `gpui_kit::init`: Tab and Shift+Tab belong to the keymap (shared/keys.toml) in the
/// reader and the app shell, not to the window root's focus traversal, which would otherwise
/// take them first (a page's Tab moved focus into the search box). Text boxes keep their own.
pub fn init_keys(cx: &mut gpui_kit::App) {
    use gpui_kit::{KeyBinding, NoAction};
    cx.bind_keys([
        KeyBinding::new("tab", NoAction {}, Some("Reader")),
        KeyBinding::new("shift-tab", NoAction {}, Some("Reader")),
        KeyBinding::new("tab", NoAction {}, Some("App")),
        KeyBinding::new("shift-tab", NoAction {}, Some("App")),
    ]);
}
