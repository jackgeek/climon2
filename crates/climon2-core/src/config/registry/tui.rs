//! `tui` (docs/for-humans/guide/configuration.md, "The terminal interface"):
//! the terminal interface's settings, its theme and its key mode. A theme
//! style and the status bar's item list are one setting each.
use super::{Artefact, Example, Given, Kind, Setting, SettingDefault, Value};
use crate::config::{
    Range,
    tui::{DRAWER_CELLS, MOST_MARGIN, MOST_MS},
};

const MILLISECONDS: Range = Range {
    min: 0,
    max: MOST_MS as u64,
};
const MARGIN: Range = Range {
    min: 0,
    max: MOST_MARGIN as u64,
};
const CELLS: Range = Range {
    min: DRAWER_CELLS as u64,
    max: u16::MAX as u64,
};
const DRAWER: Kind = Kind::Width {
    least: DRAWER_CELLS,
};
const POSITIONS: &[&str] = &[
    "top-left",
    "top-middle",
    "top-right",
    "center-left",
    "center-middle",
    "center-right",
    "bottom-left",
    "bottom-middle",
    "bottom-right",
];

/// Only the monitor is handed a `tui` setting.
const MONITOR: Given = &[Artefact::Monitor];

const fn animation(path: &'static str, default: u64, description: &'static str) -> Setting {
    Setting::integer(path, MILLISECONDS, default, description).to(MONITOR)
}

