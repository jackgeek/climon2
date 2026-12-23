//! #509 (spec #488): the Pair layer of REV-08, and LOSS-02's upgrade
//! restart (#1626). A packaged relay, linked to
//! a packaged hub monitor, sees the second-release fixture installed as the
//! current version and restarts into it in the same terminal, with its
//! original arguments and on the same port; the hub monitor links again
//! without a PIN. A live invitation holds the restart back until it ends,
//! and a new version that fails to start shows its error with nothing to
//! fall back to. Expectations come from the relay's shape and lifetime
//! resolution (#194, items 15-19) and the relay's interface resolution
//! (#408, item 9).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_fixtures::second_release::VERSION as SECOND;
use climon2_test_term::{Terminal, give_up};
use std::fs;
use support::{
    Package,
    forker::Forker,
    library::{VERSION, install_second_release},
    pair::{
        RelayHome, StillLinks, hub_monitor, hub_monitor_in, hub_size, leave, links_file, lists,
        pair, pair_piped, rename, runs,
    },
    remote::{self, RELAYED, VIEWED_ELSEWHERE, enter, listed, logged, ordinary, shows, watched},
};

/// What the relay leaves on the shell's screen as it restarts.
fn restarting_line() -> String {
    format!("climon2: relay restarting into climon2 {SECOND} for an upgrade")
}

/// The command line of a relay of `version` started as the Pair layer
/// starts one.
fn relay_of(version: &str) -> String {
    format!("/{version}/climon2-relay --listen 127.0.0.1:0")
}

/// Waits until `done` holds, saying `what` if it never does.
fn wait_until(what: &str, done: impl Fn() -> bool) {
    give_up::wait_for(what, || done().then_some(()));
}

/// A relay of the release under test, paired with `hub` as `yak`, with
/// the hub monitor's sessions drawer listing its session.
fn linked_relay(hub: &Package) -> (RelayHome, Terminal) {
    let mut relay = RelayHome::start_private();
    pair(hub, &mut relay);
    rename(hub, &["yak"]);
    assert!(relay.command_line().ends_with(&relay_of(VERSION)));
    let mut monitor = hub_monitor(hub);
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(" Linked with ");
    (relay, monitor)
}

/// Waits until the relay's process, the one that was running, runs the
/// second-release fixture's relay with its original arguments, then until
/// its status bar starts with `state`.
fn restarted(relay: &mut RelayHome, pid: i32, state: &str) {
    wait_until("the relay restarts into the new version", || {
        runs(pid, &relay_of(SECOND))
    });
    assert_eq!(relay.pid(), pid, "the same process, in the same terminal");
    relay.wait_for_screen(|screen| {
        screen
            .lines()
            .next()
            .is_some_and(|bar| bar.starts_with(state))
    });
}

/// The relay's status bar once its hub monitor has linked again, on the
/// address the hub monitor remembers: the port it kept.
const RELINKED: &str = " Linked with ";

