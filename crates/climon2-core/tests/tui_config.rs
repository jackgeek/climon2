//! #849: the `tui` section of `config.toml` (SET-01, SET-02 and SET-04's
//! start-up refusals, and the amended CFG-01, Contract layer). Every
//! expectation is written here from docs/for-humans/guide/configuration.md
//! and docs/tui/keyboard.md, never taken from the code under test.
use climon2_core::{
    config::{
        AttachConfig, ConfigError, ExecConfig, MonitorConfig,
        tui::{
            Background, COMMAND_IDS, Color, ColorSetting, Horizontal, KeyMode, StatusItem,
            StatusItemKind, Style, TuiSettings, Vertical, Width,
        },
    },
    keys::Key,
};
use std::ffi::OsStr;

fn tui(text: &str) -> TuiSettings {
    MonitorConfig::parse(text.as_bytes())
        .unwrap_or_else(|error| panic!("{text}: {error}"))
        .tui()
        .clone()
}

/// The monitor's refusal of `text`, which `exec` makes too and `attach`
/// never does.
fn refusal(text: &str) -> String {
    let Err(ConfigError::Invalid(detail)) = MonitorConfig::parse(text.as_bytes()) else {
        panic!("{text}: not refused");
    };
    assert_eq!(
        ExecConfig::parse(text.as_bytes()),
        Err(ConfigError::Invalid(detail.clone())),
        "{text}"
    );
    assert!(AttachConfig::parse(text.as_bytes()).is_ok(), "{text}");
    detail
}

fn key(text: &str) -> Key {
    Key::parse(text).unwrap()
}

const fn style(color: Color, bold: bool, inverted: bool, italic: bool) -> Style {
    Style {
        color,
        bold,
        inverted,
        italic,
    }
}

const fn ansi(index: u8) -> Color {
    Color::Ansi(index)
}

/// SET-02, CFG-01: a missing section, table or field takes the documented
/// default, every one of them.
#[test]
fn set02_every_default_is_the_documented_one() {
    let defaults = TuiSettings::default();
    for text in [
        "",
        "[tui]",
        "[tui.theme]\n[tui.theme.status]\n[tui.keys.bindings]\n[tui.toast.margin]",
    ] {
        assert_eq!(tui(text), defaults, "{text}");
    }
    assert!(defaults.show_key_hints && defaults.animations);
    assert_eq!(defaults.color, ColorSetting::Auto);
    assert_eq!(
        (defaults.session_drawer.small, defaults.session_drawer.large),
        (Width::Percent(20), Width::Percent(80))
    );
    let ms = defaults.animation_ms;
    assert_eq!(
        [
            ms.drawer_slide,
            ms.drawer_text_fade_out,
            ms.drawer_text_fade_in,
            ms.toast_border,
            ms.toast_hold,
            ms.toast_fade
        ],
        [150, 100, 100, 400, 2000, 300]
    );
    assert_eq!(
        defaults.toast.position,
        (Vertical::Bottom, Horizontal::Right)
    );
    assert_eq!(
        (defaults.toast.margin_rows, defaults.toast.margin_columns),
        (1, 2)
    );
    assert_eq!(defaults.status_bar, None);
    assert_eq!(defaults.keys.mode, KeyMode::Direct);
    assert!(defaults.keys.bindings.is_empty());
    let (yellow, red, green, blue, magenta, cyan, grey) = (
        ansi(3),
        ansi(1),
        ansi(2),
        ansi(4),
        ansi(5),
        ansi(6),
        ansi(8),
    );
    let plain = |color| style(color, false, false, false);
    let status = defaults.theme.status;
    assert_eq!(
        [
            status.needs_attention,
            status.acknowledged,
            status.running,
            status.idle,
            status.failed,
            status.succeeded,
            status.starting,
            status.awaiting_resources,
            status.unavailable,
            status.disconnected,
            status.link_lost,
            status.on_hold,
            status.upgrade,
            status.link_disconnected,
            status.dialling,
            status.terminating,
            status.removing,
            status.relay_full,
            status.pair_again,
        ],
        [
            style(yellow, true, true, false),
            style(cyan, false, true, false),
            style(blue, false, true, false),
            style(Color::Default, false, true, false),
            plain(red),
            plain(green),
            plain(grey),
            plain(grey),
            plain(red),
            plain(grey),
            plain(red),
            plain(grey),
            plain(magenta),
            plain(grey),
            plain(cyan),
            plain(red),
            plain(grey),
            plain(grey),
            plain(grey),
        ]
    );
    let toast = defaults.theme.toast;
    assert_eq!(
        [toast.copy, toast.overflow, toast.notice, toast.hint],
        [cyan, grey, grey, magenta]
    );
    let drawer = defaults.theme.drawer;
    assert_eq!(
        [
            drawer.styles.highlight,
            drawer.styles.selected,
            drawer.styles.title,
            drawer.styles.separator
        ],
        [
            style(Color::Default, false, true, false),
            style(magenta, true, false, false),
            style(Color::Default, true, false, false),
            plain(grey),
        ]
    );
    assert_eq!(drawer.background, Background::Auto);
    let palette = defaults.theme.palette;
    assert_eq!(
        [
            palette.r#match,
            palette.highlight,
            palette.keys,
            palette.unavailable
        ],
        [
            style(yellow, true, false, false),
            style(Color::Default, false, true, false),
            plain(Color::Default),
            style(Color::Default, false, false, true),
        ]
    );
    let bar = defaults.theme.bar;
    assert_eq!(
        [bar.control, bar.mode, bar.error],
        [plain(Color::Default), plain(cyan), plain(red)]
    );
}

