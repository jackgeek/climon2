//! What `c2 config` prints (#1055; resolution #969, with #970 and #973):
//! the commented `config.toml` view, `--defaults`, `--changed`, a path, the
//! limits that gave way, and the retired and unknown settings a file has.
//! Each test renders a view of a file's text and reads it as its user
//! would.
use climon2_core::config::{
    ExecConfig, MonitorConfig, RelayConfig, registry,
    view::{Request, Shown, render},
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
    }
}

/// The view of `text` (no file when `None`).
fn view(shown: Shown, path: Option<&str>, text: Option<&str>) -> Result<String, String> {
    render(&request(shown, path), text.map(str::as_bytes))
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
# Default: { color = \"blue\", inverted = true }
running = { color = \"green\" }";
    assert!(theme.contains(running), "{theme}");
    assert!(
        theme.starts_with(
            "[tui.theme.status]\n# A style is { color, bold, inverted, italic }. \
             A member left out keeps its default.\n"
        ),
        "{theme}"
    );
    assert!(view.ends_with("\n# \"session.delete\" = []\n"), "{view}");
    let styles = view
        .matches("\n# A style is { color, bold, inverted, italic }.")
        .count();
    assert_eq!(styles, 1, "only the first theme table says what a style is");
}

#[test]
fn settings_without_a_default_show_what_unset_does_and_an_example() {
    let view = every("");
    let items = "\
# What the status drawer and the status bar show, in order, and how wide.
# Unset: The status drawer and the status bar show their default items. Example:
# [[tui.status_bar.items]]
# item = \"status\"
# [[tui.status_bar.items]]
# item = \"label\"
# width = \"50%\"";
    assert_eq!(block(&view, "# What the status drawer"), items);
    let bindings = "\
[tui.keys.bindings]
# Keys for a command, by command ID: a key, a list of up to two keys, or [] for none.
# Unset: Each command keeps its default keys. Example:
# \"clipboard.copy\" = \"Ctrl+Y\"
# \"session.delete\" = []";
    assert_eq!(block(&view, "[tui.keys.bindings]"), bindings);
}

#[test]
fn settings_without_a_default_that_the_file_sets_are_live() {
    let text = "\
[[tui.status_bar.items]]
item = \"status\"

[[tui.status_bar.items]]
item = \"label\"
width = 30

[tui.keys.bindings]
\"clipboard.copy\" = [\"Ctrl+Y\", \"Y\"]
";
    let view = every(text);
    let items = "\
# What the status drawer and the status bar show, in order, and how wide.
[[tui.status_bar.items]]
item = \"status\"
[[tui.status_bar.items]]
item = \"label\"
width = 30";
    assert_eq!(block(&view, "# What the status drawer"), items);
    assert!(
        block(&view, "[tui.keys.bindings]").ends_with("\n\"clipboard.copy\" = [\"Ctrl+Y\", \"Y\"]"),
        "{view}"
    );
    let none = every("tui.status_bar.items = []\n");
    let empty = block(&none, "# What the status drawer");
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
[tui.keys.bindings]
\"clipboard.copy\" = \"Ctrl+Y\"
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
    let mut report = serde_json::to_value(&monitor).unwrap();
    report["scrollback"] = serde_json::to_value(exec.scrollback).unwrap();
    report["tui"] = serde_json::to_value(monitor.tui()).unwrap();
    report["relay"] = json!({ "limits": relay.limits });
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
    assert_eq!(set, registry::settings().len() - 2, "{lines}");
}

#[test]
fn defaults_never_read_the_file() {
    let from_garbage = render(&request(Shown::Defaults, None), Some(b"= not toml"));
    assert_eq!(from_garbage, view(Shown::Defaults, None, None));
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

#[test]
fn a_file_the_loader_refuses_is_refused_with_its_reason() {
    assert_eq!(
        view(Shown::Every, None, Some("[monitor.limits.ui]\nfps = 500\n")),
        Err(
            "config.toml is invalid: monitor.limits.ui.fps must be an integer from 1 to 120"
                .to_owned()
        )
    );
    let malformed = view(Shown::Changed, Some("tui"), Some("= x")).unwrap_err();
    assert!(
        malformed.starts_with("config.toml is malformed: "),
        "{malformed}"
    );
    let relay = view(Shown::Every, None, Some("relay.limits.memory = 1")).unwrap_err();
    assert!(relay.starts_with("config.toml is invalid: "), "{relay}");
    let exec = view(Shown::Every, None, Some("scrollback.max_rows = -1")).unwrap_err();
    assert!(exec.starts_with("config.toml is invalid: "), "{exec}");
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
        "# How a running session is drawn.\n# running = { color = \"blue\", inverted = true }\n",
        "# needs_attention = { color = \"yellow\", bold = true, inverted = true }\n",
        "# unavailable = { color = \"default\", italic = true }\n",
        "# hint = { color = \"magenta\" }\n",
        "# show_key_hints = true\n",
    ] {
        assert!(view.contains(expected), "{expected}");
    }
}
