//! Plan 1.3 and #644: `<home>/config.toml` parsing, validation scope and
//! one-shot loading.
use climon2_core::{
    config::*,
    keys::{ClientSettings, ControlKey},
    layout::HomeLayout,
};
use std::{fs, path::PathBuf};

const SAMPLE: &str = r#"
# The defaults.
[client]
escape_prefix = "Ctrl+]"      # the prefix
take_control_key = "t"

[scrollback]
max_rows = 10000
"#;

fn key(byte: u8) -> Option<ControlKey> {
    ControlKey::from_byte(byte)
}

fn exec(text: &str) -> Result<ExecConfig, ConfigError> {
    ExecConfig::parse(text.as_bytes())
}

fn attach(text: &str) -> Result<AttachConfig, ConfigError> {
    AttachConfig::parse(text.as_bytes())
}

/// The prefix and the take-control key's byte.
fn bindings(settings: ClientSettings) -> (Option<ControlKey>, Option<u8>) {
    let take = settings.take_control_key().map(|key| key.byte());
    (settings.escape_prefix(), take)
}

fn rows(text: &str) -> u32 {
    exec(text).unwrap().scrollback.max_rows.get()
}

fn malformed(result: Result<impl std::fmt::Debug, ConfigError>) -> String {
    match result.unwrap_err() {
        ConfigError::Malformed(detail) => detail,
        other => panic!("expected malformed, got {other:?}"),
    }
}

fn invalid(result: Result<impl std::fmt::Debug, ConfigError>) -> String {
    match result.unwrap_err() {
        ConfigError::Invalid(detail) => detail,
        other => panic!("expected invalid, got {other:?}"),
    }
}

#[test]
fn documented_sample_with_comments_is_the_default() {
    let config = exec(SAMPLE).unwrap();
    assert_eq!(bindings(config.client), (key(0x1D), Some(b't')));
    assert_eq!(config.scrollback.max_rows.get(), 10_000);
    assert_eq!(attach(SAMPLE).unwrap().client, config.client);
}

/// #644: neither key can be turned off; leaving one out gives its default.
#[test]
fn missing_tables_and_fields_mean_defaults() {
    let defaults = ExecConfig::default();
    assert_eq!(bindings(defaults.client), (key(0x1D), Some(b't')));
    assert_eq!(defaults.scrollback.max_rows, MaxRows::default());
    assert_eq!(MaxRows::default().get(), 10_000);
    assert_eq!(AttachConfig::default().client, ClientSettings::default());
    for empty in [
        "",
        "  \n# nothing\n",
        "[client]\n[scrollback]\n",
        "client = {}",
    ] {
        assert_eq!(exec(empty).unwrap(), defaults, "{empty}");
        assert_eq!(attach(empty).unwrap(), AttachConfig::default(), "{empty}");
    }
    for (text, expected) in [
        (
            "[client]\nescape_prefix = \"Ctrl+[\"\ntake_control_key = \"Ctrl+Space\"",
            (key(0x1B), Some(0x00)),
        ),
        ("client.escape_prefix = 'Ctrl+\\'", (key(0x1C), Some(b't'))),
        // KEY-12: the spelling the monitor shows is the same key.
        ("client.escape_prefix = 'Ctrl+6'", (key(0x1E), Some(b't'))),
        (
            "client = { take_control_key = \"Ctrl+A\" }",
            (key(0x1D), Some(0x01)),
        ),
    ] {
        assert_eq!(bindings(exec(text).unwrap().client), expected, "{text}");
        assert_eq!(bindings(attach(text).unwrap().client), expected, "{text}");
    }
    for off in ["false", "\"\"", "\"none\"", "[]"] {
        for field in ["escape_prefix", "take_control_key"] {
            let text = format!("[client]\n{field} = {off}");
            let detail = invalid(exec(&text));
            assert!(
                detail.starts_with(&format!("client.{field}: ")),
                "{text}: {detail}"
            );
        }
    }
}

