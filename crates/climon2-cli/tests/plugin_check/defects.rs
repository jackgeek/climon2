//! KIT-01: one broken stand-in for each check, and more where a check has
//! several faults to find. Each fails exactly the check it breaks.
use crate::support::{Setup, exact, failures, own};
use climon2_cli::plugin::check::{Check, Verdict};
use climon2_plugin_stand_in::{Behaviour, ByHand, Defect, EVERYTHING, Hello, Run, Start};
use serde_json::json;
use std::{collections::BTreeSet, fs, time::Duration};

/// One broken plugin: the check it fails, what the report must say was
/// seen, and how it is broken.
struct Broken {
    check: Check,
    seen: &'static str,
    /// When the plugin will do no more, so that only time ends the wait.
    stuck: fn(&Run) -> bool,
    breaks: Box<dyn Fn(&Setup)>,
}

fn broken(check: Check, seen: &'static str, breaks: impl Fn(&Setup) + 'static) -> Broken {
    stuck(check, seen, |_| false, breaks)
}

fn stuck(
    check: Check,
    seen: &'static str,
    stuck: fn(&Run) -> bool,
    breaks: impl Fn(&Setup) + 'static,
) -> Broken {
    Broken {
        check,
        seen,
        stuck,
        breaks: Box::new(breaks),
    }
}

/// Every start of the plugin is `behaviour`.
fn always(behaviour: Behaviour) -> impl Fn(&Setup) {
    move |setup| setup.stand_in.always(behaviour.clone())
}

fn with(defect: Defect) -> impl Fn(&Setup) {
    always(exact().with(defect))
}

/// Only the start made for the `nth` role answers `hello` so.
fn hello(nth: usize, hello: Hello) -> impl Fn(&Setup) {
    move |setup| {
        (1..nth).for_each(|_| setup.stand_in.next(exact()));
        setup.stand_in.next(exact().hello(hello.clone()));
    }
}

/// Only the start that is offered no version the stand-in knows answers
/// `hello` so.
fn to_other_versions(hello: Hello) -> impl Fn(&Setup) {
    move |setup| {
        let broken = exact().with(Defect::PicksAnyVersion);
        (1..4).for_each(|_| setup.stand_in.next(exact()));
        setup.stand_in.next(broken.hello(hello.clone()));
    }
}

fn says(bytes: &[u8]) -> Box<dyn Fn(&Setup)> {
    Box::new(always(exact().hello(Hello::Raw(bytes.to_vec()))))
}

/// Whether the last line the plugin has read holds `method`.
pub fn heard(run: &Run, method: &str) -> bool {
    let last = run.heard().pop();
    last.is_some_and(|line| line.contains(&format!("\"method\":\"{method}\"")))
}

/// A start with a mode of one file or folder that the file check refuses.
fn modes(path: fn(&Setup) -> std::path::PathBuf, mode: u32) -> impl Fn(&Setup) {
    move |setup| own(&path(setup), mode)
}

fn metadata(text: impl Into<String>) -> impl Fn(&Setup) {
    let text = text.into();
    move |setup| fs::write(setup.metadata(), &text).unwrap()
}

/// The modes the file check refuses. Windows has none: what it refuses is
/// WPLG-02's.
fn files_others_may_write() -> Vec<Broken> {
    if cfg!(windows) {
        return Vec::new();
    }
    let files = |seen, breaks: Box<dyn Fn(&Setup)>| broken(Check::Files, seen, breaks);
    vec![
        files(
            "not a regular executable file",
            Box::new(modes(Setup::program, 0o644)),
        ),
        files(
            "writable by group or others",
            Box::new(modes(Setup::program, 0o775)),
        ),
        files(
            "its metadata file is writable by group or others",
            Box::new(modes(Setup::metadata, 0o666)),
        ),
        files(
            "in a directory writable by group or others",
            Box::new(modes(Setup::plugins, 0o757)),
        ),
    ]
}

