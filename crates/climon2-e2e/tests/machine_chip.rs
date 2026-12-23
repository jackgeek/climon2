//! #1474 (spec #1455): the Monitor layer of STA-10, with the list half of
//! SEL-04 and the remote halves of TST-05, CLP-01 and DRW-08. A packaged
//! hub monitor, linked to a packaged relay named `yak`, shows a session of
//! the relay and one of its own whose titles both start `yak: `. Only the
//! relay's sessions have a machine chip: the relay's name, padded a space
//! each side and drawn the other way about from the text beside it, in the
//! sessions list, the Delete confirmation, a copy toast and a link toast.
//! No title is drawn so, and the search still finds the relay's sessions by
//! its name. The small drawer shows the machine as plain bright black text
//! and the band shows none, and with `tui.theme.machine` set the chip is
//! drawn as it says. The link toast's border is rounded and in its label's
//! colour alone (#1492). The host is the test terminal, read cell by cell.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use base64::Engine;
use climon2_test_term::{AnsiColor, Cell, Color, Terminal, drawer, give_up, look};
use std::fs;
use support::{
    Package,
    pair::{HUB_SMALL, framed_monitor, hub_monitor, leave, lists, themed_monitor},
    remote::*,
};

/// The relay's session's title and the hub's own: each starts with the
/// relay's name and `: `, as a label with a machine in it once did.
const TITLES: [&str; 2] = ["yak: Web", "yak: Qux"];

/// The relay's name as a chip.
const CHIP: &str = " yak ";

/// What a link toast says of a relay whose link was lost.
const LOST: &str = "Link lost";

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
    // On a highlighted row the marker and the status label are plain runs,
    // with the cells beside a drawer that has no line at its edge.
    let own = |run: &String| run.trim().trim_start_matches('▶').trim().to_owned();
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
/// title, and this machine's has no chip. When the relay is lost, the link
/// toast starts with its chip.
#[test]
fn sta_10_only_a_remote_sessions_machine_is_a_chip() {
    let (hub, mut relay) = linked(&["yak"]);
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

    // A link toast: the relay's chip, then the label its rows now show.
    relay.kill();
    give_up::wait_for("the link toast after the relay's chip", || {
        let screen = monitor.screen();
        let lost = screen.lines().enumerate();
        let mut lost = lost.filter(|(_, line)| line.contains(LOST));
        lost.any(|(row, _)| apart(&monitor, row, LOST).is_some_and(|runs| runs == [CHIP]))
            .then_some(())
    });
    relay.start_again();

    leave(monitor);
    finish(&hub);
    finish(&relay.package);
    relay.stopped();
    hub.assert_clean();
}

/// The text of those of `cells` that `kept` keeps.
fn text_of(cells: &[Cell], kept: impl Fn(&Cell) -> bool) -> String {
    let kept = cells.iter().filter(|cell| kept(cell));
    kept.map(|cell| cell.text.as_str()).collect()
}

/// The third line, across the small drawer, of the row of the relay's kept
/// session, which is not the selected one, once the drawer has slid in
/// whole: `None` until then.
fn small_machine(terminal: &Terminal) -> Option<Vec<Cell>> {
    let columns = HUB_SMALL;
    let screen = terminal.screen();
    (look::small_drawer(&screen) == Some(columns)).then_some(())?;
    let rows = look::small_rows(&screen, columns);
    let kept = |row: &look::SmallRow| !row.selected && row.status == "Idle" && row.third == "yak";
    let row = rows.into_iter().find(kept)?;
    Some(terminal.cells(row.at + 2)[..columns].to_vec())
}

/// STA-10 at the Monitor layer, where no chip is drawn and where the
/// setting draws it. With chrome on and a session of the relay selected,
/// the band names it by its title alone, with no machine before it and
/// nothing reversed, and the small
/// drawer shows the machine of the relay's other session as plain bright
/// black text: nothing in that line is reversed. A monitor whose
/// `tui.theme.machine` is bold and not inverted draws the list's chip bold,
/// padded as before, and reversed no more than the title beside it.
#[test]
fn sta_10_the_band_and_small_drawer_have_no_chip_and_the_setting_styles_it() {
    let (hub, relay) = linked(&["yak"]);
    copying(&relay.package, TITLES[0], "web");
    let all: [&[&str]; 2] = [&["Running", "yak", TITLES[0]], &["Idle", "yak", RELAYED]];
    let mut monitor = framed_monitor(&hub);
    lists(&mut monitor, &all);
    monitor.send("\x1b\x1b[I").unwrap();
    enter(&mut monitor, "Web");
    // Prefix-free Ctrl+S shows the drawers, the small one beside the session.
    monitor.send("\x13").unwrap();
    let machine = give_up::wait_for("the small drawer naming the machine", || {
        small_machine(&monitor)
    });
    assert_eq!(text_of(&machine, |cell| cell.rendition.inverse), "");
    let muted = |cell: &Cell| cell.foreground == Color::Ansi(AnsiColor::BrightBlack);
    assert_eq!(text_of(&machine, muted), "yak", "{machine:?}");
    let band = monitor.cells(0);
    let shown = text_of(&band, |_| true);
    // The links slot, at the band's other end, names the relay as its own
    // plain text; the label has no machine before it.
    let before = shown
        .split(TITLES[0])
        .next()
        .filter(|_| shown.contains(TITLES[0]));
    assert_eq!(
        before.map(|text| text.contains("yak")),
        Some(false),
        "{shown}"
    );
    assert_eq!(text_of(&band, |cell| cell.rendition.inverse), "", "{shown}");
    leave(monitor);

    let tui = serde_json::json!({ "theme": { "machine": { "inverted": false, "bold": true } } });
    let mut monitor = themed_monitor(&hub, tui, false);
    lists(&mut monitor, &all);
    give_up::wait_for("a bold chip, reversed no more than its row", || {
        bold_chip(&monitor).then_some(())
    });

    leave(monitor);
    finish(&relay.package);
    relay.stopped();
    hub.assert_clean();
}

