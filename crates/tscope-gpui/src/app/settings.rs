//! 设置 (05 M5-6, board Settings): 来源, 模型, 发送, 快捷键. The model's settings are the
//! service's (`llm.toml`, one row at a time with the keyboard as in the terminal app); the
//! key is typed here, kept in the keychain off the main thread, and never shown again.

use gpui_kit::base::input::InputEvent;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tscope_analysis::llm::Kind;
use tscope_service::llm::{SETTING_ROWS, Settings, settings_vm};

use super::{AppView, Screen, source_status};
use crate::theme::Palette;

/// The page's own state: which part is shown, its text boxes, what the last action said.
pub struct SettingsUi {
    pub tab: usize,
    /// A key moved the cursor: show it.
    keyed: bool,
    url: Entity<InputState>,
    key: Entity<InputState>,
    model: Entity<InputState>,
    /// After 保存 key: (went wrong, what happened).
    pub key_note: Option<(bool, String)>,
    /// After 测试连接.
    pub test_note: Option<(bool, String)>,
    work: Option<Task<()>>,
}

const TABS: [&str; 4] = ["来源", "模型", "发送", "快捷键"];

impl SettingsUi {
    /// The 地址 and API key boxes (tests).
    pub fn url_box(&self) -> &Entity<InputState> {
        &self.url
    }
    pub fn key_box(&self) -> &Entity<InputState> {
        &self.key
    }
}

