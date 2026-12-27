//! `c2 web edit [-n <name>] [--notifications off] <browser>` (resolution
//! #1142, items 2, 3 and 5; resolution #927, item 23): gives one paired
//! browser of the climon2 home a new name, turns its notifications off, or
//! both.
//!
//! - The browser is named by its browser ID, or by its name when no other
//!   browser has that name. A name that browsers share changes nobody:
//!   the command lists their browser IDs and fails.
//! - The new name is cleaned and cut as a name that a browser supplied
//!   is ([`crate::supplied`]), and the command says the name as it is
//!   kept. A name of which nothing is left is refused.
//! - It changes the file of paired browsers itself ([`crate::browsers`]),
//!   at every address that browser was paired at, so it works whether a
//!   web monitor runs or not. Nothing else of the pairing changes.
//! - It turns notifications off by deleting the browser's subscription
//!   from the home's file ([`crate::push::mute`]), at every address that
//!   browser was paired at, and says of each whether they were on. It
//!   never turns them on: only the browser itself does that, over its own
//!   signed-in connection.
//! - It reads a file, changes it and writes it back, so it changes
//!   nothing without the lock of the file of paired browsers. A lock that
//!   another program holds is waited for, for 5 seconds by the command's
//!   clock at most and once for all it does ([`crate::lock`]). Then the
//!   command leaves what it did not reach as it was, names the lock and
//!   fails with the climon2 error code.
//! - It then asks a web monitor that runs to read its files again
//!   ([`crate::question`]), which takes the name and lets go of the
//!   subscription before it answers. One that does not answer is left as
//!   it is: the command fails with the climon2 error code then, with the
//!   files changed, and says what that web monitor may still do.
use crate::{
    Error,
    browsers::{self, Paired, Unnamed},
    clock::{self, Clock},
    lock, push, question,
    revoke::{failure, shared},
    supplied::Supplied,
};
use climon2_core::layout::HomeLayout;
use std::{
    io::{self, Write},
    path::Path,
};

const NO_NAME: &str = "a name needs at least one character that can be shown";

/// What `c2 web edit` is to change of one browser.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Edits<'a> {
    /// Its new name, as it was typed.
    pub(crate) name: Option<&'a str>,
    /// Whether its notifications are turned off.
    pub(crate) notifications_off: bool,
}

/// Why the command fails when a web monitor that may run did not say that
/// it read its files again: what it may still do, with `renamed` and
/// `muted` as what the command changed.
fn unconfirmed(renamed: bool, muted: bool) -> String {
    let still = match (renamed, muted) {
        (true, true) => "show the old name and send that browser notifications",
        (false, true) => "send that browser notifications",
        _ => "show the old name",
    };
    format!("the web monitor did not answer, so it may still {still}. Nothing was stopped")
}

/// Runs `c2 web edit` in the canonical climon2 home `home`: the browser
/// that `named` names is changed as `edits` say. Returns 0 once that is
/// done and a web monitor that runs has acted on it; every other ending is
/// a failure with the climon2 error code and its reason.
pub(crate) fn edit(home: &Path, named: &str, edits: Edits<'_>) -> Result<u32, Error> {
    let folder = HomeLayout::at(home).map_err(failure)?.web();
    let mut clock = clock::web_clock();
    carried(&folder, named, edits, clock.as_mut(), &mut io::stdout())
}

/// Changes the browser that `named` names in the `web` folder `folder` as
/// `edits` say, says on `said` what was done, and has a web monitor that
/// runs there read its files again, waiting for its answer by `clock`.
fn carried(
    folder: &Path,
    named: &str,
    edits: Edits<'_>,
    clock: &mut dyn Clock,
    said: &mut dyn Write,
) -> Result<u32, Error> {
    let mut over = None;
    let waits = &mut || lock::waits(clock, &mut over);
    let (gone, lines) = changed(folder, named, &edits, waits)?;
    for line in lines {
        writeln!(said, "{line}")?;
    }
    let unconfirmed = unconfirmed(edits.name.is_some(), edits.notifications_off);
    let read_again = question::read_again(folder, clock);
    ended(named, gone, read_again.then_some(()).ok_or(unconfirmed))
}

/// The name `name` as it would be kept, when the command gave one. One
/// with nothing left of it is refused.
fn wanted(name: Option<&str>) -> Result<Option<Supplied>, Error> {
    let name = name.map(|name| Supplied::name(name).ok_or(NO_NAME));
    name.transpose().map_err(failure)
}

