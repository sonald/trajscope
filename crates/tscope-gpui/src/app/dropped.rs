//! 拖入任意文件 (06 M6-10): a file or folder dropped on the window opens by what is in it, as
//! `Shell::open_dropped` does in the terminal: a session (or JSON nothing recognises, its records
//! shown as they are) in the reader; rows of a dataset imported, then their task table; a folder
//! of sessions added and indexed; anything else said why not.

use std::path::Path;

use gpui_kit::*;
use tscope_service::nav::Page;
use tscope_service::sniff::{self, Kind};

use super::AppView;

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
        if self.export.is_some() || self.tql_ask.is_some() || self.opening.is_some() || self.importing.is_some() {
            let why =
                if self.importing.is_some() { "上一个拖进来的还没导入好" } else { "先关掉上面的框" };
            self.notice = Some(format!("没有打开 {}：{why}", path.display()));
            cx.notify();
            return Kind::No(why.into());
        }
        let kind = sniff::sniff(path, self.o.config.as_deref());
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
                    Err(e) => v.notice = Some(format!("导入不了 {name}：{e:#}")),
                }
                v.importing = None;
                cx.notify();
            });
        }));
        cx.notify();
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
