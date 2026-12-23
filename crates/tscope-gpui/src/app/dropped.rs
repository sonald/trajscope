//! 拖入任意文件 (06 M6-10): a file or folder dropped on the window opens by what is in it, as
//! `Shell::open_dropped` does in the terminal: a session (or JSON nothing recognises, its records
//! shown as they are) in the reader; rows of a dataset imported, then their task table; a folder
//! of sessions added and indexed; anything else said why not.

use std::path::Path;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::nav::Page;
use tscope_service::sniff::{self, Kind};

use super::AppView;
use crate::theme::Palette;

impl AppView {
    pub(crate) fn drop_target(&self, el: Div, cx: &mut Context<Self>) -> Div {
        crate::drop::drop_target(el, cx, |v| &mut v.dragged, Self::on_paths_dropped)
    }

    /// Paths dropped on the window: the first is opened (a drop of many is not a dataset).
    pub fn on_paths_dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = paths.paths().first() {
            self.open_dropped(&p.clone(), window, cx);
        }
    }

    /// Open what was dropped by what it is; what it was taken for is returned.
    pub fn open_dropped(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> Kind {
        // Over a box (export, 用一句话问, the Hub dialog) nothing opens underneath it.
        if self.export.is_some() || self.tql_ask.is_some() || self.hub.is_some() || self.importing.is_some() {
            let why =
                if self.importing.is_some() { "上一个拖进来的还没导入好" } else { "先关掉上面的框" };
            self.notice = Some(format!("没有打开 {}：{why}", path.display()));
            cx.notify();
            return Kind::No(why.into());
        }
        let kind = sniff::sniff(path, self.o.config.as_deref());
        self.show_drop_note(sniff::drop_note(path, &kind), cx);
        match &kind {
            Kind::Session(_) => self.open_session(path, window, cx),
            Kind::Unknown(_) => {
                self.open_session(path, window, cx);
                if let Some(r) = self.reader.clone() {
                    let note = format!("{}：每条记录照原样显示", kind.label());
                    r.update(cx, |r, cx| {
                        r.show_page(Page::Convo, cx);
                        r.say(note, cx);
                    });
                }
            }
            Kind::No(_) => {
                self.notice = Some(format!("{}：{}", path.display(), kind.label()));
                cx.notify();
            }
            Kind::Folder(harness) => {
                // The home page shows the folder being indexed.
                self.add_source_as(path, Some(*harness), window, cx);
                self.enter_home(window, cx);
            }
            Kind::Rows { preset } => self.import_dropped(path, preset, &kind, window, cx),
        }
        kind
    }

    fn import_dropped(&mut self, path: &Path, preset: &str, kind: &Kind, window: &mut Window, cx: &mut Context<Self>) {
        let files = if path.is_dir() {
            tscope_service::datasets::files_in(path).unwrap_or_default()
        } else {
            vec![path.to_path_buf()]
        };
        let Some(mapping) =
            tscope_service::datasets::presets(self.o.config.as_deref()).into_iter().find(|m| m.name == preset)
        else {
            self.notice = Some(format!("没有叫 {preset} 的映射"));
            cx.notify();
            return;
        };
        let name = sniff::dropped_name(&self.o.data, path);
        self.enter_datasets(window, cx);
        self.notice = Some(format!("正在导入 {name}（{}）…", kind.label()));
        let (data, asked) = (self.o.data.clone(), name.clone());
        let work = cx.background_spawn(async move {
            tscope_service::datasets::import_mapped(&data, &files, Some(mapping), Some(&asked), &[])
        });
        self.importing = Some(cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |v, window, cx| {
                match result {
                    Ok(_) => {
                        v.notice = Some(format!("{name} 导入好了，正在建索引…"));
                        if let Some(mut n) = v.drop_note.clone() {
                            n.status = "导入好了，正在建索引".into();
                            v.show_drop_note(n, cx);
                        }
                        v.open_when_indexed = Some(name.clone());
                        let source = tscope_service::datasets::source(&v.o.data);
                        if v.job.state().sources.iter().any(|s| s.source.root == source.root) {
                            v.job.again();
                        } else {
                            v.job.add(source);
                        }
                        v.job_state = v.job.state();
                        v.watch_job(window, cx);
                    }
                    Err(e) => {
                        v.notice = Some(format!("导入不了 {name}：{e:#}"));
                        if let Some(mut n) = v.drop_note.clone() {
                            n.status = "导入不了".into();
                            v.show_drop_note(n, cx);
                        }
                    }
                }
                v.importing = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The notice for a few seconds; a newer one replaces it (and its timer).
    fn show_drop_note(&mut self, note: sniff::DropNote, cx: &mut Context<Self>) {
        self.drop_note = Some(note);
        self.drop_note_job = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(6)).await;
            let _ = this.update(cx, |v, cx| {
                // An import still going keeps its notice until it is done.
                if v.importing.is_none() {
                    v.drop_note = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// The notice at the bottom (design/v4 b3-dialogs 拖进来的东西): what kind, which file and
    /// what it is, what happens now.
    pub(super) fn drop_toast(&self, n: &sniff::DropNote, p: Palette) -> Div {
        let bad = n.kind == "打不开";
        div().absolute().left_0().right_0().bottom(px(56.)).flex().justify_center().child(
            div()
                .w(px(760.))
                .h(px(52.))
                .px(px(20.))
                .flex()
                .items_center()
                .gap(px(20.))
                .rounded(px(10.))
                .bg(p.bg)
                .border_1()
                .border_color(p.line2)
                .shadow_lg()
                .child(div().flex_none().w(px(84.)).font_weight(FontWeight::SEMIBOLD).child(n.kind.clone()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .text_color(p.muted)
                        .child(format!("{} · {}", n.name, n.about)),
                )
                .when(!n.status.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(px(14.))
                            .text_color(if bad { p.bad } else { p.ink })
                            .child(n.status.clone()),
                    )
                }),
        )
    }

    /// Whether a dropped dataset is still being imported (tests wait for it).
    pub fn is_importing(&self) -> bool {
        self.importing.is_some()
    }

    /// Whether the index is still being built (tests wait for it).
    pub fn is_indexing(&self) -> bool {
        !self.job_state.finished || self.open_when_indexed.is_some()
    }
}