/// SET-01: every setting accepts each end of its range.
#[test]
fn set01_every_setting_accepts_its_limits() {
    let text = r##"
        [tui]
        show_key_hints = false
        animations = false
        color = "never"
        [tui.chrome_dimensions.session_drawer]
        small = { width = 8 }
        large = { width = 65535 }
        [tui.animation_ms]
        drawer_slide = 0
        drawer_text_fade_out = 5000
        drawer_text_fade_in = 0
        toast_border = 5000
        toast_hold = 0
        toast_fade = 5000
        [tui.toast]
        position = "top-left"
        margin = { rows = 0, columns = 10 }
        [tui.theme.status]
        running = { color = "color(0)", bold = true, inverted = false, italic = true }
        failed = { color = "#FfA0b1" }
        [tui.theme.toast]
        copy = { color = "color(255)" }
        [tui.theme.drawer]
        background = "default"
        [tui.keys]
        mode = "prefixed"
    "##;
    let settings = tui(text);
    assert!(!settings.show_key_hints && !settings.animations);
    assert_eq!(settings.color, ColorSetting::Never);
    assert_eq!(
        (settings.session_drawer.small, settings.session_drawer.large),
        (Width::Cells(8), Width::Cells(65535))
    );
    let ms = settings.animation_ms;
    assert_eq!(
        [
            ms.drawer_slide,
            ms.drawer_text_fade_out,
            ms.drawer_text_fade_in,
            ms.toast_border,
            ms.toast_hold,
            ms.toast_fade
        ],
        [0, 5000, 0, 5000, 0, 5000]
    );
    assert_eq!(settings.toast.position, (Vertical::Top, Horizontal::Left));
    assert_eq!(
        (settings.toast.margin_rows, settings.toast.margin_columns),
        (0, 10)
    );
    assert_eq!(
        settings.theme.status.running,
        style(Color::Indexed(0), true, false, true)
    );
    assert_eq!(
        settings.theme.status.failed,
        style(Color::Rgb(0xff, 0xa0, 0xb1), false, false, false)
    );
    assert_eq!(settings.theme.toast.copy, Color::Indexed(255));
    assert_eq!(
        settings.theme.drawer.background,
        Background::Color(Color::Default)
    );
    assert_eq!(settings.keys.mode, KeyMode::Prefixed);
    let widths = tui(
        "[tui.chrome_dimensions.session_drawer]\nsmall = { width = \"1%\" }\nlarge = { width = \"100%\" }",
    );
    assert_eq!(
        (widths.session_drawer.small, widths.session_drawer.large),
        (Width::Percent(1), Width::Percent(100))
    );
    for (name, expected) in [
        ("top-left", (Vertical::Top, Horizontal::Left)),
        ("top-middle", (Vertical::Top, Horizontal::Middle)),
        ("top-right", (Vertical::Top, Horizontal::Right)),
        ("center-left", (Vertical::Center, Horizontal::Left)),
        ("center-middle", (Vertical::Center, Horizontal::Middle)),
        ("center-right", (Vertical::Center, Horizontal::Right)),
        ("bottom-left", (Vertical::Bottom, Horizontal::Left)),
        ("bottom-middle", (Vertical::Bottom, Horizontal::Middle)),
        ("bottom-right", (Vertical::Bottom, Horizontal::Right)),
    ] {
        let position = tui(&format!("tui.toast.position = \"{name}\""))
            .toast
            .position;
        assert_eq!(position, expected, "{name}");
    }
    let tint = tui("tui.theme.drawer.background = \"bright-blue\"");
    assert_eq!(
        tint.theme.drawer.background,
        Background::Color(Color::Ansi(12))
    );
    let auto = tui("tui.theme.drawer.background = \"auto\"");
    assert_eq!(auto.theme.drawer.background, Background::Auto);
}

