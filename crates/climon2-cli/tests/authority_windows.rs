//! The Pair layer of AUTH-01 to AUTH-06 on Windows (#550; spec #488). A
//! packaged relay and packaged hub monitors, each in its own climon2 home,
//! over loopback, with real session daemons behind the relay, under the
//! Windows Terminal model. The relay's user cuts the link and accepts links
//! again with its dashboard's keys; a hub monitor's user disconnects and
//! reconnects a relay with `c2 monitor disconnect` and `reconnect`.
//! Expectations are the Unix suite's (`climon2-e2e`'s `authority`).
//! HOME-07's session marks at the Relay layer are here too (#713): two
//! stand-in monitors of one hub home open and control the relay's session.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    HubRecord, HubStream, OpenStream, RelayRecord, RelayStream, client,
    hub::{self as peers, Monitor},
    stand_in::archive,
};
use climon2_test_term::{HostModel, Terminal};
use std::cell::Cell;
use support::{
    drawer,
    hub::{Hub, LINKS, boxed, dialog_shown, escape, lists},
    pair::{RELAYED, RelayHome, fingerprint, host_name, links_file, outside, says, times},
    still::StillLinks,
};

climon2_test_term::outside_relay!();

const MODEL: HostModel = HostModel::WindowsTerminal;
const LINKED: &str = " p Pair  c Cut the link  f Forget  s Stop";
const HELD: &str = " p Pair  a Accept links  f Forget  s Stop";

/// A session program that titles itself `Printer` and prints a secret
/// twice a second until the work folder holds `finish`.
const PRINTER: &str = r#"param($Dir)
$e = [char]27; $b = [char]7
[Console]::Write("$e]2;Printer$b")
while (-not (Test-Path "$Dir\finish")) {
    [Console]::Write("SECRET" + "CONTENT`r`n")
    Start-Sleep -Milliseconds 500
}
"#;

/// A hub, or `None` where `pwsh` is missing locally.
fn hub() -> Option<Hub> {
    Hub::new(serde_json::json!({}))
}

/// Pairs `hub` with `relay`, as `c2 monitor pair` does.
fn pair(hub: &Hub, relay: &mut RelayHome) {
    let pin = relay.mint();
    hub.pair(&relay.listen().to_string(), &pin);
}

/// The key fingerprint of `hub`'s key for its first pairing.
fn hub_fingerprint(hub: &Hub) -> String {
    let relays = links_file(&hub.home, "relays.json").unwrap();
    fingerprint(relays["relays"][0]["public_key"].as_str().unwrap())
}

/// How the monitor log says a link to a relay ended, or was refused.
fn why(reason: &str) -> String {
    format!("why=\"{reason}\"")
}

/// Leaves `monitor`, `hub`'s monitor, and starts it again: a starting
/// monitor dials every relay it was not told to disconnect at once (K13),
/// so this is how a scenario has a hub monitor redial a refusing relay now.
fn again(hub: &Hub, monitor: Terminal) -> Terminal {
    hub.leave(monitor);
    hub.monitor(MODEL)
}

/// Takes control of the session `monitor` shows, with the take-control
/// key whenever it shows it is not controlling.
fn take_control(monitor: &mut Terminal) {
    climon2_test_term::give_up::retrying("control taken", |again| {
        let screen = monitor.screen();
        if again && screen.contains("Not controlling") {
            monitor.send("t").unwrap();
        }
        screen.contains("Controlling").then_some(())
    });
}

/// Waits until the hub monitor's initial selection (#266) has taken
/// control of one of the relay's sessions, whichever became eligible
/// first; whether it took the printer.
fn initially_controls_printer(monitor: &mut Terminal) -> bool {
    let printer = Cell::new(false);
    let controlled = |screen: &str| {
        let top = screen.lines().next().unwrap_or_default();
        printer.set(top.contains("Printer"));
        let named = printer.get() || top.contains(RELAYED);
        named && top.contains("   Controlling")
    };
    if monitor.wait_for_screen(controlled).is_err() {
        panic!("no initial selection:\n{}", monitor.screen());
    }
    printer.get()
}

