//! REV-08-W at the Pair layer on Windows (#551; spec #488): a packaged relay,
//! linked to a packaged hub monitor, sees the second-release fixture made
//! the current version and restarts into it in the same console. Windows
//! cannot replace a running process, so the relay starts the new version's
//! relay with its original arguments, hands it the listening socket and the
//! home's lock, and waits for it, passing its status through: the port
//! never closes, the hub monitor links again without a PIN, and no second
//! relay can start in the home. A live invitation holds the restart back,
//! a hold survives it, and a new version that fails to start shows its
//! error with nothing to fall back to. Expectations are the Unix suite's
//! (`climon2-e2e`'s `upgrade`), with the Windows form's hand-over.
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::{HostModel, HostSettings, JobShape, Options, Terminal};
use std::fs;
use support::{
    VERSION,
    hub::{Hub, lists},
    pair::{RELAYED, RelayHome, host_name, links_file, logged, outside},
    processes, relay_note,
    release::{SECOND, install_second_release, make_current},
    still::StillLinks,
    wait,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
/// The relay's status bar once its hub monitor has linked again.
const RELINKED: &str = " Linked with ";
/// The relay's key bar while it is on hold.
const HELD: &str = " p Pair  a Accept links  f Forget  s Stop";

/// What the relay leaves on the console as it restarts.
fn restarting_line() -> String {
    format!("climon2: relay restarting into climon2 {SECOND} for an upgrade")
}

/// Waits until `done` holds, saying `what` if it never does.
fn wait_until(what: &str, done: impl Fn() -> bool) {
    let reached = climon2_test_term::give_up::poll_for(|| (done()).then_some(()));
    assert!(reached.is_some(), "{what}");
}

/// A relay of the release under test with the second-release fixture
/// installed beside it, paired with a hub as `yak`, whose monitor lists its
/// session.
fn linked_relay() -> Option<(RelayHome, Hub, Terminal)> {
    let mut relay = RelayHome::start(MODEL)?;
    install_second_release(&relay.package);
    let hub = Hub::new(serde_json::json!({})).unwrap();
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
    hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
    let mut monitor = hub.monitor(MODEL);
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(RELINKED);
    Some((relay, hub, monitor))
}

/// The relays running from `version`'s folder of `relay`'s product.
fn relays_of(relay: &RelayHome, version: &str) -> Vec<u32> {
    processes::named(&relay.package.folder.join(version), "climon2-relay.exe")
}

/// Waits until a relay of the second-release fixture runs, started by the
/// old relay, which still waits; then until the console's status bar
/// starts with `state`. The new relay holds the home's lock: its note names
/// it.
fn restarted(relay: &mut RelayHome, state: &str) {
    wait_until("the relay restarts into the new version", || {
        relays_of(relay, SECOND).len() == 1
    });
    assert_eq!(relays_of(relay, VERSION).len(), 1, "the old relay waits");
    let [new] = relays_of(relay, SECOND)[..] else {
        unreachable!()
    };
    wait_until("the new relay notes its lock", || relay.pid() == new);
    relay.wait_for_screen(|screen| {
        screen
            .lines()
            .next()
            .is_some_and(|bar| bar.starts_with(state))
    });
}

/// REV-08-W (X15-18, RT14, LOG-03, M15): with a hub monitor linked, making
/// a new version current restarts the relay into it at once. The link
/// closes as "restarting for an upgrade", the new version's relay runs with
/// the original arguments in the same console, handed the port: the hub
/// monitor links again without a PIN, its rows and the relay's session as
/// they were. A `c2 relay` started meanwhile fails, naming the running
/// relay. Stopped from its menu, the new relay ends with 0, and so does the
/// old one, which passes its status through.
#[test]
fn rev_08_w_the_relay_restarts_into_the_new_version_and_relinks_without_a_pin() {
    outside(|| {
        let Some((mut relay, hub, mut monitor)) = linked_relay() else {
            return;
        };
        let address = relay.listen();
        let paired = links_file(&hub.home, "relays.json").unwrap();

        make_current(&relay.package, SECOND);
        restarted(&mut relay, RELINKED);
        lists(&mut monitor, &[&["yak", RELAYED]]);
        assert_eq!(
            relay_note(&relay.home).1,
            address.to_string(),
            "the same port"
        );
        let linked =
            |file: &serde_json::Value| file["relays"][0]["last_linked_at"].as_u64().unwrap();
        let kept = |mut file: serde_json::Value| {
            file["relays"][0]["last_linked_at"] = serde_json::Value::Null;
            file["relays"].clone()
        };
        let relinked = links_file(&hub.home, "relays.json").unwrap();
        assert!(linked(&relinked) >= linked(&paired));
        assert_eq!(kept(relinked), kept(paired.clone()));

        let second = second_relay(&relay);
        assert!(
            second.contains("a relay is already running in this climon2 home"),
            "{second}"
        );

        hub.leave(monitor);
        let log = logged(&relay.home, "relay-");
        let restarts: Vec<_> = log
            .lines()
            .filter(|line| line.contains("relay restarting for an upgrade into="))
            .collect();
        assert_eq!(restarts.len(), 1, "{log}");
        assert!(restarts[0].ends_with(&format!("into={SECOND}")), "{log}");
        assert!(
            log.lines().any(|line| line.contains("link to ")
                && line.ends_with("ended: relay restarting for an upgrade\"")),
            "{log}"
        );
        assert_eq!(log.matches("relay started").count(), 2, "{log}");
        let hub_log = logged(&hub.home, "monitor-");
        assert!(
            hub_log.contains("why=\"relay restarting for an upgrade\""),
            "{hub_log}"
        );

        relay.press_stop();
        relay.exited(0);
        assert!(
            relay.screen().contains(&restarting_line()),
            "{}",
            relay.screen()
        );
        assert!(relays_of(&relay, VERSION).is_empty(), "the old relay ended");
        relay.finish();
    });
}

/// `c2 relay` started in `relay`'s home while it runs: what it says.
fn second_relay(relay: &RelayHome) -> String {
    let shell = relay.shell("SECOND");
    let settings = HostSettings {
        model: MODEL,
        job: JobShape::None,
    };
    let mut terminal =
        Terminal::spawn_hosted(shell, 24, 120, Options::default(), settings).unwrap();
    wait(&mut terminal, &relay.home, "SECOND> ");
    support::enter(
        &mut terminal,
        "c2 relay --listen 127.0.0.1:0; \"SECOND-STATUS=$LASTEXITCODE\"",
    );
    wait(&mut terminal, &relay.home, "SECOND-STATUS=125");
    terminal.screen()
}

/// REV-08-W (X17, RT9): with an invitation live the relay waits, still
/// linked and still the old version, and says what it will restart into;
/// once the invitation is used up it restarts, and the hub monitor links
/// again without a PIN.
#[test]
fn rev_08_w_a_live_invitation_holds_the_restart_until_it_ends() {
    outside(|| {
        let Some((mut relay, hub, mut monitor)) = linked_relay() else {
            return;
        };
        let pin = relay.mint();
        make_current(&relay.package, SECOND);
        relay.wait_for(&format!(
            " Restarting into climon2 {SECOND} once the invitation ends"
        ));
        let still_waits = |relay: &RelayHome| {
            assert!(relays_of(relay, SECOND).is_empty(), "restarted early");
            assert!(relay.screen().contains(RELINKED));
        };
        still_waits(&relay);

        let stranger = Hub::new(serde_json::json!({})).unwrap();
        let mut digits: Vec<u8> = pin.bytes().filter(u8::is_ascii_digit).collect();
        let last = digits.last_mut().unwrap();
        *last = b'0' + (*last - b'0' + 1) % 10;
        let wrong = format!("{}\n", String::from_utf8(digits).unwrap());
        for attempt in 1..=3 {
            let refused = stranger.c2(&["monitor", "pair", &relay.listen().to_string()], &wrong);
            assert_ne!(refused.status.code(), Some(0), "{refused:?}");
            // Each refusal before the third, the old relay's answer while
            // the invitation is still live, finds it still waiting.
            if attempt < 3 {
                still_waits(&relay);
            }
        }
        restarted(&mut relay, RELINKED);
        lists(&mut monitor, &[&["yak", RELAYED]]);

        hub.leave(monitor);
        relay.stop();
    });
}

/// REV-08-W (RT14, U9): a hold survives the upgrade restart. The relay that
/// was cut and held restarts into the new version still on hold, its hold
/// still recorded: its hub monitor, dialling again, is refused as on hold.
/// Once its user accepts links the hub monitor links again without a PIN.
#[test]
fn rev_08_w_a_hold_survives_the_restart() {
    outside(|| {
        let Some((mut relay, hub, monitor)) = linked_relay() else {
            return;
        };
        relay.press("c");
        relay.wait_for(" On hold");
        wait_until("the hub monitor hears the cut", || {
            logged(&hub.home, "monitor-").contains("why=\"cut\"")
        });

        make_current(&relay.package, SECOND);
        restarted(&mut relay, " On hold");
        relay.wait_for(HELD);
        let remembered = links_file(&relay.home, "hub-monitors.json").unwrap();
        assert_eq!(remembered["hold"], true);
        hub.leave(monitor);
        let monitor = hub.monitor(MODEL);
        wait_until("the restarted relay refuses as on hold", || {
            logged(&hub.home, "monitor-").contains("why=\"on hold\"")
        });

        relay.press("a");
        relay.wait_for(" accepting links");
        hub.leave(monitor);
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &[&["yak", RELAYED]]);
        relay.wait_for(RELINKED);
        hub.leave(monitor);
        relay.stop();
    });
}