fn files() -> Vec<Broken> {
    let files = |seen, breaks: Box<dyn Fn(&Setup)>| broken(Check::Files, seen, breaks);
    let large = format!("{EVERYTHING}#{}", "x".repeat(16_384));
    vec![
        files(
            "not installed",
            Box::new(|setup| fs::remove_file(setup.program()).unwrap()),
        ),
        files(
            "its metadata file is missing",
            Box::new(|setup| fs::remove_file(setup.metadata()).unwrap()),
        ),
        files(
            "its metadata file cannot be read",
            Box::new(metadata("web = ")),
        ),
        files(
            "its metadata file cannot be read",
            Box::new(metadata(large)),
        ),
        files(
            "it has no web role",
            Box::new(metadata("link = [\"moon\"]")),
        ),
        files(
            "a program that cannot be started: ",
            Box::new(|setup| {
                // Removed first: a running copy of it may not be written.
                fs::remove_file(setup.program()).unwrap();
                fs::write(setup.program(), "#!/no/such/interpreter\n").unwrap();
                own(&setup.program(), 0o755);
            }),
        ),
    ]
}

fn before_any_start() -> Vec<Broken> {
    let tables = |seen, tables: &str| {
        let text = format!("{EVERYTHING}{tables}");
        broken(Check::OptionTables, seen, metadata(text))
    };
    vec![
        tables(
            "another form in 1, first in \"port\"",
            "[options.port]\ndefault = 1\n",
        ),
        tables(
            "another form in 2, first in \"a\"",
            "[options.a]\ndescription = \"A\"\n[options.b]\ndescription = \"B\"\nexample = 1\ndefault = 1\n",
        ),
        broken(
            Check::OptionsFile,
            "a file climon2 cannot hand over",
            |setup| setup.write_options("a = "),
        ),
        broken(Check::ByHand, "it exited without a line", |setup| {
            setup.stand_in.by_hand(ByHand::Serves);
            // The first run takes the first behaviour.
        }),
        broken(Check::ByHand, "it printed more than one line", |setup| {
            setup.stand_in.by_hand(ByHand::Rambles);
        }),
        stuck(
            Check::ByHand,
            "it was still running after 10 seconds",
            |run| run.started().arguments.is_empty(),
            |setup| setup.stand_in.by_hand(ByHand::Stays),
        ),
    ]
}

fn replies() -> Vec<Broken> {
    let name = || Hello::With("name".to_owned(), json!("bar"));
    fn version() -> Hello {
        Hello::With("version".to_owned(), json!(2))
    }
    let version_unknown = "it speaks no contract version this climon2 speaks";
    vec![
        broken(
            Check::HelloWeb,
            "it answered under another name",
            hello(1, name()),
        ),
        broken(Check::HelloHub, version_unknown, hello(2, version())),
        broken(
            Check::HelloRelay,
            "it has no link role for a relay",
            hello(3, Hello::With("link".to_owned(), json!(["hub"]))),
        ),
        broken(
            Check::HelloRelay,
            "the plugin failed; the plugin says \"no luck\"",
            hello(3, Hello::Error("internal".to_owned(), "no luck".to_owned())),
        ),
        broken(
            Check::HelloWeb,
            "it exited unexpectedly",
            hello(1, Hello::Exits),
        ),
        // It keeps the contract at first, and not in a later run.
        broken(
            Check::HelloHub,
            "it answered under another name",
            hello(6, name()),
        ),
        broken(
            Check::OtherVersions,
            "a reply that picks a version",
            with(Defect::PicksAnyVersion),
        ),
        // It replies, with a version nobody offered.
        broken(
            Check::OtherVersions,
            "a reply that picks a version",
            to_other_versions(version()),
        ),
        broken(
            Check::OtherVersions,
            "another error",
            to_other_versions(Hello::Error("internal".to_owned(), String::new())),
        ),
        broken(
            Check::OtherVersions,
            "it exited unexpectedly",
            to_other_versions(Hello::Exits),
        ),
        broken(
            Check::NewFields,
            "the plugin failed; the plugin says \"a field it does not know\"",
            with(Defect::RefusesNewFields),
        ),
        stuck(
            Check::HelloTime,
            "it did not answer within 10 seconds",
            |run| heard(run, "hello"),
            always(exact().hello(Hello::Silent)),
        ),
    ]
}

