//! The command as its user runs it: KIT-02, KIT-03's `--no-deadlines`, and
//! what the report says and never says.
use crate::support::{Ran, SECRET, Setup, exact};
use climon2_plugin_stand_in::{Behaviour, ByHand, Hello, Start};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};

const CHECK: [&str; 4] = ["plugin", "check", "transport", "foo"];

/// The end of every report.
const UNTESTED: &str = "
Not tested: rules 4, 6 to 14, 16 to 19, 22 and 24 to 34 for authors. Only the plugin's author can tell whether it keeps them:
https://github.com/jackgeek/climon2/blob/main/docs/for-humans/protocol/transport-plugin/rules.md
";

/// The report for the stand-in of `setup` with these lines.
fn report(setup: &Setup, lines: &[&str]) -> String {
    let program = setup.program();
    let heading = format!("Checking the transport plugin foo: {}\n", program.display());
    let lines: String = lines.iter().map(|line| format!("{line}\n")).collect();
    format!("{heading}\n{lines}{UNTESTED}")
}

const FIRST: [&str; 4] = [
    "ok       files",
    "ok       option tables",
    "ok       options file",
    "ok       run by hand (rule 23)",
];
const WEB: &str = "ok       `hello`, web role (rule 3)";
const HUB: &str = "ok       `hello`, hub end (rule 3)";
const RELAY: &str = "ok       `hello`, relay end (rule 3)";
const REST: [&str; 12] = [
    "ok       unknown versions (rule 3)",
    "ok       order (rule 2)",
    "ok       messages (rule 1)",
    "ok       unknown fields (rule 5)",
    "ok       unknown request (rule 5)",
    "ok       unknown notification (rule 5)",
    "ok       unknown option (rule 15)",
    "ok       time to answer `hello`",
    "ok       time to answer `start`",
    "ok       `stop` (rule 21)",
    "ok       closed stdin (rule 20)",
    "ok       processes (rule 21)",
];

fn passed(ran: &Ran, setup: &Setup, lines: &[&str]) {
    assert_eq!(ran.stdout, report(setup, lines));
    assert_eq!(ran.stderr, "");
    assert_eq!(ran.code, Some(0));
}

/// KIT-02: every line is `ok` for each role and end the metadata file
/// declares, by either form of the command, and the home is as it was.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_02_an_exact_plugin_passes_every_check() {
    let table = "[options.port]\ndescription = \"A port\"\nexample = 1\n";
    for (metadata, hellos) in [
        (
            "web = true\nlink = [\"hub\", \"relay\"]\n",
            &[WEB, HUB, RELAY][..],
        ),
        ("web = true\n", &[WEB]),
        ("link = [\"hub\"]\n", &[HUB]),
        ("link = [\"relay\"]\n", &[RELAY]),
    ] {
        let setup = Setup::declaring(&format!("{metadata}{table}"));
        let before = setup.tree();
        let lines = [&FIRST[..], hellos, &REST].concat();
        passed(&setup.run(&CHECK), &setup, &lines);
        passed(&setup.run(&["p", "c", "t", "foo"]), &setup, &lines);
        assert_eq!(setup.tree(), before);
    }
}

/// KIT-02: a plugin that starts a program of its own and takes it down
/// passes, and so does one that says what it is on its standard error.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_02_a_plugin_that_tidies_up_passes() {
    let setup = Setup::installed();
    setup.stand_in.always(exact().with_child());
    setup.stand_in.by_hand(ByHand::ExplainsOnError);
    let lines = [&FIRST[..], &[WEB, HUB, RELAY], &REST].concat();
    passed(&setup.run(&CHECK), &setup, &lines);
}

/// The plugin is asked to start nothing: one run alone is sent a `start`,
/// at the hub end, with an option it must refuse, and none of what its
/// user wrote reaches it or the terminal.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_02_the_run_gives_a_plugin_no_reason_to_reach_its_provider() {
    let setup = Setup::installed();
    setup.write_options(&format!("token = \"{SECRET}\"\n"));
    assert_eq!(setup.run(&CHECK).code, Some(0));
    let runs = setup.stand_in.runs();
    let heard: Vec<String> = runs.iter().flat_map(|run| run.heard()).collect();
    assert!(!heard.iter().any(|line| line.contains(SECRET)));
    let messages = heard.iter().map(|line| serde_json::from_str(line).unwrap());
    let starts: Vec<Value> = messages
        .filter(|message: &Value| message["method"] == "start")
        .collect();
    let options = json!({"climon2-check-unknown-option": true});
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0]["params"], json!({"options": options}));
}

