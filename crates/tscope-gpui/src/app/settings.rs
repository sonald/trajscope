//! 设置 (design/v4 b3-settings): one page in two columns. On the left 模型 (the switch, the
//! service, its address, the key, the default model, 测试连接) and what the model cost this
//! month; on the right 来源, 发送, 外观; then 快捷键. What is on the page, its rows and what a
//! row does are the service's ([`tscope_service::settings_page`]), as in the terminal app; the
//! text boxes and the work that waits (the keychain, 测试连接, 重建索引) are here.

use gpui_kit::base::input::InputEvent;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_analysis::llm::Kind;
use tscope_service::llm::Settings;
use tscope_service::settings_page::{self as sp, Page, Pressed};

use super::{AppView, Screen, kbd};
use crate::theme::Palette;

/// The page's own state: its text boxes, what the last action said, a first Delete.
pub struct SettingsUi {
    url: Entity<InputState>,
    key: Entity<InputState>,
    model: Entity<InputState>,
    font: Entity<InputState>,
    /// After 保存 key: (went wrong, what happened).
    pub key_note: Option<(bool, String)>,
    /// After 测试连接.
    pub test_note: Option<(bool, String)>,
    /// A first Delete on this source row.
    removing: Option<usize>,
    work: Option<Task<()>>,
    /// The built-in light and dark colours, for the 外观 swatches.
    swatches: (Palette, Palette),
    /// The row the page was last scrolled for (it follows the cursor, not the wheel).
    followed: std::cell::Cell<Option<usize>>,
}

impl SettingsUi {
    /// The 地址 and API key boxes (tests).
    pub fn url_box(&self) -> &Entity<InputState> {
        &self.url
    }
    pub fn key_box(&self) -> &Entity<InputState> {
        &self.key
    }
    /// The 字号 box (tests).
    pub fn font_box(&self) -> &Entity<InputState> {
        &self.font
    }
}

/// The label column of 模型's rows and the width of their boxes.
const LABEL_W: f32 = 144.0;
const BOX_W: f32 = 360.0;

