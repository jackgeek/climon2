//! What opens the links dialog and what closes it (LNK-01, #2068;
//! docs/for-humans/behaviour/monitor/links-dialog.md) through the packaged
//! monitor: over a session and with the small sessions drawer focused, but
//! not over another modal element; and Escape, the jump to attention and
//! the exit from it. Nothing here needs a test hook, so every test also
//! runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::Terminal;
use std::fs;
use support::{
    Package,
    collapsed::{self, ESCAPE, ROWS, configure, exited, finished, until},
    frames,
    links_dialog::{close, focused, shows},
    remote::{received_by, report_state, watched},
};

/// What says the links dialog is open: the title in its frame.
const DIALOG: &str = "╭─ links ";

fn monitor(package: &Package) -> Terminal {
    collapsed::monitor(package, ROWS, &[], &[])
}

/// Presses the links dialog's key and waits until it shows.
fn opens(monitor: &mut Terminal) {
    monitor.send("\x0c").unwrap();
    shows(monitor, climon2_test_term::dialog::LINKS, &["[ P Pair ]"]);
}

/// Waits until `monitor` shows `text`.
fn says(monitor: &Terminal, text: &str) {
    until(monitor, text, || monitor.screen().contains(text));
}

/// LNK-01 (Monitor): the links dialog's key opens nothing over the command
/// palette, the sessions list, the annotations editor, the key bindings
/// screen and the Delete confirmation. No frame shows it, and each still
/// has the keys: what is typed next goes to it. With none of them open the
/// same key opens it.
#[test]
fn lnk_01_the_dialog_does_not_open_over_another_modal_element() {
    let package = Package::new();
    configure(&package, "");
    watched(&package, "here");
    let mut monitor = monitor(&package);
    says(&monitor, "Controlling");
    let elements = [
        ("\x10", "Type a command"),
        ("\x07", "Search sessions"),
        ("\x05", "Colour"),
        ("\x02", " key bindings "),
        ("\x0b", "Delete session"),
    ];
    for (key, shown) in elements {
        let mark = monitor.received_total();
        monitor.send(key).unwrap();
        says(&monitor, shown);
        monitor.send("\x0c").unwrap();
        if shown == "Delete session" {
            monitor.send("\t").unwrap();
            focused(&mut monitor, " Delete session ", "[ Terminate and remove ]");
        } else {
            monitor.send("zq").unwrap();
            says(&monitor, "zq");
        }
        for frame in frames::since(&monitor, mark) {
            assert!(!frame.contains(DIALOG), "over {shown:?}:\n{frame}");
        }
        // The first Escape can clear what was typed, which had taken the
        // place of what an empty search says.
        climon2_test_term::give_up::retrying(&format!("{shown:?} to close"), |again| {
            let screen = monitor.screen();
            let closed = ![shown, "[ zq"].iter().any(|text| screen.contains(text));
            if !closed && again {
                monitor.send(ESCAPE).unwrap();
            }
            closed.then_some(())
        });
    }
    opens(&mut monitor);
    exited(monitor);
    finished(&package);
}

/// LNK-01 (Monitor): the dialog opens over a session, which is not viewed
/// while it shows, as the focus reports it asked for say, and is again once
/// Escape closes it. Opened with the small sessions drawer focused, it goes
/// back to that drawer, still focused. The jump to attention closes it
/// first and then goes to the session that needs attention: no frame shows
/// the dialog over that session. Exit works from it.
#[test]
fn lnk_01_escape_the_jump_and_exit_leave_the_dialog() {
    let package = Package::new();
    configure(&package, "");
    watched(&package, "here");
    let mut monitor = monitor(&package);
    says(&monitor, "Controlling");
    // It asks for focus reports, and is told at once that it has the focus.
    let say = package.isolation.home().join("here.say");
    fs::write(&say, "\x1b[?1004hasked").unwrap();
    let mut got = b"\x1b[I".to_vec();
    received_by(&package, "here", &got);

    opens(&mut monitor);
    got.extend(b"\x1b[O");
    received_by(&package, "here", &got);
    close(&mut monitor);
    got.extend(b"\x1b[I");
    received_by(&package, "here", &got);

    monitor.send("\x13").unwrap();
    until(&monitor, "the drawer focused", || {
        collapsed::focused(&monitor)
    });
    opens(&mut monitor);
    close(&mut monitor);
    until(&monitor, "the drawer focused again", || {
        collapsed::focused(&monitor)
    });
    monitor.send("\x13").unwrap();
    until(&monitor, "the drawer collapsed", || {
        !collapsed::focused(&monitor)
    });

    watched(&package, "asks");
    opens(&mut monitor);
    let mark = monitor.received_total();
    report_state(&package, "asks", "blocked");
    let toast = |frame: &String| frame.contains("│ asks │") && frame.contains(DIALOG);
    until(&monitor, "asks to need attention", || {
        frames::since(&monitor, mark).iter().any(toast)
    });
    let mark = monitor.received_total();
    monitor.send("\x06").unwrap();
    until(&monitor, "the jump to asks", || {
        collapsed::labelled(&monitor, "asks") && monitor.screen().contains("Acknowledged")
    });
    let frames = frames::since(&monitor, mark);
    let jumped = |frame: &&String| climon2_test_term::look::names(frame, "asks");
    for frame in frames.iter().filter(jumped) {
        assert!(!frame.contains(DIALOG), "jumped under the dialog:\n{frame}");
    }
    assert!(!monitor.screen().contains(DIALOG), "{}", monitor.screen());

    opens(&mut monitor);
    exited(monitor);
    finished(&package);
}