/// REV-08 (X15-18, RT14, LOG-03): with a hub monitor linked, installing a
/// new current version restarts the relay into it at once. The link closes
/// as "restarting for an upgrade", the relay's process runs the new
/// version's relay with its original arguments, in the same terminal, and
/// keeps its port; the hub monitor links again without a PIN, its rows and
/// the relay's session as they were. The relay logs the restart and the new
/// version's start, and leaves on the shell's screen the version it
/// restarted into.
#[test]
fn rev_08_the_relay_restarts_into_the_new_version_and_relinks_without_a_pin() {
    let hub = Package::new();
    let (mut relay, mut monitor) = linked_relay(&hub);
    let pid = relay.pid();
    let paired = links_file(&hub, "relays.json").unwrap();

    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(&relay.package);
    restarted(&mut relay, pid, RELINKED);
    forker.stop();
    lists(&mut monitor, &[&["yak", RELAYED]]);
    // The pairing is kept: only when it last linked moves on (#512).
    let linked = |file: &serde_json::Value| file["relays"][0]["last_linked_at"].as_u64().unwrap();
    let kept = |mut file: serde_json::Value| {
        file["relays"][0]["last_linked_at"] = serde_json::Value::Null;
        file["relays"].clone()
    };
    let relinked = links_file(&hub, "relays.json").unwrap();
    assert!(linked(&relinked) >= linked(&paired));
    assert_eq!(kept(relinked), kept(paired.clone()));

    leave(monitor);
    let log = logged(&relay.package, "relay-");
    let restarts = log
        .lines()
        .filter(|line| line.contains("relay restarting for an upgrade into="));
    let restarts: Vec<_> = restarts.collect();
    assert_eq!(restarts.len(), 1, "{log}");
    assert!(restarts[0].ends_with(&format!("into={SECOND}")), "{log}");
    let ended = "link to ";
    assert!(
        log.lines().any(|line| line.contains(ended)
            && line.ends_with("ended: relay restarting for an upgrade\"")),
        "{log}"
    );
    assert_eq!(log.matches("relay started").count(), 2, "{log}");
    let hub_log = logged(&hub, "monitor-");
    assert!(
        hub_log.contains("relay link ended")
            && hub_log.contains("why=\"relay restarting for an upgrade\""),
        "{hub_log}"
    );

    relay.press_stop();
    let (status, screen) = relay.exited();
    assert_eq!(status, 0);
    assert!(screen.contains(&restarting_line()), "{screen}");
    relay.finish();
    hub.assert_clean();
}

/// #1256: a relay raises its soft descriptor limit to what its limits need,
/// and the relay it restarts into for an upgrade starts from the limit the
/// first one's shell gave it, which it reads and raises afresh. So the
/// launcher, the CLI and the new relay inherit the user's limit, never the
/// raised one.
#[test]
fn issue1256_an_upgrade_restart_starts_from_the_users_descriptor_limit() {
    let mut relay = RelayHome::start_private_limited(256);
    let pid = relay.pid();
    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(&relay.package);
    restarted(&mut relay, pid, " Listening");
    forker.stop();

    let log = logged(&relay.package, "relay-");
    let raised = "descriptor limit needed=511 from=256 to=511";
    assert_eq!(log.matches(raised).count(), 2, "{log}");
    assert_eq!(log.matches("descriptor limit").count(), 2, "{log}");

    relay.press_stop();
    assert_eq!(relay.exited().0, 0);
    relay.finish();
}

/// LOSS-02 at the Pair layer, the upgrade restart of a relay whose hub
/// monitor shows a session with a local attachment (ADR 0019, #1312). The
/// hub monitor took the session from its attachment, and controls it at
/// the restart: the relay yields it before it leaves it, and the attachment
/// has it back, at its own size, for as long as the hub monitor has not
/// linked again. The links' clocks stand still, so the hub monitor dials
/// again only when the scenario lets it; then it takes the session it
/// shows once more.
#[test]
fn loss_02_the_upgrade_restart_hands_the_session_shown_back_to_its_attachment() {
    let hub = Package::new();
    let links = StillLinks::new(&hub);
    let mut relay = RelayHome::start_private_with(&links.relay_hook());
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor_in(&hub, serde_json::json!({}), &links.monitor());
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(RELINKED);
    let pid = relay.pid();
    let alpha = watched(&relay.package, "Alpha");
    let mut attach = relay.package.command("c2");
    attach.args(["attach", &alpha]);
    let mut attach = Terminal::spawn(attach, 24, 80).unwrap();
    shows(&mut attach, "SIZE 24 80");
    lists(&mut monitor, &[&["yak", "Alpha"], &["yak", RELAYED]]);
    chosen(&mut monitor, "Alpha");
    shows(&mut monitor, &hub_size());
    shows(&mut attach, VIEWED_ELSEWHERE);

    let mut forker = Forker::start();
    install_second_release(&relay.package);
    // A release archive reads no clock, so its hub monitor links again by
    // itself, and what the gap shows may be gone before it is looked at.
    let gap = [" Listening", RELINKED][usize::from(support::library::archive())];
    restarted(&mut relay, pid, gap);
    forker.stop();
    if !support::library::archive() {
        shows(&mut attach, "SIZE 24 80");
    }
    let yielded = "session yielded as its link ended";
    assert_eq!(support::pair::times(&relay.package, "relay-", yielded), 1);

    links.redial(&hub);
    relay.wait_for(RELINKED);
    shows(&mut attach, VIEWED_ELSEWHERE);
    shows(&mut monitor, &hub_size());

    leave(monitor);
    shows(&mut attach, "SIZE 24 80");
    remote::finish(&relay.package);
    assert_eq!(attach.wait_exit().unwrap(), 0);
    relay.press_stop();
    assert_eq!(relay.exited().0, 0);
    relay.finish();
    hub.assert_clean();
}

