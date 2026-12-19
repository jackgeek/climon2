//! `c2 config set` and `c2 config unset` as an edit of the file's text
//! (#1058; resolution #1037; adding a setting is in `config_add.rs`): text and one change in, the new text and
//! what to print, or a refusal, out. Every byte outside the change is
//! kept, whatever the line endings, with and without a byte order mark
//! and a final newline, in each form of table.
use climon2_core::config::{
    ConfigError, ExecConfig, MonitorConfig,
    edit::{Change, Outcome, Request, apply, put, remove},
};

const FILE: &str = "/home/me/.climon2/config.toml";
const REMINDER: &str = "Programs already running keep the value they started with.";
const MAX_ROWS: &str = "scrollback.max_rows";

/// A terminal model check that every snapshot passes.
fn held(config: MonitorConfig) -> Result<MonitorConfig, ConfigError> {
    Ok(config)
}

fn change(text: Option<&str>, path: &str, change: &Change) -> Result<Outcome, String> {
    let request = Request {
        file: FILE,
        path,
        change,
        held,
    };
    apply(&request, text.map(str::as_bytes))
}

fn set(text: &str, path: &str, value: &str) -> Result<Outcome, String> {
    change(Some(text), path, &Change::Set(value.to_owned()))
}

fn unset(text: &str, path: &str) -> Result<Outcome, String> {
    change(Some(text), path, &Change::Unset)
}

/// The text a change that was written leaves.
fn written(outcome: Result<Outcome, String>) -> String {
    outcome.unwrap().text.expect("the change is written")
}

/// The lines of a change that writes nothing and is not refused.
fn said(outcome: Result<Outcome, String>) -> Vec<String> {
    let outcome = outcome.unwrap();
    assert_eq!(outcome.text, None);
    outcome.lines
}

/// `text` in each shape a file may have: LF or CRLF endings, with or
/// without a byte order mark, with or without its final newline.
fn shapes(text: &str) -> Vec<String> {
    assert!(text.ends_with('\n') && !text.contains('\r'));
    let mut shapes = Vec::new();
    for ending in ["\n", "\r\n"] {
        for mark in ["", "\u{feff}"] {
            for last in [ending, ""] {
                let body = text.trim_end_matches('\n').replace('\n', ending);
                shapes.push(format!("{mark}{body}{last}"));
            }
        }
    }
    shapes
}

/// One setting written in each form of table, a comment on its line.
const FORMS: [&str; 4] = [
    "# mine\n[client]\nescape_prefix = \"Ctrl+A\"\n\n[scrollback]\n  max_rows   =  20_000   # rows I like\n",
    "scrollback.max_rows = 20_000 # rows I like\nclient.escape_prefix = \"Ctrl+A\"\n",
    "client.escape_prefix = \"Ctrl+A\"\nscrollback.max_rows = 20_000 # rows I like\n",
    "scrollback = { max_rows = 20_000 } # rows I like\n[client]\nescape_prefix = \"Ctrl+A\"\n",
];

#[test]
fn set_changes_only_the_values_own_text_in_every_shape_and_form() {
    for form in FORMS {
        for text in shapes(form) {
            let outcome = set(&text, MAX_ROWS, "50000").unwrap();
            assert_eq!(
                outcome.text,
                Some(text.replace("20_000", "50000")),
                "{text:?}"
            );
            assert_eq!(
                outcome.lines,
                [
                    format!("{MAX_ROWS} = 50000 in {FILE} (was 20000)"),
                    REMINDER.to_owned()
                ]
            );
        }
    }
}

#[test]
fn unset_removes_the_line_and_its_comment_in_every_shape() {
    let gone = "  max_rows   =  20_000   # rows I like\n";
    let dotted = "scrollback.max_rows = 20_000 # rows I like\n";
    for (form, line) in [(FORMS[0], gone), (FORMS[1], dotted), (FORMS[2], dotted)] {
        let kept = form.replace(line, "");
        for (text, kept) in shapes(form).into_iter().zip(shapes(&kept)) {
            let outcome = unset(&text, MAX_ROWS).unwrap();
            // A removed last line leaves the line ending before it.
            let ending = if text.contains('\r') { "\r\n" } else { "\n" };
            let kept = match text.ends_with("like") {
                true => kept + ending,
                false => kept,
            };
            assert_eq!(outcome.text.as_deref(), Some(&*kept), "{text:?}");
            assert_eq!(
                outcome.lines,
                [
                    format!("{MAX_ROWS} removed from {FILE}; the default, 10000, applies."),
                    REMINDER.to_owned()
                ]
            );
        }
    }
}

