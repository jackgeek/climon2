//! #1323: the `web` section of `config.toml` (WCMD-08, Contract layer;
//! resolution #1142, items 17 to 22). Every expectation is written here
//! from the specification's settings table, never taken from the code
//! under test: each end of each range, one past it, the wrong type and a
//! wrong form, each refused by the web monitor's read and by `exec` with
//! the same message; a mistake in another table stops the web monitor;
//! and the defaults when left out. `c2 config set` and `unset` write them,
//! the item lists as inline arrays.
use climon2_core::config::{
    AttachConfig, ConfigError, ExecConfig, MandatoryAllocation, MonitorConfig, RelayConfig,
    edit::{Change, Request, apply},
    tui::{Listed, StatusItemKind},
    web::{PixelWidth, Transport, WebConfig, WebSettings},
};
use climon2_core::protocol::TerminalSize;

fn web(text: &str) -> WebSettings {
    let config =
        WebConfig::parse(text.as_bytes()).unwrap_or_else(|error| panic!("{text}: {error}"));
    assert!(ExecConfig::parse(text.as_bytes()).is_ok(), "{text}");
    config.web().clone()
}

/// The web monitor's refusal of `text`, which `exec` makes too and
/// `attach`, the monitor and the relay never do.
fn refusal(text: &str) -> String {
    let Err(ConfigError::Invalid(detail)) = WebConfig::parse(text.as_bytes()) else {
        panic!("{text}: not refused");
    };
    assert_eq!(
        ExecConfig::parse(text.as_bytes()),
        Err(ConfigError::Invalid(detail.clone())),
        "{text}"
    );
    assert!(AttachConfig::parse(text.as_bytes()).is_ok(), "{text}");
    assert!(MonitorConfig::parse(text.as_bytes()).is_ok(), "{text}");
    assert!(RelayConfig::parse(text.as_bytes()).is_ok(), "{text}");
    detail
}

/// WCMD-08: left out, each setting has its default, whether the table is
/// missing or empty.
#[test]
fn wcmd_08_each_setting_left_out_has_its_default() {
    for text in [
        "",
        "[web]",
        "[web.header]\n[web.strip]\n[web.notifications]\n[web.limits]",
    ] {
        let settings = web(text);
        assert_eq!(settings.port, 7280, "{text}");
        assert_eq!(settings.addresses, Vec::new(), "{text}");
        assert_eq!(settings.transport, Transport::None, "{text}");
        assert_eq!(settings.pairing_days, 30, "{text}");
        assert_eq!(settings.wide_from_px, 700, "{text}");
        assert_eq!(settings.header, None, "{text}");
        assert_eq!(settings.strip, None, "{text}");
        assert!(settings.notifications.enabled, "{text}");
        assert_eq!(settings.notifications.hold_seconds, 15, "{text}");
        assert_eq!(
            settings.notifications.extra_push_hosts,
            Vec::new(),
            "{text}"
        );
        assert_eq!(settings.limits.show_bytes, 4_194_304, "{text}");
        assert_eq!(settings, WebSettings::default(), "{text}");
    }
}

/// The integer settings with their ranges, from the specification.
const RANGES: [(&str, i64, i64); 5] = [
    ("web.port", 1, 65535),
    ("web.pairing_days", 1, 365),
    ("web.wide_from_px", 320, 4096),
    ("web.notifications.hold_seconds", 0, 300),
    ("web.limits.show_bytes", 1_048_576, 67_108_864),
];

/// The value of the integer setting at `path` in `settings`.
fn integer(settings: &WebSettings, path: &str) -> i64 {
    match path {
        "web.port" => settings.port.into(),
        "web.pairing_days" => settings.pairing_days.into(),
        "web.wide_from_px" => settings.wide_from_px.into(),
        "web.notifications.hold_seconds" => settings.notifications.hold_seconds.into(),
        _ => settings.limits.show_bytes.into(),
    }
}

