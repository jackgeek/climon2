//! `c2 config set` for a setting the file does not set, and for no file
//! at all (#1059; resolution #1037): where the new line goes, and that
//! every byte outside it is kept, whatever the line endings, with and
//! without a byte order mark and a final newline.
use climon2_core::config::{
    ConfigError, MonitorConfig,
    edit::{Change, Outcome, Request, apply},
    view::{self, Form, Shown},
};

const FILE: &str = "/home/me/.climon2/config.toml";
const REMINDER: &str = "Programs already running keep the value they started with.";
const MAX_ROWS: &str = "scrollback.max_rows";
const TAKE: &str = "client.take_control_key";
const COPY: &str = "tui.keys.bindings.clipboard.copy";

/// A terminal model check that every snapshot passes.
fn held(config: MonitorConfig) -> Result<MonitorConfig, ConfigError> {
    Ok(config)
}

fn change(text: Option<&str>, path: &str, value: &str) -> Result<Outcome, String> {
    let change = Change::Set(value.to_owned());
    let request = Request {
        file: FILE,
        path,
        change: &change,
        held,
    };
    apply(&request, text.map(str::as_bytes))
}

fn set(text: &str, path: &str, value: &str) -> Result<Outcome, String> {
    change(Some(text), path, value)
}

/// The text a change that was written leaves.
fn written(outcome: Result<Outcome, String>) -> String {
    outcome.unwrap().text.expect("the change is written")
}

/// `text` with LF or CRLF endings, with or without a byte order mark.
fn shapes(text: &str) -> Vec<(String, &'static str)> {
    assert!(!text.contains('\r'));
    let mut shapes = Vec::new();
    for ending in ["\n", "\r\n"] {
        for mark in ["", "\u{feff}"] {
            let body = text.replace('\n', ending);
            shapes.push((format!("{mark}{body}"), ending));
        }
    }
    shapes
}

/// What `set` makes of `before` with `added` put in place of the `<>` in
/// it, in every shape. With `cut`, the file ends where the `<>` is and
/// has no final newline: the change then adds one first, the file's own
/// when it has one and a line feed otherwise.
fn adds(before: &str, path: &str, value: &str, added: &str) {
    let (head, tail) = before.split_once("<>").expect("a place for the line");
    for (cut, tail) in [(false, tail), (true, "")] {
        let first = if cut {
            head.trim_end_matches('\n')
        } else {
            head
        };
        let old = format!("{first}{tail}");
        let new = format!("{head}{added}{tail}");
        for ((old, _), (new, ending)) in shapes(&old).into_iter().zip(shapes(&new)) {
            // A file of one line with no ending has no ending to copy.
            if !old.contains('\n') && ending == "\r\n" {
                continue;
            }
            assert_eq!(written(set(&old, path, value)), new, "{old:?}");
        }
    }
}

fn defaults() -> String {
    let request = view::Request {
        version: "1.2.3",
        file: FILE,
        path: None,
        shown: Shown::Defaults,
        form: Form::Text,
        held,
    };
    view::render(&request, None).unwrap().text
}

#[test]
fn on_a_saved_defaults_view_the_line_goes_directly_below_the_commented_one() {
    let saved = defaults();
    let commented = "[scrollback]\n# Rows of history a session keeps for redrawing; 0 keeps none. 0 to 100000.\n# max_rows = 10000\n";
    assert_eq!(saved.matches(commented).count(), 1, "{saved}");
    let before = saved.replace(commented, &format!("{commented}<>"));
    adds(&before, MAX_ROWS, "50000", "max_rows = 50000\n");
    let outcome = set(&saved, MAX_ROWS, "50000").unwrap();
    assert_eq!(
        outcome.lines,
        [
            format!("{MAX_ROWS} = 50000 in {FILE} (was the default, 10000)"),
            REMINDER.to_owned()
        ]
    );
}