/// AUTH-01 and AUTH-06 at the Pair layer (U4, U13-15): with nobody at the
/// relay's console, a remembered hub monitor links. The relay shows its
/// name, its key fingerprint, its source address marked unauthenticated,
/// how long it has been linked and its release (REV-05), and the sessions
/// it serves, marking those open and the one it controls, by session id and
/// program and never their content. A timestamped event line records the
/// link; nothing rings.
#[test]
fn auth_01_a_remembered_hub_monitor_links_with_no_prompt_and_is_shown() {
    outside(|| {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let hub = hub().unwrap();
        let secret = relay.kept(PRINTER);
        pair(&hub, &mut relay);
        hub.ran(&["monitor", "edit", &host_name(), "--name", "yak"]);
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &[&["yak", RELAYED], &["yak", "Printer"]]);
        relay.wait_for(&format!(" Linked with {}", host_name()));
        relay.wait_for(LINKED);
        let detail = relay.row(1);
        let print = hub_fingerprint(&hub);
        assert!(
            detail.starts_with(&format!(" {print} from 127.0.0.1:")),
            "{detail}"
        );
        assert!(detail.contains(" (unauthenticated) · linked "), "{detail}");
        assert!(
            detail.ends_with(&format!(" · climon2 {}", env!("CARGO_PKG_VERSION"))),
            "the hub monitor's release (REV-05): {detail}"
        );
        let printer_first = initially_controls_printer(&mut monitor);
        relay.wait_for("│2 served · ◇ 1 open · ◆ 1 controlled");
        let (taken, open) = if printer_first {
            (secret.clone(), relay.session().to_owned())
        } else {
            (relay.session().to_owned(), secret.clone())
        };
        relay.wait_for(&format!("│◆ {taken} "));
        relay.wait_for(&format!("│◇ {open} "));
        relay.wait_for(&format!(
            " linked to {} {print} from 127.0.0.1:",
            host_name()
        ));

        support::hub::escape(&mut monitor);
        support::drawer::open(&mut monitor);
        monitor.send("Printer").unwrap();
        lists(&mut monitor, &[&["Printer"]]);
        monitor.send("\r").unwrap();
        // Only once the top row names the chosen session does T
        // take control of it, not of the one selected before.
        let chosen = |screen: &str| {
            let top = screen.lines().next().unwrap_or_default();
            top.contains("Printer") && top.contains("ontrolling")
        };
        monitor.wait_for_screen(chosen).unwrap();
        take_control(&mut monitor);
        monitor.wait_for_text("SECRETCONTENT").unwrap();
        relay.wait_for(&format!("│◆ {secret} "));
        // The other session is open and not controlled: one selected before
        // was yielded as the monitor switched away (ADR 0019).
        let other = relay.session().to_owned();
        relay.wait_for(&format!("│◇ {other} "));
        relay.wait_for("│2 served · ◇ 1 open · ◆ 1 controlled");
        assert!(!relay.screen().contains("SECRET"), "{}", relay.screen());
        assert!(!relay.rang(), "the relay rang");

        hub.leave(monitor);
        relay.wait_for(" link to ");
        relay.wait_for(" ended: hub monitor stopped");
        relay.wait_for(" Listening");
        relay.stop();
    });
}

