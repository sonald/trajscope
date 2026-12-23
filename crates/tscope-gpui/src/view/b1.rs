//! The reader's 改动 and 原文 pages (design/v4 B1, `b1-changes.png`, `b1-raw.png`). What they
//! show is [`ReaderNav`]'s: the files by folder and each change with what came right after it;
//! the session file line by line.
//!
//! [`ReaderNav`]: tscope_service::nav::ReaderNav

use std::ops::Range;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_service::changes::DiffBlock;
use tscope_service::raw::{RawKind, RawRow};

use super::{ReaderView, kbd};
use crate::theme::Palette;

/// Height of a row of the 原文 list (the density budget: ≥ 44 px).
const RAW_ROW: f32 = 44.0;
/// Height of a row of the record's tree (an exception: a table to look things up in).
const TREE_ROW: f32 = 34.0;

/// "104,872".
fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "+7 −10".
fn counts(a: u32, r: u32) -> String {
    format!("+{a} −{r}")
}

impl ReaderView {
    /// The keys that go to the task's other samples ("[ ]"), from the key table.
    pub(super) fn sample_keys(&self) -> String {
        self.keymap.hints(&[("reader.prev_turn reader.next_turn", "")]).remove(0).0
    }

    /// The keys under a page's column, from the key table.
    fn foot_keys(&self, p: Palette) -> Div {
        let mut d =
            div().flex().flex_wrap().items_center().gap_x(px(14.)).gap_y(px(6.)).text_size(px(13.)).text_color(p.muted);
        for (keys, what) in self.keymap.hints(&self.nav.foot()) {
            d = d.child(div().flex().items_center().gap(px(5.)).child(kbd(&keys, p)).child(what));
        }
        d
    }

