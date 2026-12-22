//! `web` (#1323; resolution #1142, item 17): the web monitor's own
//! settings, read once at start. Each is handed to the web monitor alone.
use super::{Artefact, Example, Given, Kind, Setting, SettingDefault, Value};
use crate::config::web::{
    HOLD_SECONDS, MOST_ADDRESSES, PAIRING_DAYS, PORT, SHOW_BYTES, WIDE_FROM_PX,
};

const WEB_MONITOR: Given = &[Artefact::WebMonitor];

const fn items(path: &'static str, meaning: &'static str, description: &'static str) -> Setting {
    Setting {
        path,
        kind: Kind::WebItems,
        default: SettingDefault::Unset {
            meaning,
            example: Example::Toml(r#"[{ item = "status" }, { item = "label", width = 240 }]"#),
        },
        description,
        checked_by: &[],
        given_to: WEB_MONITOR,
    }
}

/// Everything under `web`, in the order of the commented `config.toml`.
pub(super) const WEB: [Setting; 11] = [
    Setting::integer(
        "web.port",
        PORT,
        7280,
        "The port the web monitor serves on localhost; if it is taken, the web monitor does not start.",
    )
    .to(WEB_MONITOR),
    Setting::new(
        "web.addresses",
        Kind::Origins {
            most: MOST_ADDRESSES,
        },
        Value::List(&[]),
        "The public addresses served besides localhost, as a browser's address bar shows them.",
    )
    .to(WEB_MONITOR),
    Setting::new(
        "web.transport",
        Kind::Plugin,
        Value::Text("none"),
        "The transport plugin that makes the web monitor reachable from elsewhere.",
    )
    .to(WEB_MONITOR),
    Setting::integer(
        "web.pairing_days",
        PAIRING_DAYS,
        30,
        "Days without use after which a paired browser must be paired again.",
    )
    .to(WEB_MONITOR),
    Setting::integer(
        "web.wide_from_px",
        WIDE_FROM_PX,
        700,
        "The window width, in CSS pixels, from which a web view has the wide layout.",
    )
    .to(WEB_MONITOR),
    items(
        "web.header.items",
        "The wide layout's header shows its default items.",
        "What the wide layout's header shows, in order, and how wide: CSS pixels or a percentage.",
    ),
    items(
        "web.strip.items",
        "The phone layout's strip shows its default items.",
        "What the phone layout's strip shows, in order, and how wide: CSS pixels or a percentage.",
    ),
    Setting::new(
        "web.notifications.enabled",
        Kind::Boolean,
        Value::Boolean(true),
        "Whether a paired browser may turn notifications on; each browser still turns them on itself.",
    )
    .to(WEB_MONITOR),
    Setting::integer(
        "web.notifications.hold_seconds",
        HOLD_SECONDS,
        15,
        "Seconds a notification waits while a web view of its browser is focused.",
    )
    .to(WEB_MONITOR),
    Setting::new(
        "web.notifications.extra_push_hosts",
        Kind::Hosts,
        Value::List(&[]),
        "Push service hosts notifications may be sent to besides the known ones.",
    )
    .to(WEB_MONITOR),
    Setting::integer(
        "web.limits.show_bytes",
        SHOW_BYTES,
        4_194_304,
        "Most bytes one session's screen and history take when a web view shows it.",
    )
    .to(WEB_MONITOR),
];