/// WCMD-08: each end of each range is accepted; one past it, the wrong
/// type and a fraction are refused, naming the setting and its range.
#[test]
fn wcmd_08_each_integer_takes_each_end_of_its_range_and_nothing_past_it() {
    for (path, min, max) in RANGES {
        for end in [min, max] {
            assert_eq!(
                integer(&web(&format!("{path} = {end}")), path),
                end,
                "{path}"
            );
        }
        let message = format!("{path} must be an integer from {min} to {max}");
        for wrong in [
            (min - 1).to_string(),
            (max + 1).to_string(),
            format!("\"{min}\""),
            "1.5".to_owned(),
            "true".to_owned(),
        ] {
            assert_eq!(
                refusal(&format!("{path} = {wrong}")),
                message,
                "{path} = {wrong}"
            );
        }
    }
}

#[test]
fn wcmd_08_notifications_enabled_is_true_or_false() {
    assert!(
        !web("web.notifications.enabled = false")
            .notifications
            .enabled
    );
    assert!(
        web("web.notifications.enabled = true")
            .notifications
            .enabled
    );
    for wrong in ["\"false\"", "0"] {
        assert_eq!(
            refusal(&format!("web.notifications.enabled = {wrong}")),
            "web.notifications.enabled must be true or false"
        );
    }
}

fn addresses(list: &[&str]) -> Vec<String> {
    let quoted: Vec<String> = list.iter().map(|entry| format!("\"{entry}\"")).collect();
    let settings = web(&format!("web.addresses = [{}]", quoted.join(", ")));
    settings.addresses.iter().map(ToString::to_string).collect()
}

/// WCMD-08: `web.addresses` lists at most 16 `https` origins, each a host
/// name and an optional port with no path, kept as a browser writes them.
#[test]
fn wcmd_08_addresses_are_at_most_16_https_origins() {
    let sixteen: Vec<String> = (1..=16).map(|n| format!("https://h{n}.example")).collect();
    let refs: Vec<&str> = sixteen.iter().map(String::as_str).collect();
    assert_eq!(addresses(&refs), sixteen);
    assert_eq!(
        addresses(&[
            "https://Web.Example.com:443",
            "https://web.example.com:8443"
        ]),
        ["https://web.example.com", "https://web.example.com:8443"]
    );
    let seventeen: Vec<String> = (1..=17)
        .map(|n| format!("\"https://h{n}.example\""))
        .collect();
    assert_eq!(
        refusal(&format!("web.addresses = [{}]", seventeen.join(", "))),
        "web.addresses may list at most 16 origins"
    );
    for wrong in ["\"https://a.example\"", "1", "{ a = 1 }"] {
        assert_eq!(
            refusal(&format!("web.addresses = {wrong}")),
            "web.addresses must be a list of strings",
            "{wrong}"
        );
    }
    let form = "must be an \"https://\" origin: a host name and an optional port, with no path";
    for wrong in [
        "\"http://a.example\"",
        "\"a.example\"",
        "\"https://a.example/\"",
        "\"https://a.example:0\"",
        "\"https://a.example:65536\"",
        "\"https://*.example\"",
        "\"https://192.0.2.1\"",
        "1",
    ] {
        assert_eq!(
            refusal(&format!(
                "web.addresses = [\"https://ok.example\", {wrong}]"
            )),
            format!("web.addresses[2] {form}"),
            "{wrong}"
        );
    }
    assert_eq!(
        refusal("web.addresses = [\"https://a.example\", \"https://A.example:443\"]"),
        "web.addresses[2]: \"https://a.example\" is listed twice"
    );
}

/// WCMD-08: `web.transport` is `"none"` or a transport plugin's name.
#[test]
fn wcmd_08_transport_is_none_or_a_plugin_name() {
    assert_eq!(web("web.transport = \"none\"").transport, Transport::None);
    let longest = format!("a{}", "b".repeat(31));
    for name in ["tailscale", "my-plugin2", &longest[..]] {
        let transport = web(&format!("web.transport = \"{name}\"")).transport;
        assert_eq!(transport.name(), name);
        assert!(matches!(transport, Transport::Plugin(_)), "{name}");
    }
    let message = "web.transport must be \"none\" or a transport plugin's name: \
                   1 to 32 of a-z, 0-9 and -, starting with a letter";
    let too_long = format!("{longest}c");
    for wrong in [
        "\"\"",
        "\"Tailscale\"",
        "\"2fast\"",
        "\"a_b\"",
        &format!("\"{too_long}\"")[..],
        "1",
        "[]",
    ] {
        assert_eq!(
            refusal(&format!("web.transport = {wrong}")),
            message,
            "{wrong}"
        );
    }
}