    /// The 改动 page: the files, the picked file's changes, the diff.
    pub(super) fn changes_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme.clone();
        let c = self.nav.changes_shared();
        let page = div().flex_1().flex().min_h_0();
        let Some((at, shown)) = self.nav.changes_pick(&c) else {
            return page.child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .pt(px(48.))
                    .text_color(p.faint)
                    .child("这条会话没有编辑文件的调用"),
            );
        };
        let narrow = window.viewport_size().width.as_f32() < 1600.;
        let (w_files, w_changes) = if narrow { (300., 360.) } else { (400., 420.) };
        let f = &c.files[at];
        let col = self.nav.changes_col;

        // ---- the files, by folder
        let (ta, tr) = c.files.iter().map(|f| f.counts()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let max = c.files.iter().map(|f| f.counts()).map(|(a, r)| a + r).max().unwrap_or(1).max(1);
        let swatch = |bg: Hsla| div().w(px(14.)).h(px(5.)).rounded(px(2.)).bg(bg);
        let mut files = div()
            .id("changed-files")
            .flex_none()
            .w(px(w_files))
            .h_full()
            .bg(p.side)
            .overflow_y_scroll()
            .px(px(14.))
            .pt(px(18.))
            .pb(px(24.))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(10.))
                    .pb(px(6.))
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(15.5))
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("改了 {} 个文件", c.files.len())),
                    )
                    .child(div().text_size(px(13.)).text_color(p.muted).child(counts(ta, tr)))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .child(swatch(p.add_bar))
                            .child("加")
                            .child(swatch(p.del_bar))
                            .child("删"),
                    ),
            );
        let mut last_dir = "";
        for (i, file) in c.files.iter().enumerate() {
            if file.dir != last_dir {
                last_dir = &file.dir;
                files = files.child(
                    div()
                        .px(px(10.))
                        .pt(px(14.))
                        .pb(px(2.))
                        .font_family(t.mono.clone())
                        .text_size(px(13.5))
                        .text_color(p.faint)
                        .child(file.dir.clone()),
                );
            }
            let on = i == at;
            let (a, r) = file.counts();
            let bar_w = if narrow { 56. } else { 90. };
            let w = (bar_w * (a + r) as f32 / max as f32).max(4.);
            let wa = if a + r == 0 { 0. } else { w * a as f32 / (a + r) as f32 };
            files = files.child(
                div()
                    .id(("changed-file", i))
                    .h(px(44.))
                    .flex_none()
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.sel).border_l_2().border_color(if col == 0 { p.ink } else { p.line2 }))
                    .when(!on, |d| d.hover(|s| s.bg(p.card)))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_file(i, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(t.mono.clone())
                            .text_size(px(15.))
                            .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .text_color(if file.undone { p.faint } else { p.ink })
                            .child(file.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(bar_w))
                            .flex()
                            .child(div().h(px(5.)).w(px(wa)).bg(p.add_bar).rounded_l(px(2.)))
                            .child(div().h(px(5.)).w(px(w - wa)).bg(p.del_bar).rounded_r(px(2.))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(76.))
                            .flex()
                            .justify_end()
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .child(if file.undone { "改回原样".to_string() } else { counts(a, r) }),
                    )
                    .when(!narrow, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .w(px(34.))
                                .flex()
                                .justify_end()
                                .text_size(px(13.))
                                .text_color(p.faint)
                                .child(format!("{} 次", file.changes.len())),
                        )
                    }),
            );
        }

        // ---- the picked file's changes
        let mut changes = div()
            .id("file-changes")
            .flex_none()
            .w(px(w_changes))
            .h_full()
            .overflow_y_scroll()
            .px(px(16.))
            .pt(px(18.))
            .pb(px(24.))
            .border_r_1()
            .border_color(p.line)
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(12.))
                    .pb(px(10.))
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .child(div().text_size(px(15.5)).font_weight(FontWeight::MEDIUM).child(format!(
                        "{} 改了 {} 次",
                        f.name,
                        f.changes.len()
                    )))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .child(div().w(px(2.)).h(px(11.)).bg(p.ink))
                            .child("时刻")
                            .child(div().ml(px(6.)).w(px(7.)).h(px(7.)).bg(p.ink))
                            .child("文件里的位置"),
                    ),
            );
        let picked = |item: usize| self.nav.changes_item.min(f.changes.len() + f.net.is_some() as usize - 1) == item;
        let card = |id: usize, on: bool| {
            div()
                .id(("change-item", id))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .when(on, |d| d.bg(p.sel).border_l_2().border_color(if col == 1 { p.ink } else { p.line2 }))
                .when(!on, |d| d.hover(|s| s.bg(p.card)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.nav.pick_change(id);
                    cx.notify();
                }))
        };
        if let Some(net) = &f.net {
            changes = changes.child(
                card(0, picked(0))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(15.)).font_weight(FontWeight::MEDIUM).child("合起来看"))
                            .child(div().text_size(px(13.)).text_color(p.muted).child(if f.undone {
                                "最后改回了原样"
                            } else {
                                "这条会话对它的净改动"
                            })),
                    )
                    .child(div().text_size(px(13.)).text_color(p.muted).child(counts(net.added, net.removed))),
            );
        }
        for (k, v) in f.changes.iter().enumerate() {
            let item = k + f.net.is_some() as usize;
            let (after, bad) = match &v.after {
                Some(a) => (format!("之后：{} · {}", a.what, a.result), a.failed),
                None => ("之后：没有马上验证".to_string(), false),
            };
            let mut place = div()
                .relative()
                .mt(px(8.))
                .h(px(6.))
                .w_full()
                .child(div().absolute().top(px(2.5)).left_0().right_0().h(px(1.)).bg(p.line2));
            for &(a, b) in &v.places {
                place = place.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(relative(a))
                        .w(relative((b - a).max(0.012)))
                        .h(px(6.))
                        .rounded(px(1.))
                        .bg(p.ink),
                );
            }
            changes =
                changes.when(k > 0 || f.net.is_some(), |d| d.child(div().mx(px(12.)).h(px(1.)).bg(p.line))).child(
                    card(item, picked(item))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(div().w(px(7.)).h(px(7.)).rounded(px(4.)).bg(p.ink))
                                .child(div().text_size(px(15.)).child(v.change.place()))
                                .children(v.ts.map(|ts| {
                                    div()
                                        .text_size(px(13.))
                                        .text_color(p.faint)
                                        .child(tscope_service::reader::clock(ts, self.nav.opts.tz_offset_min))
                                }))
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(p.muted)
                                        .child(counts(v.change.added, v.change.removed)),
                                ),
                        )
                        .child(
                            div()
                                .pl(px(17.))
                                .pt(px(4.))
                                .text_size(px(13.5))
                                .text_color(if bad { p.bad } else { p.muted })
                                .truncate()
                                .child(after),
                        )
                        .child(div().pl(px(17.)).pr(px(40.)).child(place)),
                );
        }
        let changes = changes.child(div().px(px(12.)).pt(px(22.)).child(self.foot_keys(p)));

        // ---- the diff on the right
        let side = self.diff_side.unwrap_or(!narrow);
        let shown_diff = self.nav.changes_shown();
        let what = match (shown, &f.net) {
            (None, Some(_)) => "合起来看 · 会话开始前 → 会话结束后".to_string(),
            (Some(i), _) => f.changes.get(i).map(|v| v.change.place()).unwrap_or_default(),
            _ => String::new(),
        };
        let (da, dr) = match (shown, &f.net) {
            (None, Some(n)) => (n.added, n.removed),
            (Some(i), _) => f.changes.get(i).map(|v| (v.change.added, v.change.removed)).unwrap_or_default(),
            _ => f.counts(),
        };
        let mode = |label: &'static str, on: bool, to: bool| {
            div()
                .id(label)
                .px(px(6.))
                .cursor_pointer()
                .text_color(if on { p.ink } else { p.muted })
                .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.diff_side = Some(to);
                    cx.notify();
                }))
                .child(label)
        };
        let head = div()
            .flex()
            .items_baseline()
            .gap(px(14.))
            .pb(px(16.))
            .child(
                div()
                    .font_family(t.mono.clone())
                    .text_size(px(19.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(f.sum.path.clone()),
            )
            .child(div().text_size(px(13.5)).text_color(p.muted).child(counts(da, dr)))
            .child(div().text_size(px(13.5)).text_color(p.muted).child(what))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(13.5))
                    .child(mode("并排", side, true))
                    .child(mode("上下", !side, false))
                    .child(div().w(px(10.)))
                    .child(kbd(&self.keymap.hint("reader.copy_menu"), p))
                    .child(div().text_color(p.muted).child("复制")),
            );
        let body = match &shown_diff {
            None => div().text_color(p.faint).child("记录里没有这次改动的内容"),
            Some((_, _, blocks)) if blocks.is_empty() => div().text_color(p.faint).child(if f.undone {
                "改回了原样：会话结束时和开始前一样"
            } else {
                "记录里没有这次改动的内容"
            }),
            // A new file has no "before": one column.
            Some((_, _, blocks))
                if side
                    && blocks.iter().any(|b| match b {
                        DiffBlock::Same { .. } => true,
                        DiffBlock::Change { removed, .. } => !removed.is_empty(),
                        _ => false,
                    }) =>
            {
                diff_side(blocks, p, &t.mono)
            }
            Some((_, _, blocks)) => diff_unified(blocks, p, &t.mono),
        };
        let diff = div()
            .id("diff")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .px(px(32.))
            .pt(px(18.))
            .pb(px(32.))
            .child(head)
            .child(body)
            .when(c.unread > 0, |d| {
                d.child(
                    div()
                        .pt(px(14.))
                        .text_size(px(13.))
                        .text_color(p.faint)
                        .child(format!("有 {} 处改动的内容记录里没有", c.unread)),
                )
            });
        page.child(files).child(changes).child(diff)
    }

    /// The 原文 page: the whole file as a column, the lines around the picked one, its record.
    pub(super) fn raw_page(&mut self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme.clone();
        let narrow = window.viewport_size().width.as_f32() < 1600.;
        let page = div().flex_1().flex().min_h_0();
        let Some(lines) = self.nav.raw_lines() else {
            return page.child(self.raw_record(p));
        };
        let total = lines.len() as usize;
        let line = self.nav.raw_line.unwrap_or(1).clamp(1, total.max(1) as u32);
        // Keep the picked line in view when it moves.
        if self.raw_scrolled != Some(line) {
            self.raw_scroll.scroll_to_item(line as usize - 1, ScrollStrategy::Center);
            self.raw_scrolled = Some(line);
        }
        let body_h = (window.viewport_size().height.as_f32() - 56. - crate::strip::HEIGHT - 14.).max(200.);
        let visible = ((body_h - 60.) / RAW_ROW).floor().max(1.) as usize;
        let top = {
            let st = self.raw_scroll.0.borrow();
            match &st.deferred_scroll_to_item {
                Some(d) => d.item_index.saturating_sub(visible / 2),
                None => st.base_handle.logical_scroll_top().0,
            }
        }
        .min(total.saturating_sub(1));
        let view = (top as u32 + 1, (top + visible).min(total) as u32);

        // ---- the whole file, top to bottom
        let col_h = body_h - 70.;
        let cells = (col_h / 3.).floor().max(10.) as usize;
        let column = lines.column(&self.nav.traj, cells);
        let n = column.len().max(1);
        let cell_h = col_h / n as f32;
        let on_turn = self.nav.current().map(|t| t.index);
        let mut map = div().relative().w(px(110.)).h(px(col_h));
        let mut seen_turn = None;
        for (i, &(kind, turn)) in column.iter().enumerate() {
            let y = i as f32 * cell_h;
            let full = turn == on_turn;
            let bg = match kind {
                RawKind::Model => p.model,
                RawKind::Tool => p.tool,
                RawKind::Fail => p.fail,
                RawKind::You => p.ink,
                RawKind::Other => p.line2,
            }
            .opacity(if full { 1.0 } else { 0.35 });
            map = map.child(div().absolute().top(px(y)).left(px(36.)).w(px(14.)).h(px((cell_h - 1.).max(1.))).bg(bg));
            if kind == RawKind::Fail {
                map = map.child(
                    div().absolute().top(px(y - 6.)).left(px(56.)).text_size(px(11.)).text_color(p.fail).child("✗"),
                );
            }
            if turn.is_some() && turn != seen_turn {
                seen_turn = turn;
                let on = turn == on_turn;
                map = map.child(
                    div()
                        .absolute()
                        .top(px(y - 2.))
                        .left(px(2.))
                        .min_w(px(18.))
                        .h(px(18.))
                        .rounded(px(9.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(if on { p.ink } else { p.line })
                        .text_color(if on { p.bg } else { p.ink })
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(turn.unwrap_or(0).to_string()),
                );
            }
        }
        // The box: where the list on the right is.
        let (a, b) = ((view.0 - 1) as f32 / total.max(1) as f32, view.1 as f32 / total.max(1) as f32);
        map = map.child(
            div()
                .absolute()
                .top(px(a * col_h - 3.))
                .left(px(31.))
                .w(px(24.))
                .h(px(((b - a) * col_h + 6.).max(8.)))
                .rounded(px(4.))
                .border_2()
                .border_color(p.ink),
        );
        let minimap = div()
            .flex_none()
            .w(px(150.))
            .h_full()
            .bg(p.side)
            .pt(px(18.))
            .px(px(20.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().text_size(px(13.)).text_color(p.muted).child(self.nav.raw_size()))
            .child(map);

        // ---- the lines
        let rows_vm = self.nav.raw_rows(view.0, view.1 - view.0 + 1);
        let same_turn = rows_vm.first().and_then(|r| r.turn).filter(|t| rows_vm.iter().all(|r| r.turn == Some(*t)));
        let file = std::path::Path::new(&self.nav.traj.path)
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        let head = div()
            .flex()
            .items_baseline()
            .gap(px(12.))
            .px(px(32.))
            .pt(px(18.))
            .pb(px(10.))
            .child(div().text_size(px(16.)).font_weight(FontWeight::MEDIUM).child(file))
            .child(div().text_size(px(13.)).text_color(p.muted).child(match same_turn {
                Some(turn) => format!("第 {line} 行前后 · 都在第 {turn} 回合"),
                None => format!("第 {line} 行前后"),
            }));
        let mono = t.mono.clone();
        let list = uniform_list(
            "raw-lines",
            total,
            cx.processor(move |this, range: Range<usize>, _w, cx| {
                let rows = this.nav.raw_rows(range.start as u32 + 1, range.len() as u32);
                let at = this.nav.raw_line;
                rows.into_iter().map(|r| raw_row(r, at, p, &mono, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.raw_scroll)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::FitList)
        .flex_1()
        .w_full()
        .px(px(16.));
        let middle = div()
            .flex_none()
            .w(px(if narrow { 600. } else { 720. }))
            .h_full()
            .border_r_1()
            .border_color(p.line)
            .flex()
            .flex_col()
            .child(head)
            .child(list);
        page.child(minimap).child(middle).child(self.raw_record(p))
    }

    /// The picked line's record: its tree (or source text) and the line as it is.
    fn raw_record(&self, p: Palette) -> Stateful<Div> {
        let t = &self.theme;
        let mut main =
            div().id("raw").flex_1().min_w_0().h_full().overflow_y_scroll().px(px(32.)).pt(px(18.)).pb(px(32.));
        let v = match &self.raw {
            Some(Ok(v)) => v,
            Some(Err(e)) => return main.child(div().text_color(p.bad).child(format!("读不了原文：{e}"))),
            None => return main.child(div().text_color(p.faint).child("这一回合没有可以打开的记录")),
        };
        let source_mode = self.nav.raw_source;
        let mode = |label: &'static str, on: bool| {
            div()
                .px(px(6.))
                .text_color(if on { p.ink } else { p.muted })
                .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                .child(label)
        };
        let what = self.nav.raw_what();
        let mut facts = format!(
            "字节 {}–{} · {} JSON",
            thousands(v.span.offset),
            thousands(v.span.offset + v.span.len as u64),
            v.status.trim_end_matches("JSON").trim()
        );
        if v.status != "有效" {
            facts = format!(
                "字节 {}–{} · {}",
                thousands(v.span.offset),
                thousands(v.span.offset + v.span.len as u64),
                v.status
            );
        }
        if !what.is_empty() {
            facts.push_str(&format!(" · {what}"));
        }
        main = main.child(
            div()
                .flex()
                .items_baseline()
                .gap(px(12.))
                .pb(px(14.))
                .child(div().text_size(px(16.)).font_weight(FontWeight::MEDIUM).child(format!("第 {} 行", v.span.line)))
                .child(div().text_size(px(13.)).text_color(p.muted).child(facts))
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(13.5))
                        .child(mode("结构", !source_mode))
                        .child(mode("源文本", source_mode))
                        .child(div().w(px(10.)))
                        .child(kbd(&self.keymap.hint("reader.copy_menu"), p))
                        .child(div().text_color(p.muted).child("复制")),
                ),
        );
        let code = |text: String| {
            div()
                .bg(p.code)
                .rounded(px(10.))
                .px(px(16.))
                .py(px(14.))
                .font_family(t.mono.clone())
                .text_size(px(13.))
                .line_height(relative(1.6))
                .text_color(p.muted)
                .child(text)
        };
        if source_mode {
            return main.child(code(v.source.clone()));
        }
        let mut tree = div().flex().flex_col().pb(px(18.));
        for (i, (r, (value, bad))) in v.rows.iter().zip(&v.values).enumerate().skip(1) {
            let on = v.focus == Some(i);
            tree = tree.child(
                div()
                    .h(px(TREE_ROW))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .when(on, |d| d.bg(p.sel))
                    .child(div().flex_none().w(px(22. * (r.depth.saturating_sub(1)) as f32)))
                    .child(
                        div()
                            .flex_none()
                            .font_family(t.mono.clone())
                            .text_size(px(15.))
                            .text_color(if *bad { p.bad } else { p.ink })
                            .when(*bad, |d| d.font_weight(FontWeight::MEDIUM))
                            .child(r.label.clone()),
                    )
                    .child(div().flex_none().text_size(px(13.)).text_color(p.faint).child(r.kind.to_string()))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(t.mono.clone())
                            .text_size(px(15.))
                            .text_color(if *bad { p.bad } else { p.muted })
                            .child(value.clone()),
                    ),
            );
        }
        if v.cut {
            tree = tree.child(div().px(px(8.)).text_size(px(13.)).text_color(p.faint).child("后面还有，没有全部列出"));
        }
        let mut src: String = v.source.chars().take(1200).collect();
        if v.source.chars().count() > 1200 {
            src.push('…');
        }
        main.child(tree)
            .child(div().pb(px(8.)).text_size(px(13.)).text_color(p.muted).child("这一行原样"))
            .child(code(src))
    }
}

/// One row of the 原文 list.
fn raw_row(r: RawRow, at: Option<u32>, p: Palette, mono: &SharedString, cx: &mut Context<ReaderView>) -> Stateful<Div> {
    let on = at == Some(r.line);
    let line = r.line;
    let dot = match r.kind {
        RawKind::Model => p.model,
        RawKind::Tool => p.tool,
        RawKind::Fail => p.fail,
        RawKind::You => p.ink,
        RawKind::Other => p.line2,
    };
    let bad = r.kind == RawKind::Fail;
    div()
        .id(("raw-line", r.line as usize))
        .w_full()
        .overflow_hidden()
        .h(px(RAW_ROW))
        .flex()
        .items_center()
        .gap(px(14.))
        .px(px(16.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(on, |d| d.bg(p.sel).border_l_2().border_color(p.ink))
        .when(!on, |d| d.hover(|s| s.bg(p.card)))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.nav.pick_raw_line(line);
            this.cache();
            cx.notify();
        }))
        .child(
            div()
                .flex_none()
                .w(px(36.))
                .flex()
                .justify_end()
                .font_family(mono.clone())
                .text_size(px(14.))
                .text_color(p.faint)
                .child(r.line.to_string()),
        )
        .child(div().flex_none().w(px(8.)).h(px(8.)).rounded(px(2.)).bg(dot))
        .child(
            div()
                .flex_none()
                .w(px(60.))
                .text_size(px(13.5))
                .text_color(if bad { p.bad } else { p.muted })
                .child(r.label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(15.))
                .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                .child(r.text),
        )
        .child(div().flex_none().w(px(70.)).text_size(px(13.)).text_color(p.faint).child(r.clock))
        .child(div().flex_none().w(px(58.)).flex().justify_end().text_size(px(13.)).text_color(p.faint).child(r.size))
}

