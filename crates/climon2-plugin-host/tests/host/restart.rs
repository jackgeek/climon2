//! WIRE-12, WIRE-02's `Restarting` and HST-06 (Host): a plugin that
//! crashes or breaks the contract after a good start is started again,
//! with the check before a start made afresh, after a delay on the test's
//! clock that doubles from 1 second to 60 and begins again once the plugin
//! has stayed up 60 seconds. A failed check or a refusal ends the restarts.
use crate::support::{
    USER,
    harness::EVERYTHING,
    kept::{Kept, Launcher},
    name,
    stand_in::{Hello, Resolve, StandIn, Start, Stop},
};
use climon2_platform::plugin_file::Kind;
use climon2_plugin_host::{
    AtHello, Crash, Event, FIRST_DELAY, LONGEST_DELAY, LONGEST_LINE, MOST_DIAGNOSTICS, NotLoaded,
    Report, Role, STEADY_AFTER, STOP_WITHIN, Standing, State, TURN_EVERY, Unloaded, Unresolved,
    Violation,
};
use serde_json::{Value, json};
use std::{fs, time::Duration};

const MILLISECOND: Duration = Duration::from_millis(1);
const DAY: Duration = Duration::from_secs(86_400);
const STARTING: Standing = Standing::Running(Report::Starting);
const CRASHED: Standing = Standing::Restarting(Crash::Exited);

