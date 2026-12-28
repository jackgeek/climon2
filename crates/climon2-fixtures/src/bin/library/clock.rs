//! The library's hook clock, moved from inside the host (#99, #2167). A test
//! build's host names its file in `CLIMON2_CLIENT_CLOCK`, and the clock stands
//! still there until something here moves it; every library the host loads
//! reads the same file. A release archive's library has no hook clock and its
//! host names none, so there nothing here does anything: its limits run out
//! in real time.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

/// The variable naming the file of the library's hook clock.
const VARIABLE: &str = "CLIMON2_CLIENT_CLOCK";

/// One move at a time: a script's step and each fake daemon's thread may
/// move the clock, and [`pass`] reads what the last move left.
static MOVING: Mutex<()> = Mutex::new(());

/// Runs `act` on the clock's file, if the host has one: whether it has.
fn moving(act: impl FnOnce(&Path)) -> bool {
    let _one = MOVING.lock().unwrap_or_else(PoisonError::into_inner);
    let file = std::env::var_os(VARIABLE).map(PathBuf::from);
    file.as_deref().map(act).is_some()
}

/// Stands the clock still `millis` past its origin: whether there is one.
pub fn set(millis: u64) -> bool {
    moving(|file| write(file, millis))
}

/// Lets `millis` more pass on the clock.
pub fn pass(millis: u64) {
    moving(|file| write(file, standing(file) + millis));
}

/// How far past its origin the clock of `file` stands.
fn standing(file: &Path) -> u64 {
    let text = fs::read_to_string(file).expect("the clock is read");
    let millis = text.trim().strip_prefix('=').expect("a clock that stands");
    millis.parse().expect("milliseconds")
}

/// Replaces the file whole, so that no reading finds it half written.
fn write(file: &Path, millis: u64) {
    let staged = file.with_extension("staged");
    fs::write(&staged, format!("={millis}")).expect("the clock is written");
    fs::rename(&staged, file).expect("the clock is set");
}