impl AppView {
    /// The 设置 page, on 模型.
    pub fn enter_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_none() {
            let url = cx.new(|cx| InputState::new(window, cx).placeholder("https://api.anthropic.com"));
            let key = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("粘贴 API key，按 Enter 保存"));
            let model = cx.new(|cx| InputState::new(window, cx).placeholder("模型名"));
            cx.subscribe_in(&url, window, |this, input, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let v = input.read(cx).value().to_string();
                    this.edit_settings(|s| s.use_url(&v), window, cx);
                }
            })
            .detach();
            cx.subscribe_in(&model, window, |this, input, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let v = input.read(cx).value().to_string();
                    this.edit_settings(|s| s.use_model(&v), window, cx);
                }
            })
            .detach();
            cx.subscribe_in(&key, window, |this, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.save_key(window, cx);
                }
            })
            .detach();
            self.settings =
                Some(SettingsUi { tab: 1, keyed: false, url, key, model, key_note: None, test_note: None, work: None });
        }
        if let Some(ui) = &mut self.settings {
            ui.tab = 1;
            ui.test_note = None;
        }
        self.screen = Screen::Settings;
        self.cursor = 0;
        if let Some(ui) = &mut self.settings {
            ui.keyed = false;
        }
        self.fill_boxes(window, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A key was used on the page: the cursor shows from now on.
    pub(super) fn settings_keyed(&mut self) {
        if let Some(ui) = &mut self.settings
            && self.screen == Screen::Settings
        {
            ui.keyed = true;
        }
    }

    fn llm_settings(&self) -> Option<(std::path::PathBuf, Settings)> {
        let config = self.o.llm.as_ref()?.config.clone();
        let s = Settings::load(&config).unwrap_or_default();
        Some((config, s))
    }

    /// The address and model boxes show what is saved.
    fn fill_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((_, s)), Some(ui)) = (self.llm_settings(), &self.settings) else { return };
        let (url, model) = (ui.url.clone(), ui.model.clone());
        url.update(cx, |b, cx| b.set_value(s.provider.base_url.clone(), window, cx));
        model.update(cx, |b, cx| b.set_value(s.provider.model.clone(), window, cx));
    }

    /// A text box in the page has the keys.
    pub(super) fn settings_typing(&self, window: &Window, cx: &App) -> bool {
        self.settings.as_ref().is_some_and(|ui| {
            [&ui.url, &ui.key, &ui.model].iter().any(|b| b.read(cx).focus_handle(cx).is_focused(window))
        })
    }

    fn edit_settings(&mut self, f: impl FnOnce(&mut Settings), window: &mut Window, cx: &mut Context<Self>) {
        let Some((config, mut s)) = self.llm_settings() else { return };
        f(&mut s);
        if let Err(e) = s.save(&config) {
            self.notice = Some(format!("设置存不下：{e:#}"));
        }
        self.fill_boxes(window, cx);
        cx.notify();
    }

    /// Row `row` of the settings a keyboard changes (as in the terminal app).
    pub fn toggle_setting(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((config, _)) = self.llm_settings() else { return };
        if let Err(e) = tscope_service::llm::toggle_setting(&config, row) {
            self.notice = Some(format!("设置存不下：{e:#}"));
        }
        self.fill_boxes(window, cx);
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

    pub(super) fn settings_page(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = &self.o.theme;
        let tab = self.settings.as_ref().map_or(1, |ui| ui.tab);
        let subnav = div().flex_none().w(px(200.)).flex().flex_col().gap(px(2.)).pt(px(4.)).children(
            TABS.iter().enumerate().map(|(i, name)| {
                let on = i == tab;
                div()
                    .id(("settings-tab", i))
                    .flex()
                    .items_center()
                    .h(px(44.))
                    .px(px(14.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.sel).font_weight(FontWeight::MEDIUM))
                    .text_color(if on { p.ink } else { p.muted })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(ui) = &mut this.settings {
                            ui.tab = i;
                        }
                        cx.notify();
                    }))
                    .child(*name)
            }),
        );
        let body = match tab {
            0 => self.sources_part(p),
            3 => keys_part(p),
            _ => self.model_part(p, cx),
        };
        div()
            .id("settings")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .px(px(56.))
            .py(px(40.))
            .flex()
            .flex_col()
            .gap(px(32.))
            .child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child("设置"))
            .child(
                div().flex().gap(px(56.)).child(subnav).child(body.flex_1().min_w_0().max_w(px(t.body_max.min(560.)))),
            )
    }

    fn sources_part(&self, p: Palette) -> Div {
        let t = &self.o.theme;
        div().flex().flex_col().gap(px(12.)).child(section_head("来源", "这些文件夹里的会话会被读进来。", p)).children(
            self.job_state.sources.iter().map(|s| {
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(16.))
                    .py(px(14.))
                    .border_b_1()
                    .border_color(p.line)
                    .child(div().flex_none().w(px(110.)).child(tscope_service::sources::label(s.source.harness)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(t.mono.clone())
                            .text_size(px(13.5))
                            .text_color(p.faint)
                            .child(s.source.shown_path(self.o.home.as_deref())),
                    )
                    .child(div().flex_none().text_size(px(13.5)).text_color(p.muted).child(source_status(s)))
            }),
        )
    }

    fn model_part(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let (Some((_, s)), Some(ui)) = (self.llm_settings(), &self.settings) else {
            return div().text_color(p.muted).child("找不到配置目录（TSCOPE_CONFIG_DIR），设置存不下来。");
        };
        let vm = settings_vm(&s);
        let t = &self.o.theme;
        // The keyboard's row, once a key moved it.
        let cur = |row: usize| ui.keyed && self.cursor == row;
        let ring = move |d: Stateful<Div>, row: usize| {
            d.when(cur(row), |d| d.border_1().border_color(p.accent).rounded(px(8.)))
        };
        let label = |text: &'static str| div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(text);
        let hint = |text: String, bad: bool| {
            div().text_size(px(13.5)).text_color(if bad { p.bad } else { p.faint }).child(text)
        };
        let switch_row = |id: &'static str, row: usize, title: &'static str, on: bool, cx: &mut Context<Self>| {
            ring(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .min_h(px(52.))
                    .px(px(4.))
                    .border_b_1()
                    .border_color(p.line)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle_setting(row, window, cx)))
                    .child(div().flex_1().child(title))
                    .child(switch(on, p)),
                row,
            )
        };
        let radio = |id: &'static str, text: &'static str, on: bool, kind: Kind, cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex_1()
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(44.))
                .px(px(14.))
                .rounded(px(8.))
                .border_1()
                .border_color(if on { p.ink } else { p.line2 })
                .bg(p.card)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| this.edit_settings(|s| s.use_kind(kind), window, cx)))
                .child(dot(on, p))
                .child(text)
        };
        let anthropic = vm.kind == Kind::Anthropic;
        let service = ring(
            div().id("settings-service").flex().flex_col().gap(px(8.)).child(label("服务")).child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(radio("svc-anthropic", "Anthropic", anthropic, Kind::Anthropic, cx))
                    .child(radio("svc-openai", "OpenAI 兼容", !anthropic, Kind::OpenAi, cx)),
            ),
            1,
        );
        let models = if anthropic {
            div().flex().flex_wrap().gap(px(8.)).children(vm.models.iter().enumerate().map(|(i, m)| {
                let on = *m == vm.model;
                let name = m.clone();
                div()
                    .id(("model", i))
                    .h(px(40.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if on { p.ink } else { p.line2 })
                    .bg(p.card)
                    .cursor_pointer()
                    .font_family(t.mono.clone())
                    .text_size(px(14.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let name = name.clone();
                        this.edit_settings(move |s| s.use_model(&name), window, cx)
                    }))
                    .child(m.clone())
            }))
        } else {
            div().child(Input::new(&ui.model))
        };
        let key_hint = match &ui.key_note {
            Some((bad, text)) => hint(text.clone(), *bad),
            None if vm.key_set || vm.key.starts_with("用环境") => hint(vm.key.clone(), false),
            None => hint("还没有 key。存在系统钥匙串里，这里不再显示".into(), vm.enabled),
        };
        let test = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .child(
                button("settings-test", "测试连接", p).on_click(cx.listener(|this, _, _, cx| this.test_connection(cx))),
            )
            .children(ui.test_note.clone().map(|(bad, text)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(if bad { p.bad } else { p.muted })
                    .when(!bad && !text.starts_with("正在"), |d| {
                        d.child(Icon::new(IconName::Check).size(px(16.)).text_color(p.muted))
                    })
                    .child(text)
            }));
        let model_section = div()
            .flex()
            .flex_col()
            .gap(px(22.))
            .child(section_head("模型", "用你自己的 API key。没打开 LLM 功能时，什么都不会发出去。", p))
            .child(switch_row("settings-on", 0, "打开 LLM 功能（问这条会话、回合摘要）", vm.enabled, cx))
            .child(service)
            .child(div().flex().flex_col().gap(px(8.)).child(label("地址")).child(Input::new(&ui.url)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(label("API key"))
                    .child(
                        div().flex().gap(px(12.)).child(div().flex_1().min_w_0().child(Input::new(&ui.key))).child(
                            button("settings-key", if vm.key_set { "更换" } else { "保存" }, p)
                                .on_click(cx.listener(|this, _, window, cx| this.save_key(window, cx))),
                        ),
                    )
                    .child(key_hint),
            )
            .child(ring(
                div().id("settings-model").flex().flex_col().gap(px(8.)).child(label("默认模型")).child(models),
                2,
            ))
            .child(test);
        let sending = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .pt(px(32.))
            .border_t_1()
            .border_color(p.line)
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child("发送"))
            .child(switch_row(
                "settings-confirm",
                3,
                "第一次在一个项目里用时，先给我看发什么、多少钱",
                vm.confirm_first,
                cx,
            ))
            .when(vm.confirmed > 0, |d| d.child(hint(format!("{} 个项目勾了“以后不用再问”", vm.confirmed), false)));
        div().flex().flex_col().gap(px(40.)).child(model_section).child(sending)
    }
}