#[test]
fn max_rows_accepts_only_integers_from_zero_to_one_hundred_thousand() {
    assert_eq!(rows("scrollback.max_rows = 0"), 0);
    assert_eq!(rows("scrollback.max_rows = 1"), 1);
    assert_eq!(rows("scrollback.max_rows = 100_000"), 100_000);
    assert_eq!(MaxRows::new(100_000).map(MaxRows::get), Some(100_000));
    assert_eq!(MaxRows::new(0).map(MaxRows::get), Some(0));
    assert_eq!(MaxRows::new(100_001), None);
    let detail = invalid(exec("scrollback.max_rows = 100001"));
    assert_eq!(
        detail,
        "scrollback.max_rows must be an integer from 0 to 100000"
    );
    for (bad, expected) in [
        ("-1", "invalid value: integer `-1`, expected u32"),
        ("1.5", "invalid type: floating point `1.5`, expected u32"),
        (
            "1e4",
            "invalid type: floating point `10000.0`, expected u32",
        ),
        ("\"10\"", "invalid type: string \"10\", expected u32"),
        ("true", "invalid type: boolean `true`, expected u32"),
        (
            "4294967296",
            "invalid value: integer `4294967296`, expected u32",
        ),
        ("{}", "invalid type: map, expected u32"),
        ("[]", "invalid type: sequence, expected u32"),
    ] {
        let detail = invalid(exec(&format!("scrollback.max_rows = {bad}")));
        assert_eq!(detail, format!("scrollback.max_rows: {expected}"), "{bad}");
    }
}

/// #644: malformed TOML, a key given twice included, is reported with its
/// reason and where it is, counting lines and characters from 1.
#[test]
fn malformed_toml_names_its_reason_and_position() {
    for text in [
        "[client",
        "x = ",
        "x = tr ue",
        "x = \"unterminated",
        "x = [1 2]",
        "x = {",
        "= 1",
        "[client]\n[client]",
        "[client]\nescape_prefix = \"Ctrl+A\"\nescape_prefix = \"Ctrl+B\"",
        "scrollback.max_rows = 1\nscrollback.max_rows = 1",
        "x = 18446744073709551615",
        "x = 9223372036854775808",
        "{}",
    ] {
        let detail = malformed(exec(text));
        assert!(detail.contains(" at line "), "{text}: {detail}");
        malformed(attach(text));
    }
    assert_eq!(
        malformed(exec("[monitor")),
        "unclosed table, expected `]` at line 1, column 9"
    );
    let detail = malformed(exec(
        "[client]\nescape_prefix = \"Ctrl+A\"\nescape_prefix = 1",
    ));
    assert!(detail.ends_with(" at line 3, column 1"), "{detail}");
    let detail = malformed(ExecConfig::parse(b"x = 1\n\xc3\xa9 = \"\xff\""));
    assert_eq!(detail, "invalid UTF-8 at line 2, column 6");
    let detail = malformed(exec("x = \"\u{e9}\" y"));
    assert!(detail.ends_with(" at line 1, column 9"), "{detail}");
    assert!(!detail.contains('\n'), "{detail}");
}