/// Whether the chip alone is bold, and reversed no more than the title
/// beside it, in the row of one of the relay's two sessions. The monitor
/// selects one of them itself, whichever it lists first, and draws the
/// selected session's whole row bold (#2019): the other row is the one
/// that shows what the setting does.
fn bold_chip(monitor: &Terminal) -> bool {
    [TITLES[0], RELAYED].iter().any(|title| {
        let Some(row) = row_of(monitor, title) else {
            return false;
        };
        let bold = text_of(&monitor.cells(row), |cell| cell.rendition.bold);
        bold == CHIP && apart(monitor, row, title).is_some_and(|runs| runs.is_empty())
    })
}

/// The border cells of the link toast ` yak ` then `Link lost` where
/// `terminal` shows it whole, rounded, from its top-left corner along its
/// top, then its sides, then its bottom: `None` until then.
fn link_toast(terminal: &Terminal) -> Option<Vec<Cell>> {
    let said = format!("│ {CHIP} {LOST} │");
    let row = row_of(terminal, &said)?;
    let cells = terminal.cells(row);
    let line = text_of(&cells, |_| true);
    let left = line[..line.find(&said)?].chars().count();
    let right = left + said.chars().count() - 1;
    let across = |row: usize| terminal.cells(row)[left..=right].to_vec();
    let (top, bottom) = (across(row - 1), across(row + 1));
    let edge = "─".repeat(right - left - 1);
    let whole = text_of(&top, |_| true) == format!("╭{edge}╮")
        && text_of(&bottom, |_| true) == format!("╰{edge}╯");
    let sides = [cells[left].clone(), cells[right].clone()];
    whole.then(|| [top, sides.to_vec(), bottom].concat())
}

/// TST-08, LNK-08 at the Monitor layer (#1492): when the relay is lost, the
/// link toast has a rounded border in the colour of `Link lost`: red by
/// default, and the colour `tui.theme.status.link_lost` sets, of which the
/// border takes neither the bold, the inversion nor any fill. Both
/// monitors of the home are linked when the relay goes.
#[test]
fn tst_08_a_link_toasts_border_is_in_its_labels_colour_alone() {
    let (hub, mut relay) = linked(&["yak"]);
    let animation = serde_json::json!({ "toast_hold": 5000 });
    let plain = serde_json::json!({ "animation_ms": animation });
    let label = serde_json::json!({ "color": "magenta", "bold": true, "inverted": true });
    let set = serde_json::json!({
        "animation_ms": animation,
        "theme": { "status": { "link_lost": label } },
    });
    let mut monitors = [
        (themed_monitor(&hub, plain, false), AnsiColor::Red),
        (themed_monitor(&hub, set, false), AnsiColor::Magenta),
    ];
    for (monitor, _) in &mut monitors {
        lists(monitor, &[&["yak", RELAYED]]);
    }
    relay.kill();
    // Both toasts show for the same seconds, so each poll looks at both.
    let mut seen = [false; 2];
    give_up::wait_for(
        "each link toast's border in its label's colour alone",
        || {
            for (seen, (monitor, colour)) in seen.iter_mut().zip(&monitors) {
                let alone = |cell: &Cell| {
                    cell.foreground == Color::Ansi(*colour)
                        && cell.background == Color::Default
                        && !cell.rendition.bold
                        && !cell.rendition.inverse
                };
                *seen |= link_toast(monitor).is_some_and(|border| border.iter().all(alone));
            }
            (seen == [true; 2]).then_some(())
        },
    );
    relay.start_again();
    for (monitor, _) in monitors {
        leave(monitor);
    }
    finish(&relay.package);
    relay.stopped();
    hub.assert_clean();
}
