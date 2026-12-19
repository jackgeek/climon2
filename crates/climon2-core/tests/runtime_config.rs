//! #134: `runtime.directory` in `config.toml`, the folder session sockets
//! are made in, as every read that uses it accepts or refuses it. What is on
//! disk there is the platform's to check, not the loader's.
use climon2_core::{
    config::{
        AttachConfig, ConfigError, ExecConfig, MonitorConfig, RelayConfig, RuntimeSettings,
        edit::{self, Change},
        view::{self, Form, Shown},
    },
    layout::SOCKET_PATH_MAX,
};
use std::path::{Path, PathBuf};

const SETTING: &str = "runtime.directory";

/// An absolute path on this platform, ending in `rest`.
fn absolute(rest: &str) -> String {
    let root = if cfg!(windows) { "C:\\" } else { "/" };
    format!("{root}{rest}")
}

/// A file that sets only the setting, to `path`.
fn file(path: &str) -> String {
    let path = toml::Value::String(path.to_owned());
    format!("[runtime]\ndirectory = {path}\n")
}

/// What each read that uses the setting makes of `text`: `exec`, the
/// monitor and the relay.
fn reads(text: &str) -> [Result<RuntimeSettings, ConfigError>; 3] {
    let text = text.as_bytes();
    [
        ExecConfig::parse(text).map(|config| config.runtime),
        MonitorConfig::parse(text).map(|config| config.runtime().clone()),
        RelayConfig::parse(text).map(|config| config.runtime),
    ]
}

/// The folder every read gives for the setting at `path`.
fn chosen(path: &str) -> PathBuf {
    let [exec, monitor, relay] = reads(&file(path)).map(|read| {
        let layout = read.unwrap().directory.expect("a chosen folder");
        layout.directory().to_owned()
    });
    assert_eq!((&exec, &exec), (&monitor, &relay), "{path}");
    exec
}

/// Why every read refuses the file `text`.
fn refusal(text: &str) -> String {
    let [exec, monitor, relay] = reads(text).map(|read| read.unwrap_err().to_string());
    assert_eq!((&exec, &exec), (&monitor, &relay), "{text}");
    exec
}

#[test]
fn without_the_setting_no_folder_is_chosen() {
    for text in ["", "[runtime]\n", "[runtime]\nother = 1\n"] {
        for read in reads(text) {
            assert_eq!(read, Ok(RuntimeSettings::default()), "{text}");
        }
    }
    assert_eq!(RuntimeSettings::default().directory, None);
}

#[test]
fn every_read_that_makes_or_uses_sockets_gets_the_folder() {
    let path = absolute("c2-run");
    assert_eq!(chosen(&path), Path::new(&path));
}

/// A separator or a `.` at the end would have the system follow a link at
/// the name, so the checks on the folder itself would miss the link.
#[test]
fn the_folder_is_named_without_a_trailing_separator_or_dot() {
    let path = absolute("c2-run");
    for spelled in ["c2-run/", "c2-run//", "c2-run/.", "./c2-run/./"] {
        let named = chosen(&absolute(spelled));
        assert_eq!(named.as_os_str(), Path::new(&path).as_os_str(), "{spelled}");
    }
}

/// The longest folder holds a session's socket in exactly the platform's
/// limit, and one byte more is refused.
#[test]
fn a_folder_too_long_for_a_sessions_socket_is_refused() {
    let most = SOCKET_PATH_MAX - "/550e8400-e29b-41d4-a716-446655440000.sock".len();
    let of = |length: usize| absolute(&"d".repeat(length - absolute("").len()));
    let read = reads(&file(&of(most)))[0].clone().unwrap();
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    let socket = read
        .directory
        .unwrap()
        .socket_path(&id, SOCKET_PATH_MAX)
        .unwrap();
    assert_eq!(socket.as_os_str().as_encoded_bytes().len(), SOCKET_PATH_MAX);
    // A trailing separator is no part of the folder's name.
    chosen(&format!("{}/", of(most)));
    assert_eq!(
        refusal(&file(&of(most + 1))),
        format!(
            "config.toml is invalid: runtime.directory must be at most {most} bytes, \
             so that a session's socket fits the system's limit"
        )
    );
}

/// The system's limits: 103 bytes on Linux and macOS, 107 on Windows
/// (ADR 0003).
#[test]
fn the_socket_path_limit_is_the_platforms_own() {
    assert_eq!(SOCKET_PATH_MAX, if cfg!(windows) { 107 } else { 103 });
}

#[test]
fn a_path_that_is_not_absolute_or_goes_up_is_refused() {
    for path in ["", "run", "./run", "~/run", "$XDG_RUNTIME_DIR/c2"] {
        assert_eq!(
            refusal(&file(path)),
            "config.toml is invalid: runtime.directory must be an absolute path",
            "{path}"
        );
    }
    for path in ["a/../run", "run/.."] {
        assert_eq!(
            refusal(&file(&absolute(path))),
            "config.toml is invalid: runtime.directory must not contain `..`",
            "{path}"
        );
    }
}