/// Changes the browser that `named` names in the `web` folder `folder` as
/// `edits` say, with the lock waited for as `waits` says. Whether that
/// browser was gone from the file by then, and the lines that say what
/// was done: what was renamed first, then what became of the
/// notifications.
fn changed(
    folder: &Path,
    named: &str,
    edits: &Edits<'_>,
    waits: &mut dyn FnMut() -> bool,
) -> Result<(bool, Vec<String>), Error> {
    let name = wanted(edits.name)?;
    let (id, were) = edited(folder, named, name.as_ref(), waits)?;
    let renamed = |was: &Paired| {
        let was = &was.browser.name;
        let line = |name| format!("Renamed {was} to {name} (browser ID {id}).");
        name.as_ref().map(line)
    };
    let mut lines: Vec<String> = were.iter().filter_map(renamed).collect();
    if edits.notifications_off {
        let muted = push::mute(folder, &were, waits).map_err(unmuted)?;
        lines.extend(muted_lines(&were, &muted, name.as_ref()));
    }
    Ok((were.is_empty(), lines))
}

/// What the command says of the notifications of each of `were`, the
/// entries of one browser: that they were turned off where it is among
/// `muted`, and that they were off already where it is not. Each is said
/// by the name `name` when the command gave it that, and by its own
/// otherwise.
fn muted_lines(were: &[Paired], muted: &[Paired], name: Option<&Supplied>) -> Vec<String> {
    let line = |was: &Paired| {
        let (name, id) = (name.unwrap_or(&was.browser.name), was.id());
        let address = Supplied::new(&was.browser.address);
        if muted.iter().any(|muted| muted.is(was)) {
            format!("Turned notifications off in {name} at {address} (browser ID {id}).")
        } else {
            format!("Notifications were off already in {name} at {address} (browser ID {id}).")
        }
    };
    were.iter().map(line).collect()
}

