//! #1474 (spec #1455): the Monitor layer of STA-10, with the list half of
//! SEL-04 and the remote halves of TST-05, CLP-01 and DRW-08. A packaged
//! hub monitor, linked to a packaged relay named `yak`, shows a session of
//! the relay and one of its own whose titles both start `yak: `. Only the
//! relay's sessions have a machine chip: the relay's name, padded a space
//! each side and drawn the other way about from the text beside it, in the
//! sessions list, the Delete confirmation and a copy toast. No title is
//! drawn so, and the search still finds the relay's sessions by its name.
//! The host is the test terminal, read cell by cell.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use base64::Engine;
use climon2_test_term::{Terminal, drawer, give_up};
use std::fs;
use support::{
    Package,
    pair::{hub_monitor, leave, lists},
    remote::*,
};

/// The relay's session's title and the hub's own: each starts with the
/// relay's name and `: `, as a label with a machine in it once did.
const TITLES: [&str; 2] = ["yak: Web", "yak: Qux"];

/// The relay's name as a chip.
const CHIP: &str = " yak ";

/// A kept session titled `title`, reporting Running, that prints whatever
/// `$HOME/<stem>.copy` holds, then removes it, until `$HOME/finish`
/// exists.
fn copying(package: &Package, title: &str, stem: &str) -> String {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/{stem}.copy\" ]; then cat \"$HOME/{stem}.copy\"; \
         rm \"$HOME/{stem}.copy\"; fi; sleep 0.05; done"
    );
    kept(package, &script)
}

/// Has the [`copying`] session of `stem` copy `text`.
fn copy(package: &Package, stem: &str, text: &[u8]) {
    let home = package.isolation.home();
    let encoded = base64::engine::general_purpose::STANDARD.encode(text);
    let staged = home.join(format!("{stem}.copy.new"));
    fs::write(&staged, format!("\x1b]52;c;{encoded}\x1b\\")).unwrap();
    fs::rename(staged, home.join(format!("{stem}.copy"))).unwrap();
}

/// The first host row of `terminal` under its top row that shows `text`.
/// The top row is the band, which names the selected session.
fn row_of(terminal: &Terminal, text: &str) -> Option<usize> {
    let screen = terminal.screen();
    let found = screen.lines().enumerate().skip(1);
    found
        .filter(|(_, line)| line.contains(text))
        .map(|(row, _)| row)
        .next()
}

/// What stands apart from `text` in `terminal`'s row `row`: each run of
/// cells drawn the other way about from `text`'s first cell, reversed
/// where it is plain and plain where it is reversed, between the vertical
/// lines either side of `text`. A status label, which a highlighted row
/// leaves plain, the selected row's marker and blank runs are left out. `None`
/// while the row does not show `text`.
fn apart(terminal: &Terminal, row: usize, text: &str) -> Option<Vec<String>> {
    let cells = terminal.cells(row);
    let mut shown = String::new();
    let mut at = Vec::new();
    for (index, cell) in cells.iter().enumerate() {
        shown.push_str(&cell.text);
        at.resize(shown.len(), index);
    }
    let start = at[shown.find(text)?];
    let line = |index: &usize| cells[*index].text == "│";
    let left = (0..start).rev().find(line).map_or(0, |index| index + 1);
    let right = (start..cells.len()).find(line).unwrap_or(cells.len());
    let base = cells[start].rendition.inverse;
    let mut runs = vec![String::new()];
    for cell in &cells[left..right] {
        if cell.rendition.inverse == base {
            runs.push(String::new());
        } else {
            runs.last_mut().unwrap().push_str(&cell.text);
        }
    }
    // On a highlighted row the marker's column and the status label, side
    // by side, are one plain run, with the cells beside a drawer that has
    // no line at its edge.
    let own = |run: &String| run.trim().trim_start_matches('▌').trim().to_owned();
    let kept = |run: &String| !["", "Running", "Idle"].contains(&own(run).as_str());
    Some(runs.into_iter().filter(kept).collect())
}

