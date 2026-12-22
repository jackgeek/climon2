//! A relay's link invitation as its pair box shows it, read off a screen
//! that is drawn while it is read (#1116).
//!
//! A relay draws a frame cell by cell, top row first, and only the cells
//! that changed. A screen read meanwhile can show a pair box that is half
//! of one frame and half of the next: a PIN whose first digits are the new
//! invitation's and whose last are the revoked one's reads as a whole PIN,
//! and pairing with it fails as a wrong PIN. How long a frame takes to
//! arrive is not bounded on a busy machine, so no pause tells a whole PIN
//! from a half-drawn one. What does is the order a relay draws in:
//!
//! - A frame is drawn whole before the relay reads its next key, and a
//!   frame's rows arrive top to bottom.
//! - The box's rows are the PIN, then the address, then the time left.
//!
//! So a PIN is whole once a row under it has been drawn after it: the
//! address row, where no box was shown before the pair key, or else a
//! change of the time left seen after the new PIN first showed. The time
//! left changes every second, so that wait is short.

use crate::Terminal;
use std::{cell::RefCell, io};

/// What a pair box's PIN row, address row and time-left row start with.
const PIN: &str = "│ PIN ";
const ADDRESS: &str = "│ Address ";
const EXPIRES: &str = "│ Expires in ";
/// What the address row ends with.
const HINT: &str = " (a hint)";
/// How many characters a PIN is shown in: `1234-5678`.
const SHOWN: usize = 9;
/// Where the hyphen stands among them.
const HYPHEN: usize = 4;

/// The PIN the pair box on `screen` shows: eight digits in two groups.
/// None while no box is open, or while its PIN row is half drawn over
/// something else.
pub fn pin_shown(screen: &str) -> Option<String> {
    let at = screen.find(PIN)? + PIN.len();
    let shown: Vec<char> = screen[at..].chars().take(SHOWN).collect();
    let grouped = |(index, shown): (usize, &char)| match index {
        HYPHEN => *shown == '-',
        _ => shown.is_ascii_digit(),
    };
    (shown.len() == SHOWN && shown.iter().enumerate().all(grouped))
        .then(|| shown.into_iter().collect())
}

/// Whether `screen` shows either no pair box's PIN row or a whole one, so
/// that [`pin_shown`] says which PIN, if any, the next pair key revokes. A
/// box being moved to other rows shows neither for a moment.
fn settled(screen: &str) -> bool {
    !screen.contains(PIN) || pin_shown(screen).is_some()
}

/// Whether `screen` shows a pair box's address row, drawn to its end.
fn addressed(screen: &str) -> bool {
    let row = |row: &str| row.find(ADDRESS).is_some_and(|at| row[at..].contains(HINT));
    screen.lines().any(row)
}

/// The time-left row of the pair box on `screen`, from its text to the
/// box's edge: what stands beside the box changes on its own.
fn expires(screen: &str) -> Option<&str> {
    let at = screen.find(EXPIRES)? + EXPIRES.len();
    screen[at..].split(['│', '\n']).next()
}

/// One press of the pair key, from the screen before it to the new PIN.
pub struct Minting {
    /// The PIN shown before the key, which the key revokes.
    before: Option<String>,
    /// The time-left row of the first screen that showed a new PIN.
    first: RefCell<Option<Option<String>>>,
}

impl Minting {
    /// The pair key is about to be pressed on a relay whose screen is
    /// `screen`. None while `screen` does not say which PIN the key
    /// revokes: a box being drawn on other rows.
    pub fn after(screen: &str) -> Option<Self> {
        settled(screen).then(|| Self {
            before: pin_shown(screen),
            first: RefCell::default(),
        })
    }

    /// The new invitation's PIN, once `screen` shows it whole; `screen` is
    /// each screen read after the key, in the order they were read.
    pub fn pin(&self, screen: &str) -> Option<String> {
        let pin = pin_shown(screen).filter(|pin| Some(pin) != self.before.as_ref())?;
        if !addressed(screen) {
            return None;
        }
        // No box before: this address row was drawn after the PIN row.
        if self.before.is_none() {
            return Some(pin);
        }
        let expires = expires(screen).map(str::to_owned);
        let mut first = self.first.borrow_mut();
        let first = first.get_or_insert_with(|| expires.clone());
        (*first != expires).then_some(pin)
    }
}

/// Waits until `find` gives something of `terminal`'s screen, and gives
/// it: found on the very screen that was read, not on a later one.
fn found<T>(terminal: &mut Terminal, find: impl Fn(&str) -> Option<T>) -> io::Result<T> {
    let found = RefCell::new(None);
    terminal.wait_for_screen(|screen| {
        *found.borrow_mut() = find(screen);
        found.borrow().is_some()
    })?;
    Ok(found.into_inner().expect("the wait ended on a find"))
}

/// Presses the pair key on the relay in `terminal` and gives the new
/// invitation's PIN once the screen shows it whole. Each wait gives up only
/// as give-up code does.
pub fn mint(terminal: &mut Terminal) -> io::Result<String> {
    mint_after(terminal, "")
}