#[test]
fn unset_keeps_the_comment_lines_above_and_an_emptied_header() {
    let text = "[scrollback]\n# how far back\n# I scroll\nmax_rows = 5\n\n[client]\n";
    assert_eq!(
        written(unset(text, MAX_ROWS)),
        "[scrollback]\n# how far back\n# I scroll\n\n[client]\n"
    );
    assert_eq!(
        written(unset("[scrollback]\nmax_rows = 5", MAX_ROWS)),
        "[scrollback]\n"
    );
}

#[test]
fn unset_removes_every_line_of_a_value_written_over_several() {
    let path = "tui.theme.status.running";
    let text = "[tui.theme.status]\nrunning = {\n  color = \"red\", # one\n  bold = true,\n} # two\nidle = { bold = true }\n";
    assert_eq!(
        written(unset(text, path)),
        "[tui.theme.status]\nidle = { bold = true }\n"
    );
    assert_eq!(
        written(set(text, path, "{ italic = true }")),
        "[tui.theme.status]\nrunning = { italic = true } # two\nidle = { bold = true }\n"
    );
}

#[test]
fn a_text_value_needs_no_quotes() {
    let text = "[client]\nescape_prefix = 'Ctrl+A' # mine\n[tui]\ncolor = \"auto\"\n";
    let outcome = set(text, "client.escape_prefix", "Ctrl+B").unwrap();
    assert_eq!(
        outcome.text.as_deref(),
        Some("[client]\nescape_prefix = \"Ctrl+B\" # mine\n[tui]\ncolor = \"auto\"\n")
    );
    assert_eq!(
        outcome.lines[0],
        format!("client.escape_prefix = \"Ctrl+B\" in {FILE} (was \"Ctrl+A\")")
    );
    // A text setting takes even what would be a TOML literal as typed.
    assert_eq!(
        written(set(text, "tui.color", "never")),
        "[client]\nescape_prefix = 'Ctrl+A' # mine\n[tui]\ncolor = \"never\"\n"
    );
    assert_eq!(
        set(text, "client.escape_prefix", "\"Ctrl+B\""),
        Err("client.escape_prefix cannot be '\"Ctrl+B\"': client.escape_prefix: invalid key string \"\"Ctrl+B\"\"".to_owned())
    );
}

#[test]
fn a_number_and_a_true_or_false_setting_take_a_toml_literal() {
    assert_eq!(
        written(set("scrollback.max_rows = 1\n", MAX_ROWS, "0x10")),
        "scrollback.max_rows = 16\n"
    );
    assert_eq!(
        written(set(
            "[tui]\nshow_key_hints = true\n",
            "tui.show_key_hints",
            "false"
        )),
        "[tui]\nshow_key_hints = false\n"
    );
    assert_eq!(
        set("scrollback.max_rows = 1\n", MAX_ROWS, "many"),
        Err(format!(
            "{MAX_ROWS} takes a TOML value, and `many` is not one."
        ))
    );
    assert_eq!(
        set("scrollback.max_rows = 1\n", MAX_ROWS, "true"),
        Err(format!(
            "{MAX_ROWS} cannot be true: {MAX_ROWS}: invalid type: boolean `true`, expected u32"
        ))
    );
}

#[test]
fn one_argument_sets_one_value_and_never_a_second_setting() {
    for argument in [
        "5\n[client]\nescape_prefix = \"Ctrl+B\"",
        "5\nvalue = 6",
        "",
    ] {
        assert_eq!(
            set("scrollback.max_rows = 1\n", MAX_ROWS, argument),
            Err(format!(
                "{MAX_ROWS} takes a TOML value, and `{argument}` is not one."
            ))
        );
    }
}

#[test]
fn a_style_takes_an_inline_table() {
    let text = "[tui.theme.status]\nrunning = { color = \"red\" } # loud\n";
    let outcome = set(
        text,
        "tui.theme.status.running",
        "{color=\"blue\",inverted=true}",
    )
    .unwrap();
    assert_eq!(
        outcome.text.as_deref(),
        Some("[tui.theme.status]\nrunning = { color = \"blue\", inverted = true } # loud\n")
    );
    assert_eq!(
        outcome.lines[0],
        format!(
            "tui.theme.status.running = {{ color = \"blue\", inverted = true }} in {FILE} \
             (was {{ color = \"red\" }})"
        )
    );
}

