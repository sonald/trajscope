//! 06 M6-12 主题: built-in and user theme files, which one is chosen, and whether text on each
//! background can be read at true colour and at 256 colours (as the terminal app draws it).

use tscope_service::theme::{self, KEYS};

#[test]
fn the_built_in_themes_read_at_true_colour_and_256() {
    let all = theme::builtin();
    assert_eq!(all.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["浅色", "深色", "高对比"]);
    for t in &all {
        assert_eq!(t.colors.len(), KEYS.len());
        assert!(t.notes.is_empty(), "{}: {:?}", t.name, t.notes);
        assert_eq!(theme::problems(t), Vec::<String>::new(), "{}", t.name);
    }
}

#[test]
fn a_users_theme_fills_in_from_its_base_and_says_what_was_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let themes = dir.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();
    std::fs::write(
        themes.join("paper.json"),
        r##"{"name": "纸", "base": "light", "bg": "#F4ECD8", "accent": "blue", "glow": "#FFFFFF"}"##,
    )
    .unwrap();
    std::fs::write(themes.join("broken.json"), "{not json").unwrap();
    std::fs::write(themes.join("notes.txt"), "not a theme").unwrap();

    let read = theme::user_themes(dir.path());
    assert_eq!(read.len(), 2, "only .json files");
    let (bad, good): (Vec<_>, Vec<_>) = read.into_iter().partition(Result::is_err);
    assert!(bad[0].as_ref().unwrap_err().1.contains("不是 JSON"));
    let paper = good.into_iter().next().unwrap().unwrap();
    assert_eq!((paper.name.as_str(), paper.dark), ("纸", false));
    assert_eq!(paper.colors["bg"], "#F4ECD8");
    let light = &theme::builtin()[0];
    assert_eq!(paper.colors["accent"], light.colors["accent"], "not a colour: the base's");
    assert_eq!(paper.colors["ink"], light.colors["ink"], "left out: the base's");
    assert_eq!(paper.notes, ["accent 要写成 #rrggbb，用了浅色的", "不认识 glow，没用"]);

    // Found by name or file name, the user's first; the built-in ones by English name too.
    assert_eq!(theme::find(Some(dir.path()), "paper").unwrap().name, "纸");
    assert_eq!(theme::find(Some(dir.path()), "纸").unwrap().name, "纸");
    assert_eq!(theme::find(Some(dir.path()), "Dark").unwrap().name, "深色");
    assert_eq!(theme::find(None, "high-contrast").unwrap().name, "高对比");
    assert!(theme::find(Some(dir.path()), "nope").is_none());
    assert_eq!(theme::all(Some(dir.path())).len(), 4);
}

#[test]
fn choosing_a_theme_is_kept_in_appearance_toml() {
    if std::env::var_os("TSCOPE_THEME").is_some() {
        return; // the environment chooses; this test is about the file
    }
    let dir = tempfile::tempdir().unwrap();
    let c = Some(dir.path());
    assert_eq!(theme::chosen(c), (None, None), "nothing chosen: follow the system");
    theme::choose(dir.path(), Some("dark")).unwrap();
    assert_eq!(theme::chosen_name(c).as_deref(), Some("深色"));
    assert_eq!(theme::chosen(c).0.unwrap().name, "深色");
    assert!(theme::choose(dir.path(), Some("nope")).unwrap_err().to_string().contains("没有叫 nope 的主题"));
    // A name that went away (the file was deleted): said so, and the system's.
    std::fs::write(dir.path().join("appearance.toml"), "theme = \"gone\"\n").unwrap();
    assert_eq!(theme::chosen(c), (None, Some("没有叫 gone 的主题，按系统的浅色或深色".into())));
    theme::choose(dir.path(), None).unwrap();
    assert!(!dir.path().join("appearance.toml").exists());
}

#[test]
fn a_theme_that_cannot_be_read_is_reported_at_each_depth() {
    let dim = theme::parse(r##"{"base": "dark", "muted": "#3A3D45", "sel": "#1A1B1E"}"##, "dim").unwrap();
    let p = theme::problems(&dim);
    assert!(p.iter().any(|l| l.starts_with("真彩下次要文字和底色（muted / bg）对比")), "{p:?}");
    assert!(p.iter().any(|l| l.starts_with("256 色下次要文字和底色")), "{p:?}");
    assert!(p.contains(&"256 色下选中（sel）和底色（bg）成了同一个颜色".to_string()), "{p:?}");
    // The reduction is tui's: a few colours by hand.
    assert_eq!(theme::to256(0xFFFFFF), (231, 0xFFFFFF));
    assert_eq!(theme::to256(0x000000), (16, 0x000000));
    assert_eq!(theme::to256(0x808080), (244, 0x808080));
    assert_eq!(theme::to256(0x2D59B5), (16 + 6 + 3, 0x005FAF));
}
