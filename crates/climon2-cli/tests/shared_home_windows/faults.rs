//! HOME-02 at the Pair and Fault layers on Windows (#709, #763; spec
//! #705, A3, A9, A10). Expectations are the Unix suite's (`climon2-e2e`'s
//! `shared_home/faults.rs`). While one monitor of a home controls a remote
//! session, a second exits, a third is killed outright and a fourth is
//! suspended: every thread of its process is stopped with `SuspendThread`
//! (`support::processes::suspend`), so its connection stays open and goes
//! silent.
//!
//! In a test build the relay's clock and every monitor's links' clock
//! stand still from before each process starts, so every unit is heard at
//! a reading the test sets and the relay's 15-second silence limit is
//! held on that clock: no assertion rests on real elapsed time. A release
//! archive has no hooks: there the silent link's loss is waited for, with
//! a give-up limit only.
use super::*;

/// The silence limit of link revision 1, in milliseconds.
const SILENCE_MS: u64 = 15_000;
/// How long a release archive's relay is waited for to notice a link that
/// went silent: its silence limit, with room for a loaded machine. It
/// only ends a hung test.
const GIVE_UP: Duration = Duration::from_secs(300);

/// What a test build's relay logs once a connection's thread, with its
/// clock standing still `at` milliseconds past its origin, has evaluated
/// the link's silence and kept the link, having last heard a unit at
/// `heard` (`hook_clock::link_kept_line`). It is said once for each
/// reading and last unit heard.
fn kept(at: u64, heard: u64) -> String {
    format!("test hook: link kept at {at} ms, last heard at {heard} ms, on a clock standing still")
}

/// The start of every line [`kept`] gives for a reading of `at`
/// milliseconds, whenever the link last heard a unit.
fn kept_at(at: u64) -> String {
    format!("test hook: link kept at {at} ms, last heard at ")
}

/// How the relay logs a connection it lost, with `still` monitors of the
/// home linked after it.
fn lost(still: usize) -> String {
    format!("why=\"link lost\" monitors={still}")
}

/// [`settled`], the monitor's process given the environment `env` adds.
fn settled_in(hub: &Hub, listed: &[&[&str]], env: &[(&str, &str)]) -> (Terminal, u32) {
    let (mut monitor, pid) = start_in(hub, listed, env);
    let chosen = |screen: &str| {
        let top = screen.lines().next().unwrap_or_default();
        top.contains("| Controlling")
    };
    if monitor.wait_for_screen(TIMEOUT, chosen).is_err() {
        panic!("nothing chosen:\n{}", monitor.screen());
    }
    (monitor, pid)
}

