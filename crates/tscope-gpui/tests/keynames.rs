//! The desktop app and the terminal app name every key the same (shared/keys.toml): the table
//! in tests/keys/names.json is checked here from GPUI's keystrokes, and in
//! tui/test/keynames.test.ts from the bytes a terminal sends.

use gpui_kit::Keystroke;
use serde_json::Value;
use tscope_gpui::view::key_name;

#[test]
fn the_desktop_app_names_keys_as_the_terminal_does() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let table: Vec<Value> =
        serde_json::from_slice(&std::fs::read(root.join("tests/keys/names.json")).unwrap()).unwrap();
    for row in &table {
        // GPUI's parse keeps the text it was given for good.
        let text: &'static str = Box::leak(row["gpui"].as_str().unwrap().to_string().into_boxed_str());
        let ks = Keystroke::parse(text).unwrap();
        let got = key_name(&ks).map(|k| tscope_service::keymap::normalize(&k));
        assert_eq!(got.as_deref(), row["name"].as_str(), "{row}");
    }
}