fn lines() -> Vec<Broken> {
    let messages = |seen, bytes: &[u8]| broken(Check::Messages, seen, says(bytes));
    let reply = "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"version\":1,\"name\":\"foo\",\"web\":true,\"link\":[\"hub\",\"relay\"]}}";
    let long = format!("{}{}\n", reply, " ".repeat(65_536));
    vec![
        messages(
            "a control byte in a line, such as a carriage return",
            format!("{reply}\r\n").as_bytes(),
        ),
        messages(
            "a line that is not one JSON object",
            format!("\u{feff}{reply}\n").as_bytes(),
        ),
        messages("a line that is not one JSON object", b"Welcome!\n"),
        messages("a line of more than 65,536 bytes", long.as_bytes()),
        messages("a line that is not UTF-8", b"{\"a\":\"\xff\"}\n"),
        messages(
            "a JSON object that is no request, notification or answer",
            b"{\"id\":1,\"result\":{}}\n",
        ),
        broken(
            Check::Order,
            "a message before its time",
            says(b"{\"jsonrpc\":\"2.0\",\"method\":\"ready\"}\n"),
        ),
        broken(
            Check::Order,
            "a message before its time",
            with(Defect::StatesFirst),
        ),
    ]
}

fn growth_and_options() -> Vec<Broken> {
    let refuses = |code: &str, message: &str| {
        let error = Start::Error(code.to_owned(), message.to_owned());
        always(Behaviour::exact().start(error))
    };
    vec![
        broken(
            Check::NewRequest,
            "a result",
            with(Defect::AnswersEveryRequest),
        ),
        broken(
            Check::NewRequest,
            "an error with another number or code",
            with(Defect::NumbersItsOwnWay),
        ),
        broken(
            Check::NewNotification,
            "it exited unexpectedly",
            with(Defect::ExitsAtNewNotification),
        ),
        broken(
            Check::UnknownOption,
            "a `start` it accepted",
            always(Behaviour::exact()),
        ),
        broken(
            Check::UnknownOption,
            "bad-options with no message that names the option",
            refuses("bad-options", "no"),
        ),
        broken(
            Check::UnknownOption,
            "the plugin failed; the plugin says \"climon2-check-unknown-option\"",
            refuses("internal", "climon2-check-unknown-option"),
        ),
        broken(
            Check::UnknownOption,
            "it exited unexpectedly",
            always(Behaviour::exact().start(Start::Exits)),
        ),
        stuck(
            Check::StartTime,
            "it did not answer within 10 seconds",
            |run| heard(run, "start"),
            always(Behaviour::exact().start(Start::Silent)),
        ),
    ]
}

fn endings() -> Vec<Broken> {
    vec![
        stuck(
            Check::Stop,
            "it was still running after 5 seconds",
            |run| heard(run, "stop"),
            with(Defect::HangsAtStop),
        ),
        stuck(
            Check::ClosedInput,
            "it was still running after 5 seconds",
            |run| run.input_closed() && !heard(run, "stop"),
            with(Defect::OutlivesItsInput),
        ),
        broken(
            Check::LeftRunning,
            "1 still running",
            with(Defect::LeavesAProcess),
        ),
    ]
}

fn catalogue() -> Vec<Broken> {
    let all = [
        files(),
        files_others_may_write(),
        before_any_start(),
        replies(),
        lines(),
        growth_and_options(),
        endings(),
    ];
    all.into_iter().flatten().collect()
}

