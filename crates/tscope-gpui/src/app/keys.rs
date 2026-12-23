//! 设置 › 快捷键 (design/v4 b3-keys): the whole key table, a group of pages on the left, the
//! group's actions on the right. What is in it and what a key does there is the service's
//! ([`tscope_service::key_center`]), as in the terminal app; the search box (so that names can
//! be typed with an input method) and the drawing are here.

use std::rc::Rc;

use gpui_kit::base::input::InputEvent;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::key_center::{Center, CenterVm, Ctx, Out};

use super::{AppView, kbd};
use crate::theme::Palette;

impl AppView {
    /// Enter on 设置's 快捷键 row: the table, on its first group.
    pub fn open_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.key_search.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("搜动作或按键"));
            cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev
                    && let Some(c) = &mut this.key_center
                {
                    c.set_query(&input.read(cx).value());
                    this.keys_scroll.scroll_to_item(0);
                    cx.notify();
                }
            })
            .detach();
            self.key_search = Some(input);
        }
        if let Some(b) = &self.key_search {
            b.update(cx, |b, cx| b.set_value("", window, cx));
        }
        self.key_center = Some(Center::new());
        self.notice = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The search box has the keys.
    pub(super) fn keys_typing(&self, window: &Window, cx: &App) -> bool {
        self.key_search.as_ref().is_some_and(|b| b.read(cx).focus_handle(cx).is_focused(window))
    }

    /// A key in the table (as the table translates it; as pressed while it waits for a new key).
    /// False: not the table's.
    pub(super) fn center_key(&mut self, k: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(mut c) = self.key_center.take() else { return false };
        let was_search = c.typing();
        let mut km = (*self.keymap).clone();
        let config = self.o.config.clone();
        let out = c.key(k, &mut Ctx { km: &mut km, config: config.as_deref(), data: &self.o.data });
        let (row, search) = (c.row, c.typing());
        self.key_center = Some(c);
        // The box follows the stage: in it for a search, out of it after.
        if search && !was_search {
            if let Some(b) = &self.key_search {
                b.update(cx, |b, cx| b.focus(window, cx));
            }
        } else if was_search && !search {
            if self.key_center.as_ref().is_some_and(|c| c.query.is_empty())
                && let Some(b) = &self.key_search
            {
                b.update(cx, |b, cx| b.set_value("", window, cx));
            }
            window.focus(&self.focus, cx);
        }
        if k == "escape"
            && !search
            && self.key_center.as_ref().is_some_and(|c| c.query.is_empty())
            && let Some(b) = &self.key_search
        {
            b.update(cx, |b, cx| b.set_value("", window, cx));
        }
        self.keys_scroll.scroll_to_item(row);
        cx.notify();
        match out {
            Out::Used => true,
            Out::Changed => {
                self.set_keymap(km, cx);
                true
            }
            Out::Leave => {
                self.key_center = None;
                if let Some(i) = self.settings_data().section_row(5) {
                    self.cursor = i;
                }
                window.focus(&self.focus, cx);
                true
            }
            Out::Help => {
                self.help = true;
                true
            }
            Out::Unused => false,
        }
    }

    /// A key with no name here (Alt with anything, Ctrl with a key that is not a letter: the
    /// system's) pressed while the table waits for a new key: said, and it keeps waiting.
    pub(super) fn center_unnamed(&mut self, k: &Keystroke, cx: &mut Context<Self>) {
        const ALONE: [&str; 9] = ["shift", "control", "ctrl", "alt", "platform", "super", "cmd", "function", "fn"];
        if ALONE.contains(&k.key.as_str()) {
            return;
        }
        if let Some(c) = &mut self.key_center {
            c.note = Some((
                true,
                "这个组合键两端都不当快捷键（Alt 加任何键、Ctrl 加非字母键留给系统）；换一个，或 Esc 放弃".into(),
            ));
            cx.notify();
        }
    }

    /// The table changed (here or in the other app): every view keys with it now.
    pub fn set_keymap(&mut self, km: tscope_service::keymap::Keymap, cx: &mut Context<Self>) {
        self.keys_stamp = tscope_service::keymap::Keymap::stamp(self.o.config.as_deref());
        self.keymap = Rc::new(km);
        if let Some(r) = &self.reader {
            let km = self.keymap.clone();
            r.update(cx, |r, cx| {
                r.keymap = km;
                cx.notify();
            });
        }
    }

    /// `keys.json` was written since it was read (by the terminal app): read it again.
    pub(super) fn reload_keys(&mut self, cx: &mut Context<Self>) {
        let stamp = tscope_service::keymap::Keymap::stamp(self.o.config.as_deref());
        if stamp != self.keys_stamp {
            let (km, warning) = tscope_service::keymap::Keymap::load(self.o.config.as_deref());
            self.set_keymap(km, cx);
            if warning.is_some() {
                self.notice = warning;
            }
        }
    }

    pub(super) fn keys_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(c) = &self.key_center else { return div() };
        let t = &self.o.theme;
        let vm = c.vm(&self.keymap, &tscope_service::labels::codebook(&self.o.data));
        let w = window.viewport_size().width.as_f32();
        let wide = w >= 1600.0;
        let (pad_l, pad_r) = (48.0, if wide { 56.0 } else { 48.0 });
        let name_w = if wide { 300.0 } else { 220.0 };
        let search = self.key_search.clone();
        let searching_box = c.typing();
        let head = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .mb(px(26.))
            .child(
                div().flex().flex_col().child(div().text_size(px(13.)).text_color(p.faint).child("设置 ›")).child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(14.))
                        .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).child("快捷键"))
                        .child(div().text_color(p.muted).child(vm.sub.clone())),
                ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("keys-search")
                    .w(px(if wide { 380. } else { 300. }))
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .rounded(px(10.))
                    .bg(p.card)
                    .border_1()
                    .border_color(if searching_box { p.ink } else { p.line2 })
                    .children(search.map(|s| div().flex_1().min_w_0().child(Input::new(&s).appearance(false))))
                    .when(!searching_box, |d| d.child(kbd(self.keymap.hint("settings.keys.search"), p, t)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !this.key_center.as_ref().is_some_and(|c| c.typing()) {
                            this.center_key("/", window, cx);
                        }
                    })),
            );
        let groups = div().w(px(if wide { 300. } else { 250. })).flex_none().flex().flex_col().children(
            vm.groups.iter().enumerate().map(|(i, g)| {
                let on = i == vm.group && !vm.searching;
                div()
                    .id(("key-group", i))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .min_h(px(46.))
                    .mx(px(-16.))
                    .px(px(16.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .when(on, |d| {
                        d.bg(p.sel).font_weight(FontWeight::SEMIBOLD).child(
                            div().absolute().left_0().top(px(6.)).bottom(px(6.)).w(px(3.)).rounded(px(2.)).bg(p.ink),
                        )
                    })
                    .child(div().flex_1().min_w_0().truncate().child(g.name.clone()))
                    .when(g.changed > 0, |d| {
                        d.child(div().text_size(px(13.)).text_color(p.faint).child(format!("改过 {}", g.changed)))
                    })
                    .child(
                        div()
                            .w(px(26.))
                            .flex()
                            .justify_end()
                            .text_size(px(13.))
                            .text_color(p.faint)
                            .child(g.count.to_string()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(c) = &mut this.key_center {
                            c.group = i;
                            c.row = 0;
                            c.query.clear();
                            c.stage = tscope_service::key_center::Stage::Browse;
                        }
                        // The search is gone with it, box and keys.
                        if let Some(b) = &this.key_search {
                            b.update(cx, |b, cx| b.set_value("", window, cx));
                        }
                        window.focus(&this.focus, cx);
                        this.keys_scroll.scroll_to_item(0);
                        cx.notify();
                    }))
            }),
        );
        let rows = self.key_rows(&vm, name_w, p, cx);
        let right = div()
            .flex_1()
            .min_w_0()
            .max_w(px(1080.))
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(14.))
                    .mb(px(8.))
                    .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(vm.heading.clone()))
                    .child(div().text_size(px(13.)).text_color(p.faint).child(vm.heading_sub.clone())),
            )
            .child(
                div()
                    .id("keys-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.keys_scroll)
                    .flex()
                    .flex_col()
                    .px(px(18.))
                    .mx(px(-18.))
                    .children(rows),
            );
        let foot = div()
            .flex_none()
            .mx(px(pad_l))
            .h(px(52.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .items_center()
            .gap(px(22.))
            .text_size(px(13.))
            .text_color(p.muted)
            .children(vm.hints.iter().map(|(k, what)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .children(hint_keys(k).into_iter().map(|k| kbd(k, p, t)))
                    .child(what.clone())
            }))
            .child(div().flex_1())
            .child(match &vm.note {
                Some(n) => {
                    div().min_w_0().truncate().text_color(if n.bad { p.bad } else { p.ink }).child(n.text.clone())
                }
                None => div().text_color(p.faint).child("终端收不到的组合键（Ctrl+I、Ctrl+M…）按了会当场说"),
            });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .pl(px(pad_l))
                    .pr(px(pad_r))
                    .pt(px(26.))
                    .child(head)
                    .child(div().flex_1().min_h_0().flex().gap(px(64.)).child(groups).child(right)),
            )
            .child(foot)
    }

    /// The right column's rows, one child each (so the list scrolls to the cursor by index): a
    /// heading when the scope changes, the row, and under the selected row a conflict.
    fn key_rows(&self, vm: &CenterVm, name_w: f32, p: Palette, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let t = &self.o.theme;
        let chip = |k: String, strong: bool, bad: bool| {
            div()
                .flex_none()
                .min_w(px(30.))
                .h(px(30.))
                .px(px(9.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .bg(p.card)
                .border_color(if bad { p.bad } else { p.line2 })
                .when(bad, |d| d.border_2())
                .when(!bad, |d| d.border_1())
                .font_family(t.mono.clone())
                .text_size(px(14.))
                .text_color(if bad {
                    p.bad
                } else if strong {
                    p.ink
                } else {
                    p.muted
                })
                .child(k)
        };
        let mut out = Vec::new();
        let mut last_sub = String::new();
        for (i, r) in vm.rows.iter().enumerate() {
            let sel = i == vm.row;
            let sub = if vm.searching {
                format!("{}{}", r.group, if r.sub.is_empty() { String::new() } else { format!(" · {}", r.sub) })
            } else {
                r.sub.clone()
            };
            let heading = (sub != last_sub && !sub.is_empty()).then(|| sub.clone());
            last_sub = sub;
            let keys = match (sel, vm.stage) {
                (true, "capture") => div().flex().items_center().child(
                    div()
                        .h(px(34.))
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .rounded(px(8.))
                        .border_2()
                        .border_color(p.ink)
                        .bg(p.card)
                        .child(div().w(px(2.)).h(px(18.)).bg(p.ink))
                        .child("按新键…"),
                ),
                (true, "conflict") => div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(chip(vm.old.clone().unwrap_or_default(), false, false))
                    .child(div().text_color(p.faint).child("→"))
                    .child(chip(vm.pressed.clone().unwrap_or_default(), true, true)),
                _ => div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .children(r.keys.iter().map(|k| chip(k.clone(), true, false))),
            };
            let right = match (sel, vm.stage) {
                (true, "capture") => Some((false, "Esc 放弃".to_string())),
                (true, "conflict") => Some((false, "Enter 对换　Esc 放弃".to_string())),
                _ if r.fixed => Some((true, "固定".to_string())),
                _ if r.changed => Some((true, format!("改过 · {}", r.was))),
                (true, _) => Some((
                    false,
                    format!(
                        "{} 改　{} 恢复默认",
                        self.keymap.hint("settings.keys.edit"),
                        self.keymap.hint("settings.keys.reset")
                    ),
                )),
                _ => None,
            };
            let line = div()
                .relative()
                .flex()
                .items_center()
                .gap(px(20.))
                .min_h(px(52.))
                .px(px(18.))
                .mx(px(-18.))
                .rounded(px(9.))
                .when(sel, |d| {
                    d.bg(p.sel)
                        .child(div().absolute().left_0().top(px(6.)).bottom(px(6.)).w(px(3.)).rounded(px(2.)).bg(p.ink))
                })
                .child(
                    div()
                        .w(px(name_w))
                        .flex_none()
                        .truncate()
                        .when(sel, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .when(r.fixed, |d| d.text_color(p.muted))
                        .child(r.name.clone()),
                )
                .child(div().flex_1().min_w_0().child(keys))
                .children(right.map(|(faint, s)| {
                    div().flex_none().text_size(px(13.)).text_color(if faint { p.faint } else { p.muted }).child(s)
                }));
            let conflict = (sel && vm.stage == "conflict").then(|| {
                div()
                    .ml(px(name_w + 20.))
                    .mt(px(6.))
                    .mb(px(10.))
                    .flex()
                    .flex_col()
                    .line_height(relative(1.7))
                    .child(div().text_color(p.bad).child(vm.conflict.clone().unwrap_or_default()))
                    .child(
                        div().text_size(px(13.)).text_color(p.muted).child(vm.conflict_sub.clone().unwrap_or_default()),
                    )
            });
            out.push(
                div()
                    .id(("key-row", i))
                    .flex()
                    .flex_col()
                    .cursor_pointer()
                    .children(
                        heading.map(|h| div().mt(px(18.)).mb(px(4.)).text_size(px(13.)).text_color(p.faint).child(h)),
                    )
                    .child(line)
                    .children(conflict)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let open = this
                            .key_center
                            .as_ref()
                            .is_some_and(|c| c.row == i && c.stage == tscope_service::key_center::Stage::Browse);
                        if let Some(c) = &mut this.key_center
                            && !c.raw()
                        {
                            c.row = i;
                        }
                        // A second click on the selected row: change its key.
                        if open {
                            this.center_key("enter", window, cx);
                        }
                        cx.notify();
                    })),
            );
        }
        out
    }
}

/// A hint's keys ("j/k", "/", "") one chip each.
fn hint_keys(k: &str) -> Vec<String> {
    match k {
        "" => vec![],
        "/" => vec!["/".into()],
        _ => k.split('/').filter(|k| !k.is_empty()).map(str::to_string).collect(),
    }
}
