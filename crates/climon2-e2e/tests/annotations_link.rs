//! #862 (spec #845, amending #488 by #616): a remote session's
//! annotations across a monitor link, against real session daemons behind
//! a packaged relay and a packaged hub monitor. The hub monitor selects
//! `annotations-v1` because Stream opened lists it, reads the values the
//! relay forwards, and saves each field as Set annotations, which the
//! session's daemon stores for every monitor. Expectations come from the
//! links acceptance rows STR-08, STR-09, STR-10, LOSS-10 and LIM-14 and
//! the annotations editor specification.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_fixtures::second_release::VERSION as SECOND;
use climon2_test_term::{Mouse, MouseButton, Terminal, give_up, look};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use support::{
    Package,
    forker::Forker,
    library::install_second_release,
    pair::{HUB_COLS, RelayHome, hub_monitor, hub_monitor_with, leave, lists, pair, rename},
    remote::*,
};

/// Escape, then a focus-in report, so the monitor need not wait for a byte
/// after it to tell it from the start of a key.
const ESCAPE: &str = "\x1b\x1b[I";

/// Waits until `terminal`'s screen satisfies `shown`, telling each screen
/// seen on the way for a failure to show, and gives that screen (#1170).
fn waits(terminal: &Terminal, what: &str, shown: impl Fn(&str) -> bool) -> String {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{what}:\n{screen}");
            last.clone_from(&screen);
        }
        shown(&screen).then_some(screen)
    })
}

/// Row `row` of `screen`.
fn row(screen: &str, row: usize) -> &str {
    screen.lines().nth(row).unwrap_or_default()
}

/// A kept session on `package`'s machine titled `title`, reporting
/// Running, until `$HOME/finish` exists.
fn titled(package: &Package, title: &str) {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done"
    );
    kept(package, &script);
}

/// The hub monitor with the remote session `title` selected, its large
/// drawer closed.
fn selected(monitor: &mut Terminal, title: &str) {
    lists(monitor, &[&["Running", "yak", title], &["yak", RELAYED]]);
    monitor.send(ESCAPE).unwrap();
    enter(monitor, title);
    waits(monitor, "the session selected", |screen| {
        row(screen, 0).contains(title) && drawer_closed(screen)
    });
}

/// Whether the large sessions drawer is closed on `screen`.
fn drawer_closed(screen: &str) -> bool {
    support::drawer::large(screen).is_none()
}