/// REV-08-W (X19): a new version that fails to start, here because it
/// refuses the configuration the old one had already read, shows its error
/// in the relay's console, and the old relay ends with its status: nothing
/// falls back to the old version.
#[test]
fn rev_08_w_a_new_version_that_fails_to_start_shows_its_error_and_nothing_falls_back() {
    outside(|| {
        let Some((mut relay, hub, monitor)) = linked_relay() else {
            return;
        };
        let config = relay.home.home().join("config.toml");
        fs::write(&config, "relay = []").unwrap();

        make_current(&relay.package, SECOND);
        relay.exited(125);
        let screen = relay.screen();
        assert!(screen.contains(&restarting_line()), "{screen}");
        assert!(
            screen.contains("climon2: error: config.toml is invalid: "),
            "{screen}"
        );
        assert!(relays_of(&relay, VERSION).is_empty(), "nothing fell back");

        fs::remove_file(&config).unwrap();
        hub.leave(monitor);
        relay.finish();
    });
}

/// Sends a console event when this binary runs as the interrupter.
#[test]
fn climon2_interrupter() {
    support::pair::interrupter();
}

/// REV-08-W and lifecycle.md's waiting parents (#551): once the relay has
/// restarted, the old one waits through the console's events. A Ctrl+C or
/// Ctrl+Break is the new relay's, which stops with 130 and closes its link
/// as stopping; the old relay then ends with that status too, passing it
/// through, and leaves nothing running.
#[test]
fn rev_08_w_a_console_event_stops_the_new_relay_and_the_old_one_passes_it_through() {
    outside(|| {
        use windows_sys::Win32::System::Console::CTRL_BREAK_EVENT;
        let Some((mut relay, hub, monitor)) = linked_relay() else {
            return;
        };
        make_current(&relay.package, SECOND);
        restarted(&mut relay, RELINKED);
        relay.interrupt(CTRL_BREAK_EVENT);
        support::pair::says(&relay.home, "relay", "relay stopped status=130 ", 1);
        support::pair::says(&hub.home, "monitor", "why=\"relay stopping\"", 1);
        wait_until("both relays end", || {
            relays_of(&relay, VERSION).is_empty() && relays_of(&relay, SECOND).is_empty()
        });
        hub.leave(monitor);
        relay.finish();
    });
}