/// AUTH-02, AUTH-03 and AUTH-04 at the Pair layer (U6, U8-9, U16, RT11):
/// while one hub monitor is linked a second remembered one is refused as
/// busy, after it authenticated, and the link stays. Cutting closes the
/// link as cut and holds the relay: both are refused as on hold, every
/// pairing is kept, and the cut item reads "Accept links". Accepting links
/// lets one in again. A stopped hub monitor's link closes as "hub monitor
/// stopped", which lets the other in, and a stopping relay closes its link
/// as "relay stopping".
#[test]
fn auth_03_busy_cut_hold_accept_and_stop_each_close_with_their_reason() {
    outside(|| {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let (first, second) = (hub().unwrap(), hub().unwrap());
        // The relay stays reserved for the hub monitor paired last until
        // its own monitor links, so that one is the first to link.
        pair(&second, &mut relay);
        pair(&first, &mut relay);
        let mut one = first.monitor(MODEL);
        lists(&mut one, &[&[RELAYED]]);
        relay.wait_for(LINKED);
        let two = second.monitor(MODEL);
        says(&second.home, "monitor", &why("busy"), 1);
        assert_eq!(
            times(&first.home, "monitor", "relay link ended"),
            0,
            "linked"
        );

        relay.press("c");
        relay.wait_for(" On hold");
        relay.wait_for(HELD);
        relay.wait_for(" · refusing every hub monitor · every pairing is kept");
        says(&first.home, "monitor", &why("cut"), 1);
        let (one, two) = (again(&first, one), again(&second, two));
        says(&first.home, "monitor", &why("on hold"), 1);
        says(&second.home, "monitor", &why("on hold"), 1);
        let remembered = links_file(&relay.home, "hub-monitors.json").unwrap();
        assert_eq!(remembered["hold"], true);
        assert_eq!(remembered["hub_monitors"].as_array().unwrap().len(), 2);

        let busy = [&first, &second].map(|hub| times(&hub.home, "monitor", &why("busy")));
        relay.press("a");
        relay.wait_for(" accepting links");
        let remembered = links_file(&relay.home, "hub-monitors.json").unwrap();
        assert_eq!(remembered["hold"], false);
        let (one, two) = (again(&first, one), again(&second, two));
        relay.wait_for(LINKED);
        let linked_first = relay.row(1).contains(&hub_fingerprint(&first));
        let (linked, linked_hub, waiting, waiting_hub, before) = if linked_first {
            (one, &first, two, &second, busy[1])
        } else {
            (two, &second, one, &first, busy[0])
        };
        says(&waiting_hub.home, "monitor", &why("busy"), before + 1);
        linked_hub.leave(linked);
        relay.wait_for(" ended: hub monitor stopped");
        let waiting = again(waiting_hub, waiting);
        relay.wait_for(&format!(" {} from ", hub_fingerprint(waiting_hub)));
        relay.press_stop();
        relay.exited(0);
        says(&waiting_hub.home, "monitor", &why("relay stopping"), 1);
        waiting_hub.leave(waiting);
        relay.finish();
    });
}

/// AUTH-05 at the Pair layer (U17, ST10): disconnecting a relay closes its
/// link at once, and the relay shows "hub monitor disconnected". Across a
/// restart of the hub monitor nothing dials that relay until it is
/// reconnected, which links at once.
#[test]
fn auth_05_a_disconnected_relay_stays_disconnected_until_reconnected() {
    outside(|| {
        let Some(mut relay) = RelayHome::start(MODEL) else {
            return;
        };
        let hub = hub().unwrap();
        pair(&hub, &mut relay);
        let name = host_name();
        let mut monitor = hub.monitor(MODEL);
        lists(&mut monitor, &[&[RELAYED]]);
        relay.wait_for(LINKED);

        hub.ran(&["monitor", "disconnect", &name]);
        says(&relay.home, "relay", "disconnected by its user", 2);
        relay.wait_for(" Listening");
        says(&hub.home, "monitor", &why("disconnected"), 1);
        hub.leave(monitor);
        let mut monitor = hub.framed(MODEL);
        not_dialled(&mut monitor, &name);
        assert_eq!(times(&relay.home, "relay", "linked to "), 2, "redialled");
        assert!(relay.screen().contains(" Listening"));

        hub.ran(&["monitor", "reconnect", &name]);
        lists(&mut monitor, &[&[RELAYED]]);
        relay.wait_for(LINKED);
        assert_eq!(times(&relay.home, "relay", "linked to "), 3);
        hub.leave(monitor);
        relay.stop();
    });
}

/// Waits until `monitor`'s links dialog, opened here and closed again,
/// lists the relay `name` as Disconnected: the starting monitor has read
/// that it is not to dial it, and dials no relay it shows so. `monitor` is
/// framed ([`Hub::framed`]): only then has its dialog the box this reads.
fn not_dialled(monitor: &mut Terminal, name: &str) {
    if drawer::any(&monitor.screen()) {
        escape(monitor);
        drawer::wait_closed(monitor);
    }
    monitor.send("\x1dl").unwrap();
    // The dialog's name column is 20 cells wide.
    let named: String = name.chars().take(19).collect();
    let disconnected = |screen: &str| {
        let lines = boxed(screen, LINKS).unwrap_or_default();
        let row = |line: &String| line.starts_with(&named) && line.contains("Disconnected");
        lines.iter().any(row)
    };
    if monitor.wait_for_screen(disconnected).is_err() {
        panic!("{name} never shown Disconnected:\n{}", monitor.screen());
    }
    escape(monitor);
    if monitor
        .wait_for_screen(|screen| !dialog_shown(screen))
        .is_err()
    {
        panic!("the dialog stayed:\n{}", monitor.screen());
    }
}

