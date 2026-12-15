//! 笔记 in the reader (01 L-1): `m` opens a box under the top bar for a note on the focused
//! step, `M` for one on the whole trajectory. What the box is on and holds is [`ReaderNav`]'s.
//!
//! [`ReaderNav`]: tscope_service::nav::ReaderNav

use gpui_kit::component::input::Input;
use gpui_kit::*;

use super::ReaderView;
use crate::theme::Palette;

impl ReaderView {
    pub(super) fn note_focused(&self, window: &Window, cx: &App) -> bool {
        self.note_input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// The box was opened: it takes the keys, with the note that is there already.
    pub(super) fn start_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.nav.note.as_ref().map(|b| b.draft.clone()).unwrap_or_default();
        self.note_input.update(cx, |s, cx| {
            s.set_value(draft, window, cx);
            s.focus(window, cx);
        });
    }

    /// Enter (keep the note) or Esc (drop the edit) in the box; the keys go back to the reader.
    pub(super) fn end_note(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.nav.note.is_some() {
            let text = self.note_input.read(cx).value().to_string();
            self.nav.set_note_draft(&text);
            self.press(key, cx);
        }
        self.note_input.update(cx, |s, cx| s.set_value("", window, cx));
        window.focus(&self.focus, cx);
        self.refresh();
        cx.notify();
    }

    /// The band under the top bar while the box is open.
    pub(super) fn note_band(&self, p: Palette) -> Option<Div> {
        let b = self.nav.note.as_ref()?;
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(20.))
                .py(px(8.))
                .bg(p.card)
                .border_b_1()
                .border_color(p.line)
                .child(div().flex_none().text_color(p.muted).child(format!("笔记 · {}", b.what)))
                .child(div().flex_1().min_w_0().child(Input::new(&self.note_input)))
                .child(div().flex_none().text_color(p.faint).child("Enter 记下 · 清空就删掉 · Esc 不改了")),
        )
    }
}