/// Chooses the session titled `title` in the hub monitor's large drawer,
/// closing an open drawer first, and waits until the drawer has closed and
/// the top row names it.
fn chosen(terminal: &mut Terminal, title: &str) {
    let open = |screen: &str| support::drawer::large(screen).is_some();
    if open(&terminal.screen()) {
        terminal.send("\x1b\x1b[I").unwrap();
        support::drawer::wait_closed(terminal);
    }
    enter(terminal, title);
    give_up::wait_for(&format!("{title} chosen"), || {
        let screen = terminal.screen();
        let top = screen.lines().next().unwrap_or_default();
        (support::names(top, title) && !open(&screen)).then_some(())
    });
}

/// LOSS-02 and AUTH-04 at the Pair layer, the upgrade restart (L1-3, #1626):
/// the relay restarting into a new version leaves every session it holds
/// for the hub monitor. No session ends: the ordinary session the hub
/// monitor alone had open, and controls at the restart, runs on, and the
/// session it yielded as it came to show that one stays with its local
/// attachment. The hub monitor hears why the link ended, links again without a PIN
/// and lists every session as before.
#[test]
fn loss_02_the_upgrade_restart_leaves_each_session_to_its_succession() {
    let hub = Package::new();
    let (mut relay, mut monitor) = linked_relay(&hub);
    let pid = relay.pid();
    let alpha = watched(&relay.package, "Alpha");
    let gamma = ordinary(&relay.package, "Gamma");
    let mut attach = relay.package.command("c2");
    attach.args(["attach", &alpha]);
    let mut attach = Terminal::spawn(attach, 24, 80).unwrap();
    shows(&mut attach, "SIZE 24 80");
    let all: [&[&str]; 3] = [&["yak", "Alpha"], &["yak", "Gamma"], &["yak", RELAYED]];
    lists(&mut monitor, &all);
    // The hub monitor controls only the session it shows (ADR 0019,
    // #1312): it takes Alpha from its attachment, then yields it as it
    // comes to show Gamma, which hands Alpha back, so at the restart it
    // controls Gamma.
    chosen(&mut monitor, "Alpha");
    shows(&mut monitor, &hub_size());
    shows(&mut attach, VIEWED_ELSEWHERE);
    chosen(&mut monitor, "Gamma");
    shows(&mut monitor, &hub_size());
    shows(&mut attach, "SIZE 24 80");

    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(&relay.package);
    restarted(&mut relay, pid, RELINKED);
    forker.stop();
    shows(&mut attach, "SIZE 24 80");
    let hub_log = logged(&hub, "monitor-");
    assert!(
        hub_log.contains("why=\"relay restarting for an upgrade\""),
        "{hub_log}"
    );
    lists(&mut monitor, &all);
    let listed = listed(&relay.package);
    assert!(
        listed.contains(&alpha) && listed.contains(&gamma),
        "{listed:?}"
    );

    leave(monitor);
    remote::finish(&relay.package);
    assert_eq!(attach.wait_exit().unwrap(), 0);
    relay.press_stop();
    assert_eq!(relay.exited().0, 0);
    relay.finish();
    hub.assert_clean();
}

