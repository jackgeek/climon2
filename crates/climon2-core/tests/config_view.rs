//! What `c2 config` prints (#1055; resolution #969, with #970 and #973):
//! the commented `config.toml` view, `--defaults`, `--changed`, a path, the
//! limits that gave way, and the retired and unknown settings a file has;
//! the mistakes in a file and `--json` (#1056). Each test renders a view of
//! a file's text and reads it as its user would.
use climon2_core::{
    config::{
        ConfigError, ExecConfig, MandatoryAllocation, MonitorConfig, RelayConfig, registry,
        view::{Form, Request, Shown, View, render},
        web::WebConfig,
    },
    protocol::TerminalSize,
};
use serde_json::{Value, json};

const FILE: &str = "/home/me/.climon2/config.toml";
const VERSION: &str = "0.1.0-rc.1";

fn request(shown: Shown, path: Option<&str>) -> Request<'_> {
    Request {
        version: VERSION,
        file: FILE,
        path,
        shown,
        form: Form::Text,
        held: hold,
        folder: "/home/you/.c2-run",
    }
}

/// The monitor's terminal model check, at one 500x200 session's mandatory
/// allocation (as `tests/monitor_config.rs` has it).
fn hold(config: MonitorConfig) -> Result<MonitorConfig, ConfigError> {
    let largest = MandatoryAllocation {
        size: TerminalSize {
            cols: 500,
            rows: 200,
        },
        parser: 2_097_152,
        current_model: 4_850_887,
        recent_page: 12_115_200,
    };
    config.hold(largest, 16_384)
}

/// The view of `text` (no file when `None`), which every read accepts.
fn view(shown: Shown, path: Option<&str>, text: Option<&str>) -> Result<String, String> {
    rendered(&request(shown, path), text).map(|view| {
        assert!(!view.refused, "{}", view.text);
        view.text
    })
}

fn rendered(request: &Request<'_>, text: Option<&str>) -> Result<View, String> {
    render(request, text.map(str::as_bytes)).map_err(|failure| {
        assert_eq!(failure.code, 125, "{failure}");
        failure.to_string()
    })
}

fn every(text: &str) -> String {
    view(Shown::Every, None, Some(text)).unwrap()
}

/// The lines from `first` up to the next blank line.
fn block(view: &str, first: &str) -> String {
    let start = view
        .find(&format!("\n{first}"))
        .unwrap_or_else(|| panic!("no {first} in\n{view}"));
    let rest = &view[start + 1..];
    rest.split("\n\n").next().unwrap().trim_end().to_owned()
}

const THREE: &str = "\
[client]
escape_prefix = \"Ctrl+A\"

[scrollback]
max_rows = 50000