/// HOME-02 at the Pair and Fault layers (spec #705, A3, A9, A10): while
/// one monitor controls a remote session, a second exits, a third is
/// killed outright and a fourth is suspended. The controlling monitor
/// keeps control and goes on typing, and the relay stays linked: each
/// ended connection's client instances leave, and no other's, the killed
/// monitor's at once and the suspended one's when the silence limit
/// declares its link lost. A monitor started afterwards links with the
/// home's pairing and no PIN.
///
/// In a test build every clock stands still at 0, where the suspended
/// monitor's last unit was heard. With the relay's clock at 14.999
/// seconds both links are kept, and the controlling monitor types, so the
/// relay hears it then. At 15 seconds only the silent link is lost.
#[test]
fn home_02_other_monitors_ending_leave_the_controlling_one_untouched() {
    outside(
        "faults::home_02_other_monitors_ending_leave_the_controlling_one_untouched",
        || {
            let (monitors, relays) = (Still::new(), Still::relay());
            let Some(mut relay) = RelayHome::start_configured(MODEL, "{}", &relays.hook()) else {
                return;
            };
            let hub = linked_with(&mut relay, json!({}));
            let alpha = watched(&relay, "Alpha");
            let listed: [&[&str]; 2] = [&["yak", "Alpha"], &["yak", RELAYED]];
            let paired = hub.relays()["relays"][0]["public_key"].clone();
            let env = monitors.hook();
            let (mut controlling, _) = settled_in(&hub, &listed, &env);
            let (exiting, _) = settled_in(&hub, &listed, &env);
            let (killed, killed_pid) = settled_in(&hub, &listed, &env);
            let (suspended, suspended_pid) = settled_in(&hub, &listed, &env);
            // The pairing command's check link, then each monitor's own.
            says(&relay.home, "relay", "relay link up", 5);
            relay.wait_for(LINKED);
            // Control is taken last, after every monitor's initial
            // selection.
            escape(&mut controlling);
            take(&relay, &mut controlling, "Alpha", "LIVE-1");
            controlled_until(&relay, &alpha, true);

            let untouched = |controlling: &mut Terminal, relay: &RelayHome, typed: &str| {
                forget_received(relay, "Alpha");
                controlling.send(typed).unwrap();
                received_by(relay, "Alpha", typed);
                let screen = controlling.screen();
                let top = screen.lines().next().unwrap_or_default();
                assert!(top.contains("| Controlling"), "{screen}");
                assert!(controlled(relay, &alpha));
                let bar = relay.row(0);
                assert!(bar.starts_with(" Linked with "), "{bar}");
            };
            let ended = |relay: &RelayHome| times(&relay.home, "relay", " ended: ");

            hub.leave(exiting);
            says(&relay.home, "relay", "ended: hub monitor stopped", 1);
            untouched(&mut controlling, &relay, "after the exit");

            // A killed monitor's connection closes at once: no clock
            // moves.
            let before = ended(&relay);
            climon2_test_term::end_process(killed_pid);
            drop(killed);
            says(&relay.home, "relay", " ended: ", before + 1);
            says(&relay.home, "relay", &lost(2), 1);
            untouched(&mut controlling, &relay, "after the kill");

            // A suspended monitor's link goes silent: the relay ends it
            // once its silence limit runs out, and no other.
            let before = ended(&relay);
            processes::suspend(suspended_pid);
            match relays.clock.as_ref() {
                Some(clock) => {
                    clock.set(SILENCE_MS - 1);
                    // Both connections' threads kept their links then, each
                    // last heard at 0.
                    says(&relay.home, "relay", &kept(SILENCE_MS - 1, 0), 2);
                    assert_eq!(ended(&relay), before, "lost before the silence limit");
                    untouched(&mut controlling, &relay, "on the limit's eve");
                    clock.set(SILENCE_MS);
                    says(&relay.home, "relay", " ended: ", before + 1);
                    says(&relay.home, "relay", &kept_at(SILENCE_MS), 1);
                    let log = logged(&relay.home, "relay");
                    assert_eq!(log.matches(&kept(SILENCE_MS - 1, 0)).count(), 2, "{log}");
                    // Only the controlling link was kept: the silent one, last
                    // heard at 0, was not.
                    assert_eq!(log.matches(&kept(SILENCE_MS, 0)).count(), 0, "{log}");
                }
                None => {
                    let deadline = Instant::now() + GIVE_UP;
                    while ended(&relay) == before {
                        assert!(Instant::now() < deadline, "the silent link was kept");
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
            says(&relay.home, "relay", &lost(1), 1);
            assert_eq!(ended(&relay), before + 1, "only the silent link ended");
            untouched(&mut controlling, &relay, "after the suspension");

            // A monitor started later links with no PIN.
            let links = times(&relay.home, "relay", "relay link up");
            let (later, _) = start_in(&hub, &listed, &env);
            assert!(times(&relay.home, "relay", "relay link up") > links);
            assert_eq!(hub.relays()["relays"][0]["public_key"], paired);

            processes::resume(suspended_pid);
            for monitor in [controlling, suspended, later] {
                hub.leave(monitor);
            }
            relay.stop();
        },
    );
}
