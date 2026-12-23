//! 数据集 (design/v4 B3, `b3-datasets.png`): the imported datasets on the left, each a bar of its
//! tasks by kind and the share of samples that passed; the chosen one on the right — its tasks by
//! kind, how many steps passed and failed samples took, how they ended, how its rows were read,
//! its judge columns, and the pass rate by repository. Everything is worked out by
//! `tscope_service::dataset_view`, off the main thread.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::dataset_view::{Card, KINDS, KindCount, Page, kind_code};
use tscope_service::tasks::Verdict;

use super::{AppView, Opening, Screen, button, kbd};
use crate::theme::Palette;

/// A kind's colour: 有对有错 grey, 全对 ink, 全错 red, 未评测 outlined, 环境问题 hatched.
fn kind_fill(d: Div, kind: &str, p: Palette) -> Div {
    match kind {
        "mixed" => d.bg(p.line2),
        "passed" => d.bg(p.ink),
        "failed" => d.bg(p.bad),
        "unevaluated" => d.border_1().border_color(p.line2).bg(p.bg),
        _ => d.bg(pattern_slash(p.muted, 1.5, 4.0)),
    }
}

/// The tasks by kind as one bar, each kind as wide as it has tasks.
fn kinds_bar(kinds: &[KindCount], width: f32, h: f32, p: Palette) -> Div {
    let total: usize = kinds.iter().map(|k| k.n).sum();
    let shown: Vec<&KindCount> = kinds.iter().filter(|k| k.n > 0).collect();
    let room = width - 3.0 * shown.len().saturating_sub(1) as f32;
    div().flex_none().w(px(width)).h(px(h)).flex().gap(px(3.)).children(shown.into_iter().map(|k| {
        let w = (k.n as f32 / total.max(1) as f32 * room).max(5.0);
        kind_fill(div().flex_none().w(px(w)).h_full().rounded(px(2.)), k.kind, p)
    }))
}

fn swatch(kind: &str, p: Palette) -> Div {
    kind_fill(div().flex_none().size(px(9.)).rounded(px(2.)), kind, p)
}

fn section_title(title: &str, note: Option<String>, p: Palette) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(px(10.))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
        .when_some(note, |d, n| d.child(div().text_size(px(13.)).text_color(p.muted).child(n)))
}