#[test]
fn a_width_takes_cells_as_a_number_or_a_percentage_as_typed() {
    let path = "tui.chrome_dimensions.session_drawer.large.width";
    let text = "[tui.chrome_dimensions.session_drawer]\nlarge.width = \"80%\"\n";
    let cells = "[tui.chrome_dimensions.session_drawer]\nlarge.width = 60\n";
    assert_eq!(written(set(text, path, "60")), cells);
    assert_eq!(written(set(cells, path, "70%")), text.replace("80", "70"));
    // Not a number, so as typed: the loader says what a width may be.
    let refused = set(cells, path, "true").unwrap_err();
    assert!(
        refused.starts_with(&format!("{path} cannot be \"true\": ")),
        "{refused}"
    );
}

#[test]
fn a_setting_in_a_table_written_inline_is_still_found() {
    let inline = "[tui]\nkeys = { mode = \"direct\", later = 1 } # mine\n";
    assert_eq!(
        written(set(inline, "tui.keys.mode", "prefixed")),
        inline.replace("direct", "prefixed")
    );
}

#[test]
fn a_path_that_is_no_setting_is_refused_by_both_verbs() {
    let near = "scrollbak.max_rows is not a setting. Did you mean scrollback.max_rows?";
    assert_eq!(set("", "scrollbak.max_rows", "5"), Err(near.to_owned()));
    assert_eq!(unset("", "scrollbak.max_rows"), Err(near.to_owned()));
    // No command's keys are a setting, and a line a newer climon2 may have
    // written is never removed; nor is a table.
    let newer = "[scrollback]\n[tui.keys.bindings]\npalette = \"Ctrl+P\"\n";
    for path in [
        "tui.keys.bindings.palette",
        "tui.keys.bindings",
        "tui.keys.",
        "scrollback",
    ] {
        let refused = unset(newer, path).unwrap_err();
        assert!(
            refused.starts_with(&format!("{path} is not a setting.")),
            "{refused}"
        );
    }
}

/// A list of items is set as one TOML inline array, checked as the
/// loader checks it, and `unset` removes it whichever lines it spans.
#[test]
fn a_list_of_items_is_set_as_one_inline_array_and_unset() {
    let items = "tui.status_bar.items";
    let list = r#"[{ item = "status" }, { item = "label", width = "50%" }]"#;
    let outcome = set("[tui.status_bar]\n", items, list).unwrap();
    assert_eq!(
        outcome.text.as_deref(),
        Some(format!("[tui.status_bar]\nitems = {list}\n").as_str())
    );
    assert_eq!(
        outcome.lines,
        [
            format!("{items} = {list} in {FILE} (was unset)"),
            REMINDER.to_owned()
        ]
    );
    let spread = "[tui.status_bar]\nitems = [ # mine\n  { item = \"status\" },\n]\nx = 1\n";
    let changed = written(set(spread, items, "[]"));
    assert_eq!(changed, "[tui.status_bar]\nitems = []\nx = 1\n");
    assert_eq!(written(unset(spread, items)), "[tui.status_bar]\nx = 1\n");
    assert_eq!(
        said(unset("", items)),
        [format!(
            "{FILE} does not set {items}. The status drawer and the status bar show their \
             default items."
        )]
    );
    let twice = r#"[{ item = "status" }, { item = "status" }]"#;
    let refused = set("", items, twice).unwrap_err();
    assert!(
        refused.starts_with(&format!("{items} cannot be {twice}: ")),
        "{refused}"
    );
    let refused = set("", items, "status").unwrap_err();
    assert_eq!(
        refused,
        format!("{items} takes a TOML value, and `status` is not one.")
    );
}

/// Items written as tables of their own, `[[...]]`, are no one value:
/// both verbs leave them to be edited by hand.
#[test]
fn items_written_as_tables_of_their_own_are_refused_by_both_verbs() {
    let items = "tui.status_bar.items";
    let tables = "[[tui.status_bar.items]]\nitem = \"status\"\n";
    let by_hand = format!(
        "{items} is written as a table of its own in {FILE}, so `c2 config` cannot change it. \
         Edit the file by hand."
    );
    assert_eq!(set(tables, items, "[]"), Err(by_hand.clone()));
    assert_eq!(unset(tables, items), Err(by_hand));
}

