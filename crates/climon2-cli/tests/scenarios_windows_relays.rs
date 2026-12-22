//! Windows's platform scenarios of the relay and the hub monitor (#1588,
//! #1661), split from `scenarios_windows.rs` by topic: whole-product
//! scenarios that only Windows has, each cut down to the chain of shipped
//! programs, or the fact of Windows itself, that no climon2 source decides.
//! They run against the final archive when `CLIMON2_E2E_ARCHIVE` names it,
//! at release and when a change affects Windows.
//!
//! The rows of #1588's table this file holds, by scenario:
//!
//! - A closed console (`RLY-02-W`): the relay's console closing stops it
//!   with 129, and it closes a hub monitor's link as stopping before
//!   Windows ends it. The client's half, `WIN-01`, is in
//!   `scenarios_windows.rs`.
//! - Windows refusing to move a running release's folder (`REV-06-W`).
//! - The waiting old relay (`REV-08-W`): a relay restarted into a new
//!   version waits for it through the console's events and its closing.
//! - One hub monitor scenario showing a real session's content through a
//!   pseudoconsole (`WIN-14`, which walks `STR-01`'s chain).
//!
//! They run beside the old tests they were cut from (`relay_windows.rs`,
//! `revisions_windows.rs`, `upgrade_windows.rs`, `streams_windows.rs`)
//! until the Windows switch. Every wait is give-up code or a terminal wait
//! that only ends a hung test: no step depends on how fast the machine runs.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`support::pair::outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::{HostModel, Terminal, give_up};
use std::{
    fs,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};