/// The keys of the whole app.
fn keys_part(p: Palette) -> Div {
    let keys = [
        ("h s d t ,", "主页 / 会话 / 数据集 / 统计 / 设置"),
        ("/", "搜索全部会话"),
        ("j k", "上下移动"),
        ("Enter", "打开"),
        ("Esc", "回去"),
        ("?", "阅读器里的快捷键"),
        ("a", "阅读器里问这条会话；统计、审查页里用一句话写查询"),
        ("s", "阅读器里让模型写回合摘要"),
    ];
    div().flex().flex_col().gap(px(10.)).child(section_head("快捷键", "", p)).children(
        keys.iter().map(|(k, what)| {
            div().flex().gap(px(16.)).child(div().w(px(120.)).text_color(p.muted).child(*k)).child(*what)
        }),
    )
}

fn section_head(title: &'static str, sub: &'static str, p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title))
        .when(!sub.is_empty(), |d| d.child(div().text_color(p.muted).child(sub)))
}

fn switch(on: bool, p: Palette) -> Div {
    div()
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .rounded_full()
        .p(px(2.))
        .flex()
        .when(on, |d| d.justify_end().bg(p.ink))
        .when(!on, |d| d.bg(p.line2))
        .child(div().size(px(16.)).rounded_full().bg(p.bg))
}

fn dot(on: bool, p: Palette) -> Div {
    div()
        .flex_none()
        .size(px(16.))
        .rounded_full()
        .border_1()
        .border_color(if on { p.ink } else { p.line2 })
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.child(div().size(px(8.)).rounded_full().bg(p.ink)))
}

fn button(id: &'static str, text: &'static str, p: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(44.))
        .px(px(18.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(p.line2)
        .cursor_pointer()
        .hover(|s| s.bg(p.sel))
        .font_weight(FontWeight::MEDIUM)
        .child(text)
}

/// Rows a keyboard moves over on this page.
pub const ROWS: usize = SETTING_ROWS.len();