/// #1283: the limits nothing used, deleted before the first release, are no
/// settings; the other section's of the same names, where it has them, still
/// are.
#[test]
fn a_deleted_limit_is_neither_set_nor_unset() {
    for (field, kept_by) in [
        ("memory.queue_bytes_total", "relay"),
        ("discovery.stall_ms", "neither"),
        ("payload.assembly_records", "monitor"),
        ("payload.assembly_bytes", "monitor"),
        ("scheduling.loads", "monitor"),
        ("scheduling.starts", "monitor"),
        ("scheduling.newer_start_burst", "monitor"),
        ("deadlines.load_ms", "monitor"),
        ("deadlines.final_host_ms", "monitor"),
        ("deadlines.assembly_ms", "monitor"),
    ] {
        for section in ["monitor", "relay"] {
            let path = format!("{section}.limits.{field}");
            let text = format!("{path} = 2000000\n");
            let changed = set(&text, &path, "3000000");
            if section == kept_by {
                assert_eq!(written(changed), text.replace('2', "3"));
                continue;
            }
            for refused in [changed, unset(&text, &path)] {
                let refused = refused.unwrap_err();
                assert!(
                    refused.starts_with(&format!("{path} is not a setting.")),
                    "{refused}"
                );
            }
        }
    }
}

/// #1278: the monitor alone has a limit on shutting its clients down. A
/// line that gives the relay one is kept, as any name climon2 does not know.
#[test]
fn the_relay_has_no_shutdown_limit_to_set_or_unset() {
    let path = "relay.limits.deadlines.shutdown_ms";
    let text = "[relay.limits.deadlines]\nshutdown_ms = 5000\nleave_ms = 4000\n";
    for refused in [set(text, path, "6000"), unset(text, path)] {
        let refused = refused.unwrap_err();
        assert!(
            refused.starts_with(&format!("{path} is not a setting.")),
            "{refused}"
        );
    }
    assert_eq!(
        written(set(text, "relay.limits.deadlines.leave_ms", "3000")),
        text.replace("4000", "3000")
    );
    assert_eq!(
        written(set(text, "monitor.limits.deadlines.shutdown_ms", "6000")),
        format!("{text}\n[monitor.limits.deadlines]\nshutdown_ms = 6000\n")
    );
}

#[test]
fn set_refuses_a_retired_setting_and_unset_removes_it() {
    let text = "[monitor]\nbell = \"any value\" # old\nshow_key_hints = true\n";
    assert_eq!(
        set(text, "monitor.show_key_hints", "false"),
        Err(
            "monitor.show_key_hints is no longer used (since climon2 0.1.0; \
             tui.show_key_hints replaced it), so it cannot be set."
                .to_owned()
        )
    );
    let outcome = unset(text, "monitor.bell").unwrap();
    assert_eq!(
        outcome.text.as_deref(),
        Some("[monitor]\nshow_key_hints = true\n")
    );
    assert_eq!(
        outcome.lines[0],
        format!("monitor.bell removed from {FILE}; climon2 no longer uses it.")
    );
    assert_eq!(
        said(unset("", "monitor.bell")),
        [format!(
            "{FILE} does not set monitor.bell; climon2 no longer uses it."
        )]
    );
}

#[test]
fn unset_reports_a_setting_the_file_does_not_set() {
    let line = format!("{FILE} does not set {MAX_ROWS}; the default, 10000, applies.");
    assert_eq!(said(unset("[client]\n", MAX_ROWS)), [line.as_str()]);
    assert_eq!(said(change(None, MAX_ROWS, &Change::Unset)), [line]);
    // A limit that gave way is not at its default.
    let total = "monitor.limits.memory.history_bytes_total";
    assert_eq!(
        said(unset(GIGABYTE, total)),
        [
            format!("{FILE} does not set {total}."),
            format!("{total} is in use at 1073741824, to fit {PER_SESSION}."),
        ]
    );
}