#[test]
fn the_line_goes_below_the_last_comment_that_is_this_setting_in_its_own_table() {
    // Not below another setting's comment, one in another table, one that
    // is not a line of TOML, or one inside a value.
    let before = "\
# max_rows = 1
[client]
# max_rows = 2
escape_prefix = \"Ctrl+A\"

[scrollback]
  #max_rows=3 # was too small
# max_rows is the number of rows
# max_rows = 4 = 5
#   max_rows = 6
<># other = 7

[tui]
# max_rows = 8
";
    adds(before, MAX_ROWS, "50000", "max_rows = 50000\n");
}

/// A saved `c2 config --defaults` writes some settings with a dotted key
/// under the header of a table above their own.
#[test]
fn a_dotted_commented_line_in_a_table_above_takes_the_line_with_its_dotted_key() {
    const ROWS: &str = "tui.toast.margin.rows";
    let saved = defaults();
    let commented = "# margin.rows = 1\n";
    assert_eq!(saved.matches(commented).count(), 1, "{saved}");
    let before = saved.replace(commented, &format!("{commented}<>"));
    adds(&before, ROWS, "3", "margin.rows = 3\n");
    // Only the nearest table above with a header can take it: a dotted
    // key further up would name that table a second time.
    let nearest = "[tui]\n# toast.margin.rows = 1\n\n[tui.toast]\n# margin.rows = 1\n<>";
    adds(nearest, ROWS, "3", "margin.rows = 3\n");
    let far = "[tui]\n# toast.margin.rows = 1\n\n[tui.toast]\n# margin.columns = 1\n<>";
    adds(far, ROWS, "3", "\n[tui.toast.margin]\nrows = 3\n");
    let clear = "[tui]\n# toast.margin.rows = 1\n<>\n[scrollback]\n";
    adds(clear, ROWS, "3", "toast.margin.rows = 3\n");
    // The top of the file, before its first header, is the table above
    // every other.
    let top =
        "# mine\n# tui.toast.margin.rows = 1\n<>\n[scrollback]\n# tui.toast.margin.rows = 2\n";
    adds(top, ROWS, "3", "tui.toast.margin.rows = 3\n");
    adds(
        "# scrollback.max_rows = 1\n<>",
        MAX_ROWS,
        "5",
        "scrollback.max_rows = 5\n",
    );
    let first = "[client]\n# scrollback.max_rows = 1\n<>";
    adds(first, MAX_ROWS, "5", "\n[scrollback]\nmax_rows = 5\n");
    // Its own table's header comes first.
    let own = "[tui.toast]\n# margin.rows = 1\n\n[tui.toast.margin]\n<>";
    adds(own, ROWS, "3", "rows = 3\n");
}

/// The status items are a list of tables, each under a header that ends
/// the table before it.
#[test]
fn a_table_ends_at_the_header_of_a_list_of_tables() {
    let before = "\
[client]
escape_prefix = \"Ctrl+A\"
<>
[[tui.status_bar.items]]
item = \"status\"
# take_control_key = \"T\"

[[tui.status_bar.items]]
item = \"label\"
";
    adds(before, TAKE, "Y", "take_control_key = \"Y\"\n");
}

#[test]
fn a_commented_line_wins_over_the_tables_live_settings() {
    let before = "[client]\n# take_control_key = \"T\"\n<>escape_prefix = \"Ctrl+A\"\n";
    adds(before, TAKE, "Y", "take_control_key = \"Y\"\n");
}

#[test]
fn without_a_commented_line_it_goes_after_the_tables_last_live_setting() {
    let before = "\
# mine
[client]
# the key I like
  escape_prefix = \"Ctrl+A\" # mine
<># take control with T

[scrollback]
max_rows = 5
";
    adds(before, TAKE, "Y", "take_control_key = \"Y\"\n");
    // The last setting's value may end lines after it starts.
    let lines = "\
[tui.keys.bindings]
palette = \"Ctrl+P\"
exit = [
  \"Ctrl+Q\",
] # two
<>
[scrollback]
max_rows = 5
";
    adds(lines, COPY, "Ctrl+Y", "\"clipboard.copy\" = \"Ctrl+Y\"\n");
    // A setting written with dotted keys under the header is one of its
    // live settings.
    let dotted = "[tui]\ntoast.margin.rows = 2\n<># end\n";
    adds(
        dotted,
        "tui.show_key_hints",
        "false",
        "show_key_hints = false\n",
    );
}