/// KIT-03: with `--no-deadlines` an answer that comes an hour late is
/// waited for, and the four times are `skipped`.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_03_no_deadlines_waits_for_a_late_answer() {
    let untimed = |line: &&'static str| {
        let timed = ["`hello`\0", "`start`\0", "`stop` ", "closed stdin"];
        let line = format!("{line}\0");
        timed.iter().any(|name| line.contains(name))
    };
    let why = ": the time is not checked with --no-deadlines";
    let lines = [&FIRST[..], &[WEB, HUB, RELAY], &REST].concat();
    let lines: Vec<String> = lines
        .iter()
        .map(|line| match untimed(line) {
            true => format!("{}{why}", line.replace("ok     ", "skipped")),
            false => (*line).to_owned(),
        })
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    assert_eq!(lines.iter().filter(|line| line.ends_with(why)).count(), 4);
    for flagged in [
        ["p", "c", "-n", "t", "foo"],
        ["plugin", "check", "transport", "foo", "--no-deadlines"],
    ] {
        let setup = Setup::installed();
        setup.stand_in.next(exact().hello(Hello::Silent));
        let ran = setup.run_while(&flagged, || {
            // The first run is the one by hand.
            let run = setup.stand_in.wait_for_run(2);
            run.wait_for_message("hello");
            fs::write(setup.clock(), "=3600000").unwrap();
            let result = json!({
                "version": 1, "name": "foo", "web": true, "link": ["hub", "relay"],
            });
            run.send(&json!({"jsonrpc": "2.0", "id": 1, "result": result}));
        });
        passed(&ran, &setup, &lines);
    }
}

/// KIT-01 as the author reads it: the line says which rule is broken, what
/// was expected and what was seen, and the exit status is 1.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_a_broken_plugin_is_reported_and_exits_non_zero() {
    let setup = Setup::installed();
    setup.stand_in.always(Behaviour::exact());
    let ran = setup.run(&CHECK);
    let mut rest = REST;
    rest[6] = "FAILED   unknown option (rule 15): expected the error bad-options, with a \
               message that names the option; seen: a `start` it accepted";
    let lines = [&FIRST[..], &[WEB, HUB, RELAY], &rest].concat();
    assert_eq!(ran.stdout, report(&setup, &lines));
    assert_eq!((ran.code, ran.stderr.as_str()), (Some(1), ""));
}

/// What cannot be checked because of a failure is `skipped`, never `ok`.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn what_a_failure_keeps_from_being_checked_is_skipped() {
    let setup = Setup::declaring("web = true\n");
    setup.stand_in.always(exact().hello(Hello::Exits));
    let ran = setup.run(&CHECK);
    assert_eq!(ran.code, Some(1));
    let kinds: Vec<&str> = ran.stdout.lines().skip(2).take(17).collect();
    let kinds: Vec<&str> = kinds
        .iter()
        .map(|line| line.split(' ').next().unwrap())
        .collect();
    assert_eq!(kinds[..5], ["ok", "ok", "ok", "ok", "FAILED"]);
    // It exited, and left nothing running: that much was seen.
    assert_eq!(kinds[5..16], ["skipped"; 11]);
    assert_eq!(kinds[16], "ok");
    let why = "skipped  order (rule 2): not made, since another check failed\n";
    assert!(ran.stdout.contains(why), "{}", ran.stdout);
}

/// The one text of a plugin's that is printed, an error's message, is made
/// plain and cut.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn a_plugins_words_never_control_the_terminal() {
    let setup = Setup::installed();
    let words = format!("\u{1b}[2J\u{202e}\"ok\"\r\n{}", "x".repeat(5000));
    let error = Start::Error("internal".to_owned(), words);
    setup.stand_in.always(Behaviour::exact().start(error));
    let ran = setup.run(&CHECK);
    let controls = |c: char| c.is_control() && c != '\n' || c == '\u{202e}';
    assert!(!ran.stdout.contains(controls), "{:?}", ran.stdout);
    let words = format!("the plugin says \"[2J'ok'{}\"\n", "x".repeat(493));
    assert!(ran.stdout.contains(&words), "{}", ran.stdout);
    assert_eq!(ran.stdout.lines().count(), 24);
}

/// A plugin that is not there fails its files, which says why it would be
/// `Not loaded`. Nothing is created.
#[test]
fn a_plugin_that_is_not_installed_fails_its_files() {
    let setup = Setup::new();
    let ran = setup.run(&CHECK);
    let line = "\nFAILED   files: expected files that pass the check before every start, and a \
                role in the metadata file; seen: not installed\nskipped  option tables: ";
    assert!(ran.stdout.contains(line), "{}", ran.stdout);
    assert_eq!((ran.code, ran.stderr.as_str()), (Some(1), ""));
    assert!(setup.tree().is_empty());
}