/// #644: a field is set once and its table is a table; anything else in a
/// known table is invalid, named by its full path.
#[test]
fn known_tables_reject_wrong_types_bad_keys_and_conflicts() {
    for (text, expected) in [
        (
            "client = []",
            "client: invalid type: sequence, expected a table",
        ),
        (
            "client = [\"Ctrl+B\", \"Ctrl+C\"]",
            "client: invalid type: sequence, expected a table",
        ),
        (
            "client = \"Ctrl+B\"",
            "client: invalid type: string \"Ctrl+B\", expected a table",
        ),
        (
            "client.escape_prefix = 29",
            "client.escape_prefix: invalid type: integer `29`, expected a string",
        ),
        (
            "client.escape_prefix = true",
            "client.escape_prefix: invalid type: boolean `true`, expected a string",
        ),
        (
            "client.take_control_key = \"Alt+T\"",
            "client.take_control_key: invalid key string \"Alt+T\"",
        ),
        (
            "client.escape_prefix = \"Alt+X\"",
            "client.escape_prefix: invalid key string \"Alt+X\"",
        ),
        (
            "client.take_control_key = \"Ctrl+[\"",
            "client: take_control_key may not be Ctrl+[",
        ),
        (
            "client = { escape_prefix = \"Ctrl+T\", take_control_key = \"ctrl+t\" }",
            "client: escape_prefix and take_control_key are the same key",
        ),
        (
            "client = { escape_prefix = \"Ctrl+5\", take_control_key = \"Ctrl+]\" }",
            "client: escape_prefix and take_control_key are the same key",
        ),
        (
            "[client]\nescape_prefix = \"Ctrl+A\"\ntake_control_key = \"Ctrl+A\"",
            "client: escape_prefix and take_control_key are the same key",
        ),
    ] {
        assert_eq!(invalid(exec(text)), expected, "{text}");
        assert_eq!(invalid(attach(text)), expected, "{text}");
    }
    for text in [
        "scrollback = [1]",
        "scrollback = 1",
        "scrollback.max_rows = \"1\"",
    ] {
        invalid(exec(text));
    }
}

#[test]
fn attach_ignores_scrollback_and_every_operation_ignores_unknown_fields() {
    for text in [
        "scrollback.max_rows = 100001",
        "scrollback.max_rows = \"many\"",
        "scrollback = [1]",
    ] {
        assert_eq!(attach(text).unwrap(), AttachConfig::default(), "{text}");
        invalid(exec(text));
    }
    let text = "future = { x = [1, { y = \"z\" }] }\n[client]\nother = \"Ctrl+?\"\n[scrollback]\nmax_bytes = \"huge\"\nmax_rows = 5";
    assert_eq!(rows(text), 5);
    assert_eq!(attach(text).unwrap(), AttachConfig::default());
}

#[test]
fn errors_name_their_class_for_the_one_line_diagnostic() {
    assert_eq!(
        ConfigError::Malformed("x".into()).to_string(),
        "config.toml is malformed: x"
    );
    assert_eq!(
        ConfigError::Invalid("y".into()).to_string(),
        "config.toml is invalid: y"
    );
    assert_eq!(
        ConfigError::Unreadable("z".into()).to_string(),
        "cannot read config.toml: z"
    );
}

