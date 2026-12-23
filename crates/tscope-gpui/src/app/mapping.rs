//! 打开 HuggingFace 数据集 and 改映射 (06 M6-8; design/v4 b3-dialog-data): the box is the core's
//! [`HubOpen`], the same one the terminal shows. Typing the name, looked at (what the rows are
//! read as, the files, the first 3 rows, before anything is downloaded), downloading (a bar a
//! file; Enter puts it in the background, Esc stops it), broken off (Enter tries what is left),
//! and 改映射 (a row per item on the left, row 1 read with them on the right). The network work
//! runs off the main thread; a download put in the background keeps going after the box closes.
//! The desktop indexes what was imported itself (its job), then shows the tasks.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::Value;
use tscope_service::hub_open::{Done, HubDone, HubOpen, KeyOut, Stage};

use super::{AppView, POLL, kbd};
use crate::theme::Palette;

impl AppView {
    /// Ask a fake Hub instead of the real one (tests).
    pub fn set_hub(&mut self, endpoint: &str) {
        self.hub_endpoint = Some(endpoint.to_string());
        if let Some(h) = &mut self.hub {
            h.endpoint = Some(endpoint.to_string());
        }
    }

    fn new_hub(&self) -> HubOpen {
        let mut h = HubOpen::new(self.o.data.clone(), self.o.config.clone(), self.hub_endpoint.clone());
        h.home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        // The window indexes with its own job (and shows the progress on the home page).
        h.index = false;
        h
    }

