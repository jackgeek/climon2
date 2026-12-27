//! What the links dialog's suites share: the relay stand-ins they pair with
//! and the waits on what the dialog shows of them.
use super::{
    Package, found,
    pair::{links_file, pair_piped},
    stand_in::StandInRelay,
};
use climon2_link::{Advertisement, Link, Next, RelayClose, RelayEnd, RelayRecord, Session};
use climon2_test_term::{
    Terminal,
    dialog::{LINKS, boxed},
    give_up,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// A session a stand-in advertises, running `command`.
pub fn advertised(last: u8, command: &str) -> Advertisement {
    let mut id = [0x5d; 16];
    id[6] = 0x40;
    id[8] = 0x80;
    id[15] = last;
    Advertisement::Session(Session {
        id,
        encoding: 1,
        command: command.as_bytes().to_vec(),
        arguments: Vec::new(),
        working_directory: b"/".to_vec(),
        depth: 1,
        created_at: *b"2026-11-27T09:30:00.000Z",
        release: "0.0.0-stand-in".to_owned(),
    })
}

/// Pairs `hub` with the stand-in `relay`, as `c2 monitor pair` does.
pub fn paired(hub: &Package, relay: &StandInRelay) {
    let pin = format!("{}\n", relay.pin());
    let output = pair_piped(hub, &relay.address().to_string(), &pin, &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Waits until the box titled `title` holds a line starting with each of
/// `wanted`, and gives its lines on the screen that held them (#1170).
pub fn shows(monitor: &mut Terminal, title: &str, wanted: &[&str]) -> Vec<String> {
    let holding = |screen: &str| {
        boxed(screen, title).filter(|lines| {
            wanted
                .iter()
                .all(|text| lines.iter().any(|line| line.starts_with(text)))
        })
    };
    found(monitor, holding)
        .unwrap_or_else(|_| panic!("{wanted:?} never in {title:?}:\n{}", monitor.screen()))
}

/// Waits until the links dialog's table row for `name` reads `cells`,
/// each cell in order, padded as its column is.
pub fn row(monitor: &mut Terminal, cells: &[&str]) {
    let line = table_row(cells);
    shows(monitor, LINKS, &[&line]);
}

/// The table row whose cells are `cells`, padded as the dialog pads them.
pub fn table_row(cells: &[&str]) -> String {
    // Every state but `Linked` is a status label, padded one space each
    // side (#1473); the heading is not.
    let shown = |cells: &[&str]| -> Vec<String> {
        let state = |(at, cell): (usize, &&str)| match (at, *cell) {
            (1, state) if !["Linked", "STATE"].contains(&state) => format!(" {state} "),
            (_, cell) => cell.to_owned(),
        };
        cells.iter().enumerate().map(state).collect()
    };
    // STATE holds `Disconnected` and a space each side (#1473).
    let widths = [20, 14, 14, 21, 11];
    let padded: Vec<_> = shown(cells)
        .iter()
        .zip(widths)
        .map(|(cell, width)| format!("{cell:width$}"))
        .collect();
    padded.join("  ").trim_end().to_owned()
}

/// Opens the links dialog with Ctrl+L.
pub fn open(monitor: &mut Terminal) -> Vec<String> {
    monitor.send("\x1b\x1b[I\x0c").unwrap();
    shows(monitor, LINKS, &["[ P Pair ]"])
}

/// A bare Escape, which a modal takes once the next byte arrives: here a
/// focus report, which is never a key.
pub const ESCAPE: &str = "\x1b\x1b[I";

/// Closes the links dialog with Escape, and waits until it has gone.
pub fn close(monitor: &mut Terminal) {
    monitor.send(ESCAPE).unwrap();
    let gone = |screen: &str| !screen.contains("╭─ links ");
    if monitor.wait_for_screen(gone).is_err() {
        panic!("the dialog stayed:\n{}", monitor.screen());
    }
}

/// Waits until `button` alone is focused in the box titled `title`: bold,
/// and reversed on this host, which reports no colours.
pub fn focused(monitor: &mut Terminal, title: &str, button: &str) {
    shows(monitor, title, &["[ "]);
    give_up::wait_for(&format!("{button:?} focused"), || {
        let screen = monitor.screen();
        let row = screen.lines().position(|line| line.contains(button))?;
        let cells = monitor.cells(row).into_iter();
        let look = cells.filter(|cell| cell.rendition.bold && cell.rendition.inverse);
        (look.map(|cell| cell.text).collect::<String>() == button).then_some(())
    });
}

/// The names `hub` remembers, in order.
pub fn names(hub: &Package) -> Vec<String> {
    let relays = links_file(hub, "relays.json").unwrap();
    let relays = relays["relays"].as_array().unwrap().iter();
    relays
        .map(|relay| relay["name"].as_str().unwrap().to_owned())
        .collect()
}

/// A stand-in that advertises `advertised` on each link and closes the
/// link as its user's cut does once `cut` is raised. As a real relay is
/// once cut, it is on hold from then on (#824).
pub fn cutting(advertised: Advertisement, cut: &Arc<AtomicBool>) -> StandInRelay {
    ending(advertised, Some(RelayClose::Cut), cut)
}

/// A stand-in that advertises `advertised` on each link and, once `ended`
/// is raised, closes the link with `reason`, or drops it without a word.
/// From then on it is on hold: it refuses every link after its pairing's
/// first and one hub monitor's (#824). Were a later link established, its
/// fresh snapshot, with nothing advertised, would leave the relay no rows.
pub fn ending(
    advertised: Advertisement,
    reason: Option<RelayClose>,
    ended: &Arc<AtomicBool>,
) -> StandInRelay {
    let ended = Arc::clone(ended);
    StandInRelay::refusing_after(2, RelayClose::OnHold, move || {
        let ended = Arc::clone(&ended);
        let mut unsaid = Some(advertised.clone());
        let mut closed = false;
        Box::new(move |end: &mut RelayEnd| {
            if closed || !matches!(end.link(), Link::Established(_)) {
                return Next::Wait;
            }
            if ended.load(Ordering::Relaxed) {
                closed = true;
                let Some(reason) = reason else {
                    return Next::Stop;
                };
                end.close(reason).unwrap();
                return Next::Step;
            }
            let Some(advertisement) = unsaid.take() else {
                return Next::Wait;
            };
            end.send(&RelayRecord::Advertisement(advertisement))
                .unwrap();
            Next::Step
        })
    })
}
