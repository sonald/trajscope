//! Colours, type and layout from `shared/theme.tokens.json` (generated from the v0.3 look by
//! `scripts/gen-tokens.py`). Default light; dark follows the system or `TSCOPE_THEME=dark`.

use gpui_kit::*;
use serde_json::Value;

pub const TOKENS: &str = include_str!("../../../shared/theme.tokens.json");

#[derive(Clone, Copy, Debug)]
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
}

fn hex(v: &Value, key: &str) -> Hsla {
    let s = v.get(key).and_then(Value::as_str).unwrap_or("#FF00FF");
    let n = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0xFF00FF);
    rgb(n).into()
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
        }
    }

    pub fn palette(&self, dark: bool) -> Palette {
        if dark { self.dark } else { self.light }
    }
}