/// WCMD-08: extra push hosts are exact host names: no wildcard, scheme or
/// port.
#[test]
fn wcmd_08_extra_push_hosts_are_exact_host_names() {
    let hosts =
        web("web.notifications.extra_push_hosts = [\"push.example.com\", \"Other.Example\"]")
            .notifications
            .extra_push_hosts;
    let hosts: Vec<&str> = hosts.iter().map(|host| host.as_str()).collect();
    assert_eq!(hosts, ["push.example.com", "other.example"]);
    let path = "web.notifications.extra_push_hosts";
    assert_eq!(
        refusal(&format!("{path} = \"push.example.com\"")),
        format!("{path} must be a list of strings")
    );
    for wrong in [
        "\"*.example.com\"",
        "\"https://push.example.com\"",
        "\"push.example.com:443\"",
        "\"push.example.com/\"",
        "\"\"",
        "1",
    ] {
        assert_eq!(
            refusal(&format!("{path} = [{wrong}]")),
            format!("{path}[1] must be an exact host name, with no wildcard, scheme or port"),
            "{wrong}"
        );
    }
    assert_eq!(
        refusal(&format!("{path} = [\"a.example\", \"A.EXAMPLE\"]")),
        format!("{path}[2]: \"a.example\" is listed twice")
    );
}

/// WCMD-08 and WUI-07: each status item list takes the seven items, each
/// once with an optional width in CSS pixels or a percentage; an empty
/// list is not the same as leaving it out.
#[test]
fn wcmd_08_header_and_strip_items_take_the_seven_items_with_pixel_widths() {
    for (table, read) in [
        (
            "web.header",
            (|s: &WebSettings| s.header.clone()) as fn(&WebSettings) -> _,
        ),
        ("web.strip", |s: &WebSettings| s.strip.clone()),
    ] {
        assert_eq!(read(&web(&format!("{table}.items = []"))), Some(Vec::new()));
        let text = format!(
            "[[{table}.items]]\nitem = \"label\"\nwidth = 65535\n\
             [[{table}.items]]\nitem = \"status\"\nwidth = 1\n\
             [[{table}.items]]\nitem = \"palette_hint\"\nwidth = \"100%\"\n\
             [[{table}.items]]\nitem = \"control\"\n"
        );
        let listed = |item, width| Listed { item, width };
        assert_eq!(
            read(&web(&text)),
            Some(vec![
                listed(StatusItemKind::Label, Some(PixelWidth::Pixels(65535))),
                listed(StatusItemKind::Status, Some(PixelWidth::Pixels(1))),
                listed(StatusItemKind::PaletteHint, Some(PixelWidth::Percent(100))),
                listed(StatusItemKind::Control, None),
            ])
        );
        let width =
            format!("{table}.items[1].width must be 1 to 65535 pixels or \"1%\" to \"100%\"");
        for wrong in ["0", "65536", "\"0%\"", "\"101%\"", "\"20px\"", "1.5"] {
            let text = format!("{table}.items = [{{ item = \"status\", width = {wrong} }}]");
            assert_eq!(refusal(&text), width, "{wrong}");
        }
        assert_eq!(
            refusal(&format!("{table}.items = [{{ item = \"clock\" }}]")),
            format!(
                "{table}.items[1].item must be one of status, control, key_mode, error, \
                 links, label, palette_hint"
            )
        );
        assert_eq!(
            refusal(&format!(
                "{table}.items = [{{ item = \"label\" }}, {{ item = \"label\" }}]"
            )),
            format!("{table}.items[2].item: \"label\" is listed twice")
        );
        assert_eq!(
            refusal(&format!("{table}.items = {{ item = \"label\" }}")),
            format!("{table}.items must be a list of tables")
        );
    }
}