/// SET-01: one beyond each limit and a wrong type exit with the listed
/// message, naming the setting by its full path.
#[test]
fn set01_each_fault_is_refused_with_the_listed_message() {
    let position = "must be one of top-left, top-middle, top-right, center-left, center-middle, center-right, bottom-left, bottom-middle, bottom-right";
    let drawer = "must be 8 to 65535 cells or \"1%\" to \"100%\"";
    let mut cases = vec![
        (
            "tui.show_key_hints = \"true\"".to_owned(),
            "tui.show_key_hints must be true or false".to_owned(),
        ),
        (
            "tui.animations = 1".to_owned(),
            "tui.animations must be true or false".to_owned(),
        ),
        (
            "tui.color = \"always\"".to_owned(),
            "tui.color must be \"auto\" or \"never\"".to_owned(),
        ),
        (
            "tui.color = false".to_owned(),
            "tui.color must be \"auto\" or \"never\"".to_owned(),
        ),
        (
            "tui.toast.position = \"bottom\"".to_owned(),
            format!("tui.toast.position {position}"),
        ),
        (
            "tui.toast.position = 3".to_owned(),
            format!("tui.toast.position {position}"),
        ),
        (
            "tui.toast.margin.rows = 11".to_owned(),
            "tui.toast.margin.rows must be an integer from 0 to 10".to_owned(),
        ),
        (
            "tui.toast.margin.columns = -1".to_owned(),
            "tui.toast.margin.columns must be an integer from 0 to 10".to_owned(),
        ),
        (
            "tui.toast.margin = 1".to_owned(),
            "tui.toast.margin must be a table".to_owned(),
        ),
        (
            "tui.keys.mode = \"direct \"".to_owned(),
            "tui.keys.mode must be \"direct\" or \"prefixed\"".to_owned(),
        ),
        ("tui = 1".to_owned(), "tui must be a table".to_owned()),
        (
            "tui.theme.status.running.color = \"blu\"".to_owned(),
            "tui.theme.status.running.color is not a colour: \"blu\"".to_owned(),
        ),
        (
            "tui.theme.status.running.color = 4".to_owned(),
            "tui.theme.status.running.color is not a colour: 4".to_owned(),
        ),
        (
            "tui.theme.drawer.highlight.bold = \"yes\"".to_owned(),
            "tui.theme.drawer.highlight.bold must be true or false".to_owned(),
        ),
        (
            "tui.theme.palette.match.italic = 0".to_owned(),
            "tui.theme.palette.match.italic must be true or false".to_owned(),
        ),
        (
            "tui.theme.bar.error.inverted = []".to_owned(),
            "tui.theme.bar.error.inverted must be true or false".to_owned(),
        ),
        (
            "tui.theme.toast.hint.color = \"color(256)\"".to_owned(),
            "tui.theme.toast.hint.color is not a colour: \"color(256)\"".to_owned(),
        ),
        (
            "tui.theme.drawer.background = \"none\"".to_owned(),
            "tui.theme.drawer.background is not a colour: \"none\"".to_owned(),
        ),
        (
            "tui.theme.status.idle = \"blue\"".to_owned(),
            "tui.theme.status.idle must be a table".to_owned(),
        ),
    ];
    for name in [
        "drawer_slide",
        "drawer_text_fade_out",
        "drawer_text_fade_in",
        "toast_border",
        "toast_hold",
        "toast_fade",
    ] {
        let expected = format!("tui.animation_ms.{name} must be an integer from 0 to 5000");
        for wrong in ["5001", "-1", "\"100\"", "1.5"] {
            cases.push((
                format!("tui.animation_ms.{name} = {wrong}"),
                expected.clone(),
            ));
        }
    }
    for size in ["small", "large"] {
        let expected = format!("tui.chrome_dimensions.session_drawer.{size}.width {drawer}");
        for wrong in [
            "7", "65536", "0", "\"0%\"", "\"101%\"", "\"5.5%\"", "\"05%\"", "\" 5%\"", "\"5\"",
            "true",
        ] {
            cases.push((
                format!("tui.chrome_dimensions.session_drawer.{size}.width = {wrong}"),
                expected.clone(),
            ));
        }
    }
    for (text, expected) in cases {
        assert_eq!(refusal(&text), expected, "{text}");
    }
}