fn refused(setup: &Setup, arguments: &[&str], sentence: &str) {
    let ran = setup.run(arguments);
    assert_eq!(ran.stderr, format!("climon2: error: {sentence}\n"));
    assert_eq!(ran.code, Some(125));
}

#[test]
fn an_unknown_kind_or_name_is_an_error() {
    let setup = Setup::new();
    let kinds = "unknown plugin kind 'daemon'; the known kinds are: transport";
    refused(&setup, &["plugin", "check", "daemon", "foo"], kinds);
    let name = "'My.Tunnel' is not a plugin name";
    refused(&setup, &["plugin", "check", "transport", "My.Tunnel"], name);
}

/// climon2's own plugins are beside climon2, so one can be there with no
/// climon2 home, in which every plugin is started.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn a_missing_home_is_an_error_and_is_not_made() {
    let setup = Setup::installed();
    setup
        .stand_in
        .install(&setup.version(), "ssh", "link = [\"hub\"]");
    fs::remove_dir_all(setup.home()).unwrap();
    let sentence = format!("there is no climon2 home at {}", setup.home().display());
    refused(&setup, &["plugin", "check", "transport", "ssh"], &sentence);
    assert!(!setup.home().exists());
    assert!(setup.stand_in.runs().is_empty());
}

/// Windows cannot start a plugin yet, and the command says so of one whose
/// files pass their check (#2440).
#[cfg(windows)]
#[test]
fn on_windows_an_installed_plugin_cannot_be_checked_yet() {
    // The files alone: this must not need the stand-in's own build.
    let setup = Setup::new();
    fs::create_dir(setup.plugins()).unwrap();
    fs::write(setup.program(), "a program").unwrap();
    fs::write(setup.metadata(), "web = true").unwrap();
    let sentence = "c2 plugin check cannot check a plugin here: \
                    it cannot be started on Windows yet";
    refused(&setup, &CHECK, sentence);
    assert!(setup.stand_in.runs().is_empty());
}

/// The page of rules, by number: whether the author alone keeps each.
fn rules() -> Vec<(u8, bool)> {
    let page = page();
    let rows = page.lines().filter(|line| line.starts_with("| <a id="));
    let read = |row: &str| {
        let cells: Vec<&str> = row.trim_matches('|').split(" | ").map(str::trim).collect();
        let number = cells[0].rsplit('>').next().unwrap().parse().unwrap();
        (number, cells[2] == "Author")
    };
    rows.map(read).collect()
}

fn page() -> String {
    let docs = "../../docs/for-humans/protocol/transport-plugin/rules.md";
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(docs)).unwrap()
}

/// The numbers `text` lists, such as `4, 6 to 8 and 10`.
fn numbers(text: &str) -> BTreeSet<u8> {
    let ranges = text.split([',']).flat_map(|part| part.split(" and "));
    let ends = ranges.map(|range| {
        let mut ends = range.split(" to ").map(|end| end.trim().parse().unwrap());
        let first: u8 = ends.next().unwrap();
        first..=ends.next().unwrap_or(first)
    });
    ends.flatten().collect()
}

/// Every rule that rests with the author is either one a line of the
/// report names or one its end lists, and the page of rules says the same.
#[test]
fn the_report_and_the_page_of_rules_tell_the_same_rules_tested() {
    let lines = [&FIRST[..], &[WEB, HUB, RELAY], &REST].concat();
    let named = lines.iter().filter_map(|line| {
        let (_, rule) = line.split_once("(rule ")?;
        rule.trim_end_matches(')').parse().ok()
    });
    let tested: BTreeSet<u8> = named.collect();
    let listed = UNTESTED.split_once("rules ").unwrap().1;
    let untested = numbers(listed.split_once(" for authors").unwrap().0);
    assert!(tested.is_disjoint(&untested));
    let rules = rules();
    let all: BTreeSet<u8> = rules.iter().map(|(number, _)| *number).collect();
    assert_eq!(&tested | &untested, all);
    assert!(
        rules
            .iter()
            .all(|(number, author)| *author || tested.contains(number))
    );

    let page = page();
    let section = page
        .split_once("## What `c2 plugin check` tests\n")
        .unwrap()
        .1;
    let section = section.split_once("\n## ").unwrap().0;
    let rows = section.lines().filter_map(|line| line.strip_prefix("| ["));
    let shown = rows.map(|row| row.split_once(']').unwrap().0.parse().unwrap());
    assert_eq!(shown.collect::<BTreeSet<u8>>(), tested);
}