/// One record on a stand-in monitor's one session stream.
fn on_stream(record: HubStream) -> HubRecord {
    HubRecord { stream: 1, record }
}

/// The stand-in `monitor` opens the session with the bytes `session` as a
/// monitor's client does, in its connection generation `generation`, once
/// the relay has advertised it. The relay names a stream's library log by
/// its second and the generation, so two streams to one session opened in
/// one second need generations of their own.
fn open(monitor: &Monitor, session: [u8; 16], generation: u64) {
    let advertised = |record: &RelayRecord| match record {
        RelayRecord::Advertisement(climon2_link_peers::Advertisement::Session(listed)) => {
            (listed.id == session).then_some(())
        }
        _ => None,
    };
    monitor.hears(advertised);
    monitor.send(on_stream(HubStream::Open(OpenStream {
        session,
        generation,
        credit: 1 << 20,
    })));
    let opened = |record: &RelayRecord| match record {
        RelayRecord::Stream {
            record: RelayStream::Opened(_),
            ..
        } => Some(()),
        _ => None,
    };
    monitor.hears(opened);
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    monitor.send(on_stream(HubStream::Request(client::Request {
        id: 1,
        arguments: client::Arguments::Open(client::Open {
            mode: climon2_core::native::MONITOR,
            geometry: client::Geometry {
                columns: 0,
                rows: 0,
            },
            required: names(&climon2_link_peers::REQUIRED),
            optional: Vec::new(),
        }),
    })));
}

/// Waits until one whole screen of `relay`'s has the status bar `status`,
/// the sessions pane's count `count` and a session row starting `row`.
fn marked(relay: &mut RelayHome, status: &str, count: &str, row: &str) {
    relay.wait_for_screen(|screen| {
        let top = screen.lines().next().unwrap_or_default().trim_end();
        top == status && screen.contains(count) && screen.contains(row)
    });
}

/// HOME-07 at the Relay layer (V1, V3; #713), with real sessions: two
/// monitors of one hub home, each with its own monitor instance ID, link
/// with a packaged relay that serves one session. The session's row is
/// marked `◇` once a monitor has it open and `◆` once one controls it. While
/// both are linked a digit after the mark counts the monitors that have it
/// open, when more than one does, and a space keeps its place otherwise. The
/// pane counts the session once however many have it open. With one monitor
/// linked, before the second links and after it leaves, the status bar and
/// the row read as they always did. In a test build the relay's clock
/// stands still with the stand-ins' ([`StillLinks`]).
#[test]
fn home_07_a_session_several_monitors_open_is_marked_with_how_many() {
    outside(|| {
        let still = StillLinks::new(archive());
        let Some(mut relay) = still.relay(MODEL) else {
            return;
        };
        let pin = relay.mint();
        let home = peers::pair(relay.listen(), &pin, relay.link_clock()).unwrap();
        let id = relay.session().to_owned();
        let session = id.parse::<climon2_core::SessionId>().unwrap().bytes();
        let (one, several) = (" Linked with laptop", " Linked with laptop · 2 monitors");
        let counted = |open: u8, controlled: u8| {
            format!("│1 served · ◇ {open} open · ◆ {controlled} controlled")
        };

        let first = home.monitor(relay.listen(), 1);
        marked(&mut relay, one, &counted(0, 0), &format!("│  {id} "));
        open(&first, session, 1);
        marked(&mut relay, one, &counted(1, 0), &format!("│◇ {id} "));

        let second = home.monitor(relay.listen(), 2);
        marked(&mut relay, several, &counted(1, 0), &format!("│◇  {id} "));
        open(&second, session, 2);
        marked(&mut relay, several, &counted(1, 0), &format!("│◇2 {id} "));
        first.send(on_stream(HubStream::Request(client::Request {
            id: 2,
            arguments: client::Arguments::TakeControl(1),
        })));
        marked(&mut relay, several, &counted(0, 1), &format!("│◆2 {id} "));

        second.leave();
        marked(&mut relay, one, &counted(0, 1), &format!("│◆ {id} "));
        first.leave();
        relay.wait_for(" Listening");
        relay.stop();
    });
}
