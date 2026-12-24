//! `c2 web edit -n <name> <browser>` (resolution #1142, items 2, 3 and
//! 5): gives one paired browser of the climon2 home a new name.
//!
//! - The browser is named by its browser ID, or by its name when no other
//!   browser has that name. A name that browsers share renames nobody:
//!   the command lists their browser IDs and fails.
//! - The new name is cleaned and cut as a name that a browser supplied
//!   is ([`crate::supplied`]), and the command says the name as it is
//!   kept. A name of which nothing is left is refused.
//! - It changes the file of paired browsers itself ([`crate::browsers`]),
//!   at every address that browser was paired at, so it works whether a
//!   web monitor runs or not. Nothing else of the pairing changes.
//! - It reads the file, changes it and writes it back, so it changes
//!   nothing without the file's lock. A lock that another program holds
//!   is waited for, for 5 seconds by the command's clock at most
//!   ([`crate::lock`]). Then the command renames nobody, names the lock
//!   and fails with the climon2 error code.
//! - It then asks a web monitor that runs to read the file again
//!   ([`crate::question`]), which takes the name before it answers. One
//!   that does not answer is left as it is: the command fails with the
//!   climon2 error code then, with the name changed in the file.
use crate::{
    Error,
    browsers::{self, Paired, Unnamed},
    clock::{self, Clock},
    lock, question,
    revoke::{failure, shared},
    supplied::Supplied,
};
use climon2_core::layout::HomeLayout;
use std::{
    io::{self, Write},
    path::Path,
};

const NO_NAME: &str = "a name needs at least one character that can be shown";
const UNCONFIRMED: &str = "the web monitor did not answer, so it may still show the old name. \
                           Nothing was stopped";

/// Runs `c2 web edit` in the canonical climon2 home `home`: the browser
/// that `named` names gets the name `name`. Returns 0 once it is renamed
/// and a web monitor that runs has taken the name; every other ending is
/// a failure with the climon2 error code and its reason.
pub(crate) fn edit(home: &Path, named: &str, name: &str) -> Result<u32, Error> {
    let folder = HomeLayout::at(home).map_err(failure)?.web();
    let mut clock = clock::web_clock();
    carried(&folder, [named, name], clock.as_mut(), &mut io::stdout())
}

/// Gives the browser that `named` names in the `web` folder `folder` the
/// name `name`, says on `said` who was renamed, and has a web monitor
/// that runs there read the file again, waiting for its answer by
/// `clock`.
fn carried(
    folder: &Path,
    [named, name]: [&str; 2],
    clock: &mut dyn Clock,
    said: &mut dyn Write,
) -> Result<u32, Error> {
    let name = Supplied::name(name).ok_or_else(|| failure(NO_NAME))?;
    let mut over = None;
    let waits = &mut || lock::waits(clock, &mut over);
    let (id, were) = renamed(folder, named, &name, waits)?;
    for was in &were {
        let was = &was.browser.name;
        writeln!(said, "Renamed {was} to {name} (browser ID {id}).")?;
    }
    ended(named, were.is_empty(), question::read_again(folder, clock))
}

/// Gives the browser that `named` names in the file of the `web` folder
/// `folder` the name `name`: its browser ID, and each of its entries as
/// it was. The file's lock is waited for as `waits` says, and nobody is
/// renamed without it.
fn renamed(
    folder: &Path,
    named: &str,
    name: &Supplied,
    waits: &mut dyn FnMut() -> bool,
) -> Result<(String, Vec<Paired>), Error> {
    let paired = browsers::read(folder)?;
    let id = browsers::named(&paired, named).map_err(|unnamed| refusal(named, unnamed))?;
    let were = browsers::rename(folder, &id, name, waits).map_err(unrenamed)?;
    Ok((id, were))
}

/// Why the command fails when the file was not changed, for `failed`. Of
/// a lock that another program held to the end ([`lock::late`]) it says
/// that nobody was renamed.
fn unrenamed(failed: io::Error) -> Error {
    match lock::late(&failed) {
        Some(late) => failure(format!("{late}, so no browser was renamed")),
        None => Error::from(failed),
    }
}

/// How the command ends: with a failure when the browser that `named`
/// named was `gone` from the file before it could be renamed, and when
/// `read_again` says that a web monitor that may run did not confirm.
fn ended(named: &str, gone: bool, read_again: bool) -> Result<u32, Error> {
    match (gone, read_again) {
        (true, _) => Err(refusal(named, Unnamed::Nobody)),
        (false, true) => Ok(0),
        (false, false) => Err(failure(UNCONFIRMED)),
    }
}