/// STR-08 (Link, Monitor, Pair; AN1-3, AN9): the hub monitor reads and
/// saves a remote session's name, colour and note in its editor, as for a
/// local session, and clears each; a monitor on the relay's machine sees
/// every save at once, as the daemon stored it. The relay's own screen
/// never shows them.
#[test]
fn str_08_a_remote_sessions_annotations_are_read_and_saved() {
    let (hub, relay) = linked(&["yak"]);
    titled(&relay.package, "Alpha");
    let mut monitor = hub_monitor(&hub);
    selected(&mut monitor, "Alpha");

    monitor.send("\x12").unwrap();
    waits(&monitor, "the editor on the name", |screen| {
        screen.contains("Name") && screen.contains("Colour")
    });
    monitor.send("api\t").unwrap();
    waits(&monitor, "the name saved", |screen| {
        row(screen, 0).contains("api • Alpha")
    });
    monitor.send("\x1b[C\x1b[C\x1b[C\r").unwrap();
    monitor.send("first\rsecond").unwrap();
    waits(&monitor, "the note typed", |screen| {
        screen.contains("first") && screen.contains("second")
    });
    monitor.send(ESCAPE).unwrap();
    waits(&monitor, "the editor closed", |screen| {
        row(screen, 0).contains("api • Alpha") && !screen.contains("Colour")
    });

    let mut local = local_monitor(&relay.package);
    waits(&local, "the name on the relay's machine", |screen| {
        screen.contains("api • Alpha")
    });
    local.send("\x1dn").unwrap();
    waits(&local, "the colour and note stored", |screen| {
        screen.contains("green") && screen.contains("first") && screen.contains("second")
    });
    local.send(ESCAPE).unwrap();

    // Each field cleared: the name erased, no colour, the note erased.
    monitor.send("\x12").unwrap();
    monitor.send("\x7f\x7f\x7f\t").unwrap();
    waits(&monitor, "the name cleared", |screen| {
        !row(screen, 0).contains("api")
    });
    monitor.send("\x1b[D\x1b[D\x1b[D\r").unwrap();
    // The note's cursor starts at its start: Down twice and End reach its
    // end, and twelve Backspaces erase both lines.
    monitor.send("\x1b[B\x1b[B\x1b[F").unwrap();
    monitor.send("\x7f".repeat(12)).unwrap();
    monitor.send(ESCAPE).unwrap();
    waits(
        &local,
        "every field cleared on the relay's machine",
        |screen| !screen.contains("api • Alpha"),
    );
    // The name is focused, so the colour and note update in place.
    local.send("\x12").unwrap();
    waits(&local, "nothing stored", |screen| {
        screen.contains("none") && !screen.contains("first") && !screen.contains("green")
    });
    local.send(ESCAPE).unwrap();

    assert!(!relay.screen().contains("api"), "{}", relay.screen());
    leave(monitor);
    local.send("\x1dx").unwrap();
    local.wait_exit().unwrap();
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// STR-10 (Monitor, Pair, Fault; AN4-5): behind the relay runs a session
/// of the second-release fixture, whose daemon does not offer
/// `annotations-v1`, as a release from before the family. Its client does
/// not select the family, so the hub monitor's editor is read-only with
/// the daemon's reason and no reason of the relay's own, shows no value it
/// was never sent, and takes no typing.
#[test]
fn str_10_a_remote_session_whose_daemon_lacks_annotations_is_read_only() {
    let hub = Package::new();
    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    // Installed before the relay starts, which would otherwise restart
    // into it (#509).
    let mut relay = RelayHome::start_private_after(|package| {
        let current = package.executable_home().join("current");
        let named = std::fs::read(&current).unwrap();
        install_second_release(package);
        std::fs::write(&current, &named).unwrap();
    });
    // Titled with the release its daemon serves, which proves it the
    // fixture's.
    let script = concat!(
        "printf '\\033]7501;state=working\\033\\\\'; ",
        "printf '\\033]2;Vintage %s\\007' \"${CLIMON2_SECOND_RELEASE_DAEMON:-none}\"; ",
        "until [ -e \"$HOME/finish\" ]; do sleep 0.05; done",
    );
    let cli = format!("{SECOND}/climon2-cli");
    let output = support::scripted(
        &relay.package,
        &cli,
        &["exec", "--detached", "/bin/bash", "-c", script],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    forker.stop();
    pair(&hub, &mut relay);
    rename(&hub, &["yak"]);
    let mut monitor = hub_monitor(&hub);
    selected(&mut monitor, &format!("Vintage {SECOND}"));

    monitor.send("\x12").unwrap();
    let screen = waits(&monitor, "read-only with the daemon's reason", |screen| {
        screen.contains("Colour")
            && screen.contains("This session's daemon cannot store a name, colour or note.")
    });
    assert!(!screen.contains("Not connected"), "{screen}");
    assert!(!screen.to_lowercase().contains("relay"), "{screen}");
    assert!(!screen.contains('•'), "{screen}");
    let colour = screen.lines().find(|line| line.contains("Colour")).unwrap();
    assert!(colour.contains("none"), "{screen}");
    monitor.send("typed").unwrap();
    monitor.send(ESCAPE).unwrap();
    waits(&monitor, "closed", |screen| {
        row(screen, 0).contains("Vintage") && !screen.contains("Colour")
    });
    // Reopened after the typing was read: nothing was taken or saved.
    monitor.send("\x12").unwrap();
    waits(&monitor, "read-only again", |screen| {
        screen.contains("Colour") && screen.contains("daemon cannot store")
    });
    let screen = monitor.screen();
    assert!(!screen.contains("typed"), "{screen}");
    monitor.send(ESCAPE).unwrap();
    // The sessions list's pane says so too, and nothing else (#1491).
    monitor.send("\x07").unwrap();
    waits(&monitor, "the pane with the daemon's reason", |screen| {
        let pane = support::drawer::large(screen).and_then(|large| large.pane);
        let said = "This session's daemon cannot store a name, colour or note.";
        pane.is_some_and(|pane| pane.join(" ").trim_end() == said)
    });
    monitor.send(ESCAPE).unwrap();

    leave(monitor);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// Exits `terminal`'s monitor with prefix+x.
fn exit(mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// STR-09 (Monitor, Pair; AN6, AN8): while the hub monitor edits a remote
/// session's note, a monitor on the relay's machine saves the note and
/// then the name. The hub monitor shows the other note at once in place of
/// its draft, with no message (#1496), and the new name in place; what is
/// typed after that is saved over the other note, and the last save wins on
/// both monitors.
#[test]
fn str_09_two_monitors_editing_one_remote_session_last_save_wins() {
    let (hub, relay) = linked(&["yak"]);
    titled(&relay.package, "Beta");
    let mut monitor = hub_monitor(&hub);
    selected(&mut monitor, "Beta");
    let mut local = local_monitor(&relay.package);
    waits(&local, "the session on the relay's machine", |screen| {
        row(screen, 0).contains("Beta")
    });

    monitor.send("\x1dn").unwrap();
    monitor.send("hub note").unwrap();
    waits(&monitor, "the hub's draft", |screen| {
        screen.contains("hub note")
    });
    // Escape closes an editor only once its save is answered, and until
    // then the editor takes every key, Ctrl+R too (#1028): each local
    // save is waited out on the local screen before the next key.
    local.send("\x1dn").unwrap();
    local.send("local note").unwrap();
    waits(&local, "the local draft", |screen| {
        screen.contains("local note")
    });
    local.send(ESCAPE).unwrap();
    waits(&local, "the local note saved", |screen| {
        !screen.contains("Colour")
    });
    waits(&monitor, "the local note in the draft's place", |screen| {
        screen.contains("[ local note ")
            && !screen.contains("hub note")
            && !screen.contains("Revert field")
    });
    // Its cursor kept its place, 8 characters in, before `te`.
    monitor.send(" hub no").unwrap();
    waits(&monitor, "the hub's second draft", |screen| {
        screen.contains("[ local no hub note ")
    });
    local.send("\x12").unwrap();
    local.send("local").unwrap();
    waits(&local, "the local name typed", |screen| {
        screen.contains("[ local ")
    });
    local.send(ESCAPE).unwrap();
    waits(&local, "the local name saved", |screen| {
        row(screen, 0).contains("local • Beta") && !screen.contains("Colour")
    });
    waits(&monitor, "the name in place, the draft kept", |screen| {
        row(screen, 0).contains("local • Beta") && screen.contains("local no hub note")
    });

    monitor.send(ESCAPE).unwrap();
    waits(&monitor, "the hub's note saved", |screen| {
        !screen.contains("Colour")
    });
    local.send("\x12").unwrap();
    waits(&local, "the hub's note won", |screen| {
        screen.contains("local no hub note")
    });
    local.send(ESCAPE).unwrap();
    monitor.send("\x1dn").unwrap();
    waits(&monitor, "the hub's note stored", |screen| {
        screen.contains("hub note") && row(screen, 0).contains("local • Beta")
    });
    monitor.send(ESCAPE).unwrap();

    leave(monitor);
    exit(local);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// LOSS-10 (Monitor, Pair, Fault; AN7): the link drops while the hub
/// monitor edits a remote session's name. The last values stay, read-only:
/// the draft cannot be saved and says `Not connected: changes not saved`,
/// and the editor opened afresh says `Not connected`. A rename made on the
/// relay's machine during the gap reaches the hub monitor only once the
/// link returns, in the new stream's first Annotations record.
#[test]
fn loss_10_a_lost_link_keeps_the_last_values_read_only_until_it_returns() {
    let (hub, mut relay) = linked(&["yak"]);
    titled(&relay.package, "Gamma");
    let mut monitor = hub_monitor(&hub);
    selected(&mut monitor, "Gamma");
    monitor.send("\x12old\t").unwrap();
    waits(&monitor, "the name saved", |screen| {
        row(screen, 0).contains("old • Gamma")
    });
    monitor.send("\x1b[Z\x7f\x7f\x7fdraft").unwrap();
    waits(&monitor, "the draft", |screen| screen.contains("draft"));

    relay.kill();
    waits(&monitor, "the draft unsaved", |screen| {
        screen.contains("draft") && screen.contains("Not connected: changes not saved")
    });
    monitor.send(ESCAPE).unwrap();
    waits(&monitor, "closed, the last name kept", |screen| {
        row(screen, 0).contains("old • Gamma") && !screen.contains("Colour")
    });
    monitor.send("\x12").unwrap();
    waits(&monitor, "read-only", |screen| {
        screen.contains("Not connected") && !screen.contains("changes not saved")
    });
    monitor.send("typed").unwrap();
    monitor.send(ESCAPE).unwrap();
    waits(&monitor, "nothing edited", |screen| {
        !screen.contains("typed") && !screen.contains("Colour")
    });

    let mut local = local_monitor(&relay.package);
    waits(&local, "the session on the relay's machine", |screen| {
        row(screen, 0).contains("old • Gamma")
    });
    local.send(format!("\x12\x7f\x7f\x7fgap{ESCAPE}")).unwrap();
    waits(&local, "renamed in the gap", |screen| {
        row(screen, 0).contains("gap • Gamma")
    });
    waits(&monitor, "the old name kept", |screen| {
        row(screen, 0).contains("old • Gamma")
    });

    relay.start_again();
    waits(&monitor, "the new name after the reconnect", |screen| {
        row(screen, 0).contains("gap • Gamma")
    });
    monitor.send("\x12").unwrap();
    waits(&monitor, "editable again", |screen| {
        screen.contains("[ gap ") && !screen.contains("Not connected")
    });
    monitor.send(ESCAPE).unwrap();

    leave(monitor);
    exit(local);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// Has the save of the name `name`, typed into `monitor`'s editor, fail: the
/// relay is stopped before Tab sends it, so it is unanswered when the relay
/// is killed.
fn save_fails(monitor: &mut Terminal, relay: &mut RelayHome, name: &str) {
    let named = format!("[ {name} ");
    monitor.send(name).unwrap();
    waits(monitor, "the draft", |screen| {
        row(screen, 1).contains(&named)
    });
    stopped(relay);
    monitor.send("\t").unwrap();
    give_up::wait_for("the picker focused, the save sent", || {
        monitor.cells(2)[2].rendition.bold.then_some(())
    });
    relay.kill();
    waits(monitor, "the save failed", |screen| {
        row(screen, 1).contains(&named) && row(screen, 4).starts_with("  Name not saved: ")
    });
}

/// Stops the relay's process, which answers nothing from then on.
fn stopped(relay: &RelayHome) {
    let process = Pid::from_raw(relay.pid());
    kill(process, Signal::SIGSTOP).unwrap();
    give_up::wait_for("the relay stopped", || {
        let pid = process.to_string();
        let output = std::process::Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", &pid])
            .output()
            .unwrap();
        output.stdout.trim_ascii().starts_with(b"T").then_some(())
    });
}

/// ANN-04, ANN-06 and ANN-08 (Monitor, Pair, Fault, #1495): a click in the
/// session while a remote session's name is edited sends its save; until
/// the answer the editor has the keys, and what is typed goes nowhere. The
/// link is lost instead, so the save fails: the draft, the keys and an error
/// stay. Not connected, a click on another session's drawer row and one in
/// the session keep them too, switching nothing and saying why; so do the
/// focus commands, `Tab` and `Shift+Tab` (KEY-14, #1500). The first
/// Escape then warns, and the second discards the draft.
#[test]
fn ann_04_a_field_that_cannot_be_saved_keeps_the_keys() {
    let (hub, mut relay) = linked(&["yak"]);
    titled(&relay.package, "Alpha");
    titled(&relay.package, "Beta");
    let mut monitor = hub_monitor(&hub);
    enter(&mut monitor, "Alpha");
    monitor.send(format!("\x13{ESCAPE}")).unwrap();
    // The small drawer is 15% of the host.
    let columns = usize::from(HUB_COLS) * 15 / 100;
    let beta = |screen: &str| {
        let rows = look::small_rows(screen, columns);
        let row = rows.into_iter().find(|row| row.label == "Beta")?;
        Some(row.at)
    };
    waits(&monitor, "Beta in the small drawer", |screen| {
        beta(screen).is_some()
    });
    monitor.send("\x12doomed").unwrap();
    let editing = |terminal: &Terminal, says: &str| {
        waits(terminal, says, |screen| {
            let drafts = screen.contains("[ doomed ") && look::names(screen, "Alpha");
            let palette = screen.contains("Type a command");
            drafts && screen.contains(says) && !palette && terminal.cursor().visible
        });
    };
    editing(&monitor, "Colour");
    let click = |terminal: &mut Terminal, row: usize, column: usize| {
        let left = MouseButton::Left;
        terminal.mouse(Mouse::Press(left), row, column).unwrap();
        terminal.mouse(Mouse::Release(left), row, column).unwrap();
        terminal.wait_for_unread_input(0).unwrap();
    };
    stopped(&relay);
    click(&mut monitor, 4, columns + 10);
    // Ctrl+P opens the palette where the editor does not have the keys.
    monitor.send("zz\t\x10").unwrap();
    monitor.wait_for_unread_input(0).unwrap();
    relay.kill();
    editing(&monitor, "Name not saved: ");
    let row = beta(&monitor.screen()).unwrap();
    click(&mut monitor, row, 3);
    editing(&monitor, "Not connected: changes not saved");
    click(&mut monitor, 4, columns + 10);
    // Focus next and previous area, Shift+Tab and Tab.
    monitor.send("\x1d\t\x1d\x1b[Z\x1b[Z\t").unwrap();
    monitor.send(ESCAPE).unwrap();
    editing(&monitor, "Not saved. Esc again discards it");
    monitor.send(ESCAPE).unwrap();
    waits(&monitor, "discarded", |screen| {
        look::names(screen, "Alpha") && !screen.contains("doomed")
    });

    relay.start_again();
    leave(monitor);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// ANN-10 (Monitor, Pair, Fault, #1494): on a 5-row host a save of a remote
/// session's name fails as its link is lost, and Escape warns. Shrunk to 4
/// rows the editor stays, with no `Host too small`: the bar, the name and
/// the message; under 4 rows the too-small screen covers it; grown back it
/// shows again with the draft. A second Escape at 4 rows discards the draft
/// and closes with no toast. Failed again, and saved at 4 rows once the
/// link is back, the editor closes with the toast.
#[test]
fn ann_10_a_failed_draft_outlives_a_host_too_small() {
    const DISCARD: &str = "  Not saved. Esc again discards it";
    let (hub, mut relay) = linked(&["yak"]);
    watched(&relay.package, "Epsilon");
    let mut monitor = hub_monitor(&hub);
    selected(&mut monitor, "Epsilon");
    let resized = |monitor: &mut Terminal, rows: u16| monitor.resize(rows, HUB_COLS).unwrap();
    let small = |screen: &str| screen.contains("Host too small");
    let alone = |screen: &str, draft: &str, message: &str| {
        let shown = row(screen, 0).contains("Epsilon")
            && row(screen, 2).starts_with(&format!("  Name   [ {draft} "))
            && row(screen, 3).starts_with(message);
        shown && !screen.contains("Colour") && !small(screen)
    };
    resized(&mut monitor, 5);
    // The session's own size says that the monitor has taken the resize.
    let five = format!("SIZE 4 {HUB_COLS}");
    waits(&monitor, "5 rows", |screen| screen.contains(&five));
    monitor.send("\x12").unwrap();
    waits(&monitor, "the editor", |screen| {
        row(screen, 1).starts_with("  Name   [ ") && row(screen, 4).starts_with("  Note   [ ")
    });
    save_fails(&mut monitor, &mut relay, "doomed");
    monitor.send(ESCAPE).unwrap();
    let warned = |screen: &str| {
        row(screen, 1).starts_with("  Name   [ doomed ") && row(screen, 4).starts_with(DISCARD)
    };
    waits(&monitor, "the warning", warned);
    resized(&mut monitor, 4);
    waits(&monitor, "the name and the warning alone", |screen| {
        alone(screen, "doomed", DISCARD)
    });
    resized(&mut monitor, 3);
    waits(&monitor, "the too-small screen", |screen| {
        row(screen, 0).starts_with("Terminal too small") && !screen.contains("doomed")
    });
    resized(&mut monitor, 5);
    waits(&monitor, "the draft and the warning again", warned);
    resized(&mut monitor, 4);
    waits(&monitor, "alone again", |screen| {
        alone(screen, "doomed", DISCARD)
    });
    monitor.send(ESCAPE).unwrap();
    let closed = waits(&monitor, "discarded", |screen| {
        !screen.contains("Name") && row(screen, 0).contains("Epsilon")
    });
    assert!(!small(&closed) && !closed.contains("doomed"), "{closed}");

    relay.start_again();
    waits(&monitor, "the session back", |screen| {
        row(screen, 0).contains("Running")
    });
    resized(&mut monitor, 5);
    waits(&monitor, "5 rows again", |screen| screen.contains(&five));
    monitor.send("\x12").unwrap();
    waits(&monitor, "the editor again, nothing saved", |screen| {
        row(screen, 1).starts_with("  Name   [    ") && row(screen, 4).starts_with("  Note   [ ")
    });
    save_fails(&mut monitor, &mut relay, "kept");
    resized(&mut monitor, 4);
    waits(&monitor, "the name and the failure alone", |screen| {
        alone(screen, "kept", "  Name not saved: ")
    });
    relay.start_again();
    waits(&monitor, "the session back under the draft", |screen| {
        row(screen, 0).contains("Running") && row(screen, 2).contains("[ kept ")
    });
    monitor.send("\t").unwrap();
    waits(&monitor, "saved and closed, saying why", |screen| {
        row(screen, 0).contains("kept • Epsilon") && small(screen) && !screen.contains("Name")
    });

    leave(monitor);
    finish(&relay.package);
    relay.stop();
    hub.assert_clean();
}

/// LIM-14 (Link, Monitor; AN6, W17): with the hub monitor's record
/// ceiling and its event queue, its streams' first credit, at the least a
/// link allows, 16,384 bytes, it starts and links, selects
/// `annotations-v1`, and the largest annotations record crosses both ways:
/// a note of 4,096 quotes, which the session daemon's wire escapes to
/// twice that, is saved from the hub monitor and read back, on both
/// machines, and the link stays up. The relay keeps its default ceiling:
/// its client library refuses a ceiling below the frames a real session
/// daemon may send, so no session could open behind it; the link tests
/// hold a relay at 16,384.
#[test]
fn lim_14_the_largest_annotations_record_crosses_at_the_least_ceilings() {
    let (hub, relay) = linked(&["yak"]);
    titled(&relay.package, "Delta");
    let least = serde_json::json!({"limits": {
        "payload": {"wire_frame_bytes": 16384, "metadata_record_bytes": 4096},
        "queues": {"event_bytes": 16384, "progress_bytes": 8192},
        "transfer": {"chunk_bytes": 4096},
    }});
    let mut monitor = hub_monitor_with(&hub, least);
    selected(&mut monitor, "Delta");

    let quotes = "\"".repeat(4_096);
    // A row of the note, or more, on either monitor.
    let shown = "\"".repeat(40);
    monitor.send("\x1dn").unwrap();
    waits(&monitor, "the editor on the note", |screen| {
        screen.contains("Colour")
    });
    monitor.send(&quotes).unwrap();
    waits(&monitor, "the note typed", |screen| screen.contains(&shown));
    monitor.send(ESCAPE).unwrap();
    waits(&monitor, "the note saved", |screen| {
        !screen.contains("Colour") && !screen.contains("Not saved")
    });
    let mut local = local_monitor(&relay.package);
    waits(&local, "the session on the relay's machine", |screen| {
        row(screen, 0).contains("Delta")
    });
    // With the name focused, the note updates in place once the session
    // daemon's record of it arrives.
    local.send("\x12").unwrap();
    waits(&local, "the note stored whole", |screen| {
        screen.contains(&shown)
    });
    local.send(ESCAPE).unwrap();
    waits(&local, "the editor closed", |screen| {
        !screen.contains("Colour")
    });
    local.send("\x1dn").unwrap();
    waits(&local, "the editor on the stored note", |screen| {
        screen.contains("Colour") && screen.contains(&shown)
    });
    // The note is at its limit: its first quote becomes `!`. A page is its
    // four rows, so these reach the first of them.
    let first = "\x1b[5~".repeat(30);
    local
        .send(format!("{first}\x1b[H\x1b[3~!{ESCAPE}"))
        .unwrap();
    // With the name focused, the note updates in place when it arrives.
    monitor.send("\x12").unwrap();
    waits(&monitor, "the change read back over the link", |screen| {
        screen.contains(" !\"\"\"") && !screen.contains("Link lost")
    });
    monitor.send(ESCAPE).unwrap();

    leave(monitor);
    exit(local);
    finish(&relay.package);
    let relay = relay.stopped();
    let logged = [logged(&relay, "relay"), logged(&hub, "monitor-")].concat();
    assert!(!logged.contains("broke the rules"), "{logged}");
    assert!(!logged.contains("protocol violation"), "{logged}");
    assert!(logged.contains("violations=0"), "{logged}");
    assert!(!logged.contains("violations=1"), "{logged}");
    hub.assert_clean();
}