/// REV-08-W and lifecycle.md's waiting parents (#551): closing the console
/// once the relay has restarted stops the new relay with 129, which sends
/// its link's Close first; the old relay waits at most three seconds for it
/// and ends too.
#[test]
fn rev_08_w_closing_the_console_ends_both_relays() {
    outside(|| {
        let Some((mut relay, hub, monitor)) = linked_relay() else {
            return;
        };
        make_current(&relay.package, SECOND);
        restarted(&mut relay, RELINKED);
        relay.close();
        support::pair::says(&relay.home, "relay", "relay stopped status=129 ", 1);
        support::pair::says(&hub.home, "monitor", "why=\"relay stopping\"", 1);
        wait_until("both relays end", || {
            relays_of(&relay, VERSION).is_empty() && relays_of(&relay, SECOND).is_empty()
        });
        hub.leave(monitor);
        relay.finish();
    });
}

/// LOSS-02's upgrade restart of a relay whose hub monitor shows a session
/// with a local attachment (ADR 0019, #1312). The hub monitor took the
/// session from its attachment, and controls it at the restart: the relay
/// yields it before it leaves it, and the attachment has it back, at its
/// own size, for as long as the hub monitor has not linked again. The
/// links' clocks stand still, so the hub monitor dials again only when the
/// scenario lets it; then it takes the session it shows once more.
#[test]
fn loss_02_the_upgrade_restart_hands_the_session_shown_back_to_its_attachment() {
    outside(|| {
        use support::remote::*;
        let archive = climon2_link_peers::stand_in::archive();
        let still = StillLinks::new(archive);
        let Some(mut relay) = still.relay(MODEL) else {
            return;
        };
        install_second_release(&relay.package);
        let hub = Hub::new(serde_json::json!({})).unwrap();
        let pin = relay.mint();
        hub.pair(&relay.listen().to_string(), &pin);
        hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
        let mut monitor = hub.monitor_with(MODEL, &still.monitor());
        lists(&mut monitor, &[&["yak", RELAYED]]);
        relay.wait_for(RELINKED);
        let alpha = watched(&relay, "Alpha");
        let mut attached = attach(&relay, &alpha);
        shows(&mut attached, "SIZE 24 80");
        monitor.send("\x1dg").unwrap();
        lists(&mut monitor, &[&["yak", "Alpha"], &["yak", RELAYED]]);
        support::hub::escape(&mut monitor);
        enter(&mut monitor, "Alpha");
        shows(&mut monitor, &support::hub::hub_size());
        shows(&mut attached, VIEWED_ELSEWHERE);

        make_current(&relay.package, SECOND);
        // A release archive reads no clock, so its hub monitor links again
        // by itself, and what the gap shows may be gone before it is
        // looked at.
        restarted(&mut relay, [" Listening", RELINKED][usize::from(archive)]);
        if !archive {
            shows(&mut attached, "SIZE 24 80");
        }
        let yielded = "session yielded as its link ended";
        assert_eq!(support::pair::times(&relay.home, "relay-", yielded), 1);

        still.redial(&hub, 1);
        relay.wait_for(RELINKED);
        shows(&mut attached, VIEWED_ELSEWHERE);
        shows(&mut monitor, &support::hub::hub_size());

        hub.leave(monitor);
        shows(&mut attached, "SIZE 24 80");
        drop(attached);
        relay.stop();
    });
}

