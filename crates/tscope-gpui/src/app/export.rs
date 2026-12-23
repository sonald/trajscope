//! 导出 (05 M6-2): the service's [`Sheet`] over the session list, the task table or the review
//! queue (Ctrl+E). What, how many, which format, where, and that it is redacted; nothing is
//! written before Enter, and the writing runs off the window's thread.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::export::{Sheet, SheetStage};

use super::{AppView, Screen, now_ms};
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

    /// The sheet over the page (design/v4 b3-dialogs 从列表导出): the formats as buttons (Tab
    /// changes), what goes out, where it is written, that it is redacted; nothing before Enter.
    pub(super) fn export_sheet(&self, s: &Sheet, p: Palette, cx: &mut Context<Self>) -> Div {
        use super::dialogs::{buttons, card, main_button, modal, word_button};
        let vm = s.vm();
        let t = &self.o.theme;
        let key =
            |action: &str| tscope_service::keymap::label(self.keymap.keys(action).first().map_or("", |k| k.as_str()));
        let row = |label: &'static str, value: Div| {
            div()
                .flex()
                .items_start()
                .min_h(px(28.))
                .gap(px(16.))
                .child(div().w(px(64.)).flex_none().text_size(px(14.)).text_color(p.muted).child(label))
                .child(value.flex_1().min_w_0())
        };
        let formats = div().flex().items_center().gap(px(8.)).children(vm.formats.iter().map(|(name, on)| {
            // "TSM JSONL" reads as TSM beside the others.
            let short = name.split_whitespace().next().unwrap_or(name).replace("-Format", "");
            div()
                .px(px(14.))
                .h(px(34.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .border_1()
                .text_size(px(14.))
                .when(*on, |d| d.bg(p.ink).border_color(p.ink).text_color(p.bg).font_weight(FontWeight::MEDIUM))
                .when(!*on, |d| d.border_color(p.line2).text_color(p.ink))
                .child(short)
        }));
        let plan = s.stage == SheetStage::Plan;
        let result = (!vm.result.is_empty()).then(|| {
            div()
                .text_color(if s.stage == SheetStage::Failed { p.bad } else { p.ink })
                .whitespace_normal()
                .child(vm.result.clone())
        });
        let title = match s.stage {
            SheetStage::Done => "导出好了".to_string(),
            SheetStage::Writing => "正在导出……".to_string(),
            SheetStage::Failed => "没导出来".to_string(),
            _ => "导出".to_string(),
        };
        let redacted = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().text_size(px(14.)).child("打开 · 去掉密钥、邮箱和本机路径里的用户名"))
            .when(!vm.changes.is_empty(), |d| {
                d.child(div().text_size(px(13.)).text_color(p.faint).whitespace_normal().child(vm.changes.clone()))
            });
        let mut b = buttons();
        if plan {
            b = b
                .child(
                    main_button("export-go", "导出", &key("export.go"), p)
                        .on_click(cx.listener(|this, _, _, cx| this.export_key("enter", cx))),
                )
                .child(
                    word_button("export-cancel", "关掉", &key("export.close"), p, t)
                        .on_click(cx.listener(|this, _, _, cx| this.export_key("escape", cx))),
                )
                .child(
                    word_button("export-format", "换格式", &key("export.next_format"), p, t)
                        .on_click(cx.listener(|this, _, _, cx| this.export_key("tab", cx))),
                );
        } else if s.stage != SheetStage::Writing {
            b = b.child(
                main_button("export-cancel", "关掉", &key("export.done.close"), p)
                    .on_click(cx.listener(|this, _, _, cx| this.export_key("escape", cx))),
            );
        }
        let c = card(760., title, p)
            .when(plan, |d| d.child(formats))
            .child(row("导出什么", div().text_size(px(14.)).whitespace_normal().child(vm.what.clone())))
            .child(row("多大", div().text_size(px(14.)).child(vm.size.clone())))
            .child(row("写到", div().truncate().font_family(t.mono.clone()).text_size(px(13.)).child(vm.to.clone())))
            .child(row("脱敏", redacted))
            .children(result)
            .child(b);
        modal(c)
    }
}
