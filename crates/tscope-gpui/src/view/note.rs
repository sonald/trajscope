//! 笔记 in the reader (01 L-1): `m` opens a bar at the foot of the conversation for a note on the focused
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

    /// The note bar while the box is open (design/v4 B1 标注和笔记): at the foot of the
    /// conversation (of the window on other pages), what it is on, the line to write on, and
    /// its keys from the key table.
    pub(super) fn note_band(&self, p: Palette) -> Option<Div> {
        let b = self.nav.note.as_ref()?;
        let t = &self.theme;
        let k = |a: &str| super::kbd(&self.keymap.hint(a), p);
        Some(
            div()
                .flex_none()
                .h(px(60.))
                .px(px(32.))
                .flex()
                .items_center()
                .gap(px(16.))
                .border_t_1()
                .border_color(p.line)
                .bg(p.bg)
                .child(
                    div()
                        .flex_none()
                        .text_size(px(t.small))
                        .font_weight(FontWeight::MEDIUM)
                        .child(format!("笔记 · {}", b.what)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .border_b_1()
                        .border_color(p.ink)
                        .child(Input::new(&self.note_input).appearance(false)),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(t.small))
                        .text_color(p.muted)
                        .child(k("reader.note.save"))
                        .child("记下")
                        .child(div().w(px(10.)))
                        .child("清空就删掉")
                        .child(div().w(px(10.)))
                        .child(k("reader.note.cancel"))
                        .child("不改了"),
                ),
        )
    }
}