/// SET-01: only the first error is reported.
#[test]
fn set01_only_the_first_error_is_reported() {
    let text = "[tui]\nshow_key_hints = 1\nanimations = 1\ncolor = 1";
    assert_eq!(refusal(text), "tui.show_key_hints must be true or false");
}

/// SET-02: unknown fields, statuses and command IDs are ignored, whatever
/// their value, and a style's missing fields keep their defaults.
#[test]
fn set02_unknown_names_are_ignored_and_styles_merge_field_by_field() {
    let text = r#"
        [tui]
        future = 1
        [tui.theme.status]
        sleeping = { color = "nope" }
        running = { bold = true, future = 1 }
        [tui.keys.bindings]
        "no.such.command" = "Ctrl+C"
        "also.unknown" = 5
    "#;
    let settings = tui(text);
    let mut expected = TuiSettings::default();
    expected.theme.status.running.bold = true;
    assert_eq!(settings, expected);
}

/// SET-02: `NO_COLOR` set to anything nonempty is `"never"`; an invalid
/// `color` still fails whatever it holds.
#[test]
fn set02_no_color_means_never_but_an_invalid_color_still_fails() {
    let auto = tui("tui.color = \"auto\"").color;
    assert!(auto.colours(None));
    assert!(auto.colours(Some(OsStr::new(""))));
    assert!(!auto.colours(Some(OsStr::new("1"))));
    assert!(!tui("tui.color = \"never\"").color.colours(None));
    refusal("tui.color = \"Never\"");
}

/// The keys the settings give each command, in order.
fn bindings(text: &str) -> Vec<(&'static str, Vec<String>)> {
    tui(text)
        .keys
        .bindings
        .into_iter()
        .map(|(id, keys)| (id, keys.iter().map(ToString::to_string).collect()))
        .collect()
}

