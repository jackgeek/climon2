//! How the Windows installer puts a staged version folder in place of the
//! installed one, which Windows cannot do in one step (#1280): the installed
//! folder is renamed aside, then the staged one is renamed in.
//!
//! Another program that has a file in a folder open, such as a virus
//! scanner, refuses its rename for as long as it holds the file. Each rename
//! is therefore tried again for up to a second, on the error codes the key
//! store waits on (ADR 0013, decisions 3 and 4). If the staged folder still
//! cannot be renamed in, the installed one is renamed back; if that fails
//! too, it stays where it is and the error says where. The folder aside is
//! never inside the staging folder, whose clean-up deletes all it holds.
//!
//! Only Windows swaps folders so. The rules are here, apart from the rest of
//! its installer, so that every platform's tests prove them on renames they
//! refuse and a clock they move. The key store's own retry is in
//! `climon2-platform`, which the installer may not depend on (ADR 0004).

use std::{
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

/// How long the renames of one swap are tried again, all told. Renaming the
/// installed folder back gets as long again.
const RETRY_FOR: Duration = Duration::from_secs(1);
/// How long a swap rests between two tries.
const RETRY_EVERY: Duration = Duration::from_millis(10);
/// What a program that holds a file makes a rename fail with:
/// `ERROR_ACCESS_DENIED`, `ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`.
const HOLDERS: [i32; 3] = [5, 32, 33];

/// The renames a swap makes and the clock it waits on.
pub(crate) trait Disk {
    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()>;
    /// The time now, counted from any fixed moment.
    fn now(&self) -> Duration;
    /// Lets `rest` pass.
    fn pause(&mut self, rest: Duration);
}

/// The real disk, on the process's clock.
pub(crate) struct Real(Instant);

impl Real {
    pub(crate) fn new() -> Self {
        Self(Instant::now())
    }
}

impl Disk for Real {
    fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn pause(&mut self, rest: Duration) {
        std::thread::sleep(rest);
    }
}

/// Puts the version folder `staged` at `installed`. One installed there
/// waits at `aside` meanwhile, and stays there once the new one is in place,
/// for [`clear`]. A failure leaves the installed one in place, or names
/// where it is.
pub(crate) fn place(
    disk: &mut impl Disk,
    staged: &Path,
    installed: &Path,
    aside: &Path,
) -> io::Result<()> {
    let until = disk.now() + RETRY_FOR;
    if installed.try_exists()? {
        set_aside(disk, until, installed, aside)?;
    }
    rename(disk, until, staged, installed).map_err(|error| put_back(disk, installed, aside, &error))
}

/// Deletes the folder an earlier install left aside, if it left one.
pub(crate) fn clear(aside: &Path) -> io::Result<()> {
    match fs::remove_dir_all(aside) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Renames the installed folder aside, in place of one left there.
fn set_aside(
    disk: &mut impl Disk,
    until: Duration,
    installed: &Path,
    aside: &Path,
) -> io::Result<()> {
    clear(aside)
        .and_then(|()| rename(disk, until, installed, aside))
        .map_err(|error| {
            let what = format!("cannot replace {}: {error}", installed.display());
            io::Error::new(error.kind(), format!("{what}; nothing was changed"))
        })
}

/// What an install that could not rename the new folder in, for `error`,
/// reports once it has tried to rename the folder at `aside`, if there is
/// one, back.
fn put_back(disk: &mut impl Disk, installed: &Path, aside: &Path, error: &io::Error) -> io::Error {
    let until = disk.now() + RETRY_FOR;
    let old = match rename(disk, until, aside, installed) {
        Ok(()) => "; the version that was installed is back in its place".to_owned(),
        Err(back) if back.kind() == io::ErrorKind::NotFound => String::new(),
        Err(back) => format!(
            "; the version that was installed is kept in {}, because it could not be moved back: \
             {back}",
            aside.display()
        ),
    };
    let what = format!("cannot put {} in place: {error}", installed.display());
    io::Error::new(error.kind(), what + &old)
}

/// Renames `from` to `to`, again while a holder refuses it and `until` has
/// not come. Then the last try's own error stands.
fn rename(disk: &mut impl Disk, until: Duration, from: &Path, to: &Path) -> io::Result<()> {
    loop {
        match disk.rename(from, to) {
            Err(error) if held(&error) && disk.now() < until => disk.pause(RETRY_EVERY),
            outcome => return outcome,
        }
    }
}

/// Whether a program that holds a file explains `error`.
fn held(error: &io::Error) -> bool {
    error
        .raw_os_error()
        .is_some_and(|code| HOLDERS.contains(&code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const START: Duration = Duration::from_secs(7);
    const MILLISECOND: Duration = Duration::from_millis(1);
    const SECOND: Duration = Duration::from_secs(1);

    /// A home with a staged version folder, whose one file says which
    /// version each folder is.
    struct Home(tempfile::TempDir);

    impl Home {
        /// A home with a "new" version in the folder `staged`, and an "old"
        /// one in each folder of `old`.
        fn new(old: &[&str]) -> Self {
            let home = Self(tempfile::tempdir().unwrap());
            home.holds("staged", "new");
            for folder in old {
                home.holds(folder, "old");
            }
            home
        }

        fn holds(&self, folder: &str, version: &str) {
            fs::create_dir(self.path(folder)).unwrap();
            fs::write(self.path(folder).join("version"), version).unwrap();
        }

        fn path(&self, folder: &str) -> PathBuf {
            self.0.path().join(folder)
        }

        /// The version in each folder of the home, by the folder's name.
        fn versions(&self) -> Vec<(String, String)> {
            let mut versions: Vec<_> = fs::read_dir(self.0.path())
                .unwrap()
                .map(|folder| {
                    let folder = folder.unwrap();
                    let version = fs::read_to_string(folder.path().join("version")).unwrap();
                    (folder.file_name().into_string().unwrap(), version)
                })
                .collect();
            versions.sort();
            versions
        }

        #[track_caller]
        fn assert(&self, versions: &[(&str, &str)]) {
            let expected: Vec<_> = versions
                .iter()
                .map(|(folder, version)| (folder.to_string(), version.to_string()))
                .collect();
            assert_eq!(self.versions(), expected);
        }

        fn place(&self, disk: &mut Holders) -> io::Result<()> {
            let [staged, installed, aside] =
                ["staged", "installed", "aside"].map(|folder| self.path(folder));
            place(disk, &staged, &installed, &aside)
        }
    }

    /// A disk on which programs hold folders, on a clock only the swap's
    /// rests move.
    struct Holders {
        now: Duration,
        /// Each folder held, until when after the start, and the error code
        /// its rename fails with.
        held: Vec<(&'static str, Duration, i32)>,
    }

    impl Holders {
        fn of(held: &[(&'static str, Duration, i32)]) -> Self {
            let held = held.to_vec();
            Self { now: START, held }
        }

        fn passed(&self) -> Duration {
            self.now - START
        }
    }

    impl Disk for Holders {
        fn rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
            let passed = self.passed();
            let holder = self
                .held
                .iter()
                .find(|(folder, until, _)| from.ends_with(folder) && passed < *until);
            match holder {
                Some((_, _, code)) => Err(io::Error::from_raw_os_error(*code)),
                None => fs::rename(from, to),
            }
        }

        fn now(&self) -> Duration {
            self.now
        }

        fn pause(&mut self, rest: Duration) {
            self.now += rest;
        }
    }

    fn system(code: i32) -> io::Error {
        io::Error::from_raw_os_error(code)
    }

    /// #1280: a program that lets a folder go within the second delays the
    /// swap and fails nothing, whichever rename it refuses and with each
    /// code it causes. The old version waits aside.
    #[test]
    fn a_holder_that_lets_go_is_waited_out() {
        for code in HOLDERS {
            for folder in ["installed", "staged"] {
                let home = Home::new(&["installed"]);
                let mut disk = Holders::of(&[(folder, 25 * MILLISECOND, code)]);
                home.place(&mut disk).unwrap();
                assert_eq!(disk.passed(), 30 * MILLISECOND, "{folder} {code}");
                home.assert(&[("aside", "old"), ("installed", "new")]);
            }
        }
    }

    /// #1280: the two renames share one second.
    #[test]
    fn both_renames_share_one_second() {
        let home = Home::new(&["installed"]);
        let mut disk = Holders::of(&[
            ("installed", 600 * MILLISECOND, 32),
            ("staged", 2 * SECOND, 32),
        ]);
        assert!(home.place(&mut disk).is_err());
        assert_eq!(disk.passed(), SECOND);
        home.assert(&[("installed", "old"), ("staged", "new")]);
    }

    /// #1280: an installed folder held for good is left where it is.
    #[test]
    fn an_installed_folder_that_stays_held_is_left_in_place() {
        let home = Home::new(&["installed"]);
        let mut disk = Holders::of(&[("installed", Duration::MAX, 32)]);
        let refused = home.place(&mut disk).unwrap_err();
        assert_eq!(refused.kind(), system(32).kind());
        assert_eq!(
            refused.to_string(),
            format!(
                "cannot replace {}: {}; nothing was changed",
                home.path("installed").display(),
                system(32)
            )
        );
        assert_eq!(disk.passed(), SECOND);
        home.assert(&[("installed", "old"), ("staged", "new")]);
    }

    /// #1280: when the new folder stays held, the old one is renamed back.
    #[test]
    fn a_new_folder_that_stays_held_puts_the_old_one_back() {
        let home = Home::new(&["installed"]);
        let mut disk = Holders::of(&[("staged", Duration::MAX, 5)]);
        let refused = home.place(&mut disk).unwrap_err();
        assert_eq!(refused.kind(), system(5).kind());
        assert_eq!(
            refused.to_string(),
            format!(
                "cannot put {} in place: {}; the version that was installed is back in its place",
                home.path("installed").display(),
                system(5)
            )
        );
        assert_eq!(disk.passed(), SECOND);
        home.assert(&[("installed", "old"), ("staged", "new")]);
    }

    /// #1280: the rename back has a second of its own, so a program that
    /// holds the old folder for a moment does not cost the user it.
    #[test]
    fn the_old_folder_is_waited_for_a_second_of_its_own() {
        let home = Home::new(&["installed"]);
        let mut disk = Holders::of(&[
            ("staged", Duration::MAX, 5),
            ("aside", 1995 * MILLISECOND, 32),
        ]);
        let refused = home.place(&mut disk).unwrap_err().to_string();
        assert!(refused.ends_with(" is back in its place"), "{refused}");
        assert_eq!(disk.passed(), 2 * SECOND);
        home.assert(&[("installed", "old"), ("staged", "new")]);
    }

    /// #1280: when the rename back fails too, the old folder is kept and the
    /// error says where. The next install that goes through replaces it, and
    /// one that does not puts it back if it can.
    #[test]
    fn an_old_folder_that_cannot_go_back_is_kept_and_named() {
        let home = Home::new(&["installed"]);
        let mut disk = Holders::of(&[("staged", Duration::MAX, 5), ("aside", Duration::MAX, 32)]);
        let refused = home.place(&mut disk).unwrap_err();
        assert_eq!(refused.kind(), system(5).kind());
        assert_eq!(
            refused.to_string(),
            format!(
                "cannot put {} in place: {}; the version that was installed is kept in {}, \
                 because it could not be moved back: {}",
                home.path("installed").display(),
                system(5),
                home.path("aside").display(),
                system(32)
            )
        );
        assert_eq!(disk.passed(), 2 * SECOND);
        home.assert(&[("aside", "old"), ("staged", "new")]);

        let mut disk = Holders::of(&[("staged", Duration::MAX, 5)]);
        assert!(home.place(&mut disk).is_err());
        home.assert(&[("installed", "old"), ("staged", "new")]);
        home.place(&mut Holders::of(&[])).unwrap();
        home.assert(&[("aside", "old"), ("installed", "new")]);
    }

    /// A folder an earlier install left aside gives way to the one being
    /// replaced now, and is deleted when nothing needs it.
    #[test]
    fn a_folder_left_aside_is_in_nobodys_way() {
        let home = Home::new(&["installed"]);
        home.holds("aside", "older");
        home.place(&mut Holders::of(&[])).unwrap();
        home.assert(&[("aside", "old"), ("installed", "new")]);
        clear(&home.path("aside")).unwrap();
        home.assert(&[("installed", "new")]);
        clear(&home.path("aside")).expect("nothing is left aside");
        let file = home.path("installed").join("version");
        assert!(clear(&file).is_err(), "what cannot be deleted is an error");
    }

    /// A version that was not installed is renamed in, with the same
    /// patience, and its failure speaks of no other version.
    #[test]
    fn a_version_that_was_not_installed_is_renamed_in() {
        let home = Home::new(&[]);
        let mut disk = Holders::of(&[("staged", 25 * MILLISECOND, 32)]);
        home.place(&mut disk).unwrap();
        home.assert(&[("installed", "new")]);

        let home = Home::new(&[]);
        let mut disk = Holders::of(&[("staged", Duration::MAX, 32)]);
        assert_eq!(
            home.place(&mut disk).unwrap_err().to_string(),
            format!(
                "cannot put {} in place: {}",
                home.path("installed").display(),
                system(32)
            )
        );
        home.assert(&[("staged", "new")]);
    }

    /// A rename that fails for a reason no holder explains is not tried
    /// again, and the old folder still goes back.
    #[test]
    fn only_a_holder_is_waited_for() {
        for other in [2, 31, 34] {
            let home = Home::new(&["installed"]);
            let mut disk = Holders::of(&[("staged", Duration::MAX, other)]);
            assert!(home.place(&mut disk).is_err());
            assert_eq!(disk.passed(), Duration::ZERO, "{other}");
            home.assert(&[("installed", "old"), ("staged", "new")]);
        }
    }

    /// The installer's own disk renames, and rests on the clock it reads.
    #[test]
    fn the_real_disk_renames_and_rests_on_its_clock() {
        let home = Home::new(&["installed"]);
        let mut disk = Real::new();
        disk.rename(&home.path("installed"), &home.path("aside"))
            .unwrap();
        home.assert(&[("aside", "old"), ("staged", "new")]);
        let before = disk.now();
        disk.pause(RETRY_EVERY);
        assert!(disk.now() >= before + RETRY_EVERY);
    }
}