/// [`mint`], with `typed` sent before the pair key in the same write.
pub fn mint_after(terminal: &mut Terminal, typed: &str) -> io::Result<String> {
    let minting = found(terminal, Minting::after)?;
    terminal.send(format!("{typed}p"))?;
    found(terminal, |screen| minting.pin(screen))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pair box showing `pin` with `left` to go.
    fn boxed(pin: &str, left: &str) -> String {
        format!(
            "  ┌ Link invitation ─────────────────┐\n\
             \x20 │ PIN {pin}                     │\n\
             \x20 │ Address 127.0.0.1:7222 (a hint)   │\n\
             \x20 │ Expires in {left} · 3 attempts left │\n\
             \x20 └──────────────────────────────────┘\n"
        )
    }

    /// The pair key pressed on `screen`, which is settled.
    fn after(screen: &str) -> Minting {
        Minting::after(screen).unwrap()
    }

    /// The box's PIN is eight digits in two groups; a row half drawn over
    /// something else, or none, gives none.
    #[test]
    fn the_pin_is_read_only_from_a_whole_pin_row() {
        assert_eq!(
            pin_shown(&boxed("1234-5678", "5:00")),
            Some("1234-5678".to_owned())
        );
        for half in [
            "│ PIN 1234-56",
            "│ PIN 1234-────",
            "│ PIN 1234 5678 │",
            "│ PIN 123456789 │",
            "│ PIN 1234-567x │",
            "│ PIN x234-5678 │",
            "no box",
        ] {
            assert_eq!(pin_shown(half), None, "{half:?}");
        }
    }

    /// A screen says which PIN the pair key revokes once it shows a whole
    /// PIN row or none: not while a box is drawn on other rows.
    #[test]
    fn a_screen_is_settled_with_a_whole_pin_row_or_none() {
        assert!(Minting::after("Listening on 127.0.0.1:7222").is_some());
        assert!(Minting::after(&boxed("1234-5678", "5:00")).is_some());
        assert!(Minting::after("  │ PIN 1234-──────┐").is_none());
    }

    /// Where no box was shown, the PIN is whole once the address row under
    /// it is drawn: until then the PIN row may still be drawn over what
    /// was there, digits included.
    #[test]
    fn a_first_pin_is_whole_once_its_address_row_is_drawn() {
        let minting = after("Listening on 127.0.0.1:7222");
        assert_eq!(minting.pin("  │ PIN 1234-5670\n"), None);
        assert_eq!(minting.pin("  │ PIN 1234-56"), None);
        let half = boxed("1234-5678", "5:00").replace(" (a hint)", "");
        assert_eq!(minting.pin(&half), None);
        let whole = boxed("1234-5678", "5:00");
        assert_eq!(minting.pin(&whole), Some("1234-5678".to_owned()));
    }

    /// Over a box already shown, a PIN that differs from the one before
    /// may be half new and half old. It is whole once the time left has
    /// changed since it first showed: that row is drawn after the PIN's.
    #[test]
    fn a_new_pin_over_an_old_one_is_whole_once_the_time_left_changes() {
        let minting = after(&boxed("1234-5678", "4:37"));
        assert_eq!(minting.pin(&boxed("1234-5678", "4:36")), None, "the old");
        assert_eq!(minting.pin(&boxed("8765-5678", "4:36")), None, "half");
        assert_eq!(minting.pin(&boxed("8765-5678", "4:36")), None, "half");
        assert_eq!(
            minting.pin(&boxed("8765-4321", "5:00")),
            Some("8765-4321".to_owned())
        );
    }

    /// A whole new PIN whose frame was read at once is known to be whole
    /// at the next second's frame, and an old PIN never is the new one,
    /// however the time left moves.
    #[test]
    fn a_new_pin_read_whole_is_given_once_the_time_left_moves_on() {
        let minting = after(&boxed("1234-5678", "5:00"));
        assert_eq!(minting.pin(&boxed("8765-4321", "5:00")), None);
        assert_eq!(minting.pin(&boxed("1234-5678", "4:59")), None);
        assert_eq!(minting.pin(&boxed("8765-4321", "5:00")), None);
        assert_eq!(
            minting.pin(&boxed("8765-4321", "4:59")),
            Some("8765-4321".to_owned())
        );
    }

    /// What a relay draws beside its box is no part of the time left: an
    /// event line that changes there says nothing of the box.
    #[test]
    fn what_stands_beside_the_box_is_not_its_time_left() {
        let minting = after(&boxed("1234-5678", "5:00"));
        let beside =
            |event: &str| boxed("8765-5678", "5:00").replace("left │", &format!("left │ {event}"));
        assert_eq!(minting.pin(&beside("12:00:01 linked")), None);
        assert_eq!(minting.pin(&beside("12:00:02 link lost")), None);
    }

    /// A box redrawn on other rows shows its time-left row late: the row
    /// appearing is a change like any other, and a screen without the
    /// address row gives no PIN.
    #[test]
    fn a_box_moved_to_other_rows_gives_its_pin_once_its_rows_are_drawn() {
        let minting = after(&boxed("1234-5678", "4:37"));
        let whole = boxed("8765-4321", "5:00");
        let rows: Vec<&str> = whole.lines().collect();
        assert_eq!(minting.pin(&rows[..2].join("\n")), None, "no address");
        assert_eq!(minting.pin(&rows[..3].join("\n")), None, "no time left");
        assert_eq!(minting.pin(&whole), Some("8765-4321".to_owned()));
    }
}
