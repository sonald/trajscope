//! Looking before downloading, and changing the mapping (06 M6-8): the 打开 HuggingFace 数据集
//! dialog reads the first rows of the dataset with Range requests while it lists the files,
//! and says what it recognises them as and what that makes of them. 改映射 opens the mapping:
//! one box per field, the rows' columns to choose from, and the preview made again on every
//! change; 存为我的映射 keeps it in the config folder, and the download imports with it.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use tscope_service::mapedit::{FIELDS, MapEdit};

use super::{AppView, Opening, button};
use crate::theme::Palette;

impl AppView {
    /// The Hub to ask: the environment's, unless a test points it elsewhere.
    pub(super) fn hub(&self) -> tscope_service::remote::Hub {
        match &self.hub_endpoint {
            Some(e) => tscope_service::remote::Hub::new(e, std::env::var("HF_TOKEN").ok()),
            None => tscope_service::remote::Hub::from_env(),
        }
    }

    /// Ask a fake Hub instead of the real one (tests).
    pub fn set_hub(&mut self, endpoint: &str) {
        self.hub_endpoint = Some(endpoint.to_string());
    }

    /// 改映射: one box per field, filled with the mapping's paths.
    pub fn open_map_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.map_edit else { return };
        let values: Vec<String> = FIELDS.iter().map(|(f, _)| edit.get(*f)).collect();
        self.map_inputs = values
            .into_iter()
            .enumerate()
            .map(|(i, v)| {
                let input = cx.new(|cx| InputState::new(window, cx).default_value(v));
                cx.subscribe_in(&input, window, move |this, input, ev: &InputEvent, _window, cx| {
                    if let InputEvent::Change = ev {
                        let text = input.read(cx).value().to_string();
                        if let Some(e) = &mut this.map_edit {
                            e.set(FIELDS[i].0, &text);
                            this.map_note = None;
                            cx.notify();
                        }
                    }
                })
                .detach();
                input
            })
            .collect();
        self.editing_map = true;
        if let Some(first) = self.map_inputs.first() {
            first.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    /// Back to the dialog, the changes kept.
    pub fn close_map_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_map = false;
        self.map_inputs.clear();
        self.ds_input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub fn map_next_shape(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = &mut self.map_edit {
            e.next_shape();
            cx.notify();
        }
    }

    /// 存为我的映射.
    pub fn save_map(&mut self, cx: &mut Context<Self>) {
        let (Some(e), Some(config)) = (&mut self.map_edit, self.o.config.as_ref()) else {
            self.map_note = Some("没有配置目录，存不了".into());
            cx.notify();
            return;
        };
        self.map_note = Some(match e.save(config) {
            Ok(p) => format!("存好了：{}", p.display()),
            Err(err) => format!("{err:#}"),
        });
        cx.notify();
    }

    /// Tab, Shift+Tab: the next or the previous box.
    pub fn map_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.map_inputs.len();
        if n == 0 {
            return;
        }
        let at = self.map_inputs.iter().position(|i| i.read(cx).focus_handle(cx).is_focused(window));
        let next = match (at, forward) {
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
            (None, _) => 0,
        };
        self.map_inputs[next].update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// The field a box is for, when one has the keys.
    pub fn map_focused(&self, window: &Window, cx: &App) -> Option<&'static str> {
        let i = self.map_inputs.iter().position(|i| i.read(cx).focus_handle(cx).is_focused(window))?;
        Some(FIELDS[i].1)
    }

    /// A box of the mapping editor has the keys.
    pub fn map_typing(&self, window: &Window, cx: &App) -> bool {
        self.editing_map && self.map_inputs.iter().any(|i| i.read(cx).focus_handle(cx).is_focused(window))
    }

    /// What the rows are recognised as and what the mapping makes of them.
    pub(super) fn map_preview(&self, e: &MapEdit, lines: usize, p: Palette) -> Div {
        let t = &self.o.theme;
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_color(p.ink).child(e.status()))
            .child(div().text_color(p.muted).child(e.found_line()))
            .children(
                e.sample_lines(lines).into_iter().map(|l| {
                    div().font_family(t.mono.clone()).text_size(px(13.)).text_color(p.faint).truncate().child(l)
                }),
            )
    }

    /// The mapping editor, in place of the dialog's card.
    pub(super) fn map_editor(&self, e: &MapEdit, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let row = |label: &'static str, field: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().w(px(110.)).flex_none().text_color(p.muted).child(label))
                .child(div().flex_1().child(field))
        };
        let boxed = |input: &Entity<InputState>| {
            div()
                .h(px(34.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(p.line2)
                .bg(p.card)
                .font_family(t.mono.clone())
                .child(div().flex_1().child(Input::new(input).appearance(false)))
                .into_any_element()
        };
        let shape = button("map-shape", e.shape_name(), false, p)
            .on_click(cx.listener(|this, _, _, cx| this.map_next_shape(cx)))
            .into_any_element();
        let mut fields = div().flex().flex_col().gap(px(8.)).child(row("步骤的样子", shape));
        for ((_, label), input) in FIELDS.iter().zip(&self.map_inputs) {
            fields = fields.child(row(label, boxed(input)));
        }
        let card = div()
            .w(px(760.))
            .max_h_full()
            .p(px(28.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .rounded(px(14.))
            .bg(p.bg)
            .border_1()
            .border_color(p.line2)
            .shadow_lg()
            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(format!("改映射：{}", e.dataset)))
            .child(div().text_color(p.faint).text_size(px(13.)).child(format!(
                "列：{}（字段写列名，嵌套的用 . 连起来，比如 meta.score；空着就是不用）",
                e.columns.join("、")
            )))
            .child(fields)
            .child(self.map_preview(e, 3, p))
            .children(self.map_note.clone().map(|n| div().text_color(p.muted).child(n)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(12.))
                    .child(
                        button("map-back", "返回", false, p)
                            .on_click(cx.listener(|this, _, window, cx| this.close_map_edit(window, cx))),
                    )
                    .child(
                        button("map-save", "存为我的映射", true, p)
                            .on_click(cx.listener(|this, _, _, cx| this.save_map(cx))),
                    ),
            );
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::hsla(0., 0., 0., 0.25))
            .occlude()
            .child(card)
    }

    /// Whether the dialog's listing is done and has rows to show.
    pub fn map_ready(&self) -> bool {
        matches!(self.opening, Some(Opening::Listed { .. })) && self.map_edit.is_some()
    }
}