/// A table of `web` given as another type is refused by its path.
#[test]
fn wcmd_08_a_web_table_of_the_wrong_type_is_refused() {
    for path in ["web", "web.header", "web.notifications", "web.limits"] {
        assert_eq!(
            refusal(&format!("{path} = 1")),
            format!("{path} must be a table")
        );
    }
}

/// WCMD-08: a mistake in any other table stops the web monitor, with the
/// message the table's own read gives.
#[test]
fn wcmd_08_a_mistake_in_any_table_stops_the_web_monitor() {
    for (text, message) in [
        (
            "client.escape_prefix = \"Q\"",
            "client.escape_prefix: invalid key string \"Q\"",
        ),
        (
            "scrollback.max_rows = 100001",
            "scrollback.max_rows must be an integer from 0 to 100000",
        ),
        (
            "monitor.limits.ui.fps = 500",
            "monitor.limits.ui.fps must be an integer from 1 to 120",
        ),
        (
            "tui.color = \"often\"",
            "tui.color must be \"auto\" or \"never\"",
        ),
        (
            "relay.limits.payload.wire_frame_bytes = 16383",
            "relay.limits.payload.wire_frame_bytes (16383) must be at least 16384, \
             the least record ceiling a link allows",
        ),
    ] {
        let refused = WebConfig::parse(text.as_bytes()).unwrap_err();
        assert_eq!(refused, ConfigError::Invalid(message.to_owned()), "{text}");
    }
}

/// The web monitor's read hands it the monitor's own read, and its check
/// that the limits hold a session can refuse it.
#[test]
fn the_web_monitor_is_given_the_monitors_read_and_its_check() {
    let text = "client.escape_prefix = \"Ctrl+A\"\ntui.keys.mode = \"prefixed\"\n";
    let config = WebConfig::parse(text.as_bytes()).unwrap();
    assert_eq!(
        config.monitor(),
        &MonitorConfig::parse(text.as_bytes()).unwrap()
    );
    let admitted = config.clone().admitted(Ok).unwrap();
    assert_eq!(admitted, config);
    let refused = ConfigError::Invalid("too small".to_owned());
    let check = |_| Err(ConfigError::Invalid("too small".to_owned()));
    assert_eq!(config.admitted(check), Err(refused));
}

/// The check of a session whose terminal model needs few bytes.
fn small(config: MonitorConfig) -> Result<MonitorConfig, ConfigError> {
    let session = MandatoryAllocation {
        size: TerminalSize { cols: 80, rows: 24 },
        parser: 1000,
        current_model: 200,
        recent_page: 30,
    };
    config.hold(session, 16_384)
}

/// The total that `text` leaves out, as the web monitor fits it, and the
/// setting it fits. The monitor in a terminal fits none.
fn fitted_total(text: &str) -> (u64, String) {
    let alone = MonitorConfig::parse(text.as_bytes()).and_then(small);
    assert_eq!(alone.unwrap().settings().limits.fitted(), [], "{text}");
    let config = WebConfig::parse(text.as_bytes()).unwrap();
    let fitted = config.admitted(small).unwrap();
    let fitted = fitted.monitor().settings().limits.fitted();
    let [total] = &fitted[..] else {
        panic!("{text}: {fitted:?}");
    };
    assert_eq!(total.path, "monitor.limits.memory.total_bytes");
    (total.value, total.fits.clone())
}