/// SET-01, SET-03 (settings only): a command takes a key, a list of up to
/// two keys or `[]`; spellings of one key are one key.
#[test]
fn set01_bindings_take_a_key_a_list_or_none() {
    let text = r#"
        [tui.keys.bindings]
        "clipboard.copy" = "ctrl+y"
        "sessions.large" = ["Ctrl+G", "G"]
        "session.delete" = []
        "exit" = ["shift+ctrl+q", "Ctrl+Shift+Q"]
    "#;
    assert_eq!(
        bindings(text),
        vec![
            ("clipboard.copy", vec!["Ctrl+Y".to_owned()]),
            ("exit", vec!["Ctrl+Shift+Q".to_owned()]),
            ("session.delete", vec![]),
            ("sessions.large", vec!["Ctrl+G".to_owned(), "G".to_owned()]),
        ]
    );
    assert_eq!(
        tui(text).keys.bindings["sessions.large"],
        vec![key("ctrl+g"), key("g")]
    );
    for id in COMMAND_IDS
        .iter()
        .filter(|id| **id != "session.take_control")
    {
        let text = format!("tui.keys.bindings.\"{id}\" = \"Alt+Q\"");
        assert_eq!(bindings(&text), vec![(*id, vec!["Alt+Q".to_owned()])]);
    }
}

/// SET-01 and SET-04: each faulty binding is refused at start-up with the
/// listed message.
#[test]
fn set04_faulty_bindings_fail_at_start_up() {
    for (text, expected) in [
        (
            r#"tui.keys.bindings.exit = "Ctrl+F1""#,
            r#"tui.keys.bindings.exit: invalid key string "Ctrl+F1""#,
        ),
        (
            r#"tui.keys.bindings.exit = "Ctrl+C""#,
            "tui.keys.bindings.exit: Ctrl+C cannot be bound: Ctrl+C is interrupt",
        ),
        (
            r#"tui.keys.bindings.exit = ["Q", "Ctrl+Shift+Z"]"#,
            "tui.keys.bindings.exit: Ctrl+Shift+Z cannot be bound: Ctrl+Z is suspend",
        ),
        (
            r#"tui.keys.bindings.palette = "Ctrl+]""#,
            "tui.keys.bindings.palette: Ctrl+] is the prefix",
        ),
        (
            r#"tui.keys.bindings.palette = "ctrl+5""#,
            "tui.keys.bindings.palette: Ctrl+] is the prefix",
        ),
        (
            "[client]\nescape_prefix = \"Ctrl+P\"\n[tui.keys.bindings]\npalette = [\"P\", \"Ctrl+P\"]",
            "tui.keys.bindings.palette: Ctrl+P is the prefix",
        ),
        (
            "[tui.keys.bindings]\nexit = \"Ctrl+E\"\npalette = [\"P\", \"ctrl+e\"]",
            "tui.keys.bindings.exit and tui.keys.bindings.palette both use Ctrl+E",
        ),
        (
            r#"tui.keys.bindings."session.take_control" = "T""#,
            "tui.keys.bindings.session.take_control: set client.take_control_key instead",
        ),
        (
            r#"tui.keys.bindings."session.take_control" = []"#,
            "tui.keys.bindings.session.take_control: set client.take_control_key instead",
        ),
        (
            r#"tui.keys.bindings.palette = ["P", "Q", "R"]"#,
            "tui.keys.bindings.palette has more than two keys",
        ),
        (
            "tui.keys.bindings.palette = 1",
            "tui.keys.bindings.palette must be a key or a list of up to two keys",
        ),
        (
            r#"tui.keys.bindings.palette = ["P", 1]"#,
            "tui.keys.bindings.palette must be a key or a list of up to two keys",
        ),
        (
            "tui.keys.bindings = []",
            "tui.keys.bindings must be a table",
        ),
    ] {
        assert_eq!(refusal(text), expected, "{text}");
    }
}

/// SET-04: a key the settings give one command may not go to another, but
/// unknown commands are ignored before any key is compared.
#[test]
fn set04_an_unknown_command_shares_no_key() {
    let text = "[tui.keys.bindings]\nexit = \"Ctrl+E\"\n\"later.command\" = \"Ctrl+E\"";
    assert_eq!(bindings(text), vec![("exit", vec!["Ctrl+E".to_owned()])]);
}