/// REV-08 (X17, RT9): with an invitation live the relay waits, still
/// linked and still the old version, and says what it will restart into;
/// once the invitation is used up it restarts, and the hub monitor links
/// again without a PIN.
#[test]
fn rev_08_a_live_invitation_holds_the_restart_until_it_ends() {
    let hub = Package::new();
    let (mut relay, mut monitor) = linked_relay(&hub);
    let pid = relay.pid();
    let pin = relay.mint();

    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(&relay.package);
    relay.wait_for(&format!(
        " Restarting into climon2 {SECOND} once the invitation ends"
    ));
    assert!(relay.command_line().ends_with(&relay_of(VERSION)));
    assert!(relay.screen().contains(" Linked with "));
    lists(&mut monitor, &[&["yak", RELAYED]]);

    let stranger = Package::new();
    let wrong = wrong_pin(&pin);
    for _ in 0..3 {
        let refused = pair_piped(&stranger, &relay.listen().to_string(), &wrong, &[]);
        assert_ne!(refused.status.code(), Some(0), "{refused:?}");
    }
    restarted(&mut relay, pid, RELINKED);
    forker.stop();
    lists(&mut monitor, &[&["yak", RELAYED]]);

    leave(monitor);
    relay.press_stop();
    assert_eq!(relay.exited().0, 0);
    relay.finish();
    hub.assert_clean();
    stranger.assert_clean();
}

/// REV-08 (RT14, U9): a hold survives the upgrade restart. The relay that
/// was cut and held restarts into the new version still on hold, its
/// hold still recorded: its hub monitor, dialling again, is refused as on
/// hold. Once its user accepts links the hub monitor links again without
/// a PIN.
#[test]
fn rev_08_a_hold_survives_the_restart() {
    let hub = Package::new();
    let (mut relay, monitor) = linked_relay(&hub);
    let pid = relay.pid();
    relay.press("c");
    relay.wait_for(" On hold");
    wait_until("the hub monitor hears the cut", || {
        logged(&hub, "monitor-").contains("why=\"cut\"")
    });

    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(&relay.package);
    restarted(&mut relay, pid, " On hold");
    forker.stop();
    relay.wait_for(HELD);
    let remembered = links_file(&relay.package, "hub-monitors.json").unwrap();
    assert_eq!(remembered["hold"], true);
    leave(monitor);
    let monitor = hub_monitor(&hub);
    wait_until("the restarted relay refuses as on hold", || {
        logged(&hub, "monitor-").contains("why=\"on hold\"")
    });

    relay.press("a");
    relay.wait_for(" accepting links");
    leave(monitor);
    let mut monitor = hub_monitor(&hub);
    lists(&mut monitor, &[&["yak", RELAYED]]);
    relay.wait_for(RELINKED);
    leave(monitor);
    relay.press_stop();
    assert_eq!(relay.exited().0, 0);
    relay.finish();
    hub.assert_clean();
}

/// The relay's key bar while it is on hold.
const HELD: &str = " p Pair  a Accept links  f Forget  s Stop";

/// A PIN that is not `pin`, as a line to type.
fn wrong_pin(pin: &str) -> String {
    let mut digits: Vec<u8> = pin.bytes().collect();
    let last = digits.last_mut().unwrap();
    *last = b'0' + (*last - b'0' + 1) % 10;
    format!("{}\n", String::from_utf8(digits).unwrap())
}

/// REV-08 (X19): a new version that fails to start, here because it
/// refuses the configuration the old one had already read, shows its error
/// in the relay's terminal, which closes with its status: nothing falls
/// back to the old version.
#[test]
fn rev_08_a_new_version_that_fails_to_start_shows_its_error_and_nothing_falls_back() {
    let hub = Package::new();
    let (mut relay, monitor) = linked_relay(&hub);
    let config = relay.package.isolation.climon2_home().join("config.toml");
    fs::write(&config, "relay = []").unwrap();

    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(&relay.package);
    let (status, screen) = relay.exited();
    forker.stop();
    assert_eq!(status, 125, "{screen}");
    assert!(screen.contains(&restarting_line()), "{screen}");
    assert!(
        screen.contains("climon2: error: config.toml is invalid: "),
        "{screen}"
    );

    fs::remove_file(&config).unwrap();
    leave(monitor);
    relay.finish();
    hub.assert_clean();
}