#[test]
fn a_file_that_is_not_toml_is_refused() {
    assert_eq!(
        set("[scrollback]\nmax_rows = 5\n= x\n", MAX_ROWS, "6"),
        Err(
            "config.toml is malformed: unquoted keys cannot be empty, expected letters, \
             numbers, `-`, `_` at line 3, column 1"
                .to_owned()
        )
    );
    let request = Request {
        file: FILE,
        path: MAX_ROWS,
        change: &Change::Unset,
        held,
    };
    let refused = apply(&request, Some(b"scrollback.max_rows = 5 # \xff\n")).unwrap_err();
    assert!(
        refused.starts_with("config.toml is malformed: invalid UTF-8"),
        "{refused}"
    );
}

#[test]
fn a_setting_written_as_a_table_of_its_own_is_refused() {
    let path = "tui.theme.status.running";
    let refused = format!(
        "{path} is written as a table of its own in {FILE}, so `c2 config` cannot change it. \
         Edit the file by hand."
    );
    for text in [
        "[tui.theme.status.running]\ncolor = \"red\"\n",
        "[tui.theme.status]\nrunning.color = \"red\"\n",
    ] {
        assert_eq!(
            set(text, path, "{ color = \"blue\" }"),
            Err(refused.clone())
        );
        assert_eq!(unset(text, path), Err(refused.clone()));
    }
}

#[test]
fn unset_refuses_a_setting_inside_an_inline_table_with_what_to_do() {
    let refused = |key: &str, path: &str| {
        format!(
            "{path} is inside an inline table in {FILE}, so `c2 config unset` cannot remove \
             it. Remove `{key} = 5` from that table by hand."
        )
    };
    assert_eq!(
        unset("scrollback = { max_rows = 5 }\n", MAX_ROWS),
        Err(refused("max_rows", MAX_ROWS))
    );
    let deep = "monitor = { limits = { ui.fps = 5 } }\n";
    let fps = "monitor.limits.ui.fps";
    assert_eq!(unset(deep, fps), Err(refused("fps", fps)));
    assert_eq!(written(set(deep, fps, "6")), deep.replace('5', "6"));
}

#[test]
fn setting_the_value_the_file_has_writes_nothing() {
    assert_eq!(
        said(set("scrollback.max_rows = 20_000\n", MAX_ROWS, "20000")),
        [format!(
            "{MAX_ROWS} is already 20000 in {FILE}; nothing written."
        )]
    );
    // Setting the default still writes the line.
    assert_eq!(
        written(set("scrollback.max_rows = 5\n", MAX_ROWS, "10000")),
        "scrollback.max_rows = 10000\n"
    );
}

const PER_SESSION: &str = "monitor.limits.memory.history_bytes_per_session";
const GIGABYTE: &str = "[monitor.limits.memory]\nhistory_bytes_per_session = 1073741824\n";

#[test]
fn a_value_that_fits_because_unset_limits_give_way_names_each_that_moved() {
    let small = GIGABYTE.replace("1073741824", "8388608");
    let moved = set(&small, PER_SESSION, "1073741824").unwrap();
    assert_eq!(moved.text.as_deref(), Some(GIGABYTE));
    let now = |limit: &str| {
        format!("monitor.limits.memory.{limit} is in use at 1073741824, to fit {PER_SESSION}.")
    };
    assert_eq!(
        moved.lines,
        [
            format!("{PER_SESSION} = 1073741824 in {FILE} (was 8388608)"),
            REMINDER.to_owned(),
            now("total_bytes"),
            now("client_bytes"),
            now("history_bytes_total"),
        ]
    );
    let back = |limit: &str| format!("monitor.limits.memory.{limit} is back at its default.");
    let backs = [
        back("total_bytes"),
        back("client_bytes"),
        back("history_bytes_total"),
    ];
    assert_eq!(
        set(GIGABYTE, PER_SESSION, "8388608").unwrap().lines[2..],
        backs
    );
    let removed = unset(GIGABYTE, PER_SESSION).unwrap();
    assert_eq!(
        removed.lines[0],
        format!("{PER_SESSION} removed from {FILE}; the default, 16777216, applies.")
    );
    assert_eq!(removed.lines[2..], backs);
    // A limit that was already moved, and stays, is not named again.
    let same = set(GIGABYTE, PER_SESSION, "1073741825").unwrap();
    assert!(
        same.lines[2..]
            .iter()
            .all(|line| line.contains("1073741825")),
        "{same:?}"
    );
}