fn seconds(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn not_loaded(why: impl Into<NotLoaded>) -> Standing {
    let why = why.into();
    Standing::NotLoaded(Unloaded { why, says: None })
}

/// The plugin is started again at `delay` after its crash and not a
/// millisecond before, and reads `Restarting` until the new process has
/// acknowledged `start`.
fn restarts_after(kept: &mut Kept, delay: Duration, crash: Crash) {
    let starts = kept.starts();
    let restarting = Standing::Restarting(crash);
    assert_eq!(kept.standing(), restarting);
    assert!(kept.plugin.host().is_none());
    kept.pass(delay - MILLISECOND);
    assert_eq!(kept.starts(), starts, "{delay:?}");
    assert_eq!(kept.standing(), restarting);
    kept.pass(MILLISECOND);
    assert_eq!(kept.starts(), starts + 1, "{delay:?}");
    assert_eq!(kept.standing(), restarting);
    kept.turn();
    assert_eq!(kept.standing(), restarting);
    kept.turn();
    assert_eq!(kept.standing(), STARTING);
}

/// WIRE-12 and HST-06: a plugin that crashes at once after every good
/// start is restarted after 1, 2, 4, 8, 16, 32, 60 and 60 seconds, each
/// proven as a pair on the test's clock. The state reads `Restarting`
/// with `it exited unexpectedly`.
#[test]
fn wire_12_the_restart_delay_doubles_from_one_second_to_sixty() {
    assert_eq!(FIRST_DELAY, seconds(1));
    assert_eq!(LONGEST_DELAY, seconds(60));
    assert_eq!(CRASHED.clone(), Standing::Restarting(Crash::Exited));
    assert_eq!(Crash::Exited.to_string(), "it exited unexpectedly");
    let mut kept = Kept::loaded(EVERYTHING, []);
    assert_eq!(kept.standing(), STARTING);
    for delay in [1, 2, 4, 8, 16, 32, 60, 60, 60] {
        kept.crash();
        assert!(kept.last().borrow().killed);
        restarts_after(&mut kept, seconds(delay), Crash::Exited);
    }
    assert_eq!(kept.starts(), 10);
}

/// WIRE-12: after 60 seconds up the next delay is 1 second; after 59.999
/// it is not. The time up runs from the acknowledgement of `start`, not
/// from the start of the process.
#[test]
fn wire_12_the_delay_begins_again_after_sixty_seconds_up() {
    assert_eq!(STEADY_AFTER, seconds(60));
    let slow = || StandIn::exact().start(Start::Silent);
    let mut kept = Kept::loaded(
        EVERYTHING,
        [StandIn::exact(), StandIn::exact(), slow(), slow()],
    );
    kept.crash();
    restarts_after(&mut kept, seconds(1), Crash::Exited);
    kept.crash();

    // The third process takes 7 seconds to acknowledge `start`, then
    // stays up 59.999 seconds.
    kept.pass(seconds(2));
    kept.turn();
    kept.pass(seconds(7));
    assert_eq!(kept.standing(), CRASHED);
    kept.last().borrow_mut().acknowledge();
    kept.turn();
    assert_eq!(kept.standing(), STARTING);
    kept.pass(STEADY_AFTER - MILLISECOND);
    kept.crash();
    kept.pass(seconds(4) - MILLISECOND);
    assert_eq!(kept.starts(), 3);
    kept.pass(MILLISECOND);
    assert_eq!(kept.starts(), 4);

    // The fourth does the same and stays up 60 seconds.
    kept.turn();
    kept.pass(seconds(7));
    kept.last().borrow_mut().acknowledge();
    kept.turn();
    kept.pass(STEADY_AFTER);
    kept.crash();
    restarts_after(&mut kept, seconds(1), Crash::Exited);
    kept.crash();
    restarts_after(&mut kept, seconds(2), Crash::Exited);
}

/// WIRE-02: each line that breaks the framing, from a loaded plugin, is a
/// protocol violation: the plugin is killed at once, reads `Restarting`
/// with `it broke the contract`, and is restarted as a crashed one is.
#[test]
fn wire_02_a_contract_break_is_killed_and_restarted() {
    assert_eq!(
        Crash::Broke(Violation::NotJson).to_string(),
        "it broke the contract"
    );
    let long = [b"{".to_vec(), b" ".repeat(LONGEST_LINE), b"}\n".to_vec()].concat();
    let early = json!({"jsonrpc": "2.0", "id": "one", "result": {}});
    for (line, violation) in [
        (long, Violation::TooLong),
        (b"{}\r\n".to_vec(), Violation::ControlByte),
        (b"{\"a\":\"\x01\"}\n".to_vec(), Violation::ControlByte),
        (b"\xef\xbb\xbf{}\n".to_vec(), Violation::NotJson),
        (b"\xff\n".to_vec(), Violation::NotUtf8),
        (b"Listening on port 8080\n".to_vec(), Violation::NotJson),
        (format!("{early}\n").into_bytes(), Violation::NotAMessage),
    ] {
        let plugin = StandIn::exact().stop(Stop::Ignores).with_child();
        let mut kept = Kept::loaded(EVERYTHING, [plugin]);
        kept.last().borrow_mut().say(&line);
        kept.turn();
        let broken = kept.nth(0);
        assert!(broken.borrow().killed, "{violation:?}");
        assert!(!broken.borrow().child);
        assert_eq!(broken.borrow().heard.len(), 2);
        restarts_after(&mut kept, seconds(1), Crash::Broke(violation));
        kept.last().borrow_mut().say(&line);
        kept.turn();
        restarts_after(&mut kept, seconds(2), Crash::Broke(violation));
    }
}

/// WIRE-12: the file check runs before each restart, over the facts as
/// they are then, and a failed check ends the restarts: the plugin is
/// `Not loaded` with the check's sentence and is never started again,
/// even once the files pass.
#[test]
fn wire_12_a_failed_file_check_at_a_restart_ends_the_restarts() {
    let mut kept = Kept::loaded(EVERYTHING, []);
    let files = kept.installed.places.files(&name("foo"));
    assert_eq!(kept.files(), std::slice::from_ref(&files));
    kept.crash();
    restarts_after(&mut kept, seconds(1), Crash::Exited);
    assert_eq!(kept.files(), [files.clone(), files.clone()]);
    kept.crash();
    let facts = kept.installed.facts.clone();
    facts.set(&files.executable, Kind::File, USER, 0o777);
    kept.pass(seconds(2) - MILLISECOND);
    assert_eq!(kept.standing(), CRASHED);
    kept.pass(MILLISECOND);
    let Standing::NotLoaded(refusal) = kept.standing() else {
        panic!("{:?}", kept.standing());
    };
    assert!(matches!(refusal.why, NotLoaded::Files(_)));
    assert_eq!(refusal.to_string(), "writable by group or others");
    assert!(kept.plugin.finished());
    assert!(kept.plugin.host().is_none());
    facts.forget(&files.executable);
    kept.pass(DAY);
    assert_eq!(kept.starts(), 2);
    assert_eq!(kept.standing(), Standing::NotLoaded(refusal));
}

/// WIRE-12: the metadata file is read afresh at each restart too. One
/// that no longer declares the role ends the restarts, and one that
/// claims more holds the restarted plugin to it.
#[test]
fn wire_12_the_metadata_file_is_read_again_at_a_restart() {
    let mut kept = Kept::loaded("web = true", []);
    let metadata = kept.installed.places.files(&name("foo")).metadata;
    kept.crash();
    fs::write(&metadata, "link = [\"hub\"]").unwrap();
    kept.pass(seconds(1));
    assert_eq!(kept.standing(), not_loaded(NotLoaded::Lacks(Role::Web)));
    assert_eq!(kept.starts(), 1);

    let web_only = || StandIn::exact().supporting(true, &[]);
    let mut kept = Kept::loaded("web = true", [web_only(), web_only()]);
    kept.crash();
    fs::write(metadata_of(&kept), EVERYTHING).unwrap();
    kept.pass(seconds(1));
    assert_eq!(kept.starts(), 2);
    kept.turn();
    assert_eq!(kept.standing(), not_loaded(NotLoaded::Lacks(Role::Hub)));
    kept.pass(DAY);
    assert_eq!(kept.starts(), 2);
}

fn metadata_of(kept: &Kept) -> std::path::PathBuf {
    kept.installed.places.files(&name("foo")).metadata
}

/// WIRE-12: a plugin that refuses the contract version at a restart is
/// `Not loaded`, stopped as any refused plugin is, and never started
/// again.
#[test]
fn wire_12_a_refused_version_at_a_restart_ends_the_restarts() {
    let newer = StandIn::exact().hello(Hello::Error("unsupported-version", "2 only"));
    let other = StandIn::exact().hello(Hello::With("version", json!(2)));
    for (second, says) in [(newer, Some("2 only")), (other.stop(Stop::Ignores), None)] {
        let mut kept = Kept::loaded(EVERYTHING, [StandIn::exact(), second]);
        kept.crash();
        kept.pass(seconds(1));
        assert_eq!(kept.standing(), CRASHED);
        kept.turn();
        let refusal = Unloaded {
            why: AtHello::NoVersion.into(),
            says: says.map(str::to_owned),
        };
        assert_eq!(kept.standing(), Standing::NotLoaded(refusal.clone()));
        assert!(kept.plugin.host().is_none());
        kept.pass(STOP_WITHIN - MILLISECOND);
        assert_eq!(kept.last().borrow().killed, says.is_some());
        assert_eq!(kept.plugin.finished(), says.is_some());
        kept.pass(MILLISECOND);
        assert!(kept.last().borrow().killed);
        assert!(kept.plugin.finished());
        kept.pass(DAY);
        assert_eq!(kept.starts(), 2);
        assert_eq!(kept.standing(), Standing::NotLoaded(refusal));
    }
}

/// A restart ends too when the restarted plugin crashes, breaks the
/// contract or stays silent before it has acknowledged `start`: only a
/// plugin that had a good start is started again.
#[test]
fn a_restarted_plugin_that_fails_before_its_good_start_ends_the_restarts() {
    let mut gone = StandIn::exact();
    gone.exit();
    let cases = [
        (gone, not_loaded(AtHello::Exited)),
        (
            StandIn::exact().hello(Hello::Exits),
            not_loaded(AtHello::Exited),
        ),
        (
            StandIn::exact().start(Start::Exits),
            not_loaded(NotLoaded::AtStart(climon2_plugin_host::AtStart::Exited)),
        ),
        (
            StandIn::exact().hello(Hello::Raw(b"ready\n".to_vec())),
            not_loaded(NotLoaded::BrokeContract(Violation::NotJson)),
        ),
    ];
    for (second, standing) in cases {
        let mut kept = Kept::loaded(EVERYTHING, [StandIn::exact(), second]);
        kept.crash();
        kept.pass(seconds(1));
        kept.turn();
        kept.turn();
        assert_eq!(kept.standing(), standing);
        assert!(kept.last().borrow().killed);
        assert!(kept.plugin.finished());
        kept.pass(DAY);
        assert_eq!(kept.starts(), 2);
    }
    let broke = NotLoaded::BrokeContract(Violation::NotJson);
    assert_eq!(broke.to_string(), "it broke the contract");
}

/// A plugin that fails its first start is `Not loaded` and is not
/// started again: a crash, a contract break and a refusal alike.
#[test]
fn a_plugin_that_fails_its_first_start_is_not_restarted() {
    let cases = [
        (
            StandIn::exact().hello(Hello::Exits),
            not_loaded(AtHello::Exited),
        ),
        (
            StandIn::exact().hello(Hello::Raw(b"ready\n".to_vec())),
            not_loaded(NotLoaded::BrokeContract(Violation::NotJson)),
        ),
        (
            StandIn::exact().hello(Hello::With("name", json!("bar"))),
            not_loaded(AtHello::AnotherName),
        ),
    ];
    for (first, standing) in cases {
        let mut kept = Kept::start(Kept::home(EVERYTHING), [first]);
        assert_eq!(kept.standing(), STARTING);
        kept.turn();
        assert_eq!(kept.standing(), standing);
        kept.pass(DAY);
        assert_eq!(kept.starts(), 1);
        assert_eq!(kept.standing(), standing);
        assert!(kept.plugin.finished());
    }
}

/// The check before a start comes first: a plugin that fails it is `Not
/// loaded` with no process started. The files are checked before the
/// options, and a start the operating system refuses reads as a plugin
/// that exited.
#[test]
fn a_plugin_that_fails_the_check_before_a_start_gets_no_process() {
    let mut kept = Kept::start(Kept::home("link = [\"relay\"]"), []);
    assert_eq!(kept.standing(), not_loaded(NotLoaded::Lacks(Role::Web)));
    assert_eq!(kept.starts(), 0);
    assert!(kept.plugin.finished());
    assert!(kept.plugin.host().is_none());
    assert!(kept.pass(DAY).is_empty());
    kept.plugin.stop(kept.now);
    assert_eq!(kept.standing(), Standing::Stopped);

    let installed = Kept::home(EVERYTHING);
    installed.write_options("when = 1979-05-27\n");
    let kept = Kept::start(installed, []);
    assert_eq!(
        kept.standing(),
        not_loaded(NotLoaded::BadOptions(name("foo")))
    );
    assert_eq!(kept.starts(), 0);

    let installed = Kept::home("link = [\"relay\"]");
    installed.write_options("when = 1979-05-27\n");
    let kept = Kept::start(installed, []);
    assert_eq!(kept.standing(), not_loaded(NotLoaded::Lacks(Role::Web)));

    let launcher = Launcher::default();
    launcher.fail();
    let kept = Kept::launched(Kept::home(EVERYTHING), [], launcher);
    assert_eq!(kept.standing(), not_loaded(AtHello::Exited));
    assert_eq!(kept.starts(), 0);
    assert!(kept.plugin.finished());
}

/// Where the platform has no way to start a plugin yet, the plugin is not
/// loaded, with a sentence that says so.
#[test]
fn a_platform_with_no_start_leaves_the_plugin_not_loaded() {
    let launcher = Launcher::default();
    launcher.fail_as(std::io::ErrorKind::Unsupported);
    let kept = Kept::launched(Kept::home(EVERYTHING), [], launcher);
    assert_eq!(kept.standing(), not_loaded(NotLoaded::NoStart));
    assert_eq!(
        NotLoaded::NoStart.to_string(),
        "it cannot be started on Windows yet"
    );
    assert_eq!(kept.starts(), 0);
    assert!(kept.plugin.finished());
}

/// A start the operating system refuses at a restart ends the restarts.
#[test]
fn a_restart_the_operating_system_refuses_ends_the_restarts() {
    let mut kept = Kept::loaded(EVERYTHING, []);
    kept.crash();
    kept.launcher.fail();
    kept.pass(seconds(1));
    assert_eq!(kept.standing(), not_loaded(AtHello::Exited));
    assert!(kept.plugin.finished());
}

/// Every start gets the options its host read when the host itself
/// started, whatever has been written since, and the metadata file read
/// at that start.
#[test]
fn every_start_gets_the_options_the_host_read_at_its_own_start() {
    let installed = Kept::home(EVERYTHING);
    installed.write_options("public = false\n");
    let mut kept = Kept::start(installed, []);
    kept.load();
    kept.installed.write_options("public = true\n");
    kept.crash();
    kept.pass(seconds(1));
    kept.load();
    kept.installed.write_options("when = 1979-05-27\n");
    kept.crash();
    kept.pass(seconds(2));
    kept.load();
    assert_eq!(kept.standing(), STARTING);
    for nth in 0..3 {
        let heard = kept.nth(nth).borrow().heard.clone();
        let start: Value = serde_json::from_str(&heard[1]).unwrap();
        assert_eq!(start["method"], "start");
        assert_eq!(
            start["params"],
            json!({"port": 49_152, "options": {"public": false}})
        );
    }
}

/// A stopped plugin is not started again: not when it was running, and
/// not when a restart was waiting.
#[test]
fn a_stopped_plugin_is_not_restarted() {
    let mut kept = Kept::loaded(EVERYTHING, [StandIn::exact().stop(Stop::Ignores)]);
    assert!(!kept.plugin.finished());
    kept.plugin.stop(kept.now);
    assert_eq!(kept.standing(), Standing::Stopped);
    assert!(kept.plugin.host().is_none());
    assert_eq!(kept.last().borrow().heard.len(), 3);
    assert!(!kept.plugin.finished());
    kept.pass(STOP_WITHIN - MILLISECOND);
    assert!(!kept.plugin.finished());
    kept.pass(MILLISECOND);
    assert!(kept.plugin.finished());
    assert!(kept.last().borrow().killed);
    kept.pass(DAY);
    assert_eq!(kept.starts(), 1);

    let mut kept = Kept::loaded(EVERYTHING, []);
    kept.crash();
    assert!(!kept.plugin.finished());
    kept.plugin.stop(kept.now);
    assert_eq!(kept.standing(), Standing::Stopped);
    assert!(kept.plugin.finished());
    kept.pass(DAY);
    assert_eq!(kept.starts(), 1);

    let mut kept = Kept::loaded(
        EVERYTHING,
        [StandIn::exact().stop(Stop::Ignores).with_child()],
    );
    kept.plugin.kill();
    assert_eq!(kept.standing(), Standing::Stopped);
    assert!(kept.last().borrow().killed);
    assert!(!kept.plugin.finished());
    assert!(kept.turn().is_empty());
    assert!(kept.plugin.finished());
    assert!(!kept.last().borrow().child);
    assert_eq!(kept.last().borrow().heard.len(), 2);
    kept.pass(DAY);
    assert_eq!(kept.starts(), 1);

    let mut kept = Kept::loaded(EVERYTHING, []);
    kept.crash();
    kept.plugin.kill();
    assert_eq!(kept.standing(), Standing::Stopped);
    kept.pass(DAY);
    assert_eq!(kept.starts(), 1);
}

/// What the plugin reports shows through, its events reach the host's
/// own code, and the process the host talks to can be asked: the one
/// running now, and after a restart the new one.
#[test]
fn the_running_process_is_the_one_asked() {
    let mut kept = Kept::hub_starting([]);
    assert!(kept.plugin.host().is_some());
    assert!(!kept.asks(7));
    kept.load();
    let state = json!({"state": "sign-in-needed"});
    kept.last().borrow_mut().notify("state", &state);
    assert_eq!(kept.turn(), [Event::Reported]);
    assert_eq!(kept.standing(), Standing::Running(Report::SignInNeeded));
    assert!(kept.asks(7));
    let events = kept.turn();
    let [Event::Resolved { relay: 7, answer }] = &events[..] else {
        panic!("{events:?}");
    };
    assert!(answer.is_ok());
    assert_eq!(kept.nth(0).borrow().heard.len(), 3);

    kept.crash();
    assert_eq!(kept.standing(), CRASHED);
    kept.pass(seconds(1));
    kept.load();
    // What the old process last said went with it.
    assert_eq!(kept.standing(), STARTING);
    assert!(kept.asks(7));
    assert_eq!(kept.nth(1).borrow().heard.len(), 3);
    assert_eq!(kept.nth(0).borrow().heard.len(), 3);
}

/// A plugin's last words before a crash reach the log, and so do those of
/// the process started after it.
#[test]
fn diagnostics_come_through_a_restart() {
    let mut kept = Kept::loaded(EVERYTHING, []);
    kept.last().borrow_mut().complain(b"out of memory");
    let line = |text: &str| Event::Diagnostic(text.to_owned());
    assert_eq!(kept.crash(), [line("out of memory")]);
    kept.pass(seconds(1));
    kept.last().borrow_mut().complain(b"back\n");
    assert_eq!(kept.turn(), [line("back")]);
}

/// A crash ends every open `resolve` in the turn that sees it, and the
/// process started after it holds no path: a relay asked about again is
/// named by a new handle, and a relay not asked about again is not
/// mentioned to it.
#[test]
fn a_restarted_plugin_holds_no_path() {
    let silent = || StandIn::exact().resolving(Resolve::Silent);
    let mut kept = Kept::hub([silent(), silent()]);
    let ask = |kept: &mut Kept, relay| kept.asks(relay);
    assert!(ask(&mut kept, 7));
    assert!(ask(&mut kept, 8));
    let gone = [7, 8].map(|relay| Event::Resolved {
        relay,
        answer: Err(Unresolved::Gone),
    });
    assert_eq!(kept.crash(), gone);
    assert!(kept.pass(seconds(1)).is_empty());
    kept.load();
    assert!(ask(&mut kept, 7));
    kept.plugin.host().unwrap().release(8);
    let handle = |nth: usize, line: usize| {
        let heard = kept.nth(nth).borrow().heard[line].clone();
        let message: Value = serde_json::from_str(&heard).unwrap();
        message["params"]["relay"].as_str().unwrap().to_owned()
    };
    assert_eq!(kept.nth(1).borrow().heard.len(), 3);
    assert_ne!(handle(1, 2), handle(0, 2));
    assert_ne!(handle(1, 2), handle(0, 3));
    kept.last().borrow_mut().offer(&json!([]));
    assert!(matches!(
        kept.turn()[..],
        [Event::Resolved {
            relay: 7,
            answer: Ok(_)
        }]
    ));
}

/// A surface reaches the running process through its plugin and can ask
/// it, but not end it: only the plugin stops or kills its process, so it
/// always knows how the process stands.
#[test]
fn the_process_is_ended_only_through_its_plugin() {
    let mut kept = Kept::start(Kept::home(EVERYTHING), []);
    assert_eq!(kept.plugin.host().unwrap().state(), &State::Greeting);
    kept.load();
    let loaded = State::Loaded(Report::Starting);
    assert_eq!(kept.plugin.host().unwrap().state(), &loaded);
    kept.plugin.kill();
    assert!(kept.plugin.host().is_none());
    assert_eq!(kept.standing(), Standing::Stopped);
    assert!(kept.last().borrow().killed);
}

/// A plugin that is dropped kills the process it has, with what that
/// started, and one whose process has ended kills nothing twice.
#[test]
fn a_dropped_plugin_kills_its_process_once() {
    let kept = Kept::loaded(EVERYTHING, [StandIn::exact().with_child()]);
    let process = kept.last();
    assert!(!process.borrow().killed);
    drop(kept);
    assert!(process.borrow().killed);
    assert!(!process.borrow().child);
    assert_eq!(process.borrow().heard.len(), 2);

    let mut kept = Kept::loaded(EVERYTHING, []);
    kept.crash();
    let process = kept.last();
    assert_eq!(kept.standing(), CRASHED);
    drop(kept);
    assert!(process.borrow().killed);
}

/// A clock that steps back between a good start and the crash after it
/// reads as no time up at all: the plugin is restarted after the delay
/// that was due.
#[test]
fn a_clock_that_steps_back_reads_as_no_time_up() {
    let mut kept = Kept::loaded(EVERYTHING, []);
    kept.now -= seconds(3_600);
    kept.crash();
    restarts_after(&mut kept, seconds(1), Crash::Exited);
    kept.now -= MILLISECOND;
    kept.crash();
    restarts_after(&mut kept, seconds(2), Crash::Exited);
}

/// WIRE-13: the cap on standard error is the plugin's, not each
/// process's. A plugin that crashes and is restarted goes on with what
/// its last process left of the cap, and has all of it again only once a
/// process of its has stayed up 60 seconds after its good start.
#[test]
fn wire_13_the_cap_on_standard_error_holds_across_restarts() {
    let line = [b"a".repeat(255), b"\n".to_vec()].concat();
    let all = MOST_DIAGNOSTICS / 255;
    let complain = |kept: &mut Kept, lines: usize| {
        kept.last().borrow_mut().complain(&line.repeat(lines));
    };
    let mut kept = Kept::loaded(EVERYTHING, []);
    complain(&mut kept, 100);
    assert_eq!(kept.crash().len(), 100);
    kept.pass(seconds(1));
    kept.load();

    complain(&mut kept, all);
    assert_eq!(kept.turn().len(), all - 100);
    kept.pass(STEADY_AFTER - MILLISECOND);
    assert!(kept.crash().is_empty());
    kept.pass(seconds(2));
    kept.load();

    complain(&mut kept, 1);
    assert!(kept.turn().is_empty());
    kept.pass(STEADY_AFTER);
    complain(&mut kept, 1);
    assert!(kept.crash().is_empty());
    kept.pass(seconds(1));
    kept.load();

    complain(&mut kept, all + 1);
    assert_eq!(kept.turn().len(), all);
}

/// The process is started from the path the check examined: where a
/// link at the plugin's name leads, not the name.
#[test]
fn the_process_is_started_from_the_path_that_was_checked() {
    let installed = Kept::home(EVERYTHING);
    let named = installed.places.files(&name("foo"));
    let target = installed.version().join("target");
    fs::write(&target, "never run").unwrap();
    installed.facts.link(&named.executable, &target);
    let kept = Kept::start(installed, []);
    let examined = climon2_plugin_host::Files {
        executable: target,
        metadata: named.metadata,
    };
    assert_eq!(kept.files(), [examined]);
}

/// #2401: a plugin tells its owner when it next needs a turn. One with a
/// process is looked at every 10 milliseconds, a stopping one included;
/// one that waits for its restart needs none until that moment, and one
/// that is over none at all. An owner that turns then keeps each bound.
#[test]
fn a_plugin_says_when_it_next_needs_a_turn() {
    let next = |kept: &Kept| kept.plugin.next_turn(kept.now);
    let soon = |kept: &Kept| Some(kept.now + TURN_EVERY);
    assert_eq!(TURN_EVERY, Duration::from_millis(10));
    let ignores = || StandIn::exact().stop(Stop::Ignores);
    let mut kept = Kept::start(Kept::home(EVERYTHING), [StandIn::exact(), ignores()]);
    assert_eq!(next(&kept), soon(&kept));
    kept.load();
    assert_eq!(next(&kept), soon(&kept));

    kept.crash();
    let restart = kept.now + FIRST_DELAY;
    assert_eq!(next(&kept), Some(restart));
    kept.pass(FIRST_DELAY - MILLISECOND);
    assert_eq!((next(&kept), kept.starts()), (Some(restart), 1));
    kept.pass(MILLISECOND);
    assert_eq!((next(&kept), kept.starts()), (soon(&kept), 2));

    kept.plugin.stop(kept.now);
    kept.pass(STOP_WITHIN - MILLISECOND);
    assert_eq!(next(&kept), soon(&kept));
    kept.pass(MILLISECOND);
    assert_eq!(next(&kept), None);

    let missing = Kept::start(crate::support::Installed::new(), []);
    assert_eq!(next(&missing), None, "not loaded");
}