    /// Open the 打开 HuggingFace 数据集 dialog.
    pub fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_hub(self.new_hub(), window, cx);
    }

    /// Open the box on `h` (a name typed, or 改映射 for an imported dataset).
    pub(super) fn open_hub(&mut self, h: HubOpen, window: &mut Window, cx: &mut Context<Self>) {
        self.hub = Some(h);
        self.hub_indexing = false;
        self.ds_input.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        window.focus(&self.focus, cx);
        self.hub_focus(window, cx);
        cx.notify();
    }

    /// Close the box (a download going on is stopped, what is done kept).
    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hub.as_ref().is_some_and(|h| h.stage == Stage::Getting) {
            self.hub_key("escape", window, cx);
        }
        self.hub = None;
        self.hub_indexing = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// `m` on the 数据集 page: 改映射 for the chosen dataset (`h`, from its own files); Enter
    /// imports them again.
    pub(super) fn map_local(&mut self, mut h: HubOpen, window: &mut Window, cx: &mut Context<Self>) {
        h.home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        h.index = false;
        self.open_hub(h, window, cx);
    }

    /// A key while the box shows: it has them all.
    pub fn hub_key(&mut self, k: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = &mut self.hub else { return };
        if self.hub_indexing {
            // Downloaded and imported; the index is being made. Esc leaves it to finish.
            if k == "escape" {
                self.hub = None;
                self.hub_indexing = false;
                self.open_when_indexed = None;
            }
        } else {
            match h.key(k) {
                KeyOut::Close => self.hub = None,
                KeyOut::Background => {
                    self.notice = Some(format!("{} 在后台下载，下好了会说一声", h.name));
                    self.hub = None;
                }
                KeyOut::Used | KeyOut::Unused => {}
            }
        }
        self.pump_hub(window, cx);
        self.hub_focus(window, cx);
        cx.notify();
    }

    /// The text box has the keys: the name being typed, or the row being written.
    pub fn hub_typing(&self, window: &Window, cx: &App) -> bool {
        self.hub.is_some() && self.ds_input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// The box's text changed: the name, or the row being written.
    pub(super) fn hub_text(&mut self, cx: &mut Context<Self>) {
        let v = self.ds_input.read(cx).value().to_string();
        let Some(h) = &mut self.hub else { return };
        if h.typing.is_some() {
            h.typing = Some(v);
        } else if matches!(h.stage, Stage::Typing | Stage::Failed) {
            h.name = v.trim().to_string();
        }
        cx.notify();
    }

    /// While a name or a row is being written the text box has the keys; else the window does.
    fn hub_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let want = match &self.hub {
            Some(h) if h.typing.is_some() => h.typing.clone(),
            Some(h) if matches!(h.stage, Stage::Typing | Stage::Failed) && !self.hub_indexing => Some(h.name.clone()),
            _ => None,
        };
        let focused = self.ds_input.read(cx).focus_handle(cx).is_focused(window);
        match want {
            Some(v) if !focused => self.ds_input.update(cx, |s, cx| {
                s.set_value(v, window, cx);
                s.focus(window, cx);
            }),
            None if focused => window.focus(&self.focus, cx),
            _ => {}
        }
    }

    /// Start what the box asked for, off the main thread.
    fn pump_hub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.hub.as_mut().and_then(HubOpen::take_work) else { return };
        let work = cx.background_spawn(async move { w.run() });
        // Not held: a download put in the background keeps going after the box closes.
        cx.spawn_in(window, async move |this, cx| {
            let d = work.await;
            let _ = this.update_in(cx, |v, window, cx| v.hub_done(d, window, cx));
        })
        .detach();
        if self.hub.as_ref().is_some_and(|h| h.stage == Stage::Getting) {
            // The bars move while it lasts.
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(POLL).await;
                    let going = this.update(cx, |v, cx| {
                        let on = v.hub.as_ref().is_some_and(|h| h.stage == Stage::Getting) && !v.hub_indexing;
                        cx.notify();
                        on
                    });
                    if !matches!(going, Ok(true)) {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    /// What the work came back with. Imported: index it (the window's job), then its tasks.
    fn hub_done(&mut self, d: HubDone, window: &mut Window, cx: &mut Context<Self>) {
        let imported = matches!(d.what, Done::Got(Ok(())));
        if !self.hub.as_ref().is_some_and(|h| h.owns(&d)) {
            // Closed, or put in the background: said in the notice; imported is indexed all the same.
            if let Some(n) = HubOpen::orphan(&d) {
                self.notice = Some(n);
            }
            if imported {
                self.index_imported(&d.name, false, window, cx);
            }
        } else if let Some(name) = self.hub.as_mut().and_then(|h| h.work_done(d)) {
            self.hub_indexing = true;
            self.index_imported(&name, true, window, cx);
        }
        self.pump_hub(window, cx);
        self.hub_focus(window, cx);
        cx.notify();
    }

    /// Imported `name`: index the datasets folder again; then show its tasks if `open`.
    fn index_imported(&mut self, name: &str, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open {
            self.open_when_indexed = Some(name.to_string());
        }
        let source = tscope_service::datasets::source(&self.o.data);
        if self.job.state().sources.iter().any(|s| s.source.root == source.root) {
            self.job.again();
        } else {
            self.job.add(source);
        }
        self.job_state = self.job.state();
        self.watch_job(window, cx);
    }

    /// Indexed, but the dataset is not in it: the box says so.
    pub(super) fn hub_not_indexed(&mut self) {
        self.hub_indexing = false;
        if let Some(h) = &mut self.hub {
            h.stage = Stage::Failed;
            h.note = Some("导入了，但索引里没有找到它".into());
        }
    }

    /// The box over the page.
    pub(super) fn hub_dialog(&self, h: &HubOpen, p: Palette, cx: &mut Context<Self>) -> Div {
        let v = h.vm(&self.keymap);
        let k = |name: &str| v["keys"][name].as_str().unwrap_or("").to_string();
        let mapping = h.stage == Stage::Mapping;
        let width = match h.stage {
            Stage::Mapping => 1200.,
            Stage::Listed => 900.,
            Stage::Getting if !self.hub_indexing => 700.,
            _ => 640.,
        };
        let card = div()
            .w(px(width))
            .max_w(relative(0.94))
            .px(px(28.))
            .pt(px(24.))
            .pb(px(24.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .rounded(px(14.))
            .bg(p.bg)
            .border_1()
            .border_color(p.line2)
            .shadow_lg();
        let card = if mapping {
            card.child(self.map_body(&v, p, cx)).child(self.map_foot(&v, &k, p, cx))
        } else {
            let card = card
                .child(div().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child("打开 HuggingFace 数据集"))
                .child(self.hub_name(h, p));
            match h.stage {
                Stage::Getting if self.hub_indexing => card
                    .child(div().text_color(p.muted).child("下载好了，正在导入和建索引……"))
                    .child(foot(vec![], None, p, cx, &self.o.theme, vec![("hub-close", "关掉", k("stop"), "escape")])),
                Stage::Listing => card
                    .child(div().text_color(p.muted).child("正在问 Hub 这个数据集有哪些文件，读前几行……"))
                    .child(foot(vec![], None, p, cx, &self.o.theme, vec![("hub-close", "取消", k("close"), "escape")])),
                Stage::Typing | Stage::Failed => card
                    .children(v["note"].as_str().map(|n| {
                        div()
                            .text_size(px(14.))
                            .text_color(if h.stage == Stage::Failed { p.bad } else { p.muted })
                            .child(n.to_string())
                    }))
                    .child(foot(
                        vec![("hub-look", "查看".into(), k("look"), "enter")],
                        None,
                        p,
                        cx,
                        &self.o.theme,
                        vec![("hub-close", "取消", k("close"), "escape")],
                    )),
                Stage::Listed => card.child(self.listed_body(&v, p)).child(foot(
                    vec![("hub-go", v["go"].as_str().unwrap_or("").to_string(), k("go"), "enter")],
                    v["foot"].as_str().map(str::to_string),
                    p,
                    cx,
                    &self.o.theme,
                    vec![("hub-map", "改映射", k("mapping"), "m"), ("hub-close", "取消", k("close"), "escape")],
                )),
                Stage::Getting => card.child(self.getting_body(&v, p)).child(
                    foot(
                        if h.local.is_some() {
                            vec![]
                        } else {
                            vec![("hub-bg", "放到后台".into(), k("background"), "enter")]
                        },
                        None,
                        p,
                        cx,
                        &self.o.theme,
                        vec![("hub-stop", if h.local.is_some() { "关掉" } else { "停下" }, k("stop"), "escape")],
                    )
                    .when(h.local.is_none(), |d| {
                        d.child(div().text_size(px(13.)).text_color(p.muted).child("（下好的留着，下次接着下）"))
                    }),
                ),
                Stage::Unfinished => card
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_color(p.bad)
                                    .child(v["unfinished"]["line"].as_str().unwrap_or("").to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(p.muted)
                                    .child(v["unfinished"]["sub"].as_str().unwrap_or("").to_string()),
                            ),
                    )
                    .child(foot(
                        vec![("hub-again", "再试一次".into(), k("again"), "enter")],
                        None,
                        p,
                        cx,
                        &self.o.theme,
                        vec![("hub-close", "关掉", k("close"), "escape")],
                    )),
                Stage::Mapping => card,
            }
        };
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

    /// The name: a box while it can be changed, else the name as text.
    fn hub_name(&self, h: &HubOpen, p: Palette) -> Div {
        let t = &self.o.theme;
        let typing = matches!(h.stage, Stage::Typing | Stage::Failed) && !self.hub_indexing;
        if !matches!(h.stage, Stage::Typing | Stage::Failed | Stage::Listing | Stage::Listed) || self.hub_indexing {
            return div().font_family(t.mono.clone()).text_size(px(15.)).child(h.name.clone());
        }
        let field = div()
            .h(px(42.))
            .px(px(14.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .border_1()
            .border_color(if typing { p.ink } else { p.line2 })
            .bg(p.card)
            .font_family(t.mono.clone())
            .text_size(px(15.));
        if typing {
            field.child(div().flex_1().child(Input::new(&self.ds_input).appearance(false)))
        } else {
            field.child(h.name.clone())
        }
    }

    /// Looked at: what the rows are read as and the files; the first 3 rows as read.
    fn listed_body(&self, v: &Value, p: Palette) -> Div {
        let t = &self.o.theme;
        let mono = t.mono.clone();
        let small = |s: &str, c: Hsla| div().text_size(px(13.)).text_color(c).child(s.to_string());
        let format = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(v["title"].as_str().map(|s| div().font_weight(FontWeight::SEMIBOLD).child(s.to_string())))
            .children(v["sub"].as_str().map(|s| small(s, p.muted).mb(px(4.))))
            .children(arr(&v["format"]).iter().map(|f| {
                div()
                    .flex()
                    .items_baseline()
                    .h(px(28.))
                    .child(div().w(px(94.)).flex_none().text_size(px(13.)).text_color(p.muted).child(s(&f["what"])))
                    .child(div().font_family(mono.clone()).text_size(px(14.)).child(s(&f["column"])))
                    .child(div().ml(px(12.)).text_size(px(13.)).text_color(p.muted).child(s(&f["note"])))
            }));
        let files = div().w(px(250.)).flex_none().flex().flex_col().gap(px(4.)).when(v["files"].is_object(), |d| {
            d.child(div().font_weight(FontWeight::SEMIBOLD).child("文件")).children(
                ["line", "here", "to", "free"]
                    .iter()
                    .filter_map(|key| v["files"][key].as_str())
                    .map(|l| small(l, p.muted)),
            )
        });
        let most = v["most"].as_f64().unwrap_or(0.).max(1.);
        let reads = arr(&v["reads"]);
        let first = div().flex().flex_col().when(!reads.is_empty(), |d| {
            d.child(div().font_weight(FontWeight::SEMIBOLD).mb(px(6.)).child("前 3 行读出来是这样")).children(
                reads.iter().map(|r| {
                    let failed = r["passed"] == Value::Bool(false);
                    let bar = (160. * r["steps"].as_f64().unwrap_or(0.) / most).max(6.) as f32;
                    div()
                        .flex()
                        .items_center()
                        .h(px(34.))
                        .child(
                            div()
                                .w(px(240.))
                                .flex_none()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .font_family(mono.clone())
                                .text_size(px(14.))
                                .child(s(&r["task"])),
                        )
                        .child(div().w(px(176.)).flex_none().child(div().w(px(bar)).h(px(4.)).rounded(px(2.)).bg(
                            match r["passed"].as_bool() {
                                Some(true) => p.ink,
                                Some(false) => p.fail,
                                None => p.line2,
                            },
                        )))
                        .child(read_text(&s(&r["text"]), failed, p))
                }),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(div().flex().gap(px(28.)).child(format).child(files))
            .children(v["note"].as_str().map(|n| small(n, p.muted)))
            .child(first)
    }

    /// Downloading: how much of it, about how long; a bar a file.
    fn getting_body(&self, v: &Value, p: Palette) -> Div {
        let g = &v["getting"];
        let mono = self.o.theme.mono.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .when(g["total"].as_str().is_some_and(|t| !t.is_empty()), |d| {
                d.child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(12.))
                        .mb(px(10.))
                        .child(div().text_size(px(26.)).font_weight(FontWeight::MEDIUM).child(s(&g["total"])))
                        .child(div().text_size(px(14.)).text_color(p.muted).child(s(&g["eta"]))),
                )
            })
            .children(arr(&g["files"]).iter().map(|f| {
                let fill = f["fill"].as_f64().unwrap_or(0.).clamp(0., 1.) as f32;
                div()
                    .flex()
                    .items_center()
                    .h(px(36.))
                    .child(
                        div()
                            .w(px(274.))
                            .flex_none()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .font_family(mono.clone())
                            .text_size(px(14.))
                            .child(s(&f["name"])),
                    )
                    .child(div().w(px(240.)).h(px(4.)).flex_none().rounded(px(2.)).bg(p.line).child(
                        div().h_full().w(relative(fill)).rounded(px(2.)).bg(if f["broke"] == true {
                            p.fail
                        } else {
                            p.ink
                        }),
                    ))
                    .child(div().ml(px(14.)).text_size(px(13.)).text_color(p.muted).child(s(&f["text"])))
            }))
            .child(div().mt(px(8.)).text_size(px(13.)).text_color(p.muted).child(s(&g["say"])))
    }

    /// 改映射: a row per item on the left; row 1 read with them on the right.
    fn map_body(&self, v: &Value, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let mono = t.mono.clone();
        let rows = arr(&v["rows"]);
        let left = div().w(px(480.)).flex_none().flex().flex_col().gap(px(2.)).children(rows.iter().enumerate().map(
            |(i, r)| {
                let at = r["at"] == true;
                let typing = r["typing"] == true;
                let kind = r["kind"].as_str().unwrap_or("");
                let chip = div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(10.))
                    .h(px(28.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if typing { p.ink } else { p.line2 })
                    .bg(p.bg)
                    .font_family(mono.clone())
                    .text_size(px(14.));
                let chip = if typing {
                    chip.min_w(px(220.)).child(div().flex_1().child(Input::new(&self.ds_input).appearance(false)))
                } else if kind == "more" {
                    div().text_size(px(13.)).text_color(p.muted).child(s(&r["value"]))
                } else {
                    chip.child(s(&r["value"]))
                        .when(kind == "shape" || kind == "info", |d| d.child(div().text_size(px(10.)).child("▸")))
                };
                div()
                    .id(("map-row", i))
                    .flex()
                    .items_center()
                    .h(px(42.))
                    .px(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(at, |d| d.bg(p.sel))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(h) = &mut this.hub
                            && h.typing.is_none()
                        {
                            h.cursor = i;
                        }
                        this.hub_focus(window, cx);
                        cx.notify();
                    }))
                    .child(div().w(px(94.)).flex_none().text_size(px(13.)).child(s(&r["label"])))
                    .child(chip)
                    .when(r["note"].as_str().is_some_and(|n| !n.is_empty()) && kind != "more", |d| {
                        d.child(
                            div()
                                .ml(px(12.))
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(13.))
                                .text_color(p.muted)
                                .child(s(&r["note"])),
                        )
                    })
            },
        ));
        let first = &v["mapping"]["first"];
        let steps = arr(&first["steps"]);
        const SHOWN: usize = 14;
        let right = div()
            .flex_1()
            .min_w_0()
            .p(px(18.))
            .rounded(px(10.))
            .bg(p.card)
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().text_size(px(13.)).text_color(p.muted).child("第 1 行这样读出来"))
            .when(first.is_null(), |d| d.child(div().text_color(p.bad).child("这样读不出轨迹：换一列或换个样子")))
            .when(!first.is_null(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .mb(px(8.))
                        .child(
                            div()
                                .font_family(mono.clone())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(15.))
                                .child(s(&first["task"])),
                        )
                        .child(div().text_size(px(13.)).text_color(p.muted).child(s(&first["head"]))),
                )
                .children(steps.iter().take(SHOWN).map(|st| {
                    let failed = st["failed"] == true;
                    let result = s(&st["result"]);
                    div()
                        .flex()
                        .items_center()
                        .h(px(30.))
                        .gap(px(10.))
                        .child(
                            div()
                                .w(px(22.))
                                .flex_none()
                                .flex()
                                .justify_end()
                                .font_family(mono.clone())
                                .text_size(px(13.))
                                .text_color(p.muted)
                                .child(st["n"].to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .font_family(mono.clone())
                                .text_size(px(14.))
                                .child(s(&st["command"])),
                        )
                        .child(
                            div()
                                .flex_none()
                                .max_w(px(180.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(13.))
                                .text_color(if failed { p.bad } else { p.muted })
                                .child(if failed && !result.starts_with('✗') {
                                    format!("✗ {result}")
                                } else {
                                    result
                                }),
                        )
                }))
                .when(steps.len() > SHOWN, |d| {
                    d.child(
                        div()
                            .mt(px(4.))
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .child(format!("还有 {} 步", steps.len() - SHOWN)),
                    )
                })
            });
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(div().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(s(&v["mapping"]["title"])))
            .child(div().flex().gap(px(28.)).items_start().child(left).child(right))
    }

    fn map_foot(&self, v: &Value, k: &dyn Fn(&str) -> String, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let say = match v["note"].as_str() {
            Some(n) => div().text_size(px(13.)).text_color(p.muted).child(n.to_string()),
            None => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(13.))
                .text_color(p.muted)
                .child(kbd(k("down"), p, t))
                .child(kbd(k("up"), p, t))
                .child("选一项")
                .child(div().w(px(8.)))
                .child(kbd(k("change"), p, t))
                .child("换列或换样子，右边马上跟着变"),
        };
        foot(
            vec![("map-save", "存为我的映射".into(), k("save"), "ctrl+s")],
            None,
            p,
            cx,
            t,
            vec![("map-back", "返回", k("back"), "escape")],
        )
        .child(div().flex_1())
        .child(say)
    }
}

/// The box's last line: the main key as a dark button, the others as a word and its key cap;
/// `say` flush right.
fn foot(
    main: Vec<(&'static str, String, String, &'static str)>,
    say: Option<String>,
    p: Palette,
    cx: &mut Context<AppView>,
    t: &crate::theme::Theme,
    others: Vec<(&'static str, &'static str, String, &'static str)>,
) -> Div {
    div()
        .mt(px(4.))
        .flex()
        .items_center()
        .gap(px(16.))
        .children(main.into_iter().map(|(id, label, key, std)| {
            div()
                .id(id)
                .flex_none()
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(16.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(p.ink)
                .text_color(p.bg)
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .child(label)
                .child(div().opacity(0.7).font_weight(FontWeight::NORMAL).child(key))
                .on_click(cx.listener(move |this, _, window, cx| this.hub_key(std, window, cx)))
        }))
        .children(others.into_iter().map(|(id, label, key, std)| {
            div()
                .id(id)
                .flex_none()
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(14.))
                .child(label)
                .child(kbd(key, p, t))
                .on_click(cx.listener(move |this, _, window, cx| this.hub_key(std, window, cx)))
        }))
        .when_some(say, |d, say| d.child(div().flex_1()).child(div().text_size(px(13.)).text_color(p.muted).child(say)))
}

/// "31 步 · ✗ 没通过 · 上下文用尽": the ✗ part red.
fn read_text(text: &str, failed: bool, p: Palette) -> Div {
    let mut d = div().flex().items_center().text_size(px(13.)).text_color(p.muted);
    for (i, part) in text.split(" · ").enumerate() {
        if i > 0 {
            d = d.child(div().px(px(5.)).child("·"));
        }
        d = d.child(div().when(failed && part.starts_with('✗'), |d| d.text_color(p.bad)).child(part.to_string()));
    }
    d
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

fn arr(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}