/// Waits until the row of `terminal` that shows `text` has exactly `chips`
/// standing apart from that text.
fn chips_beside(terminal: &Terminal, text: &str, chips: &[&str]) {
    let what = format!("{chips:?} alone apart from {text:?}");
    // What stood apart instead is printed as it changes, for a failure.
    let mut last = None;
    give_up::wait_for(&what, || {
        let row = row_of(terminal, text)?;
        let runs = apart(terminal, row, text)?;
        if last.as_ref() != Some(&runs) {
            println!("apart from {text:?} in row {row}: {runs:?}");
            last = Some(runs.clone());
        }
        (runs == chips).then_some(())
    });
}

/// Waits until `terminal` no longer shows `text`.
fn gone(terminal: &mut Terminal, text: &str) {
    let hidden = |screen: &str| !screen.contains(text);
    terminal
        .wait_for_screen(hidden)
        .unwrap_or_else(|_| panic!("{text:?} stayed:\n{}", terminal.screen()));
}

/// The Delete confirmation of the one row the search `text` lists, asked
/// for from the large drawer: its label has exactly `chips` standing apart
/// from it, on the line under the dialog's title. Cancel, focused first,
/// then returns to the drawer, and the search is cleared.
fn confirmation(monitor: &mut Terminal, text: &str, chips: &[&str]) {
    monitor.send(text).unwrap();
    lists(monitor, &[&["Running", text]]);
    monitor.send("\x1b[B").unwrap();
    give_up::wait_for(&format!("{text} highlighted"), || {
        let large = drawer::open(monitor)?;
        let texts = drawer::highlighted_texts(monitor, &large);
        texts.iter().any(|row| row.contains(text)).then_some(())
    });
    monitor.send("\x1b[3~").unwrap();
    let what = format!("the confirmation naming {text:?} with {chips:?}");
    give_up::wait_for(&what, || {
        let row = row_of(monitor, "Delete session")? + 1;
        (apart(monitor, row, text)? == chips).then_some(())
    });
    monitor.send("\r").unwrap();
    gone(monitor, "Delete session");
    monitor.send("\x7f".repeat(text.len())).unwrap();
}

/// STA-10 at the Monitor layer, with SEL-04's list, TST-05, CLP-01 and
/// DRW-08 for a remote session. The sessions list draws the relay's name as
/// a chip on each of the relay's rows and nothing in the machine cell of
/// this machine's row, though both titles start `yak: `. Searching for the
/// relay's name with part of a command lists the relay's session alone, so
/// the search still matches the machine. The Delete confirmation names the
/// relay's session after its chip and this machine's with none. A copy in
/// each session raises a toast: the relay's starts with the chip, then the
/// title, and this machine's has no chip.
#[test]
fn sta_10_only_a_remote_sessions_machine_is_a_chip() {
    let (hub, relay) = linked(&["yak"]);
    copying(&relay.package, TITLES[0], "web");
    copying(&hub, TITLES[1], "qux");
    let mut monitor = hub_monitor(&hub);
    lists(
        &mut monitor,
        &[
            &["Running", "yak", TITLES[0]],
            &["yak", RELAYED],
            &["Running", TITLES[1]],
        ],
    );
    chips_beside(&monitor, TITLES[0], &[CHIP]);
    chips_beside(&monitor, RELAYED, &[CHIP]);
    chips_beside(&monitor, TITLES[1], &[]);

    monitor.send("yak/bin").unwrap();
    lists(&mut monitor, &[&["yak", RELAYED]]);
    monitor.send("\x7f".repeat(7)).unwrap();

    confirmation(&mut monitor, "Web", &[CHIP]);
    confirmation(&mut monitor, "Qux", &[]);

    monitor.send("\x1b\x1b[I").unwrap();
    enter(&mut monitor, "Web");
    copy(&relay.package, "web", b"Hello");
    let copied = |title: &str| format!("{title}: copied 5 B");
    chips_beside(&monitor, &copied(TITLES[0]), &[CHIP]);
    gone(&mut monitor, &copied(TITLES[0]));
    copy(&hub, "qux", b"Hello");
    chips_beside(&monitor, &copied(TITLES[1]), &[]);

    leave(monitor);
    finish(&hub);
    finish(&relay.package);
    relay.stopped();
    hub.assert_clean();
}