/// The refusal of `named`, which names no one browser, for `unnamed`.
/// What was typed is said as any text that climon2 did not write:
/// cleaned, cut and in quotes.
fn refusal(named: &str, unnamed: Unnamed) -> Error {
    match unnamed {
        Unnamed::Nobody => {
            let typed = Supplied::new(named);
            failure(format!(
                "no paired browser has the name or the browser ID {typed}"
            ))
        }
        Unnamed::Shared(ids) => shared(named, &ids),
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from WCMD-04 and WREV-05 of the web
    // monitor acceptance documents and from resolution #1142 (items 2, 3
    // and 5).
    use super::*;
    use crate::{
        key::tests::{BASE_POINT, DOUBLED, ID_OF_BASE, ID_OF_DOUBLED},
        listing::tests::{home, pairings},
        pairing::tests::browser,
        revoke::tests::{DONE, Folder, HELLO, SECOND, Stepping, THEN, monitor, names},
    };
    use std::{fs, time::Duration};

    /// What `c2 web edit -n <name> <named>` did in `folder`: how it
    /// ended, and what it said.
    fn run(
        folder: &Folder,
        named: &str,
        name: &str,
        clock: &mut Stepping,
    ) -> (Result<u32, String>, String) {
        let mut said = Vec::new();
        let ended = carried(folder.path(), [named, name], clock, &mut said);
        let ended = ended.map_err(|error| {
            assert_eq!(error.code, 125);
            error.to_string()
        });
        (ended, String::from_utf8(said).unwrap())
    }

    /// WCMD-04 (C2, C5): with no web monitor running, the browser that
    /// is named by its name or by its browser ID has the new name in the
    /// file, at every address it was paired at, and the command says each
    /// name it had. Nothing else of a pairing changes, and nobody else is
    /// renamed.
    #[test]
    fn wcmd_04_it_renames_the_named_browser_with_no_web_monitor_running() {
        let folder = home();
        let mut clock = Stepping::by(SECOND);
        let said = format!("Renamed \"Laptop\" to \"Desk\" (browser ID {ID_OF_DOUBLED}).\n");
        assert_eq!(run(&folder, "Laptop", "Desk", &mut clock), (Ok(0), said));
        assert_eq!(names(&folder), ["Phone", "Desk", "Phone, away"]);

        let said = format!(
            "Renamed \"Phone\" to \"Mine\" (browser ID {ID_OF_BASE}).\n\
             Renamed \"Phone, away\" to \"Mine\" (browser ID {ID_OF_BASE}).\n"
        );
        assert_eq!(run(&folder, ID_OF_BASE, "Mine", &mut clock), (Ok(0), said));
        assert_eq!(names(&folder), ["Mine", "Desk", "Mine"]);
        assert_eq!(clock.read, 0, "nothing is waited for");

        let now = crate::browsers::read(folder.path()).unwrap();
        for (now, was) in now.iter().zip(pairings()) {
            assert!(now.is(&was));
            assert_eq!((now.paired, now.last_used()), (was.paired, was.last_used()));
        }
        // The name they share now names nobody, and their ID still does.
        let said = format!(
            "Renamed \"Mine\" to \"Phone\" (browser ID {ID_OF_BASE}).\n\
             Renamed \"Mine\" to \"Phone\" (browser ID {ID_OF_BASE}).\n"
        );
        assert_eq!(run(&folder, ID_OF_BASE, "Phone", &mut clock), (Ok(0), said));
    }

    /// C2: a name that two paired browsers share renames neither: the
    /// command lists their browser IDs. What names nobody renames nobody.
    /// What was typed is shown cleaned and in quotes.
    #[test]
    fn a_name_that_browsers_share_or_nobody_has_renames_nobody() {
        let folder = Folder::new();
        for key in [BASE_POINT, DOUBLED] {
            crate::browsers::add(folder.path(), &browser(key, "Phone"), THEN).unwrap();
        }
        let before = fs::read(folder.path().join("browsers.json")).unwrap();
        let mut clock = Stepping::by(SECOND);
        let shared = format!(
            "the name \"Phone\" is shared by the paired browsers with the browser IDs \
             {ID_OF_DOUBLED} and {ID_OF_BASE}; name one by its browser ID"
        );
        assert_eq!(
            run(&folder, "Phone", "Desk", &mut clock),
            (Err(shared), String::new())
        );
        let nobody = "no paired browser has the name or the browser ID \"Ta\\\"blet\"";
        let ended = run(&folder, "Ta\"blet\u{7}", "Desk", &mut clock);
        assert_eq!(ended, (Err(nobody.to_owned()), String::new()));
        assert_eq!(
            fs::read(folder.path().join("browsers.json")).unwrap(),
            before
        );
        assert_eq!(ended_as(true, true), nobody_named("x"));
        assert_eq!(ended_as(true, false), nobody_named("x"));
    }

    fn ended_as(gone: bool, read_again: bool) -> String {
        ended("x", gone, read_again).unwrap_err().to_string()
    }

    fn nobody_named(named: &str) -> String {
        format!("no paired browser has the name or the browser ID \"{named}\"")
    }

    /// D9: the new name is kept cleaned and cut, as a name that a browser
    /// supplied is, and the command says it as it is kept. A name of
    /// which nothing is left is refused before anything is read.
    #[test]
    fn the_new_name_is_kept_cleaned_and_one_with_nothing_left_is_refused() {
        let folder = home();
        let mut clock = Stepping::by(SECOND);
        let long = format!(" De\u{1b}sk\n{}", "é".repeat(40));
        let kept = format!("Desk{}", "é".repeat(30));
        let (ended, said) = run(&folder, "Laptop", &long, &mut clock);
        assert_eq!(ended, Ok(0));
        let line = format!("Renamed \"Laptop\" to \"{kept}\" (browser ID {ID_OF_DOUBLED}).\n");
        assert_eq!(said, line);
        assert_eq!(names(&folder)[1], kept);

        let no_name = "a name needs at least one character that can be shown";
        fs::write(folder.path().join("browsers.json"), "{").unwrap();
        for nothing in ["", " ", "\u{7}\n"] {
            let ended = run(&folder, "Phone", nothing, &mut clock);
            assert_eq!(ended, (Err(no_name.to_owned()), String::new()));
        }
        let damaged = "browsers.json is damaged: no browser was added or removed";
        let ended = run(&folder, "Phone", "Desk", &mut clock);
        assert_eq!(ended, (Err(damaged.to_owned()), String::new()));
    }

    /// C5: a lock that another program goes on holding is waited for
    /// until 5 seconds are over by the command's clock. Then the command
    /// fails, names the lock and has renamed nobody.
    #[test]
    fn a_lock_that_is_never_let_go_fails_the_command_and_renames_nobody() {
        let folder = home();
        let lock = folder.path().join("browsers.lock");
        let _held = climon2_platform::home_lock::wait(&lock).unwrap();
        let mut clock = Stepping::by(SECOND);
        let (ended, said) = run(&folder, "Laptop", "Desk", &mut clock);
        let why = format!(
            "{}: another program holds it and did not let go of it within 5 seconds, so no \
             browser was renamed",
            lock.display()
        );
        assert_eq!((ended, said.as_str()), (Err(why), ""));
        assert_eq!(names(&folder), ["Phone", "Laptop", "Phone, away"]);
        assert_eq!(clock.ended, 5, "a wait for each of the 5 seconds");
    }

    /// WCMD-04 (C5): a web monitor that runs is asked to read the file
    /// again once the name is in it, and the command ends well with its
    /// answer, whatever its build.
    #[test]
    fn wcmd_04_a_running_web_monitor_reads_the_file_again() {
        let folder = home();
        let web = monitor(&folder, &[HELLO, DONE]);
        let mut clock = Stepping::by(Duration::ZERO);
        let (ended, said) = run(&folder, "Laptop", "Desk", &mut clock);
        assert_eq!(ended, Ok(0));
        assert_eq!(said.lines().count(), 1);
        let asked = web.asked();
        assert!(asked.ends_with("\n{\"type\":\"reread\"}\n"), "{asked}");
        assert_eq!(names(&folder)[1], "Desk");
    }

    /// C5: a web monitor that does not answer within 5 seconds fails the
    /// command, which says that the old name may still be shown. The
    /// name is changed in the file all the same, and nothing is renamed
    /// for a browser that nobody has.
    #[test]
    fn a_web_monitor_that_does_not_answer_fails_the_command() {
        let unconfirmed = "the web monitor did not answer, so it may still show the old name. \
                           Nothing was stopped";
        let folder = home();
        let web = monitor(&folder, &[HELLO]);
        let mut clock = Stepping::by(SECOND);
        let (how, said) = run(&folder, "Laptop", "Desk", &mut clock);
        assert_eq!(how, Err(unconfirmed.to_owned()));
        assert_eq!(said.lines().count(), 1, "it says what it renamed");
        assert_eq!((clock.read, clock.ended), (6, 4));
        assert_eq!(names(&folder)[1], "Desk");
        web.asked();
        assert_eq!(ended_as(false, false), unconfirmed);
        assert_eq!(ended("x", false, true).unwrap(), 0);
    }
}