#[test]
fn a_removed_limit_that_gives_way_says_the_value_in_use_not_its_default() {
    let total = "monitor.limits.memory.history_bytes_total";
    let both = format!("{GIGABYTE}history_bytes_total = 2147483648\n");
    let outcome = unset(&both, total).unwrap();
    assert_eq!(outcome.text.as_deref(), Some(GIGABYTE));
    assert_eq!(
        outcome.lines,
        [
            format!("{total} removed from {FILE}."),
            REMINDER.to_owned(),
            format!(
                "monitor.limits.memory.total_bytes is in use at 1073741824, to fit {PER_SESSION}."
            ),
            format!("{total} is in use at 1073741824, to fit {PER_SESSION}."),
        ]
    );
}

#[test]
fn a_change_that_would_make_a_valid_file_invalid_is_refused() {
    // A rule against another value the file sets.
    let total = "monitor.limits.memory.history_bytes_total";
    let both = format!("{GIGABYTE}history_bytes_total = 2147483648\n");
    assert_eq!(
        set(&both, total, "1024"),
        Err(format!(
            "{total} cannot be 1024: {PER_SESSION} (1073741824) may not exceed {total} (1024)"
        ))
    );
    // A value out of its range.
    assert_eq!(
        set("scrollback.max_rows = 5\n", MAX_ROWS, "100001"),
        Err(format!(
            "{MAX_ROWS} cannot be 100001: {MAX_ROWS} must be an integer from 0 to 100000"
        ))
    );
    // The two client keys: the default of the unset one takes part.
    let keys = "[client]\nescape_prefix = \"Ctrl+A\"\ntake_control_key = \"Ctrl+]\"\n";
    assert_eq!(
        unset(keys, "client.escape_prefix"),
        Err(
            "client.escape_prefix cannot be removed: client: escape_prefix and \
             take_control_key are the same key"
                .to_owned()
        )
    );
    // The relay alone reads this one.
    let relay = "[relay.limits.memory]\ntotal_bytes = 268435456\n";
    let refused = set(relay, "relay.limits.memory.total_bytes", "0").unwrap_err();
    assert!(
        refused.contains("cannot be 0: relay.limits.memory.total_bytes must"),
        "{refused}"
    );
    // And `exec` alone this one.
    assert!(ExecConfig::parse(b"scrollback.max_rows = 100001").is_err());
    assert!(MonitorConfig::parse(b"scrollback.max_rows = 100001").is_ok());
}

#[test]
fn the_monitors_terminal_model_check_is_one_of_the_reads() {
    fn only_ctrl_a(config: MonitorConfig) -> Result<MonitorConfig, ConfigError> {
        match config.escape_prefix().to_string().as_str() {
            "Ctrl+A" => Ok(config),
            _ => Err(ConfigError::Invalid("the model does not fit".to_owned())),
        }
    }
    let change = Change::Set("Ctrl+B".to_owned());
    let request = Request {
        file: FILE,
        path: "client.escape_prefix",
        change: &change,
        held: only_ctrl_a,
    };
    assert_eq!(
        apply(&request, Some(b"client.escape_prefix = \"Ctrl+A\"\n")),
        Err("client.escape_prefix cannot be \"Ctrl+B\": the model does not fit".to_owned())
    );
}

const TWO_WRONG: &str = "[scrollback]\nmax_rows = 999999\n[monitor.limits.ui]\nfps = 500\n";

#[test]
fn set_repairs_a_file_that_is_already_invalid() {
    let outcome = set("scrollback.max_rows = 999999\n", MAX_ROWS, "5").unwrap();
    assert_eq!(outcome.text.as_deref(), Some("scrollback.max_rows = 5\n"));
    assert_eq!(
        outcome.lines,
        [
            format!("{MAX_ROWS} = 5 in {FILE} (was 999999)"),
            REMINDER.to_owned()
        ]
    );
    // Another setting is written, and what is still wrong is said after.
    let outcome = set(TWO_WRONG, MAX_ROWS, "5").unwrap();
    assert_eq!(outcome.text, Some(TWO_WRONG.replace("999999", "5")));
    assert_eq!(
        outcome.lines[1..],
        [
            REMINDER.to_owned(),
            format!(
                "Still wrong in {FILE}: monitor.limits.ui.fps must be an integer from 1 to 120"
            ),
        ]
    );
    let outcome = unset(TWO_WRONG, "monitor.limits.ui.fps").unwrap();
    assert_eq!(
        outcome.lines[2..],
        [format!(
            "Still wrong in {FILE}: {MAX_ROWS} must be an integer from 0 to 100000"
        )]
    );
}