/// WLIM-02 (resolution #1134, items 4 and 6): the web monitor's total holds
/// at once a session, its client library's share and stack, one release, the
/// room for a copy and a web view, which needs its `show`, 1 MiB behind it,
/// two messages with 4 KiB of socket each, a paste of 1 MiB and 20 messages.
/// A total one byte smaller is refused by name.
#[test]
fn wlim_02_the_web_monitors_total_holds_a_session_and_a_web_view() {
    let session = 1000 + 200 + 30 + 3_407_872 + 2_097_152;
    let shared = 67_108_864 + 2392 * 1024 + 8;
    let beside = 2 * 1_048_576 + 2 * (65_536 + 4096) + 20 * 65_536;
    for (setting, show) in [
        ("", 4_194_304),
        ("web.limits.show_bytes = 1048576\n", 1_048_576),
    ] {
        let least: u64 = session + shared + beside + show;
        let read = |total: u64| {
            let text = format!("{setting}monitor.limits.memory.total_bytes = {total}\n");
            WebConfig::parse(text.as_bytes()).unwrap()
        };
        let config = read(least);
        assert_eq!(config.web().limits.web_view_bytes(), beside + show);
        let admitted = config.clone().admitted(small).unwrap();
        assert_eq!(admitted, config, "nothing else changes");
        let short = least - 1;
        let detail = format!(
            "what a 80x24 session and a web view need together ({least}) may not exceed \
             monitor.limits.memory.total_bytes ({short})"
        );
        let refused = read(short).admitted(small);
        assert_eq!(refused, Err(ConfigError::Invalid(detail)));
    }
}

/// WLIM-02, #970: a total that the file leaves out rises for a web view, by
/// each setting that takes from it.
#[test]
fn an_unset_total_rises_for_a_web_view() {
    const LEAST: u64 = 1230 + 3_407_872 + 2_097_152 + 67_108_864 + 2_449_416 + 7_741_440;
    for (path, default, value) in [
        ("resources.release_bytes", 67_108_864, 600_000_000),
        ("resources.stack_bytes", 2_097_152, 600_000_000),
    ] {
        let path = format!("monitor.limits.{path}");
        let total = fitted_total(&format!("{path} = {value}\n"));
        assert_eq!(total, (LEAST - default + value, path));
    }
    // The largest copy counts beside a large release.
    let release = "monitor.limits.resources.release_bytes";
    let clipboard = "monitor.limits.payload.clipboard_kib";
    let total = fitted_total(&format!("{release} = 500000000\n{clipboard} = 65536\n"));
    let expected = LEAST - 67_108_864 + 500_000_000 + 2392 * (65_536 - 1024);
    assert_eq!(total, (expected, release.to_owned()));
}

fn change(text: &str, path: &str, change: Change) -> Result<String, String> {
    let request = Request {
        file: "/home/me/.climon2/config.toml",
        path,
        change: &change,
        held: Ok,
    };
    let outcome = apply(&request, Some(text.as_bytes()))?;
    Ok(outcome.text.expect("the change is written"))
}

/// `c2 config set` writes each `web` setting, the item lists as one
/// inline array, and `unset` removes it; a wrong value writes nothing.
#[test]
fn c2_config_set_and_unset_write_the_web_settings() {
    for (path, value, line) in [
        ("web.port", "8080", "port = 8080"),
        ("web.transport", "tailscale", "transport = \"tailscale\""),
        (
            "web.addresses",
            "[\"https://a.example\"]",
            "addresses = [\"https://a.example\"]",
        ),
        ("web.notifications.enabled", "false", "enabled = false"),
        (
            "web.notifications.extra_push_hosts",
            "[\"push.example.com\"]",
            "extra_push_hosts = [\"push.example.com\"]",
        ),
        ("web.limits.show_bytes", "1048576", "show_bytes = 1048576"),
        (
            "web.header.items",
            "[{ item = \"status\", width = \"10%\" }]",
            "items = [{ item = \"status\", width = \"10%\" }]",
        ),
        (
            "web.strip.items",
            "[{ item = \"label\", width = 240 }]",
            "items = [{ item = \"label\", width = 240 }]",
        ),
    ] {
        let written = change("", path, Change::Set(value.to_owned())).unwrap();
        assert!(written.contains(line), "{path}: {written}");
        let removed = change(&written, path, Change::Unset).unwrap();
        assert!(!removed.contains(line), "{path}: {removed}");
    }
    let refused = change("", "web.port", Change::Set("0".to_owned())).unwrap_err();
    assert!(
        refused.contains("must be an integer from 1 to 65535"),
        "{refused}"
    );
    let refused = change(
        "",
        "web.addresses",
        Change::Set("https://a.example".to_owned()),
    );
    assert!(refused.unwrap_err().contains("takes a TOML value"));
}