[tui.theme.status]
running = { color = \"green\" }
";

#[test]
fn a_file_that_sets_three_settings_shows_them_live_with_their_defaults() {
    let view = every(THREE);
    let header = "\
# /home/me/.climon2/config.toml sets 3 of climon2 0.1.0-rc.1's settings.
# Printed by `c2 config`. This is not your file: your own comments and order are not in it.
# A live line is your value; a commented line is the default.

[client]
";
    assert!(view.starts_with(header), "{view}");
    assert_eq!(
        block(&view, "[client]"),
        "\
[client]
# The key that starts a command in an attached session. A Ctrl key: Ctrl+A to Ctrl+Z, Ctrl+[, Ctrl+\\, Ctrl+], Ctrl+^, Ctrl+_ or Ctrl+Space.
# Default: \"Ctrl+]\"
escape_prefix = \"Ctrl+A\"
# The key that takes control of a session shown elsewhere; not the escape prefix. A Ctrl key, or a key that types one printable character.
# take_control_key = \"T\""
    );
    assert_eq!(
        block(&view, "[scrollback]"),
        "\
[scrollback]
# Rows of history a session keeps for redrawing; 0 keeps none. 0 to 100000.
# Default: 10000
max_rows = 50000"
    );
    let theme = block(&view, "[tui.theme.status]");
    let running = "\
# How a running session is drawn.
# Default: { color = \"green\", fill = true }
running = { color = \"green\" }";
    assert!(theme.contains(running), "{theme}");
    assert!(
        theme.starts_with(
            "[tui.theme.status]\n# A style is { color, bold, inverted, italic, fill, brighten }. \
             A member left out keeps its default.\n"
        ),
        "{theme}"
    );
    assert!(view.ends_with("\n# show_bytes = 4194304\n"), "{view}");
    let styles = view
        .matches("\n# A style is { color, bold, inverted, italic, fill, brighten }.")
        .count();
    assert_eq!(styles, 1, "only the first theme table says what a style is");
}

#[test]
fn settings_without_a_default_show_what_unset_does_and_an_example() {
    let view = every("");
    let items = "\
# What the band and the status bar show, in order, and how wide.
# Unset: The band and the status bar show their default items. Example:
# [[tui.status_bar.items]]
# item = \"status\"
# [[tui.status_bar.items]]
# item = \"label\"
# width = \"50%\"";
    assert_eq!(block(&view, "# What the band"), items);
}

#[test]
fn settings_without_a_default_that_the_file_sets_are_live() {
    let text = "\
[[tui.status_bar.items]]
item = \"status\"

[[tui.status_bar.items]]
item = \"label\"
width = 30
";
    let view = every(text);
    let items = "\
# What the band and the status bar show, in order, and how wide.
[[tui.status_bar.items]]
item = \"status\"
[[tui.status_bar.items]]
item = \"label\"
width = 30";
    assert_eq!(block(&view, "# What the band"), items);
    let none = every("tui.status_bar.items = []\n");
    let empty = block(&none, "# What the band");
    assert!(empty.ends_with("\n[tui.status_bar]\nitems = []"), "{empty}");
}

#[test]
fn the_view_reads_back_as_the_file_it_shows() {
    let text = "\
[tui]
animations = false
[tui.chrome_dimensions.session_drawer]
small.width = 30
[tui.toast]
margin = { rows = 3, columns = 4 }
[[tui.status_bar.items]]
item = \"status\"
[tui.keys]
mode = \"prefixed\"
";
    let view = every(text);
    assert!(view.contains("\n[tui.toast]\n"), "{view}");
    assert!(view.contains("\nmargin.rows = 3\n"), "{view}");
    assert!(view.contains("\nsmall.width = 30\n"), "{view}");
    assert!(view.contains("\n# large.width = \"80%\"\n"), "{view}");
    assert_eq!(effective(&view), effective(text));
}

/// What every read of `text` reports, merged in the file's own shape.
fn effective(text: &str) -> Value {
    let bytes = text.as_bytes();
    let exec = ExecConfig::parse(bytes).unwrap();
    let monitor = MonitorConfig::parse(bytes).unwrap();
    let relay = RelayConfig::parse(bytes).unwrap();
    let web = WebConfig::parse(bytes).unwrap();
    let mut report = serde_json::to_value(&monitor).unwrap();
    report["scrollback"] = serde_json::to_value(exec.scrollback).unwrap();
    report["runtime"] = serde_json::to_value(&exec.runtime).unwrap();
    report["tui"] = serde_json::to_value(monitor.tui()).unwrap();
    report["relay"] = json!({ "limits": relay.limits });
    report["web"] = serde_json::to_value(web.web()).unwrap();
    report
}

/// `text` with each setting line uncommented: every `# key = value` line
/// that is not part of an example.
fn uncommented(text: &str) -> String {
    let mut example = false;
    let lines = text.lines().map(|line| {
        example = (example || line.ends_with(" Example:")) && !line.is_empty();
        match line.strip_prefix("# ") {
            Some(setting) if !example && setting.contains(" = ") => setting,
            _ => line,
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[test]
fn defaults_show_every_live_setting_commented_and_load_as_no_file() {
    let defaults = view(Shown::Defaults, None, None).unwrap();
    let header = "\
# Every climon2 0.1.0-rc.1 setting at its default, printed by `c2 config --defaults`.
# To change a setting, remove the `# ` before it and edit its value.
# A later climon2 may have other defaults: run the command again to see them.

[client]
";
    assert!(defaults.starts_with(header), "{defaults}");
    assert!(
        defaults
            .lines()
            .all(|line| line.is_empty() || line.starts_with(['#', '['])),
        "{defaults}"
    );
    for retired in registry::retired() {
        assert!(!defaults.contains(retired.path), "{}", retired.path);
    }
    let lines = uncommented(&defaults);
    assert_ne!(lines, defaults);
    assert_eq!(effective(&lines), effective(""));
    let set = lines
        .lines()
        .filter(|line| !line.starts_with('#') && line.contains(" = "));
    let set = set.count();
    // The runtime directory and the three lists of status items have
    // examples, not defaults.
    assert_eq!(set, registry::settings().len() - 4, "{lines}");
}

#[test]
fn defaults_never_read_the_file() {
    let from_garbage = rendered(&request(Shown::Defaults, None), Some("= not toml"));
    assert_eq!(from_garbage.unwrap().text, super_defaults());
    let one = view(
        Shown::Defaults,
        Some("scrollback"),
        Some("scrollback.max_rows = 5"),
    );
    let expected = "\
# Every climon2 0.1.0-rc.1 setting at its default, printed by `c2 config --defaults`.
# To change a setting, remove the `# ` before it and edit its value.
# A later climon2 may have other defaults: run the command again to see them.

[scrollback]
# Rows of history a session keeps for redrawing; 0 keeps none. 0 to 100000.
# max_rows = 10000
";
    assert_eq!(one.unwrap(), expected);
}

#[test]
fn changed_shows_only_what_the_file_sets() {
    let changed = view(Shown::Changed, None, Some(THREE)).unwrap();
    let live: Vec<&str> = changed
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with(['#', '[']))
        .collect();
    assert_eq!(
        live,
        [
            "escape_prefix = \"Ctrl+A\"",
            "max_rows = 50000",
            "running = { color = \"green\" }"
        ]
    );
    assert!(!changed.contains("take_control_key"), "{changed}");
    assert!(!changed.contains("[tui.theme.toast]"), "{changed}");
    let nothing = view(Shown::Changed, None, Some("")).unwrap();
    assert_eq!(nothing.lines().count(), 3, "{nothing}");
}

#[test]
fn a_path_narrows_the_view_to_its_table_or_setting() {
    let one = view(Shown::Every, Some("scrollback.max_rows"), Some(THREE)).unwrap();
    assert!(
        one.ends_with(
            "\n\n[scrollback]\n# Rows of history a session keeps for redrawing; 0 keeps none. \
             0 to 100000.\n# Default: 10000\nmax_rows = 50000\n"
        ),
        "{one}"
    );
    let theme = view(Shown::Every, Some("tui.theme"), Some(THREE)).unwrap();
    let headers: Vec<&str> = theme.lines().filter(|line| line.starts_with('[')).collect();
    assert_eq!(
        headers,
        [
            "[tui.theme]",
            "[tui.theme.status]",
            "[tui.theme.toast]",
            "[tui.theme.drawer]",
            "[tui.theme.palette]",
            "[tui.theme.bar]"
        ]
    );
    let toast = view(Shown::Every, Some("tui.theme.toast"), None).unwrap();
    assert!(
        toast.contains("\n[tui.theme.toast]\n# A style is"),
        "{toast}"
    );
    assert!(toast.contains("Its color: a colour name"), "{toast}");
    let prefix = view(Shown::Every, Some("tui.them"), None);
    assert_eq!(
        prefix,
        Err("tui.them is not a setting. Did you mean tui.theme?".to_owned())
    );
}

#[test]
fn a_misspelt_path_is_refused_with_the_nearest_setting() {
    let refused = |path| view(Shown::Every, Some(path), None).unwrap_err();
    assert_eq!(
        refused("scrollbak.max_rows"),
        "scrollbak.max_rows is not a setting. Did you mean scrollback.max_rows?"
    );
    assert_eq!(
        refused("clint"),
        "clint is not a setting. Did you mean client?"
    );
    assert_eq!(
        refused("clnt"),
        "clnt is not a setting. Did you mean client?",
        "two mistakes away is still near"
    );
    assert_eq!(
        refused("nothing.like.this"),
        "nothing.like.this is not a setting."
    );
    assert_eq!(
        refused("monitor.bel"),
        "monitor.bel is not a setting.",
        "a retired path is never offered"
    );
}

#[test]
fn a_limit_that_gave_way_shows_the_value_in_use() {
    let text = "monitor.limits.memory.history_bytes_per_session = 1073741824\n";
    let view = every(text);
    let total = "\
# Most memory every session's local history may use together, in bytes. 1 to 9223372036854775807.
# In use: 1073741824, to fit monitor.limits.memory.history_bytes_per_session.
# history_bytes_total = 268435456";
    assert!(view.contains(total), "{view}");
    let relay = every("relay.limits.memory.queue_bytes_total = 300000000\n");
    assert!(
        relay.contains("# In use: 300000000, to fit relay.limits.memory.queue_bytes_total.\n"),
        "{relay}"
    );
}

#[test]
fn retired_and_unknown_settings_the_file_sets_follow_the_settings() {
    let text = "\
[client]
clipboard = \"offer\"
[monitor]
bell = true
show_key_hints = false
[scrollbak]
max_row = 1
[tui]
no_such = 1
empty = {}
";
    let full = every(text);
    let lists = "\
# In config.toml but no longer used, so ignored:
#   monitor.bell              (since climon2 0.1.0; the monitor's \"Toggle bell\" command replaced it)
#   monitor.show_key_hints    (since climon2 0.1.0; tui.show_key_hints replaced it)
#   client.clipboard          (since climon2 0.1.0)

# In config.toml but not settings, so ignored:
#   scrollbak.max_row    (did you mean scrollback.max_rows?)
#   tui.empty
#   tui.no_such
";
    assert!(full.ends_with(lists), "{full}");
    assert!(full.starts_with(&format!("# {FILE} sets 0 of")), "{full}");
    let monitor = view_of(Some("monitor"), text);
    assert!(
        monitor.contains("\n# In config.toml but no longer used, so ignored:\n#   monitor.bell "),
        "{monitor}"
    );
    assert!(!monitor.contains("client.clipboard"), "{monitor}");
    assert!(!monitor.contains("not settings"), "{monitor}");
    let tui = view_of(Some("tui"), text);
    assert!(tui.ends_with("not settings, so ignored:\n#   tui.empty\n#   tui.no_such\n"));
    let changed = view(Shown::Changed, None, Some(text)).unwrap();
    assert!(changed.ends_with(lists), "{changed}");
}

/// #1278, #1283: the limits deleted before the first release, which nothing
/// used. Most are still settings of the other section.
#[test]
fn a_deleted_limit_is_listed_as_no_setting_whatever_it_holds() {
    for path in [
        "monitor.limits.memory.queue_bytes_total",
        "monitor.limits.discovery.stall_ms",
        "relay.limits.payload.assembly_records",
        "relay.limits.payload.assembly_bytes",
        "relay.limits.scheduling.loads",
        "relay.limits.scheduling.starts",
        "relay.limits.scheduling.newer_start_burst",
        "relay.limits.discovery.stall_ms",
        "relay.limits.deadlines.load_ms",
        "relay.limits.deadlines.shutdown_ms",
        "relay.limits.deadlines.final_host_ms",
        "relay.limits.deadlines.assembly_ms",
    ] {
        for value in ["5000", "\"x\""] {
            let full = every(&format!("{path} = {value}\n"));
            let unknown = format!("\n# In config.toml but not settings, so ignored:\n#   {path}");
            assert!(full.contains(&unknown), "{full}");
            assert!(full.starts_with(&format!("# {FILE} sets 0 of")), "{full}");
        }
    }
    let full = every("");
    for own in [
        "# queue_bytes_total = 67108864\n",
        "# shutdown_ms = 10000\n",
        "# load_ms = 10000\n",
        "# loads = 2\n",
    ] {
        assert_eq!(full.matches(own).count(), 1, "{own}");
    }
    assert!(!full.contains("# stall_ms"), "{full}");
}

fn view_of(path: Option<&str>, text: &str) -> String {
    view(Shown::Every, path, Some(text)).unwrap()
}

#[test]
fn a_retired_path_named_alone_is_explained() {
    let notice = "# monitor.bell is no longer used (since climon2 0.1.0; \
                  the monitor's \"Toggle bell\" command replaced it).\n";
    assert_eq!(view_of(Some("monitor.bell"), ""), notice);
    assert_eq!(
        view_of(Some("monitor.bell"), "monitor.bell = 3"),
        format!("{notice}# config.toml sets it, so it is ignored.\n")
    );
    assert_eq!(
        view(Shown::Defaults, Some("client.clipboard"), None).unwrap(),
        "# client.clipboard is no longer used (since climon2 0.1.0).\n"
    );
}

#[test]
fn with_no_file_every_setting_is_at_its_default() {
    let shown = view(Shown::Every, None, None).unwrap();
    assert!(
        shown.starts_with(&format!(
            "# No {FILE}: every setting is at its default.\n# Printed by `c2 config`."
        )),
        "{shown}"
    );
    let body = |text: &str| text.split_once("\n\n").unwrap().1.to_owned();
    let defaults = super_defaults();
    assert_eq!(body(&shown), body(&defaults));
}

fn super_defaults() -> String {
    view(Shown::Defaults, None, None).unwrap()
}

/// The view of a file some read refuses: still every setting, then why.
fn refusal(path: Option<&str>, text: &str) -> String {
    let view = rendered(&request(Shown::Every, path), Some(text)).unwrap();
    assert!(view.refused, "{}", view.text);
    view.text
}

#[test]
fn a_value_out_of_range_is_marked_and_the_file_refused() {
    let shown = refusal(None, "[monitor.limits.ui]\nfps = 500\n");
    let fps = "\
# Most frames the monitor draws a second. 1 to 120.
# INVALID: must be an integer from 1 to 120.
# Default: 30
fps = 500
";
    assert!(shown.contains(fps), "{shown}");
    assert!(shown.contains("\n# take_control_key = \"T\"\n"), "{shown}");
    let tail = "\n\n\
# climon2: error: config.toml is invalid: monitor.limits.ui.fps must be an integer from 1 to 120
# exec, monitor and web refuse this file.
";
    assert!(shown.ends_with(tail), "{shown}");
    assert_eq!(shown.matches("# INVALID: ").count(), 1, "{shown}");
}

#[test]
fn each_setting_wrong_on_its_own_is_marked_and_every_read_refusing_is_named() {
    let text = "\
scrollback.max_rows = 100001
client.escape_prefix = \"Q\"
relay.limits.memory.total_bytes = \"big\"
";
    let shown = refusal(None, text);
    for marked in [
        "# INVALID: must be an integer from 0 to 100000.\n# Default: 10000\nmax_rows = 100001\n",
        "# INVALID: invalid key string \"Q\".\n# Default: \"Ctrl+]\"\nescape_prefix = \"Q\"\n",
        "# INVALID: invalid type: string \"big\", expected u64.\n",
    ] {
        assert!(shown.contains(marked), "{marked}\n{shown}");
    }
    assert!(
        shown.ends_with("\n# exec, attach, monitor, relay and web refuse this file.\n"),
        "{shown}"
    );
    let errors = shown
        .lines()
        .filter(|line| line.starts_with("# climon2: error: "));
    assert_eq!(
        errors.count(),
        2,
        "each read stops at its first error, and exec, attach and the two monitors share one: {shown}"
    );
}

#[test]
fn limits_that_do_not_fit_together_show_the_first_error_across_settings() {
    let text = "\
[monitor.limits.retry]
cap_ms = 30000
initial_ms = 30001
";
    let shown = refusal(None, text);
    assert!(!shown.contains("# INVALID: "), "each fits alone: {shown}");
    let tail = "\n\n\
# climon2: error: config.toml is invalid: monitor.limits.retry.initial_ms (30001) may not exceed monitor.limits.retry.cap_ms (30000)
# exec, monitor and web refuse this file.
";
    assert!(shown.ends_with(tail), "{shown}");
}

#[test]
fn two_settings_on_one_key_show_the_error_and_the_reads_that_refuse() {
    let text = "\
[client]
escape_prefix = \"Ctrl+P\"
take_control_key = \"Ctrl+P\"
";
    let shown = refusal(None, text);
    assert!(
        !shown.contains("# INVALID: "),
        "each is valid alone: {shown}"
    );
    let tail = "\n\n\
# climon2: error: config.toml is invalid: client: escape_prefix and take_control_key are the same key
# exec, attach, monitor and web refuse this file.
";
    assert!(shown.ends_with(tail), "{shown}");
    let one = refusal(Some("client"), text);
    assert!(one.ends_with(tail), "a path shows the refusal too: {one}");
}

#[test]
fn a_retired_path_named_alone_still_says_why_the_file_is_refused() {
    let shown = refusal(
        Some("monitor.bell"),
        "monitor.bell = 1\nscrollback.max_rows = 100001\n",
    );
    let expected = "\
# monitor.bell is no longer used (since climon2 0.1.0; the monitor's \"Toggle bell\" command replaced it).
# config.toml sets it, so it is ignored.

# climon2: error: config.toml is invalid: scrollback.max_rows must be an integer from 0 to 100000
# exec and web refuse this file.
";
    assert_eq!(shown, expected);
}

#[test]
fn a_file_only_the_terminal_model_check_refuses_names_the_two_monitors_alone() {
    let text = "monitor.limits.memory.client_bytes = 16777216\n";
    let shown = refusal(None, text);
    let error = "the current model and recent page of a 500x200 session and its client \
                 library's share (20373959) may not exceed \
                 monitor.limits.memory.client_bytes (16777216)";
    assert!(
        shown.contains(&format!("\n# INVALID: {error}.\n# Default: ")),
        "{shown}"
    );
    let tail = format!(
        "\n\n# climon2: error: config.toml is invalid: {error}\n# monitor and web refuse this file.\n"
    );
    assert!(shown.ends_with(&tail), "{shown}");
}

#[test]
fn a_limit_only_the_terminal_model_check_raises_shows_the_value_in_use() {
    let shown = every("monitor.limits.queues.event_bytes = 60000000\n");
    let client = "\
# In use: 79325383, to fit monitor.limits.queues.event_bytes.
# client_bytes = 67174400
";
    assert!(shown.contains(client), "{shown}");
}

#[test]
fn a_record_ceiling_a_link_cannot_state_names_the_relay_and_the_web_monitor() {
    let least = "relay.limits.payload.wire_frame_bytes = 16384\n";
    assert!(every(least).contains("\nwire_frame_bytes = 16384\n"));
    let shown = refusal(None, "relay.limits.payload.wire_frame_bytes = 16383\n");
    let error = "relay.limits.payload.wire_frame_bytes (16383) must be at least 16384, \
                 the least record ceiling a link allows";
    let tail = format!(
        "\n\n# climon2: error: config.toml is invalid: {error}\n# relay and web refuse this file.\n"
    );
    assert!(shown.ends_with(&tail), "{shown}");
    let marked = format!("\n# INVALID: {error}.\n# Default: 1048576\nwire_frame_bytes = 16383\n");
    assert!(shown.contains(&marked), "{shown}");
}

#[test]
fn a_file_that_is_not_toml_is_refused_with_how_to_see_the_defaults() {
    let error = view(Shown::Changed, Some("tui"), Some("= x")).unwrap_err();
    let (first, second) = error.split_once('\n').unwrap();
    assert!(first.starts_with("config.toml is malformed: "), "{first}");
    assert!(first.ends_with(" at line 1, column 1"), "{first}");
    assert_eq!(
        second,
        "Its settings cannot be shown. 'c2 config --defaults' still prints every default."
    );
    let json = Request {
        form: Form::Json,
        ..request(Shown::Every, None)
    };
    assert_eq!(rendered(&json, Some("= x")), Err(error));
}

#[test]
fn every_kind_of_setting_says_what_it_may_hold() {
    let view = super_defaults();
    for expected in [
        "# Whether anything moves; false also stops colours being queried.\n",
        "Whether the interface draws colour; NO_COLOR also turns it off. \"auto\" or \"never\".\n",
        "or -right. \"top-left\", \"top-middle\", \"top-right\", \"center-left\", \"center-middle\", \
         \"center-right\", \"bottom-left\", \"bottom-middle\" or \"bottom-right\".\n",
        "a percentage of the terminal. At least 8 cells, or \"1%\" to \"100%\".\n",
        "\"default\" draws none. \"auto\", a colour name, \"color(N)\" or \"#rrggbb\".\n",
        "# The border of a hint toast. Its color: a colour name, \"color(N)\" or \"#rrggbb\".\n",
        "# How a running session is drawn.\n# running = { color = \"green\", fill = true }\n",
        "# needs_attention = { color = \"yellow\", bold = true, inverted = true }\n",
        "# unavailable = { color = \"default\", italic = true }\n",
        "# hint = { color = \"magenta\" }\n",
        "# show_key_hints = true\n",
    ] {
        assert!(view.contains(expected), "{expected}");
    }
}

/// `--json` of `text` as `shown` and `path` ask, read back.
fn json_of(shown: Shown, path: Option<&str>, text: Option<&str>) -> (Value, bool) {
    let request = Request {
        form: Form::Json,
        ..request(shown, path)
    };
    let view = rendered(&request, text).unwrap();
    assert!(view.text.ends_with("}\n"), "{}", view.text);
    (serde_json::from_str(&view.text).unwrap(), view.refused)
}

fn setting<'a>(object: &'a Value, path: &str) -> &'a Value {
    let settings = object["settings"].as_array().unwrap();
    let found = settings.iter().find(|setting| setting["path"] == path);
    found.unwrap_or_else(|| panic!("no {path}"))
}

const MIXED: &str = "\
[client]
escape_prefix = \"Ctrl+A\"
clipboard = \"offer\"
[monitor]
bell = true
show_key_hints = false
[monitor.limits.memory]
history_bytes_per_session = 1073741824
[scrollbak]
max_row = 1
";

#[test]
fn json_holds_every_field_in_registry_order() {
    let (object, refused) = json_of(Shown::Every, None, Some(MIXED));
    assert!(!refused);
    let request = Request {
        form: Form::Json,
        ..request(Shown::Every, None)
    };
    let text = rendered(&request, Some(MIXED)).unwrap().text;
    let keys: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("  \"")?.split_once('"'))
        .map(|(key, _)| key)
        .collect();
    let expected = [
        "version",
        "config",
        "settings",
        "unknown",
        "retired",
        "errors",
        "refused_by",
    ];
    assert_eq!(keys, expected);
    assert_eq!(object["version"], VERSION);
    assert_eq!(object["config"], FILE);
    let paths: Vec<&str> = object["settings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|setting| setting["path"].as_str().unwrap())
        .collect();
    let registry: Vec<&str> = registry::settings().iter().map(|s| s.path).collect();
    assert_eq!(paths, registry);
    assert_eq!(
        setting(&object, "client.escape_prefix"),
        &json!({
            "path": "client.escape_prefix",
            "value": "Ctrl+A",
            "from": "config.toml",
            "default": "Ctrl+]",
            "allowed": "A Ctrl key: Ctrl+A to Ctrl+Z, Ctrl+[, Ctrl+\\, Ctrl+], Ctrl+^, Ctrl+_ or Ctrl+Space.",
            "description": "The key that starts a command in an attached session.",
        })
    );
    assert_eq!(
        setting(&object, "monitor.limits.memory.history_bytes_total"),
        &json!({
            "path": "monitor.limits.memory.history_bytes_total",
            "value": 1_073_741_824,
            "from": "fitted",
            "default": 268_435_456,
            "allowed": "1 to 9223372036854775807.",
            "description": "Most memory every session's local history may use together, in bytes.",
            "fitted_to": "monitor.limits.memory.history_bytes_per_session",
        })
    );
    let animations = setting(&object, "tui.animations");
    assert_eq!(animations["from"], "default");
    assert_eq!(animations["value"], true);
    assert_eq!(animations["allowed"], Value::Null);
    let running = setting(&object, "tui.theme.status.running");
    let style = json!({
        "color": "green", "bold": false, "inverted": false, "italic": false, "fill": true, "brighten": false,
    });
    assert_eq!(running["value"], style);
    assert_eq!(running["default"], style);
    let items = setting(&object, "tui.status_bar.items");
    assert_eq!(
        (&items["value"], &items["default"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(object["unknown"], json!(["scrollbak.max_row"]));
    assert_eq!(
        object["retired"],
        json!([
            {
                "path": "monitor.bell",
                "since": "0.1.0",
                "replaced_by": null,
                "note": "the monitor's \"Toggle bell\" command",
            },
            {
                "path": "monitor.show_key_hints",
                "since": "0.1.0",
                "replaced_by": "tui.show_key_hints",
                "note": null,
            },
            {
                "path": "client.clipboard",
                "since": "0.1.0",
                "replaced_by": null,
                "note": null,
            },
        ])
    );
    assert_eq!(
        (&object["errors"], &object["refused_by"]),
        (&json!([]), &json!([]))
    );
}

/// #1384: a total that rises only for what a web view needs is shown as the
/// web monitor has it. One that the monitor's own check raises already is
/// shown once.
#[test]
fn a_total_raised_for_a_web_view_is_shown_once() {
    const TOTAL: &str = "monitor.limits.memory.total_bytes";
    for (set, value, by) in [
        (
            "monitor.limits.resources.release_bytes",
            600_000_000_u64,
            635_021_263,
        ),
        (
            "monitor.limits.memory.client_bytes",
            1_000_000_000,
            1_000_000_000,
        ),
    ] {
        let (object, _) = json_of(Shown::Every, None, Some(&format!("{set} = {value}\n")));
        let total = setting(&object, TOTAL);
        assert_eq!(
            [&total["from"], &total["fitted_to"], &total["value"]],
            [&json!("fitted"), &json!(set), &json!(by)]
        );
        let text = every(&format!("{set} = {value}\n"));
        let line = format!("# In use: {by}, to fit {set}.");
        assert_eq!(text.matches(&line).count(), 1, "{text}");
    }
}

#[test]
fn json_matches_the_text_view_of_the_same_file() {
    let (object, _) = json_of(Shown::Every, None, Some(MIXED));
    let text = every(MIXED);
    let settings = object["settings"].as_array().unwrap();
    let from = |source: &'static str| settings.iter().filter(move |s| s["from"] == source);
    let set = from("config.toml").count();
    assert!(
        text.starts_with(&format!("# {FILE} sets {set} of")),
        "{text}"
    );
    for fitted in from("fitted") {
        let line = format!(
            "\n# In use: {}, to fit {}.\n",
            fitted["value"],
            fitted["fitted_to"].as_str().unwrap()
        );
        assert!(text.contains(&line), "{line}");
    }
    let in_use = text.matches("\n# In use: ").count();
    assert_eq!(in_use, from("fitted").count());
    let (defaults, _) = json_of(Shown::Defaults, None, Some(MIXED));
    assert_eq!(defaults["config"], Value::Null);
    let settings = defaults["settings"].as_array().unwrap();
    assert!(
        settings
            .iter()
            .all(|s| s["from"] == "default" && s["value"] == s["default"])
    );
    assert_eq!(defaults["retired"], json!([]));
}

#[test]
fn json_marks_an_invalid_value_and_names_the_reads_that_refuse() {
    let text = "\
scrollback.max_rows = 100001
tui.theme.status.running = { color = \"green\", bold = 1979-05-27 }
[[tui.status_bar.items]]
item = \"status\"
";
    let (object, refused) = json_of(Shown::Every, None, Some(text));
    assert!(refused);
    let rows = setting(&object, "scrollback.max_rows");
    assert_eq!(rows["value"], 100_001);
    assert_eq!(rows["from"], "config.toml");
    assert_eq!(rows["error"], "must be an integer from 0 to 100000");
    assert_eq!(setting(&object, "client.escape_prefix").get("error"), None);
    assert_eq!(
        object["errors"],
        json!([
            "config.toml is invalid: scrollback.max_rows must be an integer from 0 to 100000",
            "config.toml is invalid: tui.theme.status.running.bold must be true or false"
        ])
    );
    assert_eq!(object["refused_by"], json!(["exec", "monitor", "web"]));
    let running = setting(&object, "tui.theme.status.running");
    let written = json!({ "color": "green", "bold": "1979-05-27" });
    assert_eq!(running["value"], written, "a date is its TOML text");
    let items = setting(&object, "tui.status_bar.items");
    assert_eq!(items["value"], json!([{ "item": "status" }]));
}

#[test]
fn json_with_a_path_holds_only_that_part() {
    let text = "\
[tui.theme.status]
running = { color = \"green\" }
nope = 1
[monitor]
bell = true
";
    let (object, _) = json_of(Shown::Every, Some("tui.theme"), Some(text));
    let settings = object["settings"].as_array().unwrap();
    assert!(!settings.is_empty());
    assert!(
        settings
            .iter()
            .all(|s| s["path"].as_str().unwrap().starts_with("tui.theme."))
    );
    assert_eq!(object["unknown"], json!(["tui.theme.status.nope"]));
    assert_eq!(object["retired"], json!([]));
    let (changed, _) = json_of(Shown::Changed, Some("tui.theme"), Some(text));
    assert_eq!(changed["settings"].as_array().unwrap().len(), 1);
    let (bell, _) = json_of(Shown::Every, Some("monitor.bell"), Some(text));
    assert_eq!(bell["settings"], json!([]));
    assert_eq!(bell["retired"][0]["path"], "monitor.bell");
}