/// The browser that `named` names in the file of the `web` folder
/// `folder`: its browser ID, and each of its entries as it was. With
/// `name` it is given that name. The file's lock is waited for as `waits`
/// says, and nobody is renamed without it.
fn edited(
    folder: &Path,
    named: &str,
    name: Option<&Supplied>,
    waits: &mut dyn FnMut() -> bool,
) -> Result<(String, Vec<Paired>), Error> {
    let mut paired = browsers::read(folder)?;
    let id = browsers::named(&paired, named).map_err(|unnamed| refusal(named, unnamed))?;
    let Some(name) = name else {
        paired.retain(|paired| paired.id() == id);
        return Ok((id, paired));
    };
    let were = browsers::rename(folder, &id, name, waits).map_err(unrenamed);
    were.map(|were| (id, were))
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

/// Why the command fails when the file of subscriptions was not changed,
/// for `failed`. Of a lock that another program held to the end
/// ([`lock::late`]) it says that no notifications were turned off.
fn unmuted(failed: io::Error) -> Error {
    match lock::late(&failed) {
        Some(late) => failure(format!("{late}, so no notifications were turned off")),
        None => Error::from(failed),
    }
}

/// How the command ends: with a failure when the browser that `named`
/// named was `gone` from the file before it could be changed, and when
/// `read_again` says why a web monitor that may run did not confirm.
fn ended(named: &str, gone: bool, read_again: Result<(), String>) -> Result<u32, Error> {
    match (gone, read_again) {
        (true, _) => Err(refusal(named, Unnamed::Nobody)),
        (false, Ok(())) => Ok(0),
        (false, Err(unconfirmed)) => Err(failure(unconfirmed)),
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
        listing::tests::{HERE, THERE, home, pairings},
        pairing::tests::browser,
        push::tests::entry,
        revoke::tests::{DONE, Folder, HELLO, SECOND, Stepping, THEN, monitor, names},
    };
    use serde_json::{Value, json};
    use std::{fs, time::Duration};

    /// What `c2 web edit -n <name> <named>` did in `folder`: how it
    /// ended, and what it said.
    fn run(
        folder: &Folder,
        named: &str,
        name: &str,
        clock: &mut Stepping,
    ) -> (Result<u32, String>, String) {
        let edits = Edits {
            name: Some(name),
            notifications_off: false,
        };
        edited_by(folder, named, edits, clock)
    }

    /// What `c2 web edit` did in `folder` to the browser that `named`
    /// names, as `edits` say: how it ended, and what it said.
    fn edited_by(
        folder: &Folder,
        named: &str,
        edits: Edits<'_>,
        clock: &mut Stepping,
    ) -> (Result<u32, String>, String) {
        let mut said = Vec::new();
        let ended = carried(folder.path(), named, edits, clock, &mut said);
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
        let read_again = read_again.then_some(()).ok_or("unconfirmed".to_owned());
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
        crate::key_files::owner_only_file_anew(folder.path().join("browsers.json"), "{");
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
        assert_eq!(ended_as(false, false), "unconfirmed");
        assert_eq!(ended("x", false, Ok(())).unwrap(), 0);
    }

    const OFF: Edits<'static> = Edits {
        name: None,
        notifications_off: true,
    };

    /// Has the file of subscriptions of `folder` hold one for the browser
    /// with the key `key` at each of `addresses`.
    fn subscribes(folder: &Folder, subscribed: &[(&str, &str)]) {
        let entries = subscribed.iter().map(|(key, address)| {
            let mut entry = entry(address);
            entry["browser"] = browser(key, "x").key.text().into();
            entry
        });
        let entries: Vec<Value> = entries.collect();
        let file = json!({ "version": 1, "subscriptions": entries });
        let store = climon2_platform::key_storage::KeyStore::open(folder.path()).unwrap();
        store
            .store("subscriptions.json", file.to_string().as_bytes())
            .unwrap();
    }

    /// The addresses of the subscriptions that the file of `folder` holds.
    fn subscribed(folder: &Folder) -> Vec<String> {
        let file = fs::read(folder.path().join("subscriptions.json")).unwrap();
        let file: Value = serde_json::from_slice(&file).unwrap();
        let held = file["subscriptions"].as_array().unwrap().iter();
        held.map(|one| one["address"].as_str().unwrap().to_owned())
            .collect()
    }

    /// WCMD-04 (C3, C5, N23): with no web monitor running, the command
    /// deletes the subscription of the browser it names, at every address
    /// it was paired at, and no other, and says of each whether they were
    /// on. Nothing of a pairing changes, and nothing turns them on.
    #[test]
    fn wcmd_04_it_turns_the_notifications_of_the_named_browser_off() {
        let folder = home();
        subscribes(&folder, &[(BASE_POINT, HERE), (DOUBLED, HERE)]);
        let pairings = fs::read(folder.path().join("browsers.json")).unwrap();
        let mut clock = Stepping::by(SECOND);
        let said = format!(
            "Turned notifications off in \"Phone\" at \"{HERE}\" (browser ID {ID_OF_BASE}).\n\
             Notifications were off already in \"Phone, away\" at \"{THERE}\" (browser ID \
             {ID_OF_BASE}).\n"
        );
        assert_eq!(
            edited_by(&folder, ID_OF_BASE, OFF, &mut clock),
            (Ok(0), said)
        );
        assert_eq!(subscribed(&folder), [HERE], "the laptop's stays");
        let said = format!(
            "Turned notifications off in \"Laptop\" at \"{HERE}\" (browser ID \
             {ID_OF_DOUBLED}).\n"
        );
        assert_eq!(edited_by(&folder, "Laptop", OFF, &mut clock), (Ok(0), said));
        assert_eq!(subscribed(&folder), [] as [&str; 0]);
        let again = format!(
            "Notifications were off already in \"Laptop\" at \"{HERE}\" (browser ID \
             {ID_OF_DOUBLED}).\n"
        );
        assert_eq!(
            edited_by(&folder, "Laptop", OFF, &mut clock),
            (Ok(0), again)
        );
        assert_eq!(clock.read, 0, "nothing is waited for");
        assert_eq!(
            fs::read(folder.path().join("browsers.json")).unwrap(),
            pairings
        );
    }

    /// C3: both options at once rename the browser and turn its
    /// notifications off, and it is said by its new name. A name of which
    /// nothing is left changes nothing at all.
    #[test]
    fn wcmd_04_it_renames_and_turns_notifications_off_at_once() {
        let folder = home();
        subscribes(&folder, &[(DOUBLED, HERE)]);
        let mut clock = Stepping::by(SECOND);
        let both = |name| Edits {
            name: Some(name),
            notifications_off: true,
        };
        let no_name = "a name needs at least one character that can be shown";
        let refused = edited_by(&folder, "Laptop", both(" "), &mut clock);
        assert_eq!(refused, (Err(no_name.to_owned()), String::new()));
        assert_eq!(subscribed(&folder), [HERE]);
        let said = format!(
            "Renamed \"Laptop\" to \"Desk\" (browser ID {ID_OF_DOUBLED}).\n\
             Turned notifications off in \"Desk\" at \"{HERE}\" (browser ID {ID_OF_DOUBLED}).\n"
        );
        let ended = edited_by(&folder, "Laptop", both("Desk"), &mut clock);
        assert_eq!(ended, (Ok(0), said));
        assert_eq!(names(&folder)[1], "Desk");
        assert_eq!(subscribed(&folder), [] as [&str; 0]);
    }

    /// C2: what names nobody, or a name that browsers share, turns
    /// nobody's notifications off.
    #[test]
    fn wcmd_04_what_names_no_one_browser_turns_no_notifications_off() {
        let folder = home();
        subscribes(&folder, &[(BASE_POINT, HERE), (DOUBLED, HERE)]);
        let before = fs::read(folder.path().join("subscriptions.json")).unwrap();
        let mut clock = Stepping::by(SECOND);
        let ended = edited_by(&folder, "Tablet", OFF, &mut clock);
        assert_eq!(ended, (Err(nobody_named("Tablet")), String::new()));
        let new = Supplied::name("Phone").unwrap();
        browsers::rename(folder.path(), ID_OF_DOUBLED, &new, &mut || false).unwrap();
        let (ended, said) = edited_by(&folder, "Phone", OFF, &mut clock);
        assert!(ended.unwrap_err().contains("is shared by"));
        assert_eq!(said, "");
        let after = fs::read(folder.path().join("subscriptions.json")).unwrap();
        assert_eq!(after, before);
    }

    /// C5: a lock that another program goes on holding fails the command,
    /// which names the lock and has turned nothing off. A file of
    /// subscriptions that is damaged fails it too, and stays as it is.
    #[test]
    fn wcmd_04_nothing_is_turned_off_without_the_lock_or_in_a_damaged_file() {
        let folder = home();
        subscribes(&folder, &[(DOUBLED, HERE)]);
        let lock = folder.path().join("browsers.lock");
        let held = climon2_platform::home_lock::wait(&lock).unwrap();
        let mut clock = Stepping::by(SECOND);
        let (ended, said) = edited_by(&folder, "Laptop", OFF, &mut clock);
        let why = format!(
            "{}: another program holds it and did not let go of it within 5 seconds, so no \
             notifications were turned off",
            lock.display()
        );
        assert_eq!((ended, said.as_str()), (Err(why), ""));
        assert_eq!(subscribed(&folder), [HERE]);
        assert_eq!(clock.ended, 5, "a wait for each of the 5 seconds");
        drop(held);

        fs::write(folder.path().join("subscriptions.json"), "{").unwrap();
        let (ended, said) = edited_by(&folder, "Laptop", OFF, &mut clock);
        let damaged = "subscriptions.json is damaged: no notification is sent";
        assert_eq!((ended, said.as_str()), (Err(damaged.to_owned()), ""));
        let kept = fs::read(folder.path().join("subscriptions.json")).unwrap();
        assert_eq!(kept, b"{");
    }

    /// WCMD-04 (C5): a web monitor that runs is asked to read its files
    /// again once the subscription is gone from the file. One that does not
    /// answer fails the command, which says what it may still do.
    #[test]
    fn wcmd_04_a_running_web_monitor_is_asked_once_notifications_are_off() {
        let folder = home();
        subscribes(&folder, &[(DOUBLED, HERE)]);
        let web = monitor(&folder, &[HELLO, DONE]);
        let mut clock = Stepping::by(Duration::ZERO);
        let (ended, said) = edited_by(&folder, "Laptop", OFF, &mut clock);
        assert_eq!(ended, Ok(0));
        assert_eq!(said.lines().count(), 1);
        let asked = web.asked();
        assert!(asked.ends_with("\n{\"type\":\"reread\"}\n"), "{asked}");
        assert_eq!(subscribed(&folder), [] as [&str; 0]);

        subscribes(&folder, &[(DOUBLED, HERE)]);
        let web = monitor(&folder, &[HELLO]);
        let mut clock = Stepping::by(SECOND);
        let (how, said) = edited_by(&folder, "Laptop", OFF, &mut clock);
        let muted = "the web monitor did not answer, so it may still send that browser \
                     notifications. Nothing was stopped";
        assert_eq!(how, Err(muted.to_owned()));
        assert_eq!(said.lines().count(), 1, "it says what it turned off");
        assert_eq!(subscribed(&folder), [] as [&str; 0]);
        web.asked();
        let both = "the web monitor did not answer, so it may still show the old name and send \
                    that browser notifications. Nothing was stopped";
        assert_eq!(unconfirmed(true, true), both);
        assert_eq!(unconfirmed(false, true), muted);
        let renamed = "the web monitor did not answer, so it may still show the old name. \
                       Nothing was stopped";
        assert_eq!(unconfirmed(true, false), renamed);
    }
}
