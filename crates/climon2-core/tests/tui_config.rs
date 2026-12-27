//! #849: the `tui` section of `config.toml` (SET-01, SET-02 and the
//! amended CFG-01, Contract layer). Every
//! expectation is written here from docs/for-humans/guide/configuration.md
//! and docs/tui/keyboard.md, never taken from the code under test.
use climon2_core::config::{
    AttachConfig, ConfigError, ExecConfig, MonitorConfig,
    tui::{
        Background, Color, ColorSetting, Horizontal, KeyMode, StatusItem, StatusItemKind, Style,
        TuiSettings, Vertical, Width,
    },
};
use std::ffi::OsStr;

mod support;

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

const fn style(color: Color, bold: bool, inverted: bool, italic: bool) -> Style {
    Style {
        color,
        bold,
        inverted,
        italic,
        fill: false,
        brighten: false,
    }
}

/// The highlight's default: brightened, inverted where that cannot be drawn.
const HIGHLIGHT: Style = Style {
    brighten: true,
    ..style(Color::Default, false, true, false)
};

/// `color` on its quiet fill, with no other style.
const fn filled(color: Color) -> Style {
    Style {
        fill: true,
        ..style(color, false, false, false)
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
        "[tui.theme]\n[tui.theme.status]\n[tui.keys]\n[tui.toast.margin]",
    ] {
        assert_eq!(tui(text), defaults, "{text}");
    }
    assert!(defaults.show_key_hints && defaults.show_tips && defaults.animations);
    assert_eq!(defaults.color, ColorSetting::Auto);
    assert_eq!(
        (defaults.session_drawer.small, defaults.session_drawer.large),
        (Width::Percent(15), Width::Percent(80))
    );
    assert_eq!(defaults.session_drawer.small_min, 30);
    let ms = defaults.animation_ms;
    assert_eq!(
        [
            ms.drawer_slide,
            ms.drawer_text_fade_out,
            ms.drawer_text_fade_in,
            ms.toast_border,
            ms.toast_hold,
            ms.toast_fade,
            ms.key_dropped
        ],
        [150, 100, 0, 400, 2000, 300, 350]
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
    let (yellow, red, green, white, magenta, cyan, grey) = (
        ansi(3),
        ansi(1),
        ansi(2),
        ansi(7),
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
            status.no_transport,
        ],
        [
            style(yellow, true, true, false),
            plain(cyan),
            filled(green),
            plain(white),
            plain(red),
            plain(green),
            plain(grey),
            plain(grey),
            plain(red),
            plain(white),
            plain(red),
            plain(grey),
            plain(magenta),
            plain(white),
            plain(white),
            plain(red),
            plain(grey),
            plain(grey),
            plain(white),
            plain(white),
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
            HIGHLIGHT,
            style(grey, true, false, false),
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
            HIGHLIGHT,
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
        show_tips = false
        animations = false
        color = "never"
        [tui.chrome_dimensions.session_drawer]
        small = { width = 8, min_width = 8 }
        large = { width = 65535 }
        [tui.animation_ms]
        drawer_slide = 0
        drawer_text_fade_out = 5000
        drawer_text_fade_in = 0
        toast_border = 5000
        toast_hold = 0
        toast_fade = 5000
        key_dropped = 0
        [tui.toast]
        position = "top-left"
        margin = { rows = 0, columns = 10 }
        [tui.theme.status]
        running = { color = "color(0)", bold = true, inverted = false, italic = true }
        failed = { color = "#FfA0b1", fill = true }
        [tui.theme.drawer.highlight]
        fill = false
        brighten = false
        [tui.theme.bar]
        mode = { brighten = true }
        [tui.theme.toast]
        copy = { color = "color(255)" }
        [tui.theme.drawer]
        background = "default"
        [tui.keys]
        mode = "prefixed"
    "##;
    let settings = tui(text);
    assert!(!settings.show_key_hints && !settings.show_tips && !settings.animations);
    assert_eq!(settings.color, ColorSetting::Never);
    assert_eq!(
        (settings.session_drawer.small, settings.session_drawer.large),
        (Width::Cells(8), Width::Cells(65535))
    );
    assert_eq!(settings.session_drawer.small_min, 8);
    let ms = settings.animation_ms;
    assert_eq!(
        [
            ms.drawer_slide,
            ms.drawer_text_fade_out,
            ms.drawer_text_fade_in,
            ms.toast_border,
            ms.toast_hold,
            ms.toast_fade,
            ms.key_dropped
        ],
        [0, 5000, 0, 5000, 0, 5000, 0]
    );
    assert_eq!(settings.toast.position, (Vertical::Top, Horizontal::Left));
    assert_eq!(
        (settings.toast.margin_rows, settings.toast.margin_columns),
        (0, 10)
    );
    assert_eq!(
        settings.theme.status.running,
        Style {
            fill: true,
            ..style(Color::Indexed(0), true, false, true)
        }
    );
    assert_eq!(
        settings.theme.status.failed,
        filled(Color::Rgb(0xff, 0xa0, 0xb1))
    );
    let highlight = settings.theme.drawer.styles.highlight;
    assert!(!highlight.fill && !highlight.brighten);
    assert!(settings.theme.bar.mode.brighten);
    assert_eq!(settings.theme.toast.copy, Color::Indexed(255));
    assert_eq!(
        settings.theme.drawer.background,
        Background::Color(Color::Default)
    );
    assert_eq!(settings.keys.mode, KeyMode::Prefixed);
    let widths = tui(
        "[tui.chrome_dimensions.session_drawer]\nsmall = { width = \"1%\", min_width = 65535 }\nlarge = { width = \"100%\" }",
    );
    assert_eq!(
        (widths.session_drawer.small, widths.session_drawer.large),
        (Width::Percent(1), Width::Percent(100))
    );
    assert_eq!(widths.session_drawer.small_min, 65535);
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
            "tui.show_tips = \"no\"".to_owned(),
            "tui.show_tips must be true or false".to_owned(),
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
            "tui.theme.machine.inverted = 1".to_owned(),
            "tui.theme.machine.inverted must be true or false".to_owned(),
        ),
        (
            "tui.theme.machine = true".to_owned(),
            "tui.theme.machine must be a table".to_owned(),
        ),
        (
            "tui.theme.status.running.fill = \"yes\"".to_owned(),
            "tui.theme.status.running.fill must be true or false".to_owned(),
        ),
        (
            "tui.theme.bar.mode.fill = 1".to_owned(),
            "tui.theme.bar.mode.fill must be true or false".to_owned(),
        ),
        (
            "tui.theme.palette.highlight.brighten = \"yes\"".to_owned(),
            "tui.theme.palette.highlight.brighten must be true or false".to_owned(),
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
        "key_dropped",
    ] {
        let expected = format!("tui.animation_ms.{name} must be an integer from 0 to 5000");
        for wrong in ["5001", "-1", "\"100\"", "1.5"] {
            cases.push((
                format!("tui.animation_ms.{name} = {wrong}"),
                expected.clone(),
            ));
        }
    }
    let floor = "tui.chrome_dimensions.session_drawer.small.min_width";
    for wrong in ["7", "65536", "0", "-1", "\"15%\"", "30.5", "true"] {
        let expected = format!("{floor} must be an integer from 8 to 65535");
        cases.push((format!("{floor} = {wrong}"), expected));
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

/// SET-01 and DRW-09 (#1480): a file from before `small.min_width` keeps
/// its width and takes the default floor; no pair of widths is refused; and
/// the large drawer has no floor to set.
#[test]
fn set01_the_small_drawers_floor_may_be_left_out_and_fits_any_width() {
    let widths = |text: &str| {
        let text = format!("[tui.chrome_dimensions.session_drawer]\n{text}");
        let widths = tui(&text).session_drawer;
        (widths.small, widths.small_min, widths.large)
    };
    let large = Width::Percent(80);
    assert_eq!(widths("small.width = 20"), (Width::Cells(20), 30, large));
    assert_eq!(
        widths("small.min_width = 90"),
        (Width::Percent(15), 90, large)
    );
    assert_eq!(
        widths("small = { width = 9, min_width = 65535 }\nlarge = { width = 8, min_width = 1 }"),
        (Width::Cells(9), 65535, Width::Cells(8))
    );
}

/// SET-01: only the first error is reported.
#[test]
fn set01_only_the_first_error_is_reported() {
    let text = "[tui]\nshow_key_hints = 1\nanimations = 1\ncolor = 1";
    assert_eq!(refusal(text), "tui.show_key_hints must be true or false");
}

/// SET-01 (#1474): the machine chip is inverted in the default colours
/// unless `tui.theme.machine` says otherwise, each key keeping its default
/// when the file leaves it out.
#[test]
fn set01_the_machine_chip_is_inverted_unless_set() {
    let inverted = style(Color::Default, false, true, false);
    assert_eq!(TuiSettings::default().theme.machine, inverted);
    assert_eq!(
        tui("[tui.theme.status]\nidle = { bold = true }")
            .theme
            .machine,
        inverted
    );
    let coloured = tui("[tui.theme.machine]\ncolor = \"cyan\"").theme.machine;
    assert_eq!(coloured, style(ansi(6), false, true, false));
    let quiet = tui("[tui.theme]\nmachine = { inverted = false, bold = true }");
    assert_eq!(
        quiet.theme.machine,
        style(Color::Default, true, false, false)
    );
}

/// SET-01 (`fill`, #1473): a file without the key keeps each style's own
/// `fill`, on for `running` alone; set, it is read on any style; and
/// `inverted` wins over it, so a style both inverted and filled draws no
/// fill.
#[test]
fn set01_fill_keeps_its_default_when_missing_and_inverted_wins_over_it() {
    let without = tui("[tui.theme.status]\nrunning = { color = \"blue\" }\nidle = { bold = true }");
    let status = without.theme.status;
    assert_eq!(status.running, filled(ansi(4)));
    assert!(status.running.fills());
    assert!(!status.idle.fill && !status.needs_attention.fill);
    let both = tui("[tui.theme.status]\nrunning = { inverted = true }\n\
         [tui.theme.palette]\nkeys = { fill = true }");
    let running = both.theme.status.running;
    assert!(running.fill && running.inverted);
    assert!(!running.fills(), "inverted wins over fill");
    assert!(both.theme.palette.keys.fills());
    let off = tui("[tui.theme.status]\nrunning = { fill = false }");
    assert!(!off.theme.status.running.fills());
    assert!(!style(ansi(2), false, false, false).fills());
}

/// SET-01 (`brighten`, #1477): a file without the key keeps each style's
/// own `brighten`, on for the two highlights alone, whose `inverted` stays on
/// for a host that cannot draw it; set, it is read on any style, with `fill`
/// and `inverted`.
#[test]
fn set01_brighten_keeps_its_default_when_missing_and_is_read_on_any_style() {
    let old = tui(
        "[tui.theme.drawer]\nhighlight = { color = \"blue\", inverted = true }\n\
         [tui.theme.palette]\nhighlight = { bold = true }",
    );
    let blue = Style {
        color: ansi(4),
        ..HIGHLIGHT
    };
    assert_eq!(old.theme.drawer.styles.highlight, blue);
    let bold = Style {
        bold: true,
        ..HIGHLIGHT
    };
    assert_eq!(old.theme.palette.highlight, bold);
    let off = tui("[tui.theme.drawer]\nhighlight = { brighten = false }");
    let reversed = style(Color::Default, false, true, false);
    assert_eq!(off.theme.drawer.styles.highlight, reversed);
    let all = tui("[tui.theme.status]\nidle = { fill = true, brighten = true, inverted = true }");
    let idle = all.theme.status.idle;
    assert!(idle.fill && idle.brighten && idle.inverted);
}

/// SET-02: unknown fields and statuses are ignored, whatever their value,
/// and a style's missing fields keep their defaults. No command's keys are
/// a setting, so `tui.keys.bindings` is as unknown as any other name: keys
/// no command may have, and values that are no keys, are not read.
#[test]
fn set02_unknown_names_are_ignored_and_styles_merge_field_by_field() {
    let text = r#"
        [tui]
        future = 1
        [tui.theme.status]
        sleeping = { color = "nope" }
        running = { bold = true, future = 1 }
        [tui.keys]
        future = 1
        [tui.keys.bindings]
        palette = "Ctrl+]"
        exit = "Ctrl+C"
        "session.delete" = "Ctrl+C"
        "session.take_control" = 5
    "#;
    let settings = tui(text);
    let mut expected = TuiSettings::default();
    expected.theme.status.running.bold = true;
    assert_eq!(settings, expected);
    assert_eq!(tui("tui.keys.bindings = []"), TuiSettings::default());
    assert!(ExecConfig::parse(text.as_bytes()).is_ok());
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

/// SET-02 (Docs): the configuration guide's settings block, generated
/// from the config registry (#1057), spells out every `tui` default.
#[test]
fn set02_the_guide_documents_every_tui_default() {
    let documented = support::documented_settings();
    assert_eq!(tui(&documented), TuiSettings::default(), "{documented}");
    assert!(documented.contains("[tui.theme.status]"));
    assert!(documented.contains("\nrunning = { color = \"green\", fill = true }\n"));
}