/// Makes each check of `catalogue` on a clock that moves on by 10 seconds
/// once in each run that is stuck.
fn kit_01(catalogue: Vec<Broken>) {
    for broken in catalogue {
        let setup = Setup::installed();
        (broken.breaks)(&setup);
        let mut now = Duration::from_secs(1000);
        let mut moved = 0;
        let findings = setup.check_on(&mut || {
            let runs = setup.stand_in.runs();
            if runs.len() > moved && (broken.stuck)(runs.last().unwrap()) {
                moved = runs.len();
                now += Duration::from_secs(10);
            }
            now
        });
        let what = format!("{:?}: {}\n{findings}", broken.check, broken.seen);
        assert_eq!(failures(&findings), [broken.check], "{what}");
        let mut verdicts = findings.verdicts();
        let (_, verdict) = verdicts.find(|(check, _)| *check == broken.check).unwrap();
        let Verdict::Failed(seen) = verdict else {
            unreachable!("it failed")
        };
        assert!(seen.starts_with(broken.seen), "{what}");
        let failed = findings.to_string();
        let mut failed = failed.lines().filter(|line| line.starts_with("FAILED "));
        let line = failed.next().unwrap();
        assert!(line.contains(broken.check.name()), "{line}");
        assert!(line.contains(": expected ") && line.ends_with(&format!("; seen: {seen}")));
    }
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_a_fault_of_the_files_fails_the_files() {
    kit_01(files());
    kit_01(files_others_may_write());
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_a_fault_before_any_start_fails_its_check() {
    kit_01(before_any_start());
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_a_wrong_reply_to_hello_fails_its_check() {
    kit_01(replies());
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_a_line_that_breaks_the_contract_fails_its_check() {
    kit_01(lines());
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_a_broken_growth_rule_or_a_taken_option_fails_its_check() {
    kit_01(growth_and_options());
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_a_plugin_that_does_not_end_as_told_fails_its_check() {
    kit_01(endings());
}

/// The files are checked before every start, so a plugin whose files
/// change under the checker fails that check in the end.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_files_that_change_meanwhile_fail_the_files() {
    let setup = Setup::installed();
    let findings = setup.check_on(&mut || {
        if setup.stand_in.runs().len() == 3 {
            let _ = fs::remove_file(setup.metadata());
        }
        Duration::from_secs(1000)
    });
    assert_eq!(failures(&findings), [Check::Files], "{findings}");
    let seen = "; seen: its metadata file is missing\n";
    assert!(findings.to_string().contains(seen), "{findings}");
}

/// A plugin that takes the unknown option has taken it, even if the host
/// reads at once with that a line that breaks the contract.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_a_plugin_that_takes_the_option_and_says_more_has_taken_it() {
    let setup = Setup::installed();
    let silent = Behaviour::exact().start(Start::Silent);
    setup.stand_in.always(silent);
    let mut said = false;
    let findings = setup.check_on(&mut || {
        let runs = setup.stand_in.runs();
        let started = runs.last().filter(|run| heard(run, "start"));
        if let Some(run) = started.filter(|_| !said) {
            said = true;
            let start = run.wait_for_message("start");
            let taken = json!({"jsonrpc": "2.0", "id": start["id"], "result": {}});
            run.say(format!("{taken}\nWelcome!\n").as_bytes());
        }
        Duration::from_secs(1000)
    });
    assert_eq!(failures(&findings), [Check::UnknownOption], "{findings}");
    let seen = "; seen: a `start` it accepted\n";
    assert!(findings.to_string().contains(seen), "{findings}");
}

/// Every check of the default run has a plugin in the catalogue that
/// breaks it: a check added without one fails here.
#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_01_every_check_has_a_broken_stand_in() {
    let findings = Setup::installed().check();
    let checks: BTreeSet<Check> = findings.verdicts().map(|(check, _)| check).collect();
    let broken: BTreeSet<Check> = catalogue().iter().map(|broken| broken.check).collect();
    assert_eq!(checks, broken);
}