/// Everything under `tui` before the theme.
pub(super) const TUI: [Setting; 18] = [
    Setting::new(
        "tui.show_key_hints",
        Kind::Boolean,
        Value::Boolean(true),
        "Whether the command palette hint and the first-run toast show.",
    )
    .to(MONITOR),
    Setting::new(
        "tui.show_tips",
        Kind::Boolean,
        Value::Boolean(true),
        "Whether a toast shares a tip when the monitor starts, each at most twice.",
    )
    .to(MONITOR),
    Setting::new(
        "tui.animations",
        Kind::Boolean,
        Value::Boolean(true),
        "Whether anything moves; false also stops colours being queried.",
    )
    .to(MONITOR),
    Setting::new(
        "tui.color",
        Kind::Choice(&["auto", "never"]),
        Value::Text("auto"),
        "Whether the interface draws colour; NO_COLOR also turns it off.",
    )
    .to(MONITOR),
    Setting::new(
        "tui.chrome_dimensions.session_drawer.small.width",
        DRAWER,
        Value::Text("15%"),
        "Width of the small sessions drawer: cells, or a percentage of the terminal.",
    )
    .to(MONITOR),
    Setting::integer(
        "tui.chrome_dimensions.session_drawer.small.min_width",
        CELLS,
        30,
        "Fewest cells a percentage small.width gives; a width in cells may be under it.",
    )
    .to(MONITOR),
    Setting::new(
        "tui.chrome_dimensions.session_drawer.large.width",
        DRAWER,
        Value::Text("80%"),
        "Width of the large sessions drawer: cells, or a percentage of the terminal.",
    )
    .to(MONITOR),
    animation(
        "tui.animation_ms.drawer_slide",
        150,
        "Milliseconds a drawer takes to slide; 0 is immediate.",
    ),
    animation(
        "tui.animation_ms.drawer_text_fade_out",
        100,
        "Milliseconds a drawer's text takes to fade out; 0 is immediate.",
    ),
    animation(
        "tui.animation_ms.drawer_text_fade_in",
        0,
        "Milliseconds a drawer's text takes to fade in; 0 is immediate.",
    ),
    animation(
        "tui.animation_ms.toast_border",
        400,
        "Milliseconds a toast's border takes to draw; 0 is immediate.",
    ),
    animation(
        "tui.animation_ms.toast_hold",
        2000,
        "Milliseconds a toast stays before it fades; a tip always stays 8 seconds.",
    ),
    animation(
        "tui.animation_ms.toast_fade",
        300,
        "Milliseconds a toast takes to fade; 0 is immediate.",
    ),
    animation(
        "tui.animation_ms.key_dropped",
        350,
        "Milliseconds a key that goes nowhere flashes the reason on screen, with animations off too; 0 turns the flash off.",
    ),
    Setting::new(
        "tui.toast.position",
        Kind::Choice(POSITIONS),
        Value::Text("bottom-right"),
        "Where toasts sit: top, center or bottom, then -left, -middle or -right.",
    )
    .to(MONITOR),
    Setting::integer(
        "tui.toast.margin.rows",
        MARGIN,
        1,
        "Rows kept between a toast and the edge.",
    )
    .to(MONITOR),
    Setting::integer(
        "tui.toast.margin.columns",
        MARGIN,
        2,
        "Columns kept between a toast and the edge.",
    )
    .to(MONITOR),
    Setting {
        path: "tui.status_bar.items",
        kind: Kind::StatusItems,
        default: SettingDefault::Unset {
            meaning: "The band and the status bar show their default items.",
            example: Example::Toml(r#"[{ item = "status" }, { item = "label", width = "50%" }]"#),
        },
        description: "What the band and the status bar show, in order, and how wide.",
        checked_by: &[],
        given_to: MONITOR,
    },
];

const fn style(
    path: &'static str,
    color: &'static str,
    [bold, inverted, italic, fill, brighten]: [bool; 5],
    description: &'static str,
) -> Setting {
    let default = Value::Style {
        color,
        bold,
        inverted,
        italic,
        fill,
        brighten,
    };
    Setting::new(path, Kind::Style, default, description).to(MONITOR)
}

const fn border(path: &'static str, color: &'static str, description: &'static str) -> Setting {
    Setting::new(path, Kind::Border, Value::Border { color }, description).to(MONITOR)
}

const PLAIN: [bool; 5] = [false; 5];
const BOLD: [bool; 5] = [true, false, false, false, false];
const INVERTED: [bool; 5] = [false, true, false, false, false];
const BRIGHTENED: [bool; 5] = [false, true, false, false, true];
const ITALIC: [bool; 5] = [false, false, true, false, false];
const FILL: [bool; 5] = [false, false, false, true, false];

/// `tui.theme`: 37 settings, one for each style.
pub(super) const THEME: [Setting; 37] = [
    style(
        "tui.theme.machine",
        "default",
        INVERTED,
        "How the chip that names a remote session's machine is drawn.",
    ),
    style(
        "tui.theme.status.needs_attention",
        "yellow",
        [true, true, false, false, false],
        "How a session that needs attention is drawn.",
    ),
    style(
        "tui.theme.status.acknowledged",
        "cyan",
        PLAIN,
        "How a session whose attention was acknowledged is drawn.",
    ),
    style(
        "tui.theme.status.running",
        "green",
        FILL,
        "How a running session is drawn.",
    ),
    style(
        "tui.theme.status.idle",
        "white",
        PLAIN,
        "How an idle session is drawn.",
    ),
    style(
        "tui.theme.status.failed",
        "red",
        PLAIN,
        "How a session whose command failed is drawn.",
    ),
    style(
        "tui.theme.status.succeeded",
        "green",
        PLAIN,
        "How a session whose command succeeded is drawn.",
    ),
    style(
        "tui.theme.status.starting",
        "bright-black",
        PLAIN,
        "How a session still starting is drawn.",
    ),
    style(
        "tui.theme.status.awaiting_resources",
        "bright-black",
        PLAIN,
        "How a session waiting for the monitor's resources is drawn.",
    ),
    style(
        "tui.theme.status.unavailable",
        "red",
        PLAIN,
        "How a session the monitor cannot show is drawn.",
    ),
    style(
        "tui.theme.status.disconnected",
        "white",
        PLAIN,
        "How a session whose daemon is not connected is drawn.",
    ),
    style(
        "tui.theme.status.link_lost",
        "red",
        PLAIN,
        "How a session whose link was lost is drawn.",
    ),
    style(
        "tui.theme.status.on_hold",
        "bright-black",
        PLAIN,
        "How a session on hold is drawn.",
    ),
    style(
        "tui.theme.status.upgrade",
        "magenta",
        PLAIN,
        "How a session that needs a newer monitor is drawn.",
    ),
    style(
        "tui.theme.status.link_disconnected",
        "white",
        PLAIN,
        "How a session whose link is disconnected is drawn.",
    ),
    style(
        "tui.theme.status.dialling",
        "white",
        PLAIN,
        "How a session whose link is dialling is drawn.",
    ),
    style(
        "tui.theme.status.terminating",
        "red",
        PLAIN,
        "How a session being ended is drawn.",
    ),
    style(
        "tui.theme.status.removing",
        "bright-black",
        PLAIN,
        "How a session being removed is drawn.",
    ),
    style(
        "tui.theme.status.relay_full",
        "bright-black",
        PLAIN,
        "How a session a full relay cannot carry is drawn.",
    ),
    style(
        "tui.theme.status.pair_again",
        "white",
        PLAIN,
        "How a session whose link must be paired again is drawn.",
    ),
    style(
        "tui.theme.status.no_transport",
        "white",
        PLAIN,
        "How a relay whose transport plugin is not loaded is drawn.",
    ),
    border(
        "tui.theme.toast.copy",
        "cyan",
        "The border of a toast about a copy.",
    ),
    border(
        "tui.theme.toast.overflow",
        "bright-black",
        "The border of a toast saying more toasts are waiting.",
    ),
    border(
        "tui.theme.toast.notice",
        "bright-black",
        "The border of a notice toast.",
    ),
    border(
        "tui.theme.toast.hint",
        "magenta",
        "The border of a hint toast.",
    ),
    style(
        "tui.theme.drawer.highlight",
        "default",
        BRIGHTENED,
        "How the highlighted row of a drawer is drawn.",
    ),
    style(
        "tui.theme.drawer.selected",
        "bright-black",
        BOLD,
        "The selected session: the frame's colour without a session colour, and the title's style.",
    ),
    style(
        "tui.theme.drawer.title",
        "default",
        BOLD,
        "How a drawer's titles are drawn.",
    ),
    style(
        "tui.theme.drawer.separator",
        "bright-black",
        PLAIN,
        "How a drawer's separators are drawn.",
    ),
    Setting::new(
        "tui.theme.drawer.background",
        Kind::Background,
        Value::Text("auto"),
        "The drawers' tint with chrome off: \"auto\", or a colour; \"default\" draws none.",
    )
    .to(MONITOR),
    style(
        "tui.theme.palette.match",
        "yellow",
        BOLD,
        "How the command palette draws the letters a search matched.",
    ),
    style(
        "tui.theme.palette.highlight",
        "default",
        BRIGHTENED,
        "How the command palette draws its highlighted command.",
    ),
    style(
        "tui.theme.palette.keys",
        "default",
        PLAIN,
        "How the command palette draws a command's keys.",
    ),
    style(
        "tui.theme.palette.unavailable",
        "default",
        ITALIC,
        "How the command palette draws a command that cannot run now.",
    ),
    style(
        "tui.theme.bar.control",
        "default",
        PLAIN,
        "How the status bar draws who controls the session.",
    ),
    style(
        "tui.theme.bar.mode",
        "cyan",
        PLAIN,
        "How the status bar draws the key mode.",
    ),
    style(
        "tui.theme.bar.error",
        "red",
        PLAIN,
        "How the status bar draws an error.",
    ),
];

/// `tui.keys`.
pub(super) const KEYS: [Setting; 1] = [Setting::new(
    "tui.keys.mode",
    Kind::Choice(&["direct", "prefixed"]),
    Value::Text("direct"),
    "The key mode the monitor starts in: commands on their own keys, or after the prefix.",
)
.to(MONITOR)];