/// `tui.status_bar.items`: entries in order, with optional widths.
#[test]
fn the_status_bar_items_are_read_in_order() {
    let text = r#"
        [[tui.status_bar.items]]
        item = "status"
        width = 18
        [[tui.status_bar.items]]
        item = "label"
        [[tui.status_bar.items]]
        item = "error"
        width = "40%"
        [[tui.status_bar.items]]
        item = "palette_hint"
        width = 1
        [[tui.status_bar.items]]
        item = "control"
        width = 65535
        [[tui.status_bar.items]]
        item = "key_mode"
        [[tui.status_bar.items]]
        item = "links"
        width = "100%"
    "#;
    let entry = |item, width| StatusItem { item, width };
    assert_eq!(
        tui(text).status_bar,
        Some(vec![
            entry(StatusItemKind::Status, Some(Width::Cells(18))),
            entry(StatusItemKind::Label, None),
            entry(StatusItemKind::Error, Some(Width::Percent(40))),
            entry(StatusItemKind::PaletteHint, Some(Width::Cells(1))),
            entry(StatusItemKind::Control, Some(Width::Cells(65535))),
            entry(StatusItemKind::KeyMode, None),
            entry(StatusItemKind::Links, Some(Width::Percent(100))),
        ])
    );
    assert_eq!(tui("tui.status_bar.items = []").status_bar, Some(vec![]));
    assert_eq!(tui("[tui.status_bar]").status_bar, None);
}

/// CHR-16 (settings only): an unknown item, an item twice, a bad width or
/// a wrong type is refused naming the entry, counted from 1.
#[test]
fn the_status_bar_items_refuse_bad_entries_by_position() {
    let items = "must be one of status, control, key_mode, error, links, label, palette_hint";
    let width = "must be 1 to 65535 cells or \"1%\" to \"100%\"";
    let entries = |third: &str| {
        format!(
            "[[tui.status_bar.items]]\nitem = \"status\"\n[[tui.status_bar.items]]\nitem = \"label\"\n[[tui.status_bar.items]]\n{third}"
        )
    };
    let mut cases = vec![
        (
            entries("item = \"clock\""),
            format!("tui.status_bar.items[3].item {items}"),
        ),
        (
            entries("item = 1"),
            format!("tui.status_bar.items[3].item {items}"),
        ),
        (
            entries("width = 3"),
            format!("tui.status_bar.items[3].item {items}"),
        ),
        (
            entries("item = \"status\""),
            "tui.status_bar.items[3].item: \"status\" is listed twice".to_owned(),
        ),
        (
            "tui.status_bar.items = \"status\"".to_owned(),
            "tui.status_bar.items must be a list of tables".to_owned(),
        ),
        (
            "tui.status_bar.items = [\"status\"]".to_owned(),
            "tui.status_bar.items[1] must be a table".to_owned(),
        ),
    ];
    for wrong in [
        "0", "65536", "\"0%\"", "\"101%\"", "\"5.5%\"", "\"x\"", "true",
    ] {
        cases.push((
            entries(&format!("item = \"error\"\nwidth = {wrong}")),
            format!("tui.status_bar.items[3].width {width}"),
        ));
    }
    for (text, expected) in cases {
        assert_eq!(refusal(&text), expected, "{text}");
    }
}

/// SET-02 (Docs): the configuration guide's `tui` block spells out every
/// default.
#[test]
fn set02_the_guide_documents_every_tui_default() {
    let guide = include_str!("../../../docs/for-humans/guide/configuration.md");
    let section = guide
        .split_once("## The terminal interface: `tui`")
        .unwrap()
        .1;
    let block = section.split_once("```toml\n").unwrap().1;
    let documented = block.split_once("\n```").unwrap().0;
    assert_eq!(tui(documented), TuiSettings::default(), "{documented}");
    assert!(documented.contains("[tui.theme.status]"));
}