use support::{
    Home, Package, VERSION,
    hub::{Hub, hub_size, lists},
    noted_relay,
    pair::{RELAYED, RelayHome, host_name, logged, outside},
    processes,
    release::{SECOND, install_second_release, make_current},
    remote::watched,
    wait,
};
use windows_sys::Win32::System::Console::{
    AttachConsole, CTRL_BREAK_EVENT, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
/// The relay's status bar once a hub monitor has linked.
const LINKED: &str = " Linked with ";
/// Set in the copy of this test binary that sends the console of the
/// process it names a console event, `<pid> <event>`: the variable
/// `RelayHome::interrupt` sets.
const INTERRUPTER: &str = "CLIMON2_TEST_INTERRUPT_CONSOLE_OF";

/// Waits until `home`'s `role` logs say `text`.
fn logs_say(home: &Home, role: &str, text: &str) {
    give_up::wait_for(&format!("{role} logs saying {text:?}"), || {
        logged(home, role).contains(text).then_some(())
    });
}

/// A relay of the release under test, paired with a hub that knows it as
/// `yak`, whose monitor lists its session, once the relay shows the link;
/// `None` where `pwsh` is missing locally.
fn linked_relay() -> Option<(RelayHome, Hub, Terminal)> {
    let mut relay = RelayHome::start(MODEL)?;
    let hub = Hub::new(serde_json::json!({}))?;
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
    hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
    let mut monitor = hub.monitor(MODEL);
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(LINKED);
    Some((relay, hub, monitor))
}

/// `RLY-02-W`, a closed console: closing the relay's console while a hub
/// monitor is linked stops the relay with 129, the close event's status;
/// its handler never returns, so the relay sends the link's Close, as
/// stopping, before Windows ends it.
#[test]
fn rly_02_w_closing_the_relays_console_stops_it_with_129_and_closes_the_link_as_stopping() {
    outside(|| {
        let Some((mut relay, hub, monitor)) = linked_relay() else {
            return;
        };
        relay.close();
        logs_say(
            &relay.home,
            "relay",
            "relay stopped status=129 cause=\"signal 1\"",
        );
        logs_say(&hub.home, "monitor", "why=\"relay stopping\"");
        hub.leave(monitor);
    });
}

/// `REV-06-W`: Windows refuses, with error 32, to move a release's version
/// folder while a session of that release runs, as its daemon runs from
/// the folder; once the session has ended, the folder moves. The session
/// is the second-release fixture's, installed beside the release under
/// test, started by that release's own CLI.
#[test]
fn rev_06_w_windows_refuses_to_move_a_running_releases_folder() {
    outside(|| {
        let (package, home) = (Package::new(), Home::new());
        install_second_release(&package);
        let folder = package.folder.join(SECOND);
        let second = |arguments: &[&str]| {
            let mut command = Command::new(folder.join("climon2-cli.exe"));
            let output = climon2_test_term::process_outside_any_session(&mut command)
                .args(arguments)
                .env("CLIMON2_HOME", home.home())
                .env("LOCALAPPDATA", home.local())
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}\n{}", home.logs());
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        // A kept session of `cmd`, which waits for input that never comes.
        let id = second(&["exec", "--detached", "--", "cmd", "/d"]);
        let moved = package.folder.join("moved");

        let refused = fs::rename(&folder, &moved);
        assert_eq!(
            refused.map_err(|error| error.raw_os_error()),
            Err(Some(32)),
            "a running release's folder was moved"
        );

        second(&["kill", &id]);
        give_up::wait_for("the ended release's folder to move", || {
            fs::rename(&folder, &moved).is_ok().then_some(())
        });
    });
}

/// The relays running from `version`'s folder of `relay`'s product.
fn relays_of(relay: &RelayHome, version: &str) -> Vec<u32> {
    processes::named(&relay.package.folder.join(version), "climon2-relay.exe")
}

/// A relay of the release under test restarted into the second-release
/// fixture, made the current version: the new version's relay runs, holds
/// the home's lock and shows its listening screen in the same console,
/// while the old one waits for it. `None` where `pwsh` is missing locally.
fn restarted_relay() -> Option<RelayHome> {
    let mut relay = RelayHome::start(MODEL)?;
    install_second_release(&relay.package);
    make_current(&relay.package, SECOND);
    let new = give_up::wait_for("the relay to restart into the new version", || {
        let [new] = relays_of(&relay, SECOND)[..] else {
            return None;
        };
        Some(new)
    });
    assert_eq!(relays_of(&relay, VERSION).len(), 1, "the old relay waits");
    give_up::wait_for("the new relay to note its lock", || {
        (relay.pid() == new).then_some(())
    });
    relay.wait_for_screen(|screen| {
        screen
            .lines()
            .next()
            .is_some_and(|bar| bar.starts_with(" Listening"))
    });
    Some(relay)
}

/// #1867: a relay's note read while the relay rewrites it, when it is empty
/// or only begun, is read again until it is whole.
#[test]
fn a_relays_note_is_read_again_until_it_is_whole() {
    let mut reads = ["", "pid 12", "pid 1234, listening on 127.0.0.1:7"].into_iter();
    let noted = noted_relay(|| reads.next().expect("a whole note ends the wait").to_owned());
    assert_eq!(noted, (1234, "127.0.0.1:7".to_owned()));
}

/// Waits until no relay of either version runs.
fn both_relays_end(relay: &RelayHome) {
    give_up::wait_for("both relays to end", || {
        let none = relays_of(relay, VERSION).is_empty() && relays_of(relay, SECOND).is_empty();
        none.then_some(())
    });
}

/// `REV-08-W`, the waiting old relay (lifecycle.md, "waiting parents"):
/// once the relay has restarted, the old one waits through the console's
/// events. A Ctrl+Break is the new relay's, which stops with 130; the old
/// relay then ends too, and nothing is left running.
#[test]
fn rev_08_w_a_console_event_stops_the_new_relay_and_the_old_one_ends_with_it() {
    outside(|| {
        let Some(relay) = restarted_relay() else {
            return;
        };
        relay.interrupt(CTRL_BREAK_EVENT);
        logs_say(&relay.home, "relay", "relay stopped status=130 ");
        both_relays_end(&relay);
    });
}

/// `REV-08-W`, the waiting old relay: closing the console once the relay
/// has restarted stops the new relay with 129; the old relay waits at most
/// three seconds for it and ends too.
#[test]
fn rev_08_w_closing_the_console_ends_both_relays() {
    outside(|| {
        let Some(mut relay) = restarted_relay() else {
            return;
        };
        relay.close();
        logs_say(&relay.home, "relay", "relay stopped status=129 ");
        both_relays_end(&relay);
    });
}

/// Set once the console event [`climon2_interrupter`] sends reaches it too.
static HEARD: AtomicBool = AtomicBool::new(false);

/// In the copy `RelayHome::interrupt` starts: joins the console of the
/// process [`INTERRUPTER`] names, ignoring its events itself, and sends
/// every process on it the event, as a program on that console may; then
/// waits until the event has reached this process too, on a thread of its
/// own, so it never ends while that thread runs. A host may have no key for
/// Ctrl+Break, so the event is sent rather than typed. Elsewhere it does
/// nothing.
#[test]
fn climon2_interrupter() {
    let Some(asked) = std::env::var_os(INTERRUPTER) else {
        return;
    };
    let asked = asked.into_string().unwrap();
    let (pid, event) = asked.split_once(' ').unwrap();
    let (pid, event): (u32, u32) = (pid.parse().unwrap(), event.parse().unwrap());
    // SAFETY: console calls with no pointers: this process leaves its own
    // console, joins the relay's and handles the event it sends.
    unsafe {
        FreeConsole();
        assert_ne!(AttachConsole(pid), 0, "attach to {pid}");
        SetConsoleCtrlHandler(Some(heard), 1);
        assert_ne!(GenerateConsoleCtrlEvent(event, 0), 0);
    }
    give_up::wait_for("the event to reach the interrupter too", || {
        HEARD.load(Ordering::SeqCst).then_some(())
    });
}

/// Handles every console event by noting it and ignoring it.
unsafe extern "system" fn heard(_event: u32) -> i32 {
    HEARD.store(true, Ordering::SeqCst);
    1
}

/// Opens the large sessions drawer, searches for `text` and selects its one
/// row once it is Running and highlighted: Enter acquires only a row whose
/// client is connected, and a frame can be read before its last column is
/// painted.
fn select(monitor: &mut Terminal, text: &str) {
    support::drawer::open(monitor);
    monitor.send(text).unwrap();
    lists(monitor, &[&["Running", text]]);
    monitor.send("\x1b[B").unwrap();
    give_up::wait_for(&format!("{text} highlighted"), || {
        highlighted(monitor, text).then_some(())
    });
    monitor.send("\r").unwrap();
}

/// Whether the open large drawer's row naming `text` is highlighted: it is
/// reversed in the list's last column, which no status label reaches.
fn highlighted(monitor: &Terminal, text: &str) -> bool {
    let Some(large) = climon2_test_term::drawer::open(monitor) else {
        return false;
    };
    let texts = climon2_test_term::drawer::highlighted_texts(monitor, &large);
    texts.iter().any(|row| row.contains(text))
}

/// Waits until the `watched` session `title` on `relay`'s machine has
/// received exactly `expected`.
fn received(relay: &RelayHome, title: &str, expected: &str) {
    let path = relay.work().join(format!("{title}.got"));
    give_up::wait_for(&format!("{title} to receive {expected:?}"), || {
        (fs::read_to_string(&path).unwrap_or_default() == expected).then_some(())
    });
}

/// `WIN-14`, one hub monitor scenario showing a real session's content
/// through a pseudoconsole, walking `STR-01`'s chain: a packaged hub monitor opens a real
/// session on a packaged relay's machine. The session's pseudoconsole
/// draws its size at the hub monitor's, which the hub monitor shows; the
/// hub monitor takes control, and what it types reaches the session.
#[test]
fn win_14_a_hub_monitor_shows_and_drives_a_real_session_through_its_pseudoconsole() {
    outside(|| {
        let Some((relay, hub, mut monitor)) = linked_relay() else {
            return;
        };
        watched(&relay, "Alpha");
        lists(
            &mut monitor,
            &[&["Running", "yak", "Alpha"], &["yak", RELAYED]],
        );
        select(&mut monitor, "Alpha");
        wait(&mut monitor, &hub.home, &hub_size());
        wait(&mut monitor, &hub.home, "Controlling");
        monitor.send("typed here").unwrap();
        received(&relay, "Alpha", "typed here");
        hub.leave(monitor);
    });
}