#[test]
fn a_value_that_is_not_text_is_refused_by_its_name() {
    for value in ["1", "true", "[\"/run\"]", "{ path = \"/run\" }"] {
        let refused = refusal(&format!("runtime.directory = {value}"));
        let named = "config.toml is invalid: runtime.directory: invalid type: ";
        assert!(refused.starts_with(named), "{refused}");
    }
    let refused = refusal("runtime = 1");
    assert!(refused.contains("runtime: invalid type"), "{refused}");
}

/// Attach finds a session by its recorded socket path, so a mistake here
/// never keeps the user from a session that runs.
#[test]
fn attach_never_reads_the_setting() {
    for text in ["runtime = 1", "runtime.directory = \"run\""] {
        assert_eq!(
            AttachConfig::parse(text.as_bytes()),
            Ok(AttachConfig::default())
        );
    }
}

/// The view of the setting in the file `text`, as `form`.
fn viewed(text: &str, form: Form) -> view::View {
    let request = view::Request {
        version: "1.2.3",
        file: "/home/me/config.toml",
        path: Some(SETTING),
        shown: Shown::Every,
        form,
        held: Ok,
    };
    view::render(&request, Some(text.as_bytes())).unwrap()
}

/// The lines of `view` from the `[runtime]` header to the next blank one.
fn table(view: &str) -> Vec<&str> {
    let lines = view.lines().skip_while(|line| *line != "[runtime]");
    lines.take_while(|line| !line.is_empty()).collect()
}

#[test]
fn c2_config_shows_the_folder_and_what_leaving_it_out_does() {
    let unset = viewed("", Form::Text);
    let [header, description, meaning, example] = table(&unset.text)[..] else {
        panic!("{}", unset.text);
    };
    assert_eq!(header, "[runtime]");
    assert!(description.starts_with("# The folder "), "{description}");
    assert!(meaning.starts_with("# Unset: ") && meaning.ends_with(" Example:"));
    // The example, uncommented, is a folder every read accepts.
    let example = example.strip_prefix("# directory = ").unwrap();
    assert!(reads(&format!("runtime.directory = {example}"))[0].is_ok());

    let path = absolute("c2-run");
    let set = viewed(&file(&path), Form::Text);
    assert!(!set.refused);
    let value = toml::Value::String(path);
    assert_eq!(
        table(&set.text),
        ["[runtime]", description, &format!("directory = {value}")]
    );
}

#[test]
fn c2_config_marks_a_wrong_folder_and_names_the_commands_that_refuse_it() {
    let wrong = viewed(&file("run"), Form::Text);
    assert!(wrong.refused);
    assert_eq!(
        table(&wrong.text)[2..],
        [
            "# INVALID: must be an absolute path.",
            "directory = \"run\""
        ]
    );
    let refused = "# exec, monitor, relay and web refuse this file.\n";
    assert!(wrong.text.ends_with(refused), "{}", wrong.text);

    let json: serde_json::Value =
        serde_json::from_str(&viewed(&file("run"), Form::Json).text).unwrap();
    let setting = &json["settings"][0];
    assert_eq!(setting["value"], "run");
    assert_eq!(setting["default"], serde_json::Value::Null);
    assert_eq!(setting["error"], "must be an absolute path");
    let most = SOCKET_PATH_MAX - 42;
    assert_eq!(
        setting["allowed"],
        format!("An absolute path of at most {most} bytes.")
    );
}

/// `change` made to the file `text`.
fn changed(text: Option<&str>, change: Change) -> Result<edit::Outcome, String> {
    let request = edit::Request {
        file: "/home/me/config.toml",
        path: SETTING,
        change: &change,
        held: Ok,
    };
    edit::apply(&request, text.map(str::as_bytes))
}

#[test]
fn c2_config_set_takes_the_folder_as_typed_and_unset_removes_it() {
    let path = absolute("my run");
    let set = changed(None, Change::Set(path.clone())).unwrap();
    let text = set.text.unwrap();
    assert!(text.ends_with(&file(&path)), "{text}");
    let was = "(was a folder climon2 makes for this climon2 home)";
    assert!(set.lines[0].ends_with(was), "{:?}", set.lines);

    let unset = changed(Some(&text), Change::Unset).unwrap();
    assert!(!unset.text.unwrap().contains("directory"));
    assert_eq!(
        unset.lines[0],
        "runtime.directory removed from /home/me/config.toml; climon2 makes a folder \
         for this climon2 home."
    );
}

#[test]
fn c2_config_set_refuses_a_folder_the_commands_would_refuse() {
    assert_eq!(
        changed(None, Change::Set("run".to_owned())),
        Err(
            "runtime.directory cannot be \"run\": runtime.directory must be an absolute path"
                .to_owned()
        )
    );
}
