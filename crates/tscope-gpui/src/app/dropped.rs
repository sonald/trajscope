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
    /// The whole window takes dropped files. Not with `on_drop`: gpui asks whether the element
    /// is hovered, and after a key press (the app is driven by keys) nothing is, until the mouse
    /// moves; a file dragged in moves no mouse, so the drop would be lost. Instead the paths are
    /// kept while they are dragged over, and taken when let go, while the drag is still on (a
    /// drag that left the window is over, and its paths are not opened by a later click).
    pub(crate) fn drop_target(&self, el: Div, cx: &mut Context<Self>) -> Div {
        let me = cx.entity().downgrade();
        el.on_drag_move(cx.listener(|this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
            this.dragged = Some(ev.drag(cx).clone());
        }))
        .child(
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let me = me.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || !cx.has_active_drag() {
                            return;
                        }
                        let _ = me.update(cx, |this, cx| {
                            if let Some(paths) = this.dragged.take() {
                                cx.stop_active_drag(window);
                                cx.stop_propagation();
                                this.on_paths_dropped(&paths, window, cx);
                            }
                        });
                    });
                },
            )
            .absolute()
            .size_0(),
        )
    }

    /// Paths dropped on the window: the first is opened (a drop of many is not a dataset).
    pub fn on_paths_dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = paths.paths().first() {
            self.open_dropped(&p.clone(), window, cx);
        }
    }

    /// Open what was dropped by what it is; what it was taken for is returned.
    pub fn open_dropped(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> Kind {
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
            Kind::Folder(_) => {
                // The home page shows the folder being indexed.
                self.add_source(path, window, cx);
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
        let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("dataset");
        let name = file.split('.').next().filter(|s| !s.is_empty()).unwrap_or("dataset").to_string();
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
