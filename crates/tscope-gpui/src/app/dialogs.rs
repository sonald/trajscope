//! The dialogs' shared look (design/v4 b3-dialogs): a card over the dimmed page, a title, the
//! main button with its key, quieter ones as words with theirs; and 发给模型之前, which every
//! send shows first (判定列试跑、全部运行、用一句话问).
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::send_card::SendCard;

use crate::theme::{Palette, Theme};

/// The page dimmed, the card in the middle, nothing under it clickable.
pub(super) fn modal(card: impl IntoElement) -> Div {
    div().absolute().inset_0().flex().items_center().justify_center().bg(hsla(0., 0., 0., 0.28)).occlude().child(card)
}

/// The card: its width, the title on top.
pub(super) fn card(width: f32, title: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .w(px(width))
        .bg(p.bg)
        .rounded(px(12.))
        .border_1()
        .border_color(p.line)
        .shadow_lg()
        .px(px(28.))
        .py(px(24.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
}

/// The main button: "发送 Enter".
pub(super) fn main_button(id: &'static str, text: &str, key: &str, p: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .h(px(40.))
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(8.))
        .bg(p.ink)
        .text_color(p.bg)
        .font_weight(FontWeight::MEDIUM)
        .child(text.to_string())
        .child(div().text_size(px(13.)).opacity(0.7).child(key.to_string()))
}

/// A quieter choice: "返回 Esc".
pub(super) fn word_button(id: &'static str, text: &str, key: &str, p: Palette, t: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(14.))
        .text_color(p.muted)
        .hover(|s| s.text_color(p.ink))
        .child(text.to_string())
        .child(super::kbd(key.to_string(), p, t))
}

/// The row of buttons under a card.
pub(super) fn buttons() -> Div {
    div().pt(px(6.)).flex().items_center().gap(px(18.))
}

/// 发给模型之前: three figures, what each request carries, the first one as it goes, the box
/// to not be asked again (where offered). The buttons go under it.
pub(super) fn send_card_body(c: &SendCard, p: Palette, t: &Theme) -> Div {
    let figures = div().flex().gap(px(36.)).children(c.figures.iter().map(|f| {
        div()
            .flex()
            .flex_col()
            .min_w(px(90.))
            .child(div().text_size(px(28.)).font_weight(FontWeight::SEMIBOLD).line_height(px(36.)).child(f.big.clone()))
            .child(div().text_size(px(13.)).text_color(p.muted).child(f.label.clone()))
            .child(div().text_size(px(13.)).text_color(p.faint).child(f.sub.clone()))
    }));
    let first = div()
        .px(px(14.))
        .py(px(10.))
        .rounded(px(8.))
        .bg(p.code)
        .flex()
        .flex_col()
        .gap(px(2.))
        .font_family(t.mono.clone())
        .text_size(px(13.))
        .children(c.first.iter().map(|l| div().truncate().child(l.clone())));
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(figures)
        .child(div().text_size(px(14.)).text_color(p.muted).whitespace_normal().child(c.each.clone()))
        .when(!c.first.is_empty(), |d| d.child(first))
        .when(!c.note.is_empty(), |d| d.child(div().text_size(px(13.)).text_color(p.faint).child(c.note.clone())))
        .when(!c.blocked.is_empty(), |d| d.child(div().text_size(px(14.)).text_color(p.bad).child(c.blocked.clone())))
}

/// The "这个项目以后不用再问" box.
pub(super) fn remember_box(id: &'static str, on: bool, text: &str, key: &str, p: Palette, t: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(14.))
        .text_color(p.muted)
        .child(
            div()
                .size(px(16.))
                .rounded(px(4.))
                .border_1()
                .border_color(if on { p.ink } else { p.line2 })
                .when(on, |d| d.bg(p.ink))
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| d.child(div().text_size(px(11.)).text_color(p.bg).child("✓"))),
        )
        .child(text.to_string())
        .child(super::kbd(key.to_string(), p, t))
}