#[test]
fn an_invalid_file_is_not_given_a_value_wrong_on_its_own() {
    assert_eq!(
        set(TWO_WRONG, MAX_ROWS, "888888"),
        Err(format!(
            "{MAX_ROWS} cannot be 888888: {MAX_ROWS} must be an integer from 0 to 100000"
        ))
    );
}
/// Limits of the monitor go back to their defaults while one of the
/// relay's stays where it gave way, and a setting that is no limit says
/// its own default whatever limits have moved.
#[test]
fn only_the_limits_the_change_moved_are_named() {
    let text = format!(
        "{GIGABYTE}[relay.limits.memory]\nqueue_bytes_total = 1073741824\n\
         [scrollback]\nmax_rows = 5\n"
    );
    let back = |limit: &str| format!("monitor.limits.memory.{limit} is back at its default.");
    assert_eq!(
        set(&text, PER_SESSION, "8388608").unwrap().lines[2..],
        [
            back("total_bytes"),
            back("client_bytes"),
            back("history_bytes_total")
        ]
    );
    assert_eq!(
        unset(&text, MAX_ROWS).unwrap().lines,
        [
            format!("{MAX_ROWS} removed from {FILE}; the default, 10000, applies."),
            REMINDER.to_owned()
        ]
    );
}

/// #974: the same edit for any other file climon2 saves changes or adds
/// one value and keeps every other byte, in every shape; a key that holds
/// dots is one key.
#[test]
fn put_changes_or_adds_one_value_of_any_file() {
    let before = "# mine\nversion = 3\nb.y = 1\na = 2 # two\nb.x = 1\n\n[bindings]\nexit = \"Q\"\n";
    let copy = ["bindings", "clipboard.copy"];
    for (keys, value, from, to) in [
        (&["a"][..], "5", "a = 2 #", "a = 5 #"),
        (&["c"], "true", "b.x = 1\n", "b.x = 1\nc = true\n"),
        (
            &copy,
            "[\"Ctrl+Y\"]",
            "\"Q\"\n",
            "\"Q\"\n\"clipboard.copy\" = [\"Ctrl+Y\"]\n",
        ),
    ] {
        for (text, wanted) in shapes(before).iter().zip(shapes(&before.replace(from, to))) {
            let put = put(text, keys, value).unwrap();
            assert_eq!(put.trim_end(), wanted.trim_end(), "{text:?}");
        }
    }
}

/// #974: nothing is changed that cannot be changed alone.
#[test]
fn put_refuses_what_is_not_one_value() {
    for (text, keys, value) in [
        ("a = ", &["a"][..], "1"),
        ("a = 1\n", &["a"], "1\nb = 2"),
        ("[a]\nx = 1\n", &["a"], "1"),
        ("a = { x = 1 }\n", &["a", "y"], "1"),
    ] {
        assert_eq!(put(text, keys, value), None, "{text:?}");
    }
}

/// #975: the same edit removes one value with its line, keeping every other
/// byte, in every shape; a value that is not there changes nothing.
#[test]
fn remove_takes_one_value_out_of_any_file() {
    let before = "# mine\nversion = 3\nb.y = 1\nb.x = 1\n\n[bindings]\n# keys\n\
                  'some.copy' = [ 'Q',\n  'U' ] # two\nexit = 'Q'\n[later]\nx = 1\n";
    for (keys, gone) in [
        (
            &["bindings", "some.copy"][..],
            "'some.copy' = [ 'Q',\n  'U' ] # two\n",
        ),
        (&["bindings", "exit"], "exit = 'Q'\n"),
        (&["b", "y"], "b.y = 1\n"),
        (&["bindings", "some", "copy"], ""),
        (&["missing"], ""),
    ] {
        for (text, wanted) in shapes(before).iter().zip(shapes(&before.replace(gone, ""))) {
            assert_eq!(remove(text, keys).as_ref(), Some(&wanted), "{text:?}");
        }
    }
}

/// #975: nothing is removed that cannot be removed alone.
#[test]
fn remove_refuses_what_is_not_a_line_of_its_own() {
    for (text, keys) in [
        ("a = ", &["a"][..]),
        ("[a]\nx = 1\n", &["a"]),
        ("a = { x = 1 }\n", &["a", "x"]),
    ] {
        assert_eq!(remove(text, keys), None, "{text:?}");
    }
}