impl AppView {
    /// The datasets page: the list read now, the cards and the chosen one off the main thread.
    pub fn enter_datasets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Screen::Datasets;
        self.cursor = 0;
        self.ds_removing = None;
        self.load_datasets(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Read the datasets again: their order now, the cards and the chosen one in the background.
    pub(super) fn load_datasets(&mut self, cx: &mut Context<Self>) {
        self.ds_list = tscope_service::dataset_view::ordered(&self.o.data);
        self.cursor = self.cursor.min(self.ds_list.len().saturating_sub(1));
        let (data, config, tz) = (self.o.data.clone(), self.o.config.clone(), self.o.tz_offset_min);
        let work = cx.background_spawn(async move {
            tscope_service::dataset_view::cards(&data, config.as_deref(), super::now_ms(), tz)
        });
        self.ds_cards_work = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                match r {
                    Ok(c) => v.ds_cards = c,
                    Err(e) => v.notice = Some(format!("读不了数据集：{e:#}")),
                }
                v.ds_cards_work = None;
                cx.notify();
            });
        }));
        self.ds_page = None;
        self.load_ds_page(cx);
    }

    /// The chosen dataset in full, unless it is the one shown.
    pub(super) fn load_ds_page(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.ds_list.get(self.cursor).map(|l| l.name.clone()) else {
            self.ds_page = None;
            return;
        };
        if self.ds_page.as_ref().is_some_and(|p| p.card.name == name) {
            return;
        }
        let (data, config, home, tz) =
            (self.o.data.clone(), self.o.config.clone(), self.o.home.clone(), self.o.tz_offset_min);
        let work = cx.background_spawn(async move {
            tscope_service::dataset_view::page(&data, &name, config.as_deref(), home.as_deref(), super::now_ms(), tz)
        });
        self.ds_page_work = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                match r {
                    // Only the one still chosen.
                    Ok(page) if v.ds_list.get(v.cursor).is_some_and(|l| l.name == page.card.name) => {
                        v.ds_page = Some(page)
                    }
                    Ok(_) => {}
                    Err(e) => v.notice = Some(format!("读不了这个数据集：{e:#}")),
                }
                v.ds_page_work = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn select_dataset(&mut self, i: usize, cx: &mut Context<Self>) {
        self.cursor = i.min(self.ds_list.len().saturating_sub(1));
        self.load_ds_page(cx);
        cx.notify();
    }

    /// The task table of the chosen dataset, on `tab`.
    pub(super) fn open_dataset_tab(&mut self, tab: Verdict, cx: &mut Context<Self>) {
        let Some(name) = self.ds_list.get(self.cursor).map(|l| l.name.clone()) else { return };
        self.dataset = Some(name.clone());
        self.task_tab = tab;
        self.task_table = None;
        self.show_tasks(&name, cx);
    }

    /// Delete: the first asks, the second takes the dataset out of the index (its files stay).
    pub(super) fn remove_dataset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.ds_list.get(self.cursor).map(|l| l.name.clone()) else { return };
        if self.ds_removing.as_deref() != Some(name.as_str()) {
            let key = self.keymap.hint("datasets.remove");
            self.notice =
                Some(tscope_service::dataset_view::remove_question(&self.o.data, &name, self.o.home.as_deref(), &key));
            self.ds_removing = Some(name);
            cx.notify();
            return;
        }
        self.ds_removing = None;
        match tscope_service::datasets::remove_files(&self.o.data, &name) {
            Ok(()) => {
                if self.dataset.as_deref() == Some(name.as_str()) {
                    (self.dataset, self.task_table, self.group) = (None, None, None);
                }
                self.notice = Some(format!("移除了 {name}（原来的文件没动）"));
                // The index forgets its rows on the next pass.
                let source = tscope_service::datasets::source(&self.o.data);
                if self.job.state().sources.iter().any(|s| s.source.root == source.root) {
                    self.job.again();
                } else {
                    self.job.add(source);
                }
                self.job_state = self.job.state();
                self.watch_job(window, cx);
                self.load_datasets(cx);
            }
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
        cx.notify();
    }

    /// `m`: 改映射 for the chosen dataset; Enter in the dialog imports its files again with it.
    pub(super) fn map_dataset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.ds_list.get(self.cursor).map(|l| l.name.clone()) else { return };
        match tscope_service::dataset_view::mapping_for(&self.o.data, &name, self.o.config.as_deref()) {
            Ok((files, m)) => {
                let h = tscope_service::hub_open::HubOpen::local(
                    self.o.data.clone(),
                    self.o.config.clone(),
                    &name,
                    files.clone(),
                    m,
                );
                let bytes = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
                self.map_edit = h.edit;
                self.map_note = None;
                self.map_local = Some(files.clone());
                self.ds_input.update(cx, |s, cx| s.set_value(name.clone(), window, cx));
                self.opening = Some(Opening::Listed { name, files: files.len(), bytes, missing: 0 });
                self.open_map_edit(window, cx);
            }
            Err(e) => self.notice = Some(e),
        }
        cx.notify();
    }

    pub(super) fn datasets_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = window.viewport_size().width.as_f32();
        let left_w = (w * 0.31).clamp(420.0, 600.0);
        let right_w = w - left_w;
        div().flex_1().min_h_0().flex().child(self.ds_left(left_w, p, cx)).child(self.ds_right(right_w, p, cx))
    }

    fn ds_left(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let km = &self.keymap;
        let pad = 48.0;
        let inner = width - 2.0 * pad;
        let head = div()
            .flex()
            .items_baseline()
            .gap(px(14.))
            .child(
                div().text_size(px(30.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.3)).child("数据集"),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .text_color(p.muted)
                    .child(tscope_service::dataset_view::count_text(self.ds_list.len())),
            );
        let open = div()
            .id("ds-hub")
            .cursor_pointer()
            .mt(px(22.))
            .h(px(40.))
            .px(px(14.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .border_1()
            .border_color(p.line2)
            .bg(p.card)
            .hover(|s| s.border_color(p.muted))
            .child(div().flex_1().text_size(px(15.)).text_color(p.muted).child("打开 HuggingFace 数据集：组织/名字"))
            .child(kbd(km.hint("datasets.open_hub"), p, t))
            .on_click(cx.listener(|this, _, window, cx| this.open_dialog(window, cx)));
        let cards = div()
            .id("ds-cards")
            .mt(px(26.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .ml(px(-18.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(self.ds_list.iter().enumerate().map(|(i, l)| {
                let card = self.ds_cards.iter().find(|c| c.name == l.name);
                ds_card(i, &l.name, card, i == self.cursor, inner + 18.0, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.select_dataset(i, cx)))
            }))
            .when(self.ds_list.is_empty(), |d| {
                d.child(div().ml(px(18.)).text_color(p.muted).child("还没有导入过数据集。"))
            })
            .when(!self.ds_list.is_empty(), |d| {
                d.child(
                    div()
                        .ml(px(18.))
                        .mt(px(18.))
                        .flex()
                        .flex_wrap()
                        .gap(px(18.))
                        .text_size(px(13.))
                        .text_color(p.muted)
                        .children(KINDS.iter().map(|k| {
                            div().flex().items_center().gap(px(6.)).child(swatch(kind_code(*k), p)).child(k.text())
                        })),
                )
            });
        let hint = |keys: Vec<String>, what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .children(keys.into_iter().map(|k| kbd(k, p, t)))
                .child(div().ml(px(2.)).child(what))
        };
        let foot = div()
            .flex_none()
            .pt(px(14.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .flex_col()
            .gap(px(10.))
            .when_some(self.notice.clone(), |d, n| {
                d.child(
                    div()
                        .text_size(px(13.5))
                        .text_color(if self.ds_removing.is_some() { p.ink } else { p.bad })
                        .child(n),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(18.))
                    .gap_y(px(6.))
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child(hint(vec![km.hint("list.down"), km.hint("list.up")], "选"))
                    .child(hint(vec![km.hint("list.open")], "题目表"))
                    .child(hint(vec![km.hint("datasets.open_hub")], "打开"))
                    .when(!self.ds_list.is_empty(), |d| d.child(hint(vec![km.hint("datasets.remove")], "移除")))
                    .child(hint(vec![km.hint("datasets.back")], "回主页")),
            );
        div()
            .flex_none()
            .w(px(width))
            .h_full()
            .px(px(pad))
            .pt(px(34.))
            .pb(px(18.))
            .border_r_1()
            .border_color(p.line)
            .flex()
            .flex_col()
            .child(head)
            .child(open)
            .child(div().mt(px(10.)).text_size(px(13.)).text_color(p.faint).child("也可以把文件或目录拖进窗口"))
            .child(cards)
            .child(foot)
    }

    fn ds_right(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let (pl, pr) = (46.0, 48.0);
        let inner = width - pl - pr;
        let body =
            div().id("ds-page").flex_1().min_h_0().overflow_y_scroll().pl(px(pl)).pr(px(pr)).pt(px(30.)).pb(px(24.));
        let Some(page) = &self.ds_page else {
            let say = if self.ds_list.is_empty() { "" } else { "正在读……" };
            return body.child(div().text_color(p.faint).child(say));
        };
        let km = &self.keymap;
        let t = &self.o.theme;
        let c = &page.card;
        let head = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(div().flex_none().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child(c.name.clone()))
            .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(p.muted).child(page.meta.clone()))
            .child(
                button("ds-open", format!("打开题目表 {}", km.hint("list.open")), true, p)
                    .on_click(cx.listener(|this, _, _, cx| this.open_dataset_tab(Verdict::All, cx))),
            );
        let total: usize = c.kinds.iter().map(|k| k.n).sum();
        let tab = |id: usize, label: String, n: usize, kind: Option<&'static str>, tab: Verdict| {
            let on = kind.is_none();
            div()
                .id(("ds-tab", id))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(7.))
                .pb(px(6.))
                .text_size(px(15.))
                .when(on, |d| d.border_b_2().border_color(p.ink).font_weight(FontWeight::MEDIUM))
                .when(!on, |d| d.text_color(p.muted).hover(|s| s.text_color(p.ink)))
                .when_some(kind, |d, k| d.child(swatch(k, p)))
                .child(label)
                .child(div().text_size(px(13.)).text_color(if on { p.ink } else { p.faint }).child(n.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| this.open_dataset_tab(tab, cx)))
        };
        let tabs = div()
            .mt(px(12.))
            .flex()
            .flex_wrap()
            .gap_x(px(26.))
            .child(tab(0, "全部".into(), total, None, Verdict::All))
            .children(
                KINDS
                    .iter()
                    .zip(&c.kinds)
                    .enumerate()
                    .filter(|(_, (_, k))| k.n > 0)
                    .map(|(i, (v, k))| tab(i + 1, k.name.to_string(), k.n, Some(k.kind), *v)),
            );
        let gap = 80.0;
        let col = ((inner - gap) / 2.0).max(280.0);
        let steps =
            div().flex_none().w(px(col)).flex().flex_col().child(section_title("走了几步", None, p)).child(match &page
                .steps
            {
                Some(b) => div()
                    .flex()
                    .flex_col()
                    .child(div().mt(px(2.)).text_size(px(13.)).text_color(p.muted).child(b.note.clone()))
                    .child(step_chart(b, col, p)),
                None => div().mt(px(8.)).text_size(px(13.)).text_color(p.faint).child("这份数据的采样没有分步"),
            });
        let most = page.endings.iter().map(|e| e.n).max().unwrap_or(1).max(1);
        let ends = div()
            .flex_none()
            .w(px(col))
            .flex()
            .flex_col()
            .child(section_title("怎么结束的", None, p))
            .when(page.endings.is_empty(), |d| {
                d.child(div().mt(px(8.)).text_size(px(13.)).text_color(p.faint).child("这份数据没有记结束方式"))
            })
            .child(div().mt(px(10.)).flex().flex_col().children(page.endings.iter().map(|e| {
                let bar_w = (e.n as f32 / most as f32 * (col - 160.0)).max(6.0);
                let bar = div().flex_none().w(px(bar_w)).h(px(7.)).rounded(px(2.));
                div()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .text_size(px(13.5))
                    .child(div().flex_none().w(px(98.)).child(e.name.clone()))
                    .child(if e.infra { bar.bg(pattern_slash(p.muted, 1.5, 4.0)) } else { bar.bg(p.line2) })
                    .child(div().ml(px(14.)).text_color(p.muted).child(e.n.to_string()))
            })));
        let format = div()
            .flex_none()
            .w(px(col))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .child(div().flex_1().child(section_title("认出来的格式", Some(page.format_by.clone()), p)))
                    .child(
                        div()
                            .id("ds-map")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .hover(|s| s.text_color(p.ink))
                            .child("改映射")
                            .child(kbd(km.hint("datasets.mapping"), p, t))
                            .on_click(cx.listener(|this, _, window, cx| this.map_dataset(window, cx))),
                    ),
            )
            .child(div().mt(px(8.)).flex().flex_col().children(page.format.iter().map(|r| {
                div()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .text_size(px(13.5))
                    .child(div().flex_none().w(px(78.)).child(r.what.clone()))
                    .child(div().flex_none().font_family(t.mono.clone()).text_size(px(14.)).child(r.column.clone()))
                    .child(
                        div()
                            .ml(px(16.))
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .child(r.note.clone()),
                    )
            })));
        let judges = div()
            .flex_none()
            .w(px(col))
            .flex()
            .flex_col()
            .child(
                div().flex().items_baseline().child(div().flex_1().child(section_title("判定列", None, p))).child(
                    div()
                        .id("ds-judge")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .text_color(p.muted)
                        .hover(|s| s.text_color(p.ink))
                        .child("+ 加一列")
                        .child(kbd(km.hint("global.judges"), p, t))
                        .on_click(cx.listener(|this, _, window, cx| this.enter_judges(window, cx))),
                ),
            )
            .when(page.judges.is_empty(), |d| {
                d.child(div().mt(px(10.)).text_size(px(13.)).text_color(p.faint).child("还没有判定列问过这个数据集"))
            })
            .child(div().mt(px(8.)).flex().flex_col().children(page.judges.iter().map(|j| {
                div()
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(div().flex_none().text_size(px(15.)).child(j.name.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(if j.failed { p.bad } else { p.muted })
                            .child(j.trial.clone()),
                    )
                    .child(div().flex_none().text_size(px(13.)).child(j.run.clone()))
            })));
        let row = |a: Div, b: Div| div().flex().gap(px(gap)).child(a).child(b);
        body.child(head)
            .child(div().mt(px(20.)).child(kinds_bar(&c.kinds, inner, 10.0, p)))
            .child(tabs)
            .child(div().mt(px(28.)).child(row(steps, ends)))
            .child(div().mt(px(30.)).child(row(format, judges)))
            .when(!page.repos.is_empty(), |d| d.child(div().mt(px(34.)).child(repos(page, inner, p))))
    }
}

/// One dataset in the list: name, kinds bar, size and when, what its result is; the pass rate.
fn ds_card(i: usize, name: &str, c: Option<&Card>, on: bool, width: f32, p: Palette) -> Stateful<Div> {
    let left = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().text_size(px(18.)).font_weight(FontWeight::MEDIUM).child(name.to_string()))
        .when_some(c, |d, c| {
            d.child(div().mt(px(6.)).child(kinds_bar(&c.kinds, ((width - 150.0) * 0.52).clamp(140.0, 200.0), 7.0, p)))
                .child(div().mt(px(6.)).text_size(px(13.)).text_color(p.muted).truncate().child(c.sub.clone()))
                .child(div().text_size(px(13.)).text_color(p.muted).truncate().child(c.about.clone()))
        });
    let right = div().flex_none().w(px(96.)).flex().flex_col().items_end().when_some(c, |d, c| {
        d.child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child(c.rate.clone()))
            .child(div().text_size(px(13.)).text_color(p.muted).child("采样通过"))
    });
    div()
        .id(("ds-card", i))
        .cursor_pointer()
        .relative()
        .w(px(width))
        .px(px(18.))
        .py(px(11.))
        .rounded(px(10.))
        .flex()
        .items_center()
        .gap(px(16.))
        .when(on, |d| {
            d.bg(p.sel).child(div().absolute().left_0().top(px(8.)).bottom(px(8.)).w(px(3.)).rounded(px(2.)).bg(p.ink))
        })
        .when(!on, |d| d.hover(|s| s.bg(p.side)))
        .child(left)
        .child(right)
}

/// 走了几步: a column a bin, passed samples up from the line in ink, failed ones down in red.
fn step_chart(b: &tscope_service::dataset_view::StepBins, width: f32, p: Palette) -> Div {
    let (up, down) = (64.0, 60.0);
    let most = b.bins.iter().map(|(a, f)| (*a).max(*f)).max().unwrap_or(1).max(1) as f32;
    let n = b.bins.len().max(1) as f32;
    let slot = width / n;
    let bar = (slot * 0.5).clamp(6.0, 26.0);
    let mut chart = div().relative().mt(px(12.)).w(px(width)).h(px(up + down + 1.0 + 24.0));
    chart = chart.child(div().absolute().left_0().top(px(up)).w(px(width)).h(px(1.)).bg(p.line2));
    for (i, (pass, fail)) in b.bins.iter().enumerate() {
        let x = i as f32 * slot + (slot - bar) / 2.0;
        if *pass > 0 {
            let h = (*pass as f32 / most * up).max(2.0);
            chart = chart.child(div().absolute().left(px(x)).top(px(up - h)).w(px(bar)).h(px(h)).bg(p.ink));
        }
        if *fail > 0 {
            let h = (*fail as f32 / most * down).max(2.0);
            chart = chart.child(div().absolute().left(px(x)).top(px(up + 1.0)).w(px(bar)).h(px(h)).bg(p.bad));
        }
    }
    for (i, label) in &b.ticks {
        chart = chart.child(
            div()
                .absolute()
                .left(px(*i as f32 * slot))
                .top(px(up + down + 6.0))
                .text_size(px(12.))
                .text_color(p.muted)
                .child(label.clone()),
        );
    }
    chart.child(
        div().absolute().right_0().top(px(up + down + 6.0)).text_size(px(12.)).text_color(p.muted).child("步数 →"),
    )
}

/// 按仓库: a column per repository, as tall as its scored samples, passed (ink) over failed (red).
fn repos(page: &Page, width: f32, p: Palette) -> Div {
    let slot_min = 58.0;
    let fit = ((width / slot_min).floor() as usize).max(1);
    let shown: Vec<_> = page.repos.iter().take(fit).collect();
    let slot = width / shown.len().max(1) as f32;
    let most = shown.iter().map(|r| r.passed + r.failed).max().unwrap_or(1).max(1) as f32;
    let room = 84.0;
    let bars = div().mt(px(16.)).flex().children(shown.into_iter().map(|r| {
        let all = (r.passed + r.failed) as f32;
        let h = (all / most * room).max(10.0);
        let top = h * r.passed as f32 / all.max(1.0);
        div()
            .flex_none()
            .w(px(slot))
            .h(px(room + 44.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .child(div().text_size(px(12.)).child(r.rate.clone()))
            .child(
                div()
                    .mt(px(4.))
                    .w(px(26.))
                    .h(px(h))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .when(r.passed > 0, |d| {
                        d.child(div().flex_none().h(px((top - 1.0).max(1.0))).rounded_t(px(3.)).bg(p.ink))
                    })
                    .when(r.failed > 0, |d| d.child(div().flex_1().rounded_b(px(3.)).bg(p.bad))),
            )
            .child(
                // A long name may reach a little into its neighbours' room (theirs are centred).
                div()
                    .mt(px(6.))
                    .w(px(slot + 16.0))
                    .mx(px(-8.))
                    .truncate()
                    .text_center()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(r.name.clone()),
            )
    }));
    div()
        .flex()
        .flex_col()
        .child(section_title(
            "按仓库",
            Some("题目名 __ 前面那段；黑色是通过的采样，红色是没通过的，按通过率排".into()),
            p,
        ))
        .child(bars)
}
