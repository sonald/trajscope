//! Colours, type and layout from `shared/theme.tokens.json` (generated from the v4 look by
//! `scripts/gen-tokens.py`). Default light; dark follows the system. A chosen theme (06 M6-12,
//! `tscope_service::theme`: `TSCOPE_THEME` or `tscope theme use`) replaces the colours, and its
//! base fixes light or dark.

use gpui_kit::*;
use serde_json::Value;

pub const TOKENS: &str = include_str!("../../../shared/theme.tokens.json");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub bg: Hsla,
    pub side: Hsla,
    pub card: Hsla,
    pub sel: Hsla,
    pub line: Hsla,
    pub line2: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub bad: Hsla,
    pub bad_soft: Hsla,
    pub code: Hsla,
    /// v4 (design/gen/v4/look4.py): time away and empty tracks.
    pub away: Hsla,
    pub track: Hsla,
    /// The data colours: the model working, a tool running (tool2: other turns), a check that
    /// did not pass, a background task.
    pub model: Hsla,
    pub tool: Hsla,
    pub tool2: Hsla,
    pub fail: Hsla,
    pub bgtask: Hsla,
    /// A diff's added and removed lines: bars and row tints (never blue or green).
    pub add_bar: Hsla,
    pub del_bar: Hsla,
    pub add_bg: Hsla,
    pub del_bg: Hsla,
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub light: Palette,
    pub dark: Palette,
    pub sans: SharedString,
    pub mono: SharedString,
    pub body: f32,
    pub small: f32,
    pub title: f32,
    pub mono_size: f32,
    pub top_bar: f32,
    pub outline: f32,
    pub body_max: f32,
    pub detail: f32,
    /// The chosen theme's name; none: the system's light or dark.
    pub chosen: Option<String>,
    /// Its colours are not the built-in light or dark ones: the input widgets are given them too.
    pub custom: bool,
}

fn hex(v: &Value, key: &str) -> Hsla {
    let s = v.get(key).and_then(Value::as_str).unwrap_or("#FF00FF");
    rgb(tscope_service::theme::rgb(s).unwrap_or(0xFF00FF)).into()
}

fn palette(v: &Value) -> Palette {
    Palette {
        bg: hex(v, "bg"),
        side: hex(v, "side"),
        card: hex(v, "card"),
        sel: hex(v, "sel"),
        line: hex(v, "line"),
        line2: hex(v, "line2"),
        ink: hex(v, "ink"),
        muted: hex(v, "muted"),
        faint: hex(v, "faint"),
        accent: hex(v, "accent"),
        bad: hex(v, "bad"),
        bad_soft: hex(v, "bad_soft"),
        code: hex(v, "code"),
        away: hex(v, "away"),
        track: hex(v, "track"),
        model: hex(v, "model"),
        tool: hex(v, "tool"),
        tool2: hex(v, "tool2"),
        fail: hex(v, "fail"),
        bgtask: hex(v, "bgtask"),
        add_bar: hex(v, "add_bar"),
        del_bar: hex(v, "del_bar"),
        add_bg: hex(v, "add_bg"),
        del_bg: hex(v, "del_bg"),
    }
}

impl Theme {
    /// `installed` lists the font families on this machine; the first listed token family that
    /// is installed wins.
    pub fn load(installed: &[String]) -> Theme {
        let v: Value = serde_json::from_str(TOKENS).expect("theme tokens");
        let pick = |key: &str| -> SharedString {
            let fams: Vec<&str> =
                v["fonts"][key].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            fams.iter()
                .find(|f| installed.iter().any(|i| i == *f))
                .or(fams.first())
                .map(|s| SharedString::from(s.to_string()))
                .unwrap_or_else(|| "sans-serif".into())
        };
        let num = |a: &str, b: &str| v[a][b].as_f64().unwrap_or(0.0) as f32;
        Theme {
            light: palette(&v["light"]),
            dark: palette(&v["dark"]),
            sans: pick("sans"),
            mono: pick("mono"),
            body: num("type", "body"),
            small: num("type", "small"),
            title: num("type", "title"),
            mono_size: num("type", "mono"),
            top_bar: num("layout", "top_bar"),
            outline: num("layout", "outline"),
            body_max: num("layout", "body_max"),
            detail: num("layout", "detail"),
            chosen: None,
            custom: false,
        }
    }

    /// With a chosen theme's colours (none: as loaded). Gives the light or dark it fixes.
    pub fn with_chosen(mut self, t: Option<&tscope_service::theme::Theme>) -> (Theme, Option<bool>) {
        let Some(t) = t else { return (self, None) };
        let p = palette(&serde_json::to_value(&t.colors).unwrap_or_default());
        self.custom = p != self.palette(t.dark);
        (self.light, self.dark) = (p, p);
        self.chosen = Some(t.name.clone());
        (self, Some(t.dark))
    }

    pub fn palette(&self, dark: bool) -> Palette {
        if dark { self.dark } else { self.light }
    }
}

/// The input widgets (gpui-component) in the same light or dark, and with a chosen theme's
/// colours when it has its own.
pub fn sync_components(theme: &Theme, dark: bool, cx: &mut App) {
    use gpui_kit::component::{Theme as ComponentTheme, ThemeMode};
    if !cx.has_global::<ComponentTheme>() {
        return;
    }
    ComponentTheme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    if theme.custom {
        let p = theme.palette(dark);
        ComponentTheme::update(cx, |t| {
            let c = &mut t.colors;
            (c.background, c.foreground, c.caret) = (p.card, p.ink, p.ink);
            (c.input, c.border, c.ring) = (p.line2, p.line, p.accent);
            (c.muted_foreground, c.primary) = (p.muted, p.accent);
            (c.selection, c.accent) = (p.sel, p.sel);
        });
    }
}