fn home(name: &str) -> HomeLayout {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("config-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    HomeLayout::resolve(Some(root.as_os_str()), &root).unwrap()
}

#[test]
fn source_is_read_once_from_the_home_and_missing_means_defaults() {
    let home = home("load");
    assert_eq!(home.config(), home.root().join("config.toml"));
    let missing = ConfigSource::read(&home).unwrap();
    assert_eq!(missing.exec().unwrap(), ExecConfig::default());
    assert_eq!(missing.attach().unwrap(), AttachConfig::default());

    fs::write(
        home.config(),
        "client.escape_prefix = \"Ctrl+B\"\nscrollback.max_rows = 7",
    )
    .unwrap();
    let source = ConfigSource::read(&home).unwrap();
    fs::remove_file(home.config()).unwrap();
    let config = source.exec().unwrap();
    assert_eq!(bindings(config.client), (key(0x02), Some(b't')));
    assert_eq!(config.scrollback.max_rows.get(), 7);
    assert_eq!(source.attach().unwrap().client, config.client);

    fs::write(home.config(), "scrollback.max_rows = -1").unwrap();
    let source = ConfigSource::read(&home).unwrap();
    invalid(source.exec());
    assert_eq!(source.attach().unwrap(), AttachConfig::default());
    fs::write(home.config(), "[").unwrap();
    malformed(ConfigSource::read(&home).unwrap().attach());
    fs::remove_dir_all(home.root()).unwrap();
}

/// #2388: the whole file as TOML, with settings no loader knows and wrong
/// ones alike; a missing file is an empty one, and one that is not TOML an
/// error.
#[test]
fn the_whole_file_is_read_without_checking_a_setting() {
    let home = home("table");
    let table = || ConfigSource::read(&home).unwrap().table();
    assert!(table().unwrap().is_empty());
    fs::write(home.config(), "web.transport = \"x\"\nscrollback = -1").unwrap();
    let read = table().unwrap();
    assert_eq!(read["web"]["transport"].as_str(), Some("x"));
    assert_eq!(read["scrollback"].as_integer(), Some(-1));
    fs::write(home.config(), "[").unwrap();
    malformed(table());
    fs::remove_dir_all(home.root()).unwrap();
}

#[test]
fn an_existing_unreadable_file_is_an_error_not_defaults() {
    let home = home("unreadable");
    fs::create_dir(home.config()).unwrap();
    let error = ConfigSource::read(&home).unwrap_err();
    assert!(matches!(error, ConfigError::Unreadable(_)), "{error:?}");
    fs::remove_dir_all(home.root()).unwrap();
}

/// LIM-01 (exec-provided assembly limits): exec reads the daemon's
/// notification assembly limits from `monitor.limits`, the documented
/// defaults when absent, and refuses the file when one is out of range.
#[test]
fn exec_passes_on_the_daemon_notification_assembly_limits() {
    let defaults = exec("").unwrap().assembly;
    assert_eq!(defaults, Assembly::new(32, 65_536, 5_000).unwrap());
    let text = "[monitor.limits.payload]\nassembly_records = 2\nassembly_bytes = 40\n[monitor.limits.deadlines]\nassembly_ms = 1000";
    assert_eq!(
        exec(text).unwrap().assembly,
        Assembly::new(2, 40, 1_000).unwrap()
    );
    for text in [
        "monitor.limits.payload.assembly_records = 0",
        "monitor.limits.deadlines.assembly_ms = 3600001",
    ] {
        invalid(exec(text));
    }
}

/// ADR 0023 (exec-provided clipboard limit): exec reads the largest copy
/// the new session's daemon holds from `monitor.limits.payload.clipboard_kib`,
/// 1,024 units of 1,024 bytes when absent, as the monitor does, and refuses
/// the file when it is out of range or past what a total it sets holds.
#[test]
fn exec_passes_on_the_largest_clipboard_copy() {
    assert_eq!(
        exec("").unwrap().clipboard,
        ClipboardLimit::new(1024).unwrap()
    );
    for kib in [1, 2048, 65_536] {
        let text = format!("monitor.limits.payload.clipboard_kib = {kib}");
        let limit = ClipboardLimit::new(kib).unwrap();
        assert_eq!(exec(&text).unwrap().clipboard, limit);
        let monitor = MonitorConfig::parse(text.as_bytes()).unwrap();
        assert_eq!(monitor.settings().limits.clipboard(), limit);
    }
    for text in [
        "monitor.limits.payload.clipboard_kib = 0",
        "monitor.limits.payload.clipboard_kib = 65537",
        "monitor.limits.payload.clipboard_kib = \"1024\"",
        "[monitor.limits]\npayload.clipboard_kib = 65536\nmemory.total_bytes = 100000000",
    ] {
        invalid(exec(text));
    }
}

/// #476 (owner decision, 2026-11-30: pass-through is removed):
/// `client.clipboard` is no longer a setting. Like any field climon2 does
/// not know, every value it once took or refused is ignored wherever the
/// client section is read, and the settings beside it still apply.
#[test]
fn client_clipboard_is_no_longer_read() {
    let monitor = |text: &str| MonitorConfig::parse(text.as_bytes());
    for value in ["\"offer\"", "\"passthrough\"", "false", "\"off\"", "1"] {
        let text = format!("[client]\nclipboard = {value}\nescape_prefix = \"Ctrl+B\"");
        assert_eq!(
            bindings(exec(&text).unwrap().client).0,
            key(0x02),
            "{value}"
        );
        assert_eq!(
            bindings(attach(&text).unwrap().client).0,
            key(0x02),
            "{value}"
        );
        assert_eq!(
            monitor(&text).unwrap().escape_prefix(),
            key(0x02).unwrap(),
            "{value}"
        );
        assert!(
            !monitor(&text).unwrap().to_string().contains("clipboard ="),
            "{value}"
        );
    }
}
