//! PLG-08 (Host): a plugin's options are its options file as its host read
//! it once, handed over in `start` as one JSON object.
use crate::support::{
    Installed,
    harness::{EVERYTHING, Harness},
    name,
    stand_in::StandIn,
};
use climon2_core::layout::HomeLayout;
use climon2_plugin_host::{LONGEST_LINE, NotLoaded, Options, Serving, Snapshot};
use std::fs;

const BAD: &str = "its options in transport-foo.toml were not accepted";

/// The `start` a host sends the plugin `foo`, at the hub end, with
/// `options`.
fn start_with(options: Options) -> String {
    let mut harness = Harness::serving(StandIn::exact(), Serving::Hub, EVERYTHING, options);
    harness.greet();
    harness.heard().remove(1)
}

/// The `start` a host that starts now sends the plugin `foo`.
fn start_in(installed: &Installed) -> String {
    start_with(installed.snapshot().of(&name("foo")).unwrap())
}

/// What a host that starts now makes of an options file that says `file`.
fn read(file: impl AsRef<[u8]>) -> Result<Options, NotLoaded> {
    let installed = Installed::new();
    installed.write_options(file);
    installed.snapshot().of(&name("foo"))
}

fn start_of(options: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"start\",\"params\":{{\"options\":{options}}}}}\n"
    )
}

/// PLG-08: `start` carries the whole file as one JSON object, each value
/// as the file has it. The bytes are written here by hand.
#[test]
fn plg_08_start_carries_the_whole_options_file_as_one_json_object() {
    let installed = Installed::new();
    installed.write_options(
        "program = 'C:\\tools\\ngrok.exe'\npublic = false\nport = 8_022\nratio = 0.5\n\
         big = 9007199254740992\nsmall = -9007199254740992\nhuge = 1e300\n\
         said = \"a \\\"b\\\"\\tc\\u0007\"\nallow_emails = [\"a@example.com\", \"b@example.com\"]\n\
         mixed = [1, [true, 'x'], { k = 2.5 }]\n\n[forward]\nhost = \"relay\"\n\n\
         [forward.keep]\nalive = true\n\n[[rule]]\nn = 1\n\n[[rule]]\nn = 2\n",
    );
    let options = concat!(
        r#"{"allow_emails":["a@example.com","b@example.com"],"big":9007199254740992,"#,
        r#""forward":{"host":"relay","keep":{"alive":true}},"huge":1e+300,"#,
        r#""mixed":[1,[true,"x"],{"k":2.5}],"port":8022,"#,
        r#""program":"C:\\tools\\ngrok.exe","public":false,"ratio":0.5,"#,
        r#""rule":[{"n":1},{"n":2}],"said":"a \"b\"\tc\u0007","small":-9007199254740992}"#,
    );
    assert_eq!(start_in(&installed), start_of(options));
}

/// PLG-08: with no options file, `start` carries an empty object, and so
/// it does for an empty file.
#[test]
fn plg_08_no_options_file_is_an_empty_object() {
    let installed = Installed::new();
    assert_eq!(start_in(&installed), start_of("{}"));
    assert_eq!(start_with(Options::default()), start_of("{}"));
    installed.write_options("");
    assert_eq!(start_in(&installed), start_of("{}"));
    installed.write_options("# every option at its default\n");
    assert_eq!(start_in(&installed), start_of("{}"));
}