/// LOSS-02's upgrade restart (L1-3), with AUTH-04's "restarting for an
/// upgrade": the restart leaves every session the hub monitor held. A
/// session with a local attachment goes back to it, and an ordinary session
/// with nobody else runs on detached.
#[test]
fn loss_02_the_upgrade_restart_leaves_each_session_to_its_succession() {
    outside(|| {
        use support::remote::*;
        let Some((mut relay, hub, mut monitor)) = linked_relay() else {
            return;
        };
        let alpha = watched(&relay, "Alpha");
        let gamma = ordinary(&relay, "Gamma");
        let mut attached = attach(&relay, &alpha);
        shows(&mut attached, "SIZE 24 80");
        monitor.send("\x1dg").unwrap();
        lists(
            &mut monitor,
            &[&["yak", "Alpha"], &["yak", "Gamma"], &["yak", RELAYED]],
        );
        support::hub::escape(&mut monitor);
        // The hub monitor controls only the session it shows (ADR 0019,
        // #1312): it takes Alpha from its attachment, then yields it as it
        // comes to show Gamma, which hands Alpha back, so at the restart
        // it controls Gamma.
        enter(&mut monitor, "Alpha");
        shows(&mut monitor, &support::hub::hub_size());
        shows(&mut attached, VIEWED_ELSEWHERE);
        enter(&mut monitor, "Gamma");
        shows(&mut monitor, &support::hub::hub_size());
        shows(&mut attached, "SIZE 24 80");

        make_current(&relay.package, SECOND);
        restarted(&mut relay, RELINKED);
        shows(&mut attached, "SIZE 24 80");
        let listed = listed(&relay);
        assert!(
            listed.contains(&alpha) && listed.contains(&gamma),
            "{listed:?}"
        );
        let hub_log = logged(&hub.home, "monitor-");
        assert!(
            hub_log.contains("why=\"relay restarting for an upgrade\""),
            "{hub_log}"
        );

        hub.leave(monitor);
        drop(attached);
        relay.stop();
    });
}