/// A line of code in a diff: its number, its text, and how it is marked.
fn code_line(num: Option<u32>, text: &str, mark: Option<bool>, p: Palette, mono: &SharedString) -> Div {
    // Some(true): added (warm, dark bar); Some(false): removed (faint, light bar).
    div()
        .h(px(22.))
        .flex()
        .items_center()
        .when(mark == Some(true), |d| d.bg(p.add_bg))
        .child(div().flex_none().w(px(3.)).h_full().when_some(mark, |d, m| d.bg(if m { p.add_bar } else { p.del_bar })))
        .child(
            div()
                .flex_none()
                .w(px(40.))
                .pr(px(12.))
                .flex()
                .justify_end()
                .text_color(p.faint)
                .child(num.map(|n| n.to_string()).unwrap_or_default()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(mono.clone())
                .text_color(if mark == Some(false) { p.faint } else { p.ink })
                .child(text.to_string()),
        )
}

fn fold_line(text: String, p: Palette) -> Div {
    div().h(px(30.)).pl(px(46.)).flex().items_center().text_size(px(13.)).text_color(p.faint).child(text)
}

fn fold_text(b: &DiffBlock) -> Option<String> {
    match b {
        DiffBlock::Fold { n } if *n > 0 => Some(format!("… 没变的 {n} 行")),
        DiffBlock::Fold { .. } => Some("…".to_string()),
        DiffBlock::Cut { n } => Some(format!("还有 {n} 行没显示")),
        _ => None,
    }
}

/// Before on the left, after on the right; a line one side does not have is hatched there.
fn diff_side(blocks: &[DiffBlock], p: Palette, mono: &SharedString) -> Div {
    let hatch = || div().h(px(22.)).bg(pattern_slash(p.line2.opacity(0.7), 1.0, 6.0));
    let (mut left, mut right) = (div().flex().flex_col(), div().flex().flex_col());
    for b in blocks {
        match b {
            DiffBlock::Same { old, new, lines } => {
                for (i, l) in lines.iter().enumerate() {
                    left = left.child(code_line(old.map(|n| n + i as u32), l, None, p, mono));
                    right = right.child(code_line(new.map(|n| n + i as u32), l, None, p, mono));
                }
            }
            DiffBlock::Change { old, new, removed, added } => {
                for i in 0..removed.len().max(added.len()) {
                    left = match removed.get(i) {
                        Some(l) => left.child(code_line(old.map(|n| n + i as u32), l, Some(false), p, mono)),
                        None => left.child(hatch()),
                    };
                    right = match added.get(i) {
                        Some(l) => right.child(code_line(new.map(|n| n + i as u32), l, Some(true), p, mono)),
                        None => right.child(hatch()),
                    };
                }
            }
            other => {
                let text = fold_text(other).unwrap_or_default();
                left = left.child(fold_line(text.clone(), p));
                right = right.child(fold_line(text, p));
            }
        }
    }
    let pane = |title: &'static str, body: Div| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().pl(px(46.)).text_size(px(13.)).text_color(p.muted).child(title))
            .child(div().bg(p.code).rounded(px(8.)).py(px(8.)).overflow_hidden().text_size(px(14.)).child(body))
    };
    div().flex().gap(px(16.)).child(pane("之前", left)).child(pane("之后", right))
}

/// Removed lines above the lines added in their place, in one column.
fn diff_unified(blocks: &[DiffBlock], p: Palette, mono: &SharedString) -> Div {
    let mut col = div().flex().flex_col();
    for b in blocks {
        match b {
            DiffBlock::Same { new, lines, .. } => {
                for (i, l) in lines.iter().enumerate() {
                    col = col.child(code_line(new.map(|n| n + i as u32), l, None, p, mono));
                }
            }
            DiffBlock::Change { old, new, removed, added } => {
                for (i, l) in removed.iter().enumerate() {
                    col = col.child(code_line(old.map(|n| n + i as u32), l, Some(false), p, mono));
                }
                for (i, l) in added.iter().enumerate() {
                    col = col.child(code_line(new.map(|n| n + i as u32), l, Some(true), p, mono));
                }
            }
            other => col = col.child(fold_line(fold_text(other).unwrap_or_default(), p)),
        }
    }
    div().bg(p.code).rounded(px(8.)).py(px(8.)).overflow_hidden().text_size(px(14.)).child(col)
}