/// PLG-08: every start and restart in one host process carries what the
/// host read at its own start: an edit, a removal and a file written
/// later change nothing until a host starts again.
#[test]
fn plg_08_every_start_carries_what_the_host_read_at_its_own_start() {
    let installed = Installed::new();
    installed.write_options("public = false\n");
    let snapshot = installed.snapshot();
    let first = start_with(snapshot.of(&name("foo")).unwrap());
    assert_eq!(first, start_of(r#"{"public":false}"#));

    installed.write_options("public = true\n");
    assert_eq!(start_with(snapshot.of(&name("foo")).unwrap()), first);
    installed.write_options("public = 2026-12-26\n");
    assert_eq!(start_with(snapshot.of(&name("foo")).unwrap()), first);
    fs::remove_file(installed.home().join("transport-foo.toml")).unwrap();
    assert_eq!(start_with(snapshot.of(&name("foo")).unwrap()), first);

    let none = installed.snapshot();
    installed.write_options("public = true\n");
    assert_eq!(none.of(&name("foo")), Ok(Options::default()));
    assert_eq!(start_in(&installed), start_of(r#"{"public":true}"#));

    let bad = read("public = 2026-12-26\n");
    assert_eq!(bad, Err(NotLoaded::BadOptions(name("foo"))));
    let installed = Installed::new();
    installed.write_options("public = nan\n");
    let snapshot = installed.snapshot();
    installed.write_options("public = true\n");
    assert_eq!(snapshot.of(&name("foo")), bad);
}

/// PLG-08: a `[transport.<name>]` table in `config.toml` is ignored, and
/// so is everything else in the home: only the plugin's own options file
/// is handed to it.
#[test]
fn plg_08_only_the_plugins_own_options_file_is_handed_over() {
    let installed = Installed::new();
    let home = installed.home();
    fs::write(
        home.join("config.toml"),
        "[transport.foo]\npublic = true\n\n[web]\ntransport = \"foo\"\n",
    )
    .unwrap();
    for other in [
        "transport-bar.toml",
        "transport-foo.toml.bak",
        "transport-foo",
        "transport-.toml",
        "transport-none.toml",
        "transport-foo_.toml",
        "foo.toml",
        "xtransport-foo.toml",
    ] {
        fs::write(home.join(other), "public = true\n").unwrap();
    }
    fs::create_dir(home.join("plugins")).unwrap();
    fs::write(home.join("plugins/transport-foo.toml"), "public = true\n").unwrap();
    assert_eq!(start_in(&installed), start_of("{}"));
    assert_eq!(
        start_with(installed.snapshot().of(&name("bar")).unwrap()),
        start_of(r#"{"public":true}"#)
    );
    assert_eq!(
        installed.snapshot().of(&name("none-")),
        Ok(Options::default())
    );
}

/// PLG-08: an options file of 16,384 bytes is handed over, and one of
/// 16,385 bytes leaves the plugin not loaded.
#[test]
fn plg_08_an_options_file_over_its_cap_is_not_loaded() {
    let filled = |bytes: usize| format!("a = \"{}\"\n", "x".repeat(bytes - 7));
    assert_eq!(filled(16_384).len(), 16_384);
    let start = start_with(read(filled(16_384)).unwrap());
    assert_eq!(
        start,
        start_of(&format!("{{\"a\":\"{}\"}}", "x".repeat(16_377)))
    );
    assert_eq!(
        read(filled(16_385)),
        Err(NotLoaded::BadOptions(name("foo")))
    );
    let commented = format!("a = 1\n#{}\n", "x".repeat(16_378));
    assert_eq!(commented.len(), 16_386);
    assert_eq!(read(commented), Err(NotLoaded::BadOptions(name("foo"))));
}

/// PLG-08: an options file that cannot be read, is not valid TOML, or
/// holds a value JSON cannot carry exactly leaves the plugin not loaded,
/// with the sentence that names the file. A caller without options has
/// nothing to start the plugin with.
#[test]
fn plg_08_each_bad_options_file_is_not_loaded() {
    for bad in [
        &b"public = \n"[..],
        b"public = true\npublic = false\n",
        b"just words\n",
        b"a = \"\xff\"\n",
        b"\xff\xfe",
        b"when = 2026-12-26\n",
        b"when = 2026-12-26T10:00:00Z\n",
        b"when = 2026-12-26T10:00:00\n",
        b"when = 10:00:00\n",
        b"ratio = nan\n",
        b"ratio = -nan\n",
        b"ratio = inf\n",
        b"ratio = +inf\n",
        b"ratio = -inf\n",
        b"count = 9007199254740993\n",
        b"count = -9007199254740993\n",
        b"count = 9223372036854775807\n",
        b"count = -9223372036854775808\n",
        b"list = [1, 2, 9007199254740993]\n",
        b"list = [[1], [nan]]\n",
        b"[deep.er]\nwhen = 10:00:00\n",
        b"[[rule]]\nn = 1\n\n[[rule]]\nn = inf\n",
        b"inline = { a = 1, b = { c = 1979-05-27 } }\n",
    ] {
        let refusal = read(bad).unwrap_err();
        let shown = String::from_utf8_lossy(bad);
        assert_eq!(refusal, NotLoaded::BadOptions(name("foo")), "{shown}");
        assert_eq!(refusal.to_string(), BAD, "{shown}");
    }

    let installed = Installed::new();
    fs::create_dir(installed.home().join("transport-foo.toml")).unwrap();
    let refusal = installed.snapshot().of(&name("foo")).unwrap_err();
    assert_eq!(refusal.to_string(), BAD);
    assert_eq!(
        installed.snapshot().of(&name("bar")),
        Ok(Options::default())
    );
}

/// One plugin's bad options file is that plugin's alone.
#[test]
fn a_bad_options_file_leaves_other_plugins_theirs() {
    let installed = Installed::new();
    installed.write_options("ratio = nan\n");
    fs::write(installed.home().join("transport-bar.toml"), "a = 1\n").unwrap();
    let snapshot = installed.snapshot();
    assert_eq!(
        snapshot.of(&name("foo")).unwrap_err().to_string(),
        "its options in transport-foo.toml were not accepted"
    );
    assert_eq!(
        start_with(snapshot.of(&name("bar")).unwrap()),
        start_of(r#"{"a":1}"#)
    );
    assert_eq!(snapshot.of(&name("baz")), Ok(Options::default()));
}

/// A home that cannot be listed gives no plugin its options: none is
/// started on defaults its user may have narrowed. A home that is not
/// there has no options files.
#[test]
fn a_home_that_cannot_be_listed_hands_over_no_options() {
    let installed = Installed::new();
    let file = installed.home().join("not-a-folder");
    fs::write(&file, "").unwrap();
    let snapshot = Snapshot::take(&HomeLayout::at(&file).unwrap());
    assert_eq!(
        snapshot.of(&name("bar")),
        Err(NotLoaded::BadOptions(name("bar")))
    );
    assert_eq!(
        snapshot.of(&name("bar")).unwrap_err().to_string(),
        "its options in transport-bar.toml were not accepted"
    );

    let missing = installed.home().join("no-such-home");
    let snapshot = Snapshot::take(&HomeLayout::at(&missing).unwrap());
    assert_eq!(snapshot.of(&name("foo")), Ok(Options::default()));
    assert!(!missing.exists());
}

/// PLG-08: climon2 never creates or changes an options file, and reading
/// leaves the home as it was.
#[test]
fn plg_08_reading_creates_and_changes_nothing() {
    let listing = |installed: &Installed| {
        let entries = fs::read_dir(installed.home()).unwrap();
        let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
        names.sort();
        names
    };
    let installed = Installed::new();
    start_in(&installed);
    assert!(listing(&installed).is_empty());

    for text in ["public = true\n", "public = nan\n"] {
        installed.write_options(text);
        let _ = installed.snapshot().of(&name("foo"));
        assert_eq!(listing(&installed), ["transport-foo.toml"]);
        let kept = fs::read_to_string(installed.home().join("transport-foo.toml")).unwrap();
        assert_eq!(kept, text);
    }
}

/// An options file whose name differs from the plugin's only in case is
/// the plugin's exactly where the file system says it is: the host opens
/// the file by its one name.
#[test]
fn an_options_file_is_opened_by_its_one_name() {
    let installed = Installed::new();
    let home = installed.home();
    fs::write(home.join("Transport-Foo.TOML"), "public = true\n").unwrap();
    let found = installed.places.options_file(&name("foo")).exists();
    let expected = if found { r#"{"public":true}"# } else { "{}" };
    assert_eq!(start_in(&installed), start_of(expected));
}

/// An options file within its cap fits in the one line of `start`: the
/// values that grow most as JSON, filling the file, stay within the line.
#[test]
fn a_full_options_file_fits_in_one_line() {
    for item in ["1e15,", "\"\\e\","] {
        let file = format!("a=[{}]", item.repeat(16_380 / item.len()));
        assert!(file.len() > 16_378 && file.len() <= 16_384);
        let serving = Serving::Relay { port: 65_535 };
        let options = read(&file).unwrap();
        let mut harness = Harness::serving(StandIn::exact(), serving, EVERYTHING, options);
        harness.greet();
        let start = harness.heard().remove(1);
        assert!(start.len() > file.len() + 10_000, "{item}");
        assert!(start.len() <= LONGEST_LINE, "{item}");
    }
}

/// A file nested as deep as its cap allows is refused like any other the
/// host cannot hand over, and costs it nothing more.
#[test]
fn an_options_file_nested_without_end_is_not_loaded() {
    let file = format!("a={}{}", "[".repeat(8_000), "]".repeat(8_000));
    assert_eq!(read(file), Err(NotLoaded::BadOptions(name("foo"))));
    let file = format!("a={}1{}", "{b=".repeat(4_000), "}".repeat(4_000));
    assert_eq!(read(file), Err(NotLoaded::BadOptions(name("foo"))));
}
