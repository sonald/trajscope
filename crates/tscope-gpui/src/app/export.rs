//! 导出 (05 M6-2): the service's [`Sheet`] over the session list, the task table or the review
//! queue (Ctrl+E). What, how many, which format, where, and that it is redacted; nothing is
//! written before Enter, and the writing runs off the window's thread.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::export::{Sheet, SheetStage};

use super::{AppView, Screen, button, now_ms};
use crate::theme::Palette;

impl AppView {
    /// The sheet for what this page lists; why not, on the notice line.
    pub fn open_export(&mut self, cx: &mut Context<Self>) {
        let (data, now, tz) = (self.o.data.clone(), now_ms(), self.o.tz_offset_min);
        if self.export_running == 0 {
            self.export_work.clear();
        }
        let Some(dir) = self.export_dir.clone().or_else(tscope_service::export::export_dir) else {
            self.notice = Some("没有放导出文件的目录（设 TSCOPE_EXPORT_DIR）".into());
            cx.notify();
            return;
        };
        let sheet = match self.screen {
            Screen::Sessions => {
                let search = self.found_for.clone();
                let paths: Vec<String> = if search.trim().is_empty() {
                    self.all.iter().map(|r| r.path.clone()).collect()
                } else {
                    self.found.iter().map(|s| s.session.path.clone()).collect()
                };
                Sheet::for_sessions(&data, &dir, &paths, &search, now, tz)
            }
            Screen::Tasks => match &self.task_table {
                Some(t) => Sheet::for_tasks(&data, &dir, t, self.task_tab.text(), now, tz),
                None => Err("题目表还没出来".into()),
            },
            Screen::Review => match &self.review {
                Some(r) => Sheet::for_review(&data, &dir, r, now, tz),
                None => Err("审查队列还没出来".into()),
            },
            Screen::Reader => match &self.reader {
                Some(r) => {
                    let path = std::path::PathBuf::from(&r.read(cx).nav.traj.path);
                    Ok(Sheet::for_reader(&data, &dir, &path, now, tz))
                }
                None => return,
            },
            _ => return,
        };
        match sheet {
            Ok(s) => {
                self.export = Some(s);
                self.notice = None;
                self.pump_export(cx);
            }
            Err(e) => self.notice = Some(e),
        }
        cx.notify();
    }

    /// A key while the sheet shows: it has them all.
    pub(super) fn export_key(&mut self, k: &str, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.export
            && !s.key(k)
        {
            self.export = None;
        }
        self.pump_export(cx);
        cx.notify();
    }

    fn pump_export(&mut self, cx: &mut Context<Self>) {
        while let Some(w) = self.export.as_mut().and_then(Sheet::take_work) {
            let work = cx.background_spawn(async move { w.run() });
            self.export_running += 1;
            self.export_work.push(cx.spawn(async move |this, cx| {
                let d = work.await;
                let _ = this.update(cx, |v, cx| {
                    v.export_running -= 1;
                    if let Some(s) = &mut v.export {
                        s.work_done(d);
                    }
                    cx.notify();
                });
            }));
        }
    }

    /// A count or a write still going.
    pub fn is_exporting(&self) -> bool {
        self.export_running > 0
    }

    /// The sheet over the page (design/v4 B1 导出): what, which format, how big, where, and
    /// that it is redacted; the keys on the buttons, from the key table.
    pub(super) fn export_sheet(&self, s: &Sheet, p: Palette, cx: &mut Context<Self>) -> Div {
        let vm = s.vm();
        let t = &self.o.theme;
        let key = |action: &str| {
            let k = tscope_service::keymap::label(self.keymap.keys(action).first().map_or("", |k| k.as_str()));
            div()
                .flex_none()
                .px(px(5.))
                .rounded(px(5.))
                .border_1()
                .border_color(p.line2)
                .font_family(t.mono.clone())
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(p.muted)
                .child(k)
        };
        let row = |label: &'static str, value: Div| {
            div()
                .flex()
                .items_center()
                .min_h(px(32.))
                .gap(px(16.))
                .child(div().w(px(48.)).flex_none().text_color(p.muted).child(label))
                .child(value.flex_1().min_w_0())
        };
        let formats = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .children(vm.formats.iter().map(|(name, on)| {
                // "TSM JSONL" reads as TSM beside the others.
                let short = name.split_whitespace().next().unwrap_or(name).replace("-Format", "");
                div()
                    .px(px(10.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .rounded(px(13.))
                    .text_size(px(13.))
                    .when(*on, |d| d.bg(p.ink).text_color(p.bg).font_weight(FontWeight::MEDIUM))
                    .when(!*on, |d| d.bg(p.sel).text_color(p.muted))
                    .child(short)
            }))
            .child(div().w(px(4.)))
            .child(key("export.next_format"))
            .child(div().text_size(px(13.)).text_color(p.faint).child("换"));
        let plan = s.stage == SheetStage::Plan;
        let result = (!vm.result.is_empty()).then(|| {
            div()
                .text_color(if s.stage == SheetStage::Failed { p.bad } else { p.ink })
                .whitespace_normal()
                .child(vm.result.clone())
        });
        let close = if plan { "export.close" } else { "export.done.close" };
        let mut buttons = div().flex().justify_end().items_center().gap(px(16.)).child(
            div()
                .id("export-cancel")
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_color(p.muted)
                .on_click(cx.listener(|this, _, _, cx| this.export_key("escape", cx)))
                .child(if plan { "取消" } else { "关掉" })
                .child(key(close)),
        );
        if plan {
            buttons = buttons.child(
                button("export-go", format!("导出 {}", tscope_service::keymap::label("enter")), true, p)
                    .on_click(cx.listener(|this, _, _, cx| this.export_key("enter", cx))),
            );
        }
        // "这一条轨迹（big.jsonl）" → 导出这一条轨迹.
        let what = vm.what.split('（').next().unwrap_or(&vm.what).to_string();
        let redacted = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(gpui_kit::component::Icon::new(gpui_kit::component::IconName::Check).size(px(14.)))
                    .child("去掉密钥和本机路径"),
            )
            .when(!vm.changes.is_empty(), |d| {
                d.child(div().text_size(px(13.)).text_color(p.faint).whitespace_normal().child(vm.changes.clone()))
            });
        let card = div()
            .w(px(560.))
            .px(px(28.))
            .py(px(24.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(12.))
            .bg(p.bg)
            .border_1()
            .border_color(p.line2)
            .shadow_lg()
            .child(div().pb(px(6.)).text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(match s.stage {
                SheetStage::Done => "导出好了".to_string(),
                SheetStage::Writing => "正在导出……".to_string(),
                _ => format!("导出{what}"),
            }))
            .child(row("格式", formats))
            .child(row("大小", div().child(vm.size.clone())))
            .child(row("写到", div().truncate().font_family(t.mono.clone()).text_size(px(13.)).child(vm.to.clone())))
            .child(row("脱敏", redacted))
            .children(result)
            .child(div().pt(px(8.)).child(buttons));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::hsla(0., 0., 0., 0.25))
            // The page under it takes no clicks while it shows.
            .occlude()
            .child(card)
    }
}