#[test]
fn in_a_table_with_no_live_setting_it_goes_after_the_header() {
    let before =
        "[client]\nescape_prefix = \"Ctrl+A\"\n\n[scrollback] # history\n<># note\n\n[tui]\n";
    adds(before, MAX_ROWS, "5", "max_rows = 5\n");
    adds("[scrollback]\n<>", MAX_ROWS, "5", "max_rows = 5\n");
}

#[test]
fn with_no_header_a_blank_line_the_header_and_the_setting_end_the_file() {
    let before = "# mine\n[client]\nescape_prefix = \"Ctrl+A\" # mine\n<>";
    adds(before, MAX_ROWS, "5", "\n[scrollback]\nmax_rows = 5\n");
    // A table that only its sub-tables' headers name has no header.
    let implicit = "[tui.toast.margin]\nrows = 2\n<>";
    adds(
        implicit,
        "tui.show_key_hints",
        "false",
        "\n[tui]\nshow_key_hints = false\n",
    );
    // Keys at the top of the file, dotted or not, do not stop a header.
    let top = "scrollback.max_rows = 5\n<>";
    adds(top, TAKE, "Y", "\n[client]\ntake_control_key = \"Y\"\n");
}

#[test]
fn a_file_with_nothing_in_it_gets_the_header_and_the_setting_only() {
    for (empty, _) in shapes("") {
        assert_eq!(
            written(set(&empty, MAX_ROWS, "5")),
            format!("{empty}[scrollback]\nmax_rows = 5\n")
        );
    }
}

#[test]
fn a_table_written_with_dotted_keys_or_inline_is_refused_with_the_line_to_add() {
    let refused = |table: &str, line: &str| {
        format!(
            "{FILE} does not write {table} under a [{table}] header of its own (it uses dotted \
             keys or an inline table), so `c2 config set` cannot add to it. Add `{line}` to \
             that table by hand."
        )
    };
    let client = refused("client", "take_control_key = \"Y\"");
    for text in [
        "client.escape_prefix = \"Ctrl+A\"\n",
        "client = { escape_prefix = \"Ctrl+A\" }\n",
    ] {
        assert_eq!(set(text, TAKE, "Y"), Err(client.clone()), "{text}");
    }
    // A table inside one written with dotted keys under a header.
    let inner = "[monitor]\nlimits.memory.total_bytes = 603979776\n";
    assert_eq!(
        set(inner, "monitor.limits.memory.client_bytes", "67174400"),
        Err(refused("monitor.limits.memory", "client_bytes = 67174400"))
    );
    let keys = "[tui.keys]\nbindings = { exit = \"Ctrl+Q\" }\n";
    assert_eq!(
        set(keys, COPY, "Ctrl+Y"),
        Err(refused(
            "tui.keys.bindings",
            "\"clipboard.copy\" = \"Ctrl+Y\""
        ))
    );
    // What is not a table at all is refused the same way.
    assert_eq!(
        set("scrollback = 5\n", MAX_ROWS, "5"),
        Err(refused("scrollback", "max_rows = 5"))
    );
}

#[test]
fn one_commands_keys_go_under_the_bindings_table_the_same_way() {
    let line = "\"clipboard.copy\" = \"Ctrl+Y\"\n";
    adds(
        "[tui.keys.bindings]\nexit = \"Ctrl+Q\"\n<>",
        COPY,
        "Ctrl+Y",
        line,
    );
    adds(
        "[tui.keys.bindings]\n# \"clipboard.copy\" = \"Ctrl+C\"\n<># \"session.delete\" = []\n",
        COPY,
        "Ctrl+Y",
        line,
    );
    adds(
        "[tui.keys]\n<>",
        COPY,
        "[\"Ctrl+Y\", \"Ctrl+U\"]",
        "\n[tui.keys.bindings]\n\"clipboard.copy\" = [\"Ctrl+Y\", \"Ctrl+U\"]\n",
    );
    // A comment inside a value is no place for a line.
    adds(
        "[tui.keys.bindings]\nexit = [\n# \"clipboard.copy\" = \"Ctrl+C\"\n  \"Ctrl+Q\",\n]\n<>",
        COPY,
        "Ctrl+Y",
        line,
    );
    // A command ID without a dot needs no quotes.
    adds(
        "[tui.keys.bindings]\n<>",
        "tui.keys.bindings.exit",
        "Ctrl+Q",
        "exit = \"Ctrl+Q\"\n",
    );
    assert_eq!(
        set("", COPY, "Ctrl+Y").unwrap().lines[0],
        format!("{COPY} = \"Ctrl+Y\" in {FILE} (was the command's default keys)")
    );
}