impl AppView {
    /// The 设置 page, on 模型.
    pub fn enter_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The page, not the key table (as the terminal app's core).
        self.key_center = None;
        if self.settings.is_none() {
            let url = cx.new(|cx| InputState::new(window, cx).placeholder("https://api.anthropic.com"));
            let key =
                cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("粘贴 API key，按 Enter 存进钥匙串"));
            let model = cx.new(|cx| InputState::new(window, cx).placeholder("模型名"));
            let font = cx.new(|cx| InputState::new(window, cx).placeholder("15"));
            for (input, field) in [(&url, "url"), (&model, "model"), (&font, "font")] {
                cx.subscribe_in(input, window, move |this, input, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => {
                        let v = input.read(cx).value().to_string();
                        this.save_box(field, &v, window, cx);
                        window.focus(&this.focus, cx);
                    }
                    InputEvent::Blur => {
                        let v = input.read(cx).value().to_string();
                        this.save_box(field, &v, window, cx);
                    }
                    _ => {}
                })
                .detach();
            }
            cx.subscribe_in(&key, window, |this, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.save_key(window, cx);
                    window.focus(&this.focus, cx);
                }
            })
            .detach();
            let builtin = crate::theme::Theme::load(&[]);
            self.settings = Some(SettingsUi {
                url,
                key,
                model,
                font,
                key_note: None,
                test_note: None,
                removing: None,
                work: None,
                swatches: (builtin.light, builtin.dark),
                followed: Default::default(),
            });
        }
        if let Some(ui) = &mut self.settings {
            ui.test_note = None;
            ui.removing = None;
        }
        self.screen = Screen::Settings;
        self.notice = None;
        self.cursor = self.settings_data().first_row();
        self.fill_boxes(window, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn llm_config(&self) -> Option<std::path::PathBuf> {
        self.o.llm.as_ref().map(|e| e.config.clone())
    }

    /// The page as the service draws it: the folders as the index job has them.
    pub fn settings_data(&self) -> Page {
        let lines = self
            .job_state
            .sources
            .iter()
            .filter(|s| s.source.harness != tscope_model::Harness::Dataset)
            .map(|s| sp::source_line(s, self.o.home.as_deref()))
            .collect();
        let now = tscope_service::home::now_ms();
        let config = self.llm_config();
        sp::page(lines, config.as_deref(), &self.o.data, now, self.o.tz_offset_min, self.o.theme.body.round() as u32)
    }

    /// The boxes show what is saved.
    fn fill_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ui) = &self.settings else { return };
        let (url, model, font, key) = (ui.url.clone(), ui.model.clone(), ui.font.clone(), ui.key.clone());
        let page = self.settings_data();
        let held = page.model.as_ref().is_some_and(|m| m.key_set || m.key.starts_with("用环境"));
        let say = if held {
            "已存在系统钥匙串里，这里不显示"
        } else {
            "粘贴 API key，按 Enter 存进钥匙串"
        };
        key.update(cx, |b, cx| b.set_placeholder(say, window, cx));
        let config = self.llm_config();
        let start = |f: &str| sp::edit_start(config.as_deref(), f, &page);
        url.update(cx, |b, cx| b.set_value(start("url"), window, cx));
        model.update(cx, |b, cx| b.set_value(start("model"), window, cx));
        font.update(cx, |b, cx| b.set_value(start("font"), window, cx));
    }

    /// A text box in the page has the keys.
    pub(super) fn settings_typing(&self, window: &Window, cx: &App) -> bool {
        self.settings.as_ref().is_some_and(|ui| {
            [&ui.url, &ui.key, &ui.model, &ui.font].iter().any(|b| b.read(cx).focus_handle(cx).is_focused(window))
        })
    }

    /// Esc in a box: out of it, what is saved shown again.
    pub(super) fn leave_settings_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.fill_boxes(window, cx);
        cx.notify();
    }

    fn save_box(&mut self, field: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = self.llm_config() else { return };
        match sp::edit_save(&config, field, text) {
            Ok(()) => {
                if field == "font" {
                    self.reload_theme(window, cx);
                }
            }
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
        self.fill_boxes(window, cx);
        cx.notify();
    }

    /// The colours or the font size changed: draw with them now.
    fn reload_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.llm_config().or_else(|| self.o.config.clone());
        let installed = cx.text_system().all_font_names();
        let (chosen, _) = tscope_service::theme::chosen(config.as_deref());
        let (mut theme, forced) = crate::theme::Theme::load(&installed).with_chosen(chosen.as_ref());
        if let Some(n) = tscope_service::theme::font_size(config.as_deref()) {
            theme.body = n as f32;
        }
        self.o.forced_dark = forced;
        self.dark =
            forced.unwrap_or(matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark));
        crate::theme::sync_components(&theme, self.dark, cx);
        self.o.theme = std::rc::Rc::new(theme);
        window.refresh();
    }

    /// A key on 设置 that is the page's own; false: the generic keys (j/k, Esc, the pages) take it.
    pub(super) fn settings_press(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if key != "delete"
            && let Some(ui) = &mut self.settings
        {
            ui.removing = None;
        }
        let page = self.settings_data();
        if let Some(n) = key.parse::<u8>().ok().filter(|n| (1..=5).contains(n)) {
            if let Some(i) = page.section_row(n) {
                self.cursor = i;
            }
            cx.notify();
            return true;
        }
        match key {
            "enter" | "space" | " " => {
                let at = self.cursor;
                self.settings_row(&page, at, window, cx);
            }
            "delete" => self.remove_source_row(&page),
            "a" => self.pick_folder(window, cx),
            "ctrl+r" => self.rebuild_index(window, cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Enter (or a click) on row `at`.
    fn settings_row(&mut self, page: &Page, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor = at;
        let config = self.llm_config();
        match sp::press(config.as_deref(), page, at) {
            Ok(Pressed::Saved) => {
                self.notice = None;
                self.fill_boxes(window, cx);
            }
            Ok(Pressed::Edit(field)) => {
                if let Some(ui) = &self.settings {
                    let b = match field {
                        "url" => ui.url.clone(),
                        "key" => ui.key.clone(),
                        "model" => ui.model.clone(),
                        _ => ui.font.clone(),
                    };
                    b.update(cx, |b, cx| b.focus(window, cx));
                }
            }
            Ok(Pressed::Test) => self.test_connection(cx),
            Ok(Pressed::Theme) => self.reload_theme(window, cx),
            Ok(Pressed::Nothing(n)) => self.notice = n,
            Ok(Pressed::Keys) => self.open_keys(window, cx),
            Err(e) => self.notice = Some(format!("设置存不下：{e:#}")),
        }
        cx.notify();
    }

    /// Delete on a source row you added: once asks, twice removes.
    fn remove_source_row(&mut self, page: &Page) {
        let at = page.row(self.cursor).strip_prefix("source:").and_then(|i| i.parse::<usize>().ok());
        let Some(line) = at.and_then(|i| page.sources.get(i)) else { return };
        let asked = self.settings.as_ref().and_then(|ui| ui.removing);
        if asked.is_none() || asked != at {
            let key = self.keymap.hint("settings.remove");
            match sp::remove_ask(line, &key) {
                Ok(ask) => {
                    if let Some(ui) = &mut self.settings {
                        ui.removing = at;
                    }
                    self.notice = Some(ask);
                }
                Err(why) => self.notice = Some(why),
            }
            return;
        }
        if let Some(ui) = &mut self.settings {
            ui.removing = None;
        }
        let (Some(config), Some(src)) = (
            self.llm_config().or_else(|| self.o.config.clone()),
            self.job_state
                .sources
                .iter()
                .find(|s| s.source.shown_path(self.o.home.as_deref()) == line.path)
                .map(|s| s.source.clone()),
        ) else {
            return;
        };
        if !self.job.remove(&src.root) {
            self.notice = Some("索引正在建，建完再移除".into());
            return;
        }
        self.notice = Some(match sp::remove_source(&config, &self.o.data, &src, &line.path) {
            Ok(n) => n,
            Err(e) => format!("移除不了：{e:#}"),
        });
        self.job_state = self.job.state();
        self.cursor = self.cursor.min(self.settings_data().rows.len().saturating_sub(1));
    }

    /// 重建索引 (Ctrl+R): every folder read again; what did not change is kept.
    pub fn rebuild_index(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.job.again() {
            self.notice = None;
            self.job_started = std::time::Instant::now();
            self.job_state = self.job.state();
            self.watch_job(window, cx);
        } else {
            self.notice = Some("索引正在建，建完再说".into());
        }
        cx.notify();
    }

    /// 保存 the key: the box is emptied at once; the keychain is written off the main thread
    /// (it can ask for a password or wait).
    fn save_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(env), Some(ui)) = (self.o.llm.clone(), &mut self.settings) else { return };
        let key = ui.key.read(cx).value().to_string();
        ui.key.update(cx, |b, cx| b.set_value("", window, cx));
        if key.trim().is_empty() {
            return;
        }
        ui.key_note = Some((false, "正在存进系统钥匙串……".into()));
        let work = cx.background_spawn(async move {
            let mut s = Settings::load(&env.config)?;
            s.set_key(env.keys.as_ref(), &key)?;
            s.save(&env.config)
        });
        ui.work = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(ui) = &mut v.settings {
                    ui.key_note = Some(match r {
                        Ok(()) => (false, "存好了".into()),
                        Err(e) => (true, format!("{e:#}。也可以用环境变量 TSCOPE_LLM_KEY")),
                    });
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// 测试连接: one short request with a fixed text, off the main thread.
    pub fn test_connection(&mut self, cx: &mut Context<Self>) {
        let (Some(env), Some(ui)) = (self.o.llm.clone(), &mut self.settings) else { return };
        let Ok(s) = Settings::load(&env.config) else { return };
        ui.test_note = Some((false, "正在连……".into()));
        let work = cx.background_spawn(async move {
            tscope_service::llm::test_connection(&s, env.keys.as_ref(), env.http.as_ref())
        });
        ui.work = Some(cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(ui) = &mut v.settings {
                    ui.test_note = Some(match r {
                        Ok(t) => (false, t),
                        Err(e) => (true, e),
                    });
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn settings_busy(&self) -> bool {
        self.settings.as_ref().is_some_and(|ui| {
            ui.work.as_ref().is_some_and(|_| {
                ui.key_note.as_ref().is_some_and(|n| n.1.starts_with("正在"))
                    || ui.test_note.as_ref().is_some_and(|n| n.1.starts_with("正在"))
            })
        })
    }

    pub(super) fn settings_page(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let page = self.settings_data();
        let w = window.viewport_size().width.as_f32();
        let pad = if w >= 1600.0 { 48.0 } else { 40.0 };
        let wide = w >= 1200.0;
        let cur = page.row(self.cursor).to_string();
        // A window too short for the page: the cursor's row is kept in sight (外观 and 快捷键
        // are at the bottom, the rest near the top); the wheel scrolls freely in between.
        if let Some(ui) = &self.settings
            && ui.followed.get() != Some(self.cursor)
        {
            ui.followed.set(Some(self.cursor));
            match page.rows.get(self.cursor).map(|r| r.section) {
                Some(4 | 5) => self.settings_scroll.scroll_to_bottom(),
                Some(1 | 2) => self.settings_scroll.set_offset(gpui::point(px(0.), px(0.))),
                _ => {}
            }
        }
        let left = div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(14.))
                    .mb(px(18.))
                    .child(div().text_size(px(30.)).font_weight(FontWeight::SEMIBOLD).child("设置"))
                    .child(div().text_size(px(15.)).text_color(p.muted).child("改了马上生效")),
            )
            .child(self.model_section(&page, &cur, p, cx))
            .child(self.keys_section(&page, &cur, p, cx));
        let right = div()
            .flex()
            .flex_col()
            .gap(px(34.))
            .child(self.sources_section(&page, &cur, p, cx))
            .child(self.send_section(&page, &cur, p, cx))
            .child(self.look_section(&page, &cur, p, cx));
        let km = &self.keymap;
        let foot = div()
            .flex_none()
            .mx(px(pad))
            .h(px(52.))
            .border_t_1()
            .border_color(p.line)
            .flex()
            .items_center()
            .gap(px(22.))
            .text_size(px(13.))
            .text_color(p.muted)
            .children(
                [
                    (format!("{}–{}", km.hint("settings.section_1"), km.hint("settings.section_5")), "跳到一节"),
                    (format!("{} {}", km.hint("settings.down"), km.hint("settings.up")), "上下"),
                    (km.hint("settings.toggle"), "改这一项（进了输入框，打字只是打字，Esc 出来）"),
                    (km.hint("settings.flip"), "开关"),
                    (km.hint("settings.help"), "全部快捷键"),
                    (km.hint("settings.back"), "回去"),
                ]
                .into_iter()
                .map(|(k, what)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .children(k.split(' ').map(|k| kbd(k.to_string(), p, t)).collect::<Vec<_>>())
                        .child(what)
                }),
            )
            .children(self.notice.clone().map(|n| div().flex_1().min_w_0().truncate().text_color(p.ink).child(n)));
        let body = if wide {
            div()
                .flex()
                .gap(px(56.))
                .child(div().flex_1().min_w_0().child(left))
                .child(div().w(relative(0.44)).flex_none().min_w_0().child(right))
        } else {
            div().flex().flex_col().gap(px(44.)).child(left).child(right)
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("settings")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.settings_scroll)
                    .px(px(pad))
                    .pt(px(34.))
                    .pb(px(28.))
                    .child(body),
            )
            .child(foot)
    }

    /// One row of a section: the band and the bar on its left when the cursor is on it.
    fn set_row(&self, page: &Page, id: &str, cur: &str, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = id == cur;
        let at = page.rows.iter().position(|r| r.id == id);
        div()
            .id(SharedString::from(format!("set-{id}")))
            .relative()
            .flex()
            .items_center()
            .min_h(px(56.))
            .mx(px(-16.))
            .px(px(16.))
            .rounded(px(8.))
            .when(on, |d| {
                d.bg(p.sel)
                    .child(div().absolute().left_0().top(px(6.)).bottom(px(6.)).w(px(3.)).rounded(px(2.)).bg(p.ink))
            })
            .when_some(at, |d, at| {
                d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                    let page = this.settings_data();
                    this.settings_row(&page, at, window, cx);
                }))
            })
    }

    fn section_head(&self, n: u8, page: &Page, p: Palette) -> Div {
        let s = &page.sections[(n - 1) as usize];
        div()
            .flex()
            .items_baseline()
            .gap(px(12.))
            .pb(px(10.))
            .child(div().text_size(px(21.)).font_weight(FontWeight::SEMIBOLD).child(s.title))
            .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(p.muted).child(s.sub))
            .child(kbd(n.to_string(), p, &self.o.theme))
    }

    fn model_section(&self, page: &Page, cur: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let head = self.section_head(2, page, p);
        let (Some(m), Some(ui)) = (&page.model, &self.settings) else {
            return div()
                .flex()
                .flex_col()
                .child(head)
                .child(div().text_color(p.muted).child("找不到配置目录（TSCOPE_CONFIG_DIR），设置存不下来。"));
        };
        let label = |text: &'static str| div().flex_none().w(px(LABEL_W)).text_size(px(15.)).child(text);
        let hint = |text: String| {
            div().flex_1().min_w_0().flex().justify_end().text_size(px(13.)).text_color(p.faint).child(text)
        };
        let pill = |id: &'static str, text: &'static str, on: bool, kind: Kind, cx: &mut Context<Self>| {
            div()
                .id(id)
                .h(px(36.))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(if on { p.ink } else { p.line2 })
                .when(on, |d| d.bg(p.ink).text_color(p.bg))
                .cursor_pointer()
                .text_size(px(15.))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(c) = this.llm_config() {
                        let mut s = Settings::load(&c).unwrap_or_default();
                        s.use_kind(kind);
                        let _ = s.save(&c);
                    }
                    this.fill_boxes(window, cx);
                    cx.notify();
                }))
                .child(text)
        };
        let anthropic = m.kind == Kind::Anthropic;
        let boxed = |d: Div| d.flex_none().w(px(BOX_W)).font_family(t.mono.clone());
        let model_box = if anthropic {
            div()
                .flex_none()
                .w(px(BOX_W))
                .h(px(38.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(p.line2)
                .bg(p.card)
                .font_family(t.mono.clone())
                .text_size(px(14.))
                .child(div().flex_1().truncate().child(m.model.clone()))
                .child(div().text_color(p.muted).child("▾"))
        } else {
            boxed(div()).child(Input::new(&ui.model))
        };
        let key_hint = match &ui.key_note {
            Some((bad, text)) => {
                div().text_size(px(13.)).text_color(if *bad { p.bad } else { p.muted }).child(text.clone())
            }
            None => div().text_size(px(13.)).text_color(p.muted).child(if m.key_set { "更换" } else { "" }),
        };
        let test = match &ui.test_note {
            Some((bad, text)) => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(if *bad { p.bad } else { p.ink })
                .when(!bad && !text.starts_with("正在"), |d| {
                    d.child(Icon::new(IconName::Check).size(px(16.)).text_color(p.ink))
                })
                .child(text.clone()),
            None => div().text_color(p.faint).child("还没试过"),
        };
        let spend = &page.spend;
        let most = spend.lines.iter().map(|l| l.usd).fold(0.0_f64, f64::max);
        let card = div()
            .mt(px(22.))
            .p(px(20.))
            .rounded(px(10.))
            .bg(p.sel)
            .flex()
            .gap(px(28.))
            .child(
                div()
                    .flex_none()
                    .w(px(112.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().text_size(px(13.)).text_color(p.muted).child("这个月花在模型上"))
                    .child(div().text_size(px(28.)).font_weight(FontWeight::SEMIBOLD).child(spend.usd_text.clone()))
                    .child(div().text_size(px(13.)).text_color(p.muted).child(spend.tokens_text.clone())),
            )
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(8.)).children(spend.lines.iter().map(|l| {
                let w = if most > 0.0 { (l.usd / most * 200.0).max(4.0) } else { 4.0 } as f32;
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .text_size(px(13.5))
                    .child(div().flex_none().w(px(90.)).child(l.name.clone()))
                    .child(div().flex_none().w(px(w)).h(px(6.)).rounded(px(3.)).bg(p.line2))
                    .child(div().text_color(p.muted).child(l.text.clone()))
            })));
        div()
            .flex()
            .flex_col()
            .child(head)
            .child(
                self.set_row(page, "on", cur, p, cx)
                    .child(label("模型功能"))
                    .child(div().flex().items_center().gap(px(12.)).child(switch(m.enabled, p)).child(if m.enabled {
                        "打开"
                    } else {
                        "关"
                    }))
                    .child(hint("问这条会话、回合摘要、判定列、用一句话问".into())),
            )
            .child(
                self.set_row(page, "service", cur, p, cx).child(label("服务")).child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .child(pill("svc-anthropic", "Anthropic", anthropic, Kind::Anthropic, cx))
                        .child(pill("svc-openai", "OpenAI 兼容", !anthropic, Kind::OpenAi, cx)),
                ),
            )
            .child(
                self.set_row(page, "url", cur, p, cx)
                    .child(label("地址"))
                    .child(boxed(div()).child(Input::new(&ui.url))),
            )
            .child(
                self.set_row(page, "key", cur, p, cx)
                    .child(label("API key"))
                    .child(div().flex_none().w(px(BOX_W)).child(Input::new(&ui.key)))
                    .child(div().ml(px(14.)).child(key_hint)),
            )
            .child(
                self.set_row(page, "model", cur, p, cx).child(label("默认模型")).child(model_box).child(hint(
                    if anthropic { "Enter 换一个；每次发送前还能换" } else { "每次发送前还能换" }.into(),
                )),
            )
            .child(
                self.set_row(page, "test", cur, p, cx)
                    .child(label("测试连接"))
                    .child(test)
                    .child(hint(format!("在这一行按 {} 再试", self.keymap.hint("settings.toggle")))),
            )
            .child(card)
    }

    /// 快捷键: the table itself is edited in a later step; for now where it lives.
    /// 快捷键: what the table holds; Enter opens it (设置 › 快捷键, [`AppView::keys_page`]).
    fn keys_section(&self, page: &Page, cur: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let line = tscope_service::key_center::summary(&self.keymap, &tscope_service::labels::codebook(&self.o.data));
        div().mt(px(44.)).flex().flex_col().child(self.section_head(5, page, p)).child(
            self.set_row(page, "keys", cur, p, cx)
                .min_h(px(52.))
                .gap(px(16.))
                .child(div().flex_1().min_w_0().truncate().child(line))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .text_color(p.muted)
                        .child(kbd(self.keymap.hint("settings.toggle"), p, t))
                        .child("打开整张表"),
                ),
        )
    }

    fn sources_section(&self, page: &Page, cur: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let km = &self.keymap;
        let action =
            |text: &'static str, key: String| div().flex().items_center().gap(px(6.)).child(text).child(kbd(key, p, t));
        div()
            .flex()
            .flex_col()
            .child(self.section_head(1, page, p))
            .children(page.sources.iter().enumerate().map(|(i, s)| {
                self.set_row(page, &format!("source:{i}"), cur, p, cx)
                    .min_h(px(54.))
                    .border_b_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(15.)).child(s.name.clone()))
                            .child(
                                div()
                                    .truncate()
                                    .font_family(t.mono.clone())
                                    .text_size(px(13.5))
                                    .text_color(p.muted)
                                    .child(s.path.clone()),
                            ),
                    )
                    .child(div().flex_none().text_size(px(13.5)).text_color(p.muted).child(s.count.clone()))
            }))
            .child(
                div()
                    .pt(px(12.))
                    .flex()
                    .gap(px(18.))
                    .text_size(px(13.5))
                    .text_color(p.muted)
                    .child(action("+ 添加目录", km.hint("settings.add_folder")))
                    .child(action("移除", km.hint("settings.remove")))
                    .child(action("重建索引", km.hint("settings.rebuild"))),
            )
    }

    fn send_section(&self, page: &Page, cur: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let head = self.section_head(3, page, p);
        let Some(m) = &page.model else { return div().flex().flex_col().child(head) };
        div()
            .flex()
            .flex_col()
            .child(head)
            .child(
                self.set_row(page, "confirm", cur, p, cx)
                    .child(div().flex_none().w(px(LABEL_W)).text_size(px(15.)).child("先给我看"))
                    .child(switch(m.confirm_first, p)),
            )
            .child(
                div()
                    .pt(px(2.))
                    .pb(px(10.))
                    .text_size(px(13.5))
                    .text_color(p.muted)
                    .child("第一次在一个项目里用模型功能时，先列出要发的内容、多少 token、多少钱，确认了才发。"),
            )
            .children(page.places.iter().enumerate().map(|(i, l)| {
                self.set_row(page, &format!("place:{i}"), cur, p, cx)
                    .min_h(px(44.))
                    .border_t_1()
                    .border_color(p.line)
                    .child(div().flex_1().min_w_0().truncate().text_size(px(15.)).child(l.name.clone()))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .gap(px(12.))
                            .text_size(px(13.))
                            .child(div().text_color(p.muted).child(l.when.clone()))
                            .child("恢复"),
                    )
            }))
    }

    fn look_section(&self, page: &Page, cur: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = &self.o.theme;
        let Some(ui) = &self.settings else { return div() };
        let (light, dark) = ui.swatches;
        let mini = |c: Palette| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(10.))
                .child(div().w(px(150.)).h(px(4.)).rounded(px(2.)).bg(c.line2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .child(div().w(px(40.)).h(px(5.)).rounded(px(2.)).bg(c.model))
                        .child(div().w(px(28.)).h(px(5.)).rounded(px(2.)).bg(c.tool))
                        .child(div().w(px(3.)).h(px(7.)).bg(c.fail)),
                )
        };
        let colors_on = cur == "colors";
        let swatches = div()
            .id("set-colors")
            .mx(px(-16.))
            .px(px(16.))
            .py(px(10.))
            .rounded(px(8.))
            .when(colors_on, |d| d.bg(p.sel))
            .flex()
            .gap(px(14.))
            .children(page.look.choices.iter().enumerate().map(|(i, c)| {
                let sw = match c.dark {
                    Some(true) => div().h(px(56.)).rounded(px(6.)).bg(dark.bg).child(mini(dark)),
                    Some(false) => div().h(px(56.)).rounded(px(6.)).bg(light.bg).child(mini(light)),
                    None => div()
                        .h(px(56.))
                        .rounded(px(6.))
                        .overflow_hidden()
                        .flex()
                        .bg(light.bg)
                        .child(div().w(relative(0.55)).child(mini(light)))
                        .child(div().flex_1().bg(dark.bg)),
                };
                let id = c.id.clone();
                div()
                    .id(("swatch", i))
                    .flex_1()
                    .min_w_0()
                    .p(px(8.))
                    .rounded(px(10.))
                    .border_1()
                    .when(c.on, |d| d.border_2())
                    .border_color(if c.on { p.ink } else { p.line2 })
                    .bg(p.card)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(config) = this.llm_config().or_else(|| this.o.config.clone()) {
                            let _ = tscope_service::theme::choose(&config, (id != "system").then_some(id.as_str()));
                            this.reload_theme(window, cx);
                            cx.notify();
                        }
                    }))
                    .child(sw)
                    .child(
                        div()
                            .pt(px(8.))
                            .text_size(px(13.5))
                            .when(c.on, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(c.label.clone()),
                    )
            }));
        div()
            .flex()
            .flex_col()
            .child(self.section_head(4, page, p))
            .child(swatches)
            .child(
                self.set_row(page, "font", cur, p, cx)
                    .min_h(px(50.))
                    .child(div().flex_none().w(px(LABEL_W)).text_size(px(15.)).child("字号"))
                    .child(div().flex_none().w(px(70.)).font_family(t.mono.clone()).child(Input::new(&ui.font)))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_end()
                            .text_size(px(13.))
                            .text_color(p.faint)
                            .child(page.look.font_note),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_h(px(48.))
                    .child(div().flex_none().w(px(LABEL_W)).text_size(px(15.)).child("终端版"))
                    .child(div().text_size(px(14.)).text_color(p.muted).child(page.look.terminal)),
            )
    }
}

fn switch(on: bool, p: Palette) -> Div {
    div()
        .flex_none()
        .w(px(40.))
        .h(px(22.))
        .rounded_full()
        .p(px(2.))
        .flex()
        .when(on, |d| d.justify_end().bg(p.ink))
        .when(!on, |d| d.bg(p.line2))
        .child(div().size(px(18.)).rounded_full().bg(p.bg))
}