#[test]
fn with_no_file_the_new_one_holds_a_pointer_the_header_and_the_setting() {
    let outcome = change(None, MAX_ROWS, "50000").unwrap();
    assert_eq!(
        outcome.text.as_deref(),
        Some(
            "# climon2 settings. Run `c2 config` to see every setting and its default.\n\n\
             [scrollback]\nmax_rows = 50000\n"
        )
    );
    assert_eq!(
        outcome.lines,
        [
            format!("{MAX_ROWS} = 50000 in {FILE} (was the default, 10000)"),
            REMINDER.to_owned()
        ]
    );
    let style = change(None, "tui.theme.status.running", "{ color = \"blue\" }");
    assert!(written(style).ends_with("\n\n[tui.theme.status]\nrunning = { color = \"blue\" }\n"));
}

#[test]
fn a_value_refused_for_a_file_is_refused_the_same_way_with_no_file() {
    let total = "monitor.limits.memory.total_bytes";
    for (path, value) in [
        (MAX_ROWS, "100001"),
        (MAX_ROWS, "many"),
        ("client.escape_prefix", "T"),
        (total, "1"),
        ("monitor.bell", "true"),
        ("scrollbak.max_rows", "5"),
    ] {
        let refused = set("", path, value).unwrap_err();
        assert!(refused.contains(path), "{refused}");
        assert_eq!(change(None, path, value), Err(refused));
    }
    // The two client keys cannot be the same key, and the default of the
    // one the file leaves unset takes part.
    let same = set("[scrollback]\n", "client.escape_prefix", "Ctrl+T");
    assert!(same.is_ok(), "{same:?}");
    let clash = set("[scrollback]\n", TAKE, "Ctrl+]").unwrap_err();
    assert!(
        clash.starts_with(&format!("{TAKE} cannot be \"Ctrl+]\": ")),
        "{clash}"
    );
}

#[test]
fn a_new_limit_names_each_limit_that_gives_way_and_what_it_replaced() {
    let per_session = "monitor.limits.memory.history_bytes_per_session";
    let total = "monitor.limits.memory.history_bytes_total";
    let outcome = set("[monitor.limits.memory]\n", per_session, "1073741824").unwrap();
    let now = |limit: &str| {
        format!("monitor.limits.memory.{limit} is in use at 1073741824, to fit {per_session}.")
    };
    assert_eq!(
        outcome.lines,
        [
            format!("{per_session} = 1073741824 in {FILE} (was the default, 16777216)"),
            REMINDER.to_owned(),
            now("total_bytes"),
            now("client_bytes"),
            now("history_bytes_total"),
        ]
    );
    // A limit that had given way was not at its default.
    let text = outcome.text.unwrap();
    assert_eq!(
        set(&text, total, "2147483648").unwrap().lines[0],
        format!("{total} = 2147483648 in {FILE} (was in use at 1073741824, to fit {per_session})")
    );
}

#[test]
fn a_new_setting_is_added_to_a_file_that_is_already_invalid() {
    let text = "[scrollback]\nmax_rows = 100001\n";
    let outcome = set(text, TAKE, "Y").unwrap();
    assert_eq!(
        outcome.text.as_deref(),
        Some("[scrollback]\nmax_rows = 100001\n\n[client]\ntake_control_key = \"Y\"\n")
    );
    assert!(outcome.lines[2].starts_with(&format!("Still wrong in {FILE}: ")));
    let wrong = set(text, TAKE, "Ctrl+]").unwrap_err();
    assert!(wrong.starts_with(&format!("{TAKE} cannot be ")), "{wrong}");
}
