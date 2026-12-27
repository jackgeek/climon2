//! The paired browsers a web monitor remembers (resolution #236, items 1
//! and 14): one owner-only file in the home's `web` folder, which holds
//! each browser's public key, name, address, pairing date, last use and
//! the session it showed last (`shown`), and nothing that proves a
//! pairing. Whoever reads it can check a
//! browser and cannot pose as one.
//!
//! A pairing's last use (resolution #1132, item 16) is the last moment
//! that a web view of it was connected, as far as it was saved: a
//! pairing that was never used since was last used when it was paired.
//!
//! A file that is missing means that no browser is paired. Anything else
//! that is not a whole, valid file is damage: it is a failure, never read
//! as empty and never repaired, so a damaged file can lose nobody's
//! pairing and admit nobody. It is opened only when it is a plain file,
//! never through a link, and replaced whole under a new name.
//!
//! The file is changed by the web monitor, which adds a browser it pairs,
//! saves a last use and the session shown last, renames a browser and removes one that a web view
//! revokes or whose pairing ended without use, and by `c2 web edit` and
//! `c2 web revoke`, which
//! works whether a web monitor runs or not (resolution #1142, item 5). So
//! whoever changes it holds a lock of its own meanwhile, and no change of
//! one is lost to another's.
//!
//! Nobody waits for that lock without a limit ([`crate::lock`]), and
//! whoever does not have it in time changes nothing, which is a failure
//! like a file that could not be written. What only a turn of the web
//! monitor does ([`pair`], [`used`]) waits as a turn may. What a command
//! does too ([`end`], [`remove`], [`rename`]) waits as its caller says.
use crate::{json, key::PublicKey, lock, pairing::Browser, state, supplied::Supplied};
use climon2_platform::{patience::Patience, private};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

mod ending;
mod shown;

pub(crate) use ending::DaysLeft;
pub(crate) use shown::{last_shown, shows};

/// The file of paired browsers.
const FILE: &str = "browsers.json";
/// Where a new one is written before it takes the file's name.
const FRESH: &str = "browsers.json.new";
/// The lock that whoever changes the file holds while it does.
const LOCK: &str = "browsers.lock";
/// The one version of the file so far.
const VERSION: u64 = 1;
/// The most browsers that are paired (resolution #236, item 13; #1134,
/// item 13).
pub(crate) const MOST: usize = 32;
/// The most bytes of the file that are read: far more than the browsers a
/// web monitor may pair take.
const FILE_MOST: u64 = 1024 * 1024;

/// How long a pairing lasts without use (resolution #236, item 13).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Life {
    seconds: u64,
}

impl Life {
    /// A life of `days` days.
    pub(crate) const fn days(days: u16) -> Self {
        Self {
            seconds: days as u64 * 24 * 60 * 60,
        }
    }
}

/// The lock of the `web` folder `folder` that whoever changes the file of
/// paired browsers holds while it does. What follows the pairings is
/// changed under it too ([`crate::push`]).
pub(crate) fn lock(folder: &Path) -> std::path::PathBuf {
    folder.join(LOCK)
}

/// A paired browser, as the file holds it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Paired {
    pub(crate) browser: Browser,
    /// When it was paired, in seconds since the Unix epoch.
    pub(crate) paired: u64,
    /// Its last use, in seconds since the Unix epoch.
    used: u64,
    /// The session reference of the session it showed last (`shown`).
    shown: Option<String>,
}

impl Paired {
    /// The pairing of `browser` that was made at `paired`, in seconds
    /// since the Unix epoch, and was not used since.
    pub(crate) fn at(browser: Browser, paired: u64) -> Self {
        Self {
            browser,
            paired,
            used: paired,
            shown: None,
        }
    }

    /// Its last use, in seconds since the Unix epoch: the last moment a
    /// web view of it was connected, as the file has it, and its pairing
    /// when it was not used since.
    pub(crate) fn last_used(&self) -> u64 {
        self.used
    }

    /// Its browser ID.
    pub(crate) fn id(&self) -> String {
        self.browser.key.browser_id()
    }

    /// Whether it has ended at the wall-clock time `now`: it was not used
    /// for `life`, counted in whole seconds from its last use. The file
    /// may hold it still; nothing it signs is accepted.
    pub(crate) fn ended(&self, life: Life, now: Duration) -> bool {
        now.as_secs().saturating_sub(self.last_used()) >= life.seconds
    }

    /// Whether `other` is this pairing: the same key at the same address,
    /// whatever its name and its dates.
    pub(crate) fn is(&self, other: &Self) -> bool {
        (self.browser.key, &self.browser.address) == (other.browser.key, &other.browser.address)
    }

    fn written(&self) -> Value {
        json!({
            "key": self.browser.key.text(),
            "name": self.browser.name.text(),
            "address": self.browser.address,
            "paired": self.paired,
            "used": self.used,
            "shown": self.shown,
        })
    }

    fn read(entry: &Value) -> Option<Self> {
        let browser = Self::browser(entry)?;
        let paired = json::number(entry, "paired")?;
        let used = Self::last_use(entry, paired)?;
        let shown = Self::shown(entry)?;
        Some(Self {
            browser,
            paired,
            used,
            shown,
        })
    }

    /// The browser that `entry` names.
    fn browser(entry: &Value) -> Option<Browser> {
        let [key, name, address] = json::texts(entry, ["key", "name", "address"])?;
        Some(Browser {
            key: PublicKey::read(key)?,
            name: Supplied::name(name)?,
            address: address.to_owned(),
        })
    }

    /// The last use that `entry` names, and `paired`, the time of its
    /// pairing, when it names none: it was not used since.
    fn last_use(entry: &Value, paired: u64) -> Option<u64> {
        match entry.get("used") {
            Some(_) => json::number(entry, "used"),
            None => Some(paired),
        }
    }
}

/// The damage that a file which is not a whole, valid one is.
fn damaged() -> io::Error {
    let message = format!("{FILE} is damaged: no browser was added or removed");
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// The browsers that the file's `text` holds.
fn parsed(text: &str) -> Option<Vec<Paired>> {
    let file: Value = serde_json::from_str(text).ok()?;
    let known = json::number(&file, "version") == Some(VERSION);
    let entries = file.get("browsers")?.as_array()?;
    let browsers: Option<Vec<_>> = entries.iter().map(Paired::read).collect();
    browsers.filter(|_| known)
}

/// Every paired browser of the `web` folder `folder`, in the order they
/// were paired. A file or a folder that others than its user can reach is
/// a failure that names it, and nobody is paired by it: whoever could
/// change it could have written who is.
pub(crate) fn read(folder: &Path) -> io::Result<Vec<Paired>> {
    let file = match private::open_private_file(&folder.join(FILE)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut text = String::new();
    file.take(FILE_MOST + 1).read_to_string(&mut text)?;
    let whole = text.len() as u64 <= FILE_MOST;
    parsed(&text).filter(|_| whole).ok_or_else(damaged)
}

/// The file's content: one line of JSON.
fn text(browsers: &[Paired]) -> String {
    let browsers: Vec<_> = browsers.iter().map(Paired::written).collect();
    format!("{}\n", json!({ "version": VERSION, "browsers": browsers }))
}

/// Changes the paired browsers of `folder` as `change` does, and gives
/// what `change` made of them. Only one process at a time is here, so the
/// browsers that `change` is given are those its result replaces. The file
/// is written only when they are others than before: whole under a new
/// name, owner-only, and renamed into place, so it is never seen half
/// written. Nothing is read or changed without the file's lock, which is
/// waited for as `waits` says, nor in a folder that others than its user can
/// reach: that is refused by its name. When another program holds the file,
/// all of it is done anew for up to a second, on what the file holds then.
fn changed<T>(
    folder: &Path,
    waits: &mut dyn FnMut() -> bool,
    mut change: impl FnMut(&mut Vec<Paired>) -> T,
) -> io::Result<T> {
    private::require_private_directory(folder)?;
    let (file, lock) = (folder.join(FILE), lock(folder));
    let patience = &mut Patience::default();
    lock::patiently(&file, &lock, waits, patience, |alone| {
        let _alone = alone?;
        rewritten(folder, &mut change)
    })
}

/// One try of [`changed`], by whoever has the file's lock.
fn rewritten<T>(folder: &Path, change: impl FnOnce(&mut Vec<Paired>) -> T) -> io::Result<T> {
    let were = read(folder)?;
    let mut browsers = were.clone();
    let made = change(&mut browsers);
    if browsers != were {
        save(folder, &browsers)?;
    }
    Ok(made)
}

/// Replaces the file of `folder` with one that holds `browsers`.
fn save(folder: &Path, browsers: &[Paired]) -> io::Result<()> {
    let fresh = folder.join(FRESH);
    write(&fresh, &text(browsers))?;
    fs::rename(&fresh, folder.join(FILE))
}

/// What became of a browser that was to be paired.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pairs {
    /// It was added to the file.
    Anew,
    /// It was paired at that address already, and its pairing has not
    /// ended: nothing was changed.
    Already,
    /// As many browsers are paired as may be: nothing was changed.
    Full,
}

/// How many of `browsers` count against [`MOST`] at the wall-clock time
/// `now`. A pairing that was not used for `life` has ended and does not
/// count, whether or not the file still holds it.
fn counted<'a>(browsers: impl Iterator<Item = &'a Paired>, life: Life, now: Duration) -> usize {
    browsers.filter(|paired| !paired.ended(life, now)).count()
}

/// How many browsers are paired in `folder`, of the [`MOST`] that may be,
/// at the wall-clock time `now`.
pub(crate) fn count(folder: &Path, life: Life, now: Duration) -> io::Result<usize> {
    Ok(counted(read(folder)?.iter(), life, now))
}

/// Whether as many browsers are paired in `folder` as may be, at the
/// wall-clock time `now`: one more pairing is not started then.
pub(crate) fn filled(folder: &Path, life: Life, now: Duration) -> io::Result<bool> {
    Ok(count(folder, life, now)? >= MOST)
}

/// Puts `anew` among `browsers` at the wall-clock time `now`, where a
/// pairing lasts `life` without use. Its own earlier entry is none of
/// the others: while that has not ended and `renews` is false, the
/// browser is paired already and nothing changes; otherwise `anew` takes
/// its place, when the others leave room. Nothing is removed to make
/// room.
fn placed(
    browsers: &mut Vec<Paired>,
    anew: Paired,
    renews: bool,
    life: Life,
    now: Duration,
) -> Pairs {
    let own = browsers.iter().filter(|paired| paired.is(&anew));
    let lives = own.filter(|paired| !paired.ended(life, now)).count() != 0;
    if lives && !renews {
        return Pairs::Already;
    }
    let others = browsers.iter().filter(|paired| !paired.is(&anew));
    if counted(others, life, now) >= MOST {
        return Pairs::Full;
    }
    browsers.retain(|paired| !paired.is(&anew));
    browsers.push(anew);
    Pairs::Anew
}

/// Pairs `browser` at the wall-clock time `now`, where a pairing lasts
/// `life` without use: it is added to the paired browsers of `folder`
/// when fewer than [`MOST`] others are paired, judged on the file as it
/// is under its lock, so that no two pairings at once make one more.
///
/// A browser that was already paired at that address is paired anew when
/// `renews`, and its earlier entry goes: a pairing that was approved.
/// Without `renews` such a browser is left as it is, with its dates.
pub(crate) fn pair(
    folder: &Path,
    browser: &Browser,
    renews: bool,
    life: Life,
    now: Duration,
) -> io::Result<Pairs> {
    changed(folder, &mut lock::briefly(), |browsers| {
        let anew = Paired::at(browser.clone(), now.as_secs());
        placed(browsers, anew, renews, life, now)
    })
}

/// Adds `browser`, paired at the wall-clock time `now`, to the paired
/// browsers of `folder`, however many it holds: what a test begins with.
#[cfg(test)]
pub(crate) fn add(folder: &Path, browser: &Browser, now: Duration) -> io::Result<()> {
    changed(folder, &mut lock::briefly(), |browsers| {
        let anew = Paired::at(browser.clone(), now.as_secs());
        browsers.retain(|paired| !paired.is(&anew));
        browsers.push(anew);
    })
}

/// Saves the last use of each pairing of `uses` that `folder` holds: the
/// wall-clock time beside it, in whole seconds. Nothing else of a pairing
/// changes, and one that the file does not hold is not put there.
pub(crate) fn used(folder: &Path, uses: &[(&Paired, Duration)]) -> io::Result<()> {
    changed(folder, &mut lock::briefly(), |browsers| {
        for (user, at) in uses {
            let its = browsers.iter_mut().filter(|paired| paired.is(user));
            its.for_each(|paired| paired.used = at.as_secs());
        }
    })
}

/// Revokes the paired browser with the browser ID `id`: removes it from
/// the paired browsers of `folder`, at every address it was paired at,
/// and gives what was removed. Nothing, when no browser has that ID: the
/// file is left as it was then. Once this returns, nothing that browser
/// signs is accepted. The file's lock is waited for as `waits` says.
pub(crate) fn remove(
    folder: &Path,
    id: &str,
    waits: &mut dyn FnMut() -> bool,
) -> io::Result<Vec<Paired>> {
    end(folder, waits, |paired| paired.id() == id)
}

/// Removes every pairing of which `ends` says so from the paired
/// browsers of `folder`, and gives what was removed. The file is judged
/// as it is under its lock, which is waited for as `waits` says, and is
/// left as it was when nobody goes.
pub(crate) fn end(
    folder: &Path,
    waits: &mut dyn FnMut() -> bool,
    ends: impl Fn(&Paired) -> bool,
) -> io::Result<Vec<Paired>> {
    changed(folder, waits, |browsers| {
        let all = std::mem::take(browsers);
        let (gone, kept) = all.into_iter().partition(&ends);
        *browsers = kept;
        gone
    })
}

/// Removes the file of paired browsers of `folder` whole, whatever it
/// holds, a damaged one too: nobody is paired from then on. It goes under
/// the file's lock, so no change of another process puts it back, and
/// without it, as a failure, once `waits` says so ([`state::remove`]).
/// Another program that holds the file is waited for with `patience`.
/// True when there was a file. A home that has no `web` folder has none,
/// and no folder is made for the asking.
pub(crate) fn clear(
    folder: &Path,
    waits: &mut dyn FnMut() -> bool,
    patience: &mut Patience,
) -> io::Result<bool> {
    if !folder.exists() {
        return Ok(false);
    }
    state::remove(&folder.join(FILE), &lock(folder), waits, patience)
}

/// Gives the paired browser with the browser ID `id` the name `name`, at
/// every address it was paired at, and gives its entries as they were
/// before. Nothing, when no browser has that ID: the file is left as it
/// was then. Nothing else of a pairing changes: its key, its address, its
/// pairing date and its last use stay. The file's lock is waited for as
/// `waits` says.
pub(crate) fn rename(
    folder: &Path,
    id: &str,
    name: &Supplied,
    waits: &mut dyn FnMut() -> bool,
) -> io::Result<Vec<Paired>> {
    changed(folder, waits, |browsers| {
        let its = browsers.iter_mut().filter(|paired| paired.id() == id);
        let renamed = |paired: &mut Paired| {
            let was = paired.clone();
            paired.browser.name = name.clone();
            was
        };
        its.map(renamed).collect()
    })
}

/// Why some text names no one paired browser.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Unnamed {
    /// No browser has it as its browser ID or as its name.
    Nobody,
    /// It is the name of browsers with these browser IDs, in order.
    Shared(Vec<String>),
}

/// The browser ID of the one of `browsers` that `named` names: the browser
/// with that browser ID, and else the only one with that name (resolution
/// #1142, item 2). A browser ID is looked for first, so that no name a
/// browser was given can stand in the way of revoking another by its ID.
pub(crate) fn named(browsers: &[Paired], named: &str) -> Result<String, Unnamed> {
    if browsers.iter().any(|paired| paired.id() == named) {
        return Ok(named.to_owned());
    }
    let called = browsers
        .iter()
        .filter(|paired| paired.browser.name.text() == named);
    let mut ids: Vec<_> = called.map(Paired::id).collect();
    ids.sort();
    ids.dedup();
    match ids.len() {
        0 => Err(Unnamed::Nobody),
        1 => Ok(ids.remove(0)),
        _ => Err(Unnamed::Shared(ids)),
    }
}

/// Writes `text` to a new owner-only file at `fresh`, in place of any that
/// an interrupted write left, and has the system store it.
fn write(fresh: &Path, text: &str) -> io::Result<()> {
    state::gone(fs::remove_file(fresh))?;
    let mut file = private::create_private_file(fresh)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        key::tests::{BASE_POINT, DOUBLED, ID_OF_BASE, ID_OF_DOUBLED, RFC_6979, text as key_text},
        key_files,
        pairing::tests::browser,
    };

    const THEN: Duration = Duration::from_millis(1_797_498_720_999);

    fn file(folder: &tempfile::TempDir) -> std::path::PathBuf {
        folder.path().join(FILE)
    }

    fn written(folder: &tempfile::TempDir) -> String {
        fs::read_to_string(file(folder)).unwrap()
    }

    /// P1, P14: the file is one line of JSON, owner-only, that holds the
    /// browser's public key, name, address and pairing date and nothing
    /// else. A folder with no file has no paired browser.
    #[test]
    fn the_file_holds_the_public_key_the_name_the_address_and_the_date() {
        let folder = crate::key_files::private_tempdir();
        assert_eq!(read(folder.path()).unwrap(), []);
        assert!(!file(&folder).exists(), "reading makes no file");
        let phone = browser(BASE_POINT, "My \"phone\"");
        add(folder.path(), &phone, THEN).unwrap();
        let expected = format!(
            "{{\"browsers\":[{{\"address\":\"http://localhost:7280\",\"key\":\"{}\",\
             \"name\":\"My \\\"phone\\\"\",\"paired\":1797498720,\
             \"shown\":null,\"used\":1797498720}}],\
             \"version\":1}}\n",
            key_text(BASE_POINT)
        );
        assert_eq!(written(&folder), expected);
        key_files::assert_owner_only_file(&file(&folder));
        assert!(!folder.path().join(FRESH).exists());
        let paired = Paired::at(phone, 1_797_498_720);
        assert_eq!(
            paired.last_used(),
            1_797_498_720,
            "its pairing is its first use"
        );
        assert_eq!(read(folder.path()).unwrap(), [paired]);
    }

    /// A browser at the address of the port `7000 + number`: each is a
    /// paired browser of its own (P12).
    pub(crate) fn numbered(number: u16) -> Browser {
        Browser {
            address: format!("http://localhost:{}", 7000 + number),
            ..browser(BASE_POINT, &format!("Browser {number}"))
        }
    }

    /// Pairs the browsers `numbered` from 1 to `count` in `folder`, at
    /// `at`.
    pub(crate) fn fill(folder: &Path, count: u16, at: Duration) {
        for number in 1..=count {
            add(folder, &numbered(number), at).unwrap();
        }
    }

    const LIFE: Life = Life::days(30);

    /// WLIM-03 (P13, M13): the 32nd browser is paired and a 33rd is not,
    /// whether or not its pairing was approved. The file is left as it
    /// was, to its last byte: nothing is removed to make room.
    #[test]
    fn wlim_03_a_33rd_browser_is_not_paired_and_nothing_is_removed() {
        let folder = crate::key_files::private_tempdir();
        fill(folder.path(), 31, THEN);
        assert!(!filled(folder.path(), LIFE, THEN).unwrap(), "31 paired");
        let last = numbered(32);
        assert_eq!(
            pair(folder.path(), &last, false, LIFE, THEN).unwrap(),
            Pairs::Anew
        );
        assert!(filled(folder.path(), LIFE, THEN).unwrap(), "32 paired");
        let held = written(&folder);
        for renews in [false, true] {
            let over = pair(folder.path(), &numbered(33), renews, LIFE, THEN);
            assert_eq!(over.unwrap(), Pairs::Full);
        }
        assert_eq!(written(&folder), held);
        assert_eq!(read(folder.path()).unwrap().len(), 32);
    }

    /// With 32 paired, one of them is still paired anew at its own
    /// address when its pairing was approved: it takes its own place and
    /// nobody else's. Without an approval it is left as it is, with its
    /// dates and its place in the file.
    #[test]
    fn a_paired_browser_takes_its_own_place_among_32() {
        let folder = crate::key_files::private_tempdir();
        fill(folder.path(), 32, THEN);
        let later = THEN + Duration::from_secs(60);
        let held = written(&folder);
        let fifth = numbered(5);
        assert_eq!(
            pair(folder.path(), &fifth, false, LIFE, later).unwrap(),
            Pairs::Already
        );
        assert_eq!(written(&folder), held, "nothing changed");
        assert_eq!(
            pair(folder.path(), &fifth, true, LIFE, later).unwrap(),
            Pairs::Anew
        );
        let kept = read(folder.path()).unwrap();
        assert_eq!(kept.len(), 32);
        assert_eq!(kept[31], Paired::at(fifth, later.as_secs()));
        assert_eq!(kept[4].browser, numbered(6), "the others moved up");
    }

    /// A pairing that ended without use does not count against the 32,
    /// from its bound on and not a second before, though the file holds
    /// it still. It is not removed here either. A browser whose own
    /// pairing ended is paired anew, approved or not.
    #[test]
    fn a_pairing_that_ended_does_not_count_against_the_32() {
        let folder = crate::key_files::private_tempdir();
        let day = Duration::from_secs(86_400);
        add(folder.path(), &numbered(1), THEN).unwrap();
        for number in 2..=32 {
            add(folder.path(), &numbered(number), THEN + day).unwrap();
        }
        let bound = THEN + 30 * day;
        let before = bound - Duration::from_secs(1);
        assert!(filled(folder.path(), LIFE, before).unwrap());
        assert_eq!(
            pair(folder.path(), &numbered(33), false, LIFE, before).unwrap(),
            Pairs::Full
        );
        assert!(!filled(folder.path(), LIFE, bound).unwrap());
        assert_eq!(
            pair(folder.path(), &numbered(33), false, LIFE, bound).unwrap(),
            Pairs::Anew
        );
        assert_eq!(
            read(folder.path()).unwrap().len(),
            33,
            "the ended one stays"
        );
        assert!(filled(folder.path(), LIFE, bound).unwrap());
        assert_eq!(
            pair(folder.path(), &numbered(34), false, LIFE, bound).unwrap(),
            Pairs::Full
        );
        // The first one's pairing ended: it pairs again only once another
        // has ended too, and then in its own entry's place.
        assert_eq!(
            pair(folder.path(), &numbered(1), false, LIFE, bound).unwrap(),
            Pairs::Full
        );
        let next = bound + day;
        assert_eq!(
            pair(folder.path(), &numbered(1), false, LIFE, next).unwrap(),
            Pairs::Anew
        );
        let kept = read(folder.path()).unwrap();
        assert_eq!(kept.len(), 33);
        assert_eq!(kept[32], Paired::at(numbered(1), next.as_secs()));
    }

    /// A file that cannot be read pairs nobody and is not judged full or
    /// not: it is a failure, and is left as it was.
    #[test]
    fn a_damaged_file_pairs_nobody() {
        let folder = crate::key_files::private_tempdir();
        crate::key_files::owner_only_file_anew(file(&folder), "damaged");
        assert!(filled(folder.path(), LIFE, THEN).is_err());
        assert!(pair(folder.path(), &numbered(1), true, LIFE, THEN).is_err());
        assert_eq!(written(&folder), "damaged");
    }

    /// Browsers are kept in the order they were paired. One paired again
    /// at the same address takes a new entry in place of its old one; the
    /// same key at another address is another paired browser (P12).
    #[test]
    fn a_browser_paired_again_replaces_its_own_entry_alone() {
        let folder = crate::key_files::private_tempdir();
        let later = THEN + Duration::from_secs(60);
        let phone = browser(BASE_POINT, "Phone");
        let laptop = browser(DOUBLED, "Laptop");
        let elsewhere = Browser {
            address: "http://localhost:9000".to_owned(),
            ..browser(BASE_POINT, "Phone, forwarded")
        };
        let renamed = browser(BASE_POINT, "Phone again");
        for added in [&phone, &laptop, &elsewhere] {
            add(folder.path(), added, THEN).unwrap();
        }
        add(folder.path(), &renamed, later).unwrap();
        let kept: Vec<_> = read(folder.path()).unwrap();
        let expected = [(laptop, THEN), (elsewhere, THEN), (renamed, later)]
            .map(|(browser, at)| Paired::at(browser, at.as_secs()));
        assert_eq!(kept, expected);
    }

    /// A file left by an earlier write that did not finish, whatever its
    /// permissions, is replaced by the new one.
    #[test]
    fn a_half_written_file_is_replaced() {
        let folder = crate::key_files::private_tempdir();
        key_files::hand_made_file(&folder.path().join(FRESH), b"left behind");
        add(folder.path(), &browser(BASE_POINT, "Phone"), THEN).unwrap();
        assert_eq!(read(folder.path()).unwrap().len(), 1);
        key_files::assert_owner_only_file(&file(&folder));
        assert!(!folder.path().join(FRESH).exists());
    }

    /// A file that is not a whole, valid one is damage: reading fails,
    /// nothing is added, and the file is left exactly as it was.
    #[test]
    fn a_damaged_file_is_a_failure_and_is_left_as_it_was() {
        let folder = crate::key_files::private_tempdir();
        let key = key_text(BASE_POINT);
        let entry = |key: &str, name: &str, address: &str, paired: &str| {
            format!(
                "{{\"version\":1,\"browsers\":[{{\"key\":\"{key}\",\"name\":{name},\
                 \"address\":{address},\"paired\":{paired}}}]}}"
            )
        };
        let good = entry(&key, "\"Phone\"", "\"http://localhost:7280\"", "5");
        crate::key_files::owner_only_file_anew(file(&folder), &good);
        assert_eq!(read(folder.path()).unwrap().len(), 1, "the form is good");
        let damaged = [
            String::new(),
            "{".to_owned(),
            "[]".to_owned(),
            "{\"browsers\":[]}".to_owned(),
            "{\"version\":1}".to_owned(),
            "{\"version\":2,\"browsers\":[]}".to_owned(),
            "{\"version\":\"1\",\"browsers\":[]}".to_owned(),
            "{\"version\":1,\"browsers\":{}}".to_owned(),
            "{\"version\":1,\"browsers\":[7]}".to_owned(),
            entry("AAAA", "\"Phone\"", "\"http://localhost:7280\"", "5"),
            entry(&key, "\"\"", "\"http://localhost:7280\"", "5"),
            entry(&key, "7", "\"http://localhost:7280\"", "5"),
            entry(&key, "\"Phone\"", "7", "5"),
            entry(&key, "\"Phone\"", "\"http://localhost:7280\"", "\"5\""),
            entry(&key, "\"Phone\"", "\"http://localhost:7280\"", "-5"),
        ];
        for text in damaged {
            crate::key_files::owner_only_file_anew(file(&folder), &text);
            let failed = read(folder.path()).unwrap_err();
            assert_eq!(failed.kind(), io::ErrorKind::InvalidData, "{text}");
            assert_eq!(
                failed.to_string(),
                "browsers.json is damaged: no browser was added or removed"
            );
            let refused = add(folder.path(), &browser(DOUBLED, "Laptop"), THEN);
            assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert_eq!(written(&folder), text, "left as it was");
            assert!(!folder.path().join(FRESH).exists());
        }
    }

    /// WREV-07: a file whose access was changed, however it was, pairs
    /// nobody: it is refused by its name, nothing in it is changed, and it
    /// is left as it is.
    #[test]
    fn wrev_07_a_file_whose_access_was_changed_is_refused_and_left_as_it_was() {
        for (change, expose) in key_files::exposures() {
            let folder = key_files::private_tempdir();
            add(folder.path(), &browser(BASE_POINT, "Phone"), THEN).unwrap();
            let (path, was) = (file(&folder), written(&folder));
            expose(&path);
            let exposed = key_files::access(&path);

            let refused = format!("{} is not private to its user", path.display());
            let laptop = browser(DOUBLED, "Laptop");
            for failed in [
                read(folder.path()).map(drop),
                add(folder.path(), &laptop, THEN).map(drop),
                remove(folder.path(), ID_OF_BASE, &mut || false).map(drop),
            ] {
                assert_eq!(failed.unwrap_err().to_string(), refused, "{change}");
            }
            assert_eq!(key_files::access(&path), exposed, "{change}");
            assert_eq!(written(&folder), was, "{change}");
        }
    }

    /// WREV-07: in a folder whose access was changed no browser is paired
    /// and nothing is made. The folder is named and left as it is.
    #[test]
    fn wrev_07_a_folder_whose_access_was_changed_is_refused_and_left_as_it_was() {
        let folder = key_files::private_tempdir();
        key_files::expose_folder(folder.path());
        let exposed = key_files::access(folder.path());
        let refused = format!(
            "unsafe runtime directory {}: {}",
            folder.path().display(),
            key_files::LOOSE
        );
        let phone = browser(BASE_POINT, "Phone");
        for failed in [
            read(folder.path()).map(drop),
            add(folder.path(), &phone, THEN).map(drop),
            remove(folder.path(), ID_OF_BASE, &mut || false).map(drop),
        ] {
            assert_eq!(failed.unwrap_err().to_string(), refused);
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
        assert_eq!(key_files::access(folder.path()), exposed);
    }

    /// A file larger than any that this web monitor writes is damage, and
    /// one of exactly the most bytes read is still read whole.
    #[test]
    fn a_file_over_the_most_bytes_read_is_damage() {
        let folder = crate::key_files::private_tempdir();
        let whole = "{\"version\":1,\"browsers\":[]}";
        let padded = |bytes: u64| format!("{whole}{}", " ".repeat(bytes as usize - whole.len()));
        crate::key_files::owner_only_file_anew(file(&folder), padded(FILE_MOST));
        assert_eq!(read(folder.path()).unwrap(), []);
        crate::key_files::owner_only_file_anew(file(&folder), padded(FILE_MOST + 1));
        assert_eq!(
            read(folder.path()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    /// What is at the file's name and is no plain file is never read, and
    /// a folder that cannot be written fails the pairing.
    #[test]
    fn what_is_no_plain_file_is_never_read() {
        let folder = crate::key_files::private_tempdir();
        fs::create_dir(file(&folder)).unwrap();
        assert!(read(folder.path()).is_err());
        assert!(add(folder.path(), &browser(BASE_POINT, "Phone"), THEN).is_err());
        let missing = folder.path().join("no such folder");
        assert_eq!(read(&missing).unwrap(), []);
        let failed = add(&missing, &browser(BASE_POINT, "Phone"), THEN).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::NotFound);
        // A folder where the new file goes cannot be cleared as a file.
        let blocked = crate::key_files::private_tempdir();
        fs::create_dir(blocked.path().join(FRESH)).unwrap();
        assert!(add(blocked.path(), &browser(BASE_POINT, "Phone"), THEN).is_err());
        assert!(!file(&blocked).exists());
    }

    /// The same key at another address, which is another paired browser
    /// with the same browser ID (P12).
    fn elsewhere(name: &str) -> Browser {
        Browser {
            address: "http://localhost:9000".to_owned(),
            ..browser(BASE_POINT, name)
        }
    }

    /// P16: a revoked browser is gone from the file at every address it
    /// was paired at, and nobody else is. Revoking a browser that is not
    /// there removes nobody and writes nothing.
    #[test]
    fn revoking_removes_that_browser_alone_and_wherever_it_was_paired() {
        let folder = crate::key_files::private_tempdir();
        assert_eq!(
            remove(folder.path(), ID_OF_BASE, &mut || false).unwrap(),
            []
        );
        assert!(!file(&folder).exists(), "nothing to change makes no file");
        let (phone, laptop) = (browser(BASE_POINT, "Phone"), browser(DOUBLED, "Laptop"));
        for added in [&phone, &laptop, &elsewhere("Phone, forwarded")] {
            add(folder.path(), added, THEN).unwrap();
        }
        let gone = remove(folder.path(), ID_OF_BASE, &mut || false).unwrap();
        let names: Vec<_> = gone.iter().map(|gone| gone.browser.name.text()).collect();
        assert_eq!(names, ["Phone", "Phone, forwarded"]);
        let kept = [Paired::at(laptop, THEN.as_secs())];
        assert_eq!(read(folder.path()).unwrap(), kept);
        key_files::assert_owner_only_file(&file(&folder));
        assert!(!folder.path().join(FRESH).exists());
        let written = written(&folder);
        // Left as it is: a file that were written again would replace this.
        key_files::hand_made_file(&file(&folder), written.as_bytes());
        let was = fs::metadata(file(&folder)).unwrap().permissions();
        assert_eq!(
            remove(folder.path(), ID_OF_BASE, &mut || false).unwrap(),
            []
        );
        assert_eq!(
            remove(folder.path(), "Laptop", &mut || false).unwrap(),
            [],
            "no name"
        );
        assert_eq!(fs::metadata(file(&folder)).unwrap().permissions(), was);
        assert_eq!(read(folder.path()).unwrap(), kept);
    }

    /// C14, P16: the file goes whole, whatever it holds, under its lock,
    /// and nobody is paired from then on. With no file, and in a home
    /// without a `web` folder, there is nothing to remove, and nothing is
    /// made.
    #[test]
    fn clearing_removes_the_file_whole_under_its_lock() {
        let folder = crate::key_files::private_tempdir();
        add(folder.path(), &browser(BASE_POINT, "Phone"), THEN).unwrap();
        add(folder.path(), &browser(DOUBLED, "Laptop"), THEN).unwrap();
        assert!(clear(folder.path(), &mut || false, &mut Patience::default()).unwrap());
        assert!(!file(&folder).exists());
        assert_eq!(read(folder.path()).unwrap(), []);
        assert!(
            !clear(folder.path(), &mut || false, &mut Patience::default()).unwrap(),
            "nothing was there"
        );

        crate::key_files::owner_only_file_anew(file(&folder), "{");
        assert!(read(folder.path()).is_err(), "it is damaged");
        assert!(
            clear(folder.path(), &mut || false, &mut Patience::default()).unwrap(),
            "a damaged file goes too"
        );
        assert!(!file(&folder).exists());

        let missing = folder.path().join("no such folder");
        assert!(!clear(&missing, &mut || false, &mut Patience::default()).unwrap());
        assert!(!missing.exists(), "no folder was made");

        // Without the lock it goes too, and that is a failure.
        add(folder.path(), &browser(BASE_POINT, "Phone"), THEN).unwrap();
        fs::remove_file(folder.path().join(LOCK)).unwrap();
        fs::create_dir(folder.path().join(LOCK)).unwrap();
        assert!(clear(folder.path(), &mut || false, &mut Patience::default()).is_err());
        assert!(!file(&folder).exists());
    }

    /// C2, C5, D4: a browser is renamed by its browser ID at every address
    /// it was paired at, and nobody else is. Its key, its address, its
    /// pairing date and its last use stay as they were. Renaming a
    /// browser that is not there, and one to the name it has, writes
    /// nothing.
    #[test]
    fn renaming_changes_that_browsers_name_alone_and_wherever_it_was_paired() {
        let folder = crate::key_files::private_tempdir();
        let new = Supplied::name("Jack's phone").unwrap();
        assert_eq!(
            rename(folder.path(), ID_OF_BASE, &new, &mut || false).unwrap(),
            []
        );
        assert!(!file(&folder).exists(), "nothing to change makes no file");
        let (phone, laptop) = (browser(BASE_POINT, "Phone"), browser(DOUBLED, "Laptop"));
        let forwarded = elsewhere("Phone, forwarded");
        for added in [&phone, &laptop, &forwarded] {
            add(folder.path(), added, THEN).unwrap();
        }
        let then = THEN.as_secs();
        let [phone, laptop, forwarded] =
            [phone, laptop, forwarded].map(|browser| Paired::at(browser, then));
        let hour = Duration::from_secs(3600);
        used(folder.path(), &[(&phone, THEN + hour)]).unwrap();

        let were = rename(folder.path(), ID_OF_BASE, &new, &mut || false).unwrap();
        let names: Vec<_> = were.iter().map(|was| was.browser.name.text()).collect();
        assert_eq!(names, ["Phone", "Phone, forwarded"]);
        let kept = read(folder.path()).unwrap();
        let names: Vec<_> = kept.iter().map(|kept| kept.browser.name.text()).collect();
        assert_eq!(names, ["Jack's phone", "Laptop", "Jack's phone"]);
        let last: Vec<_> = kept.iter().map(Paired::last_used).collect();
        assert_eq!(last, [then + 3600, then, then], "each last use stays");
        let mut same = kept.clone();
        for (one, was) in same.iter_mut().zip([&phone, &laptop, &forwarded]) {
            one.browser.name = was.browser.name.clone();
            one.used = was.used;
        }
        assert_eq!(same, [phone, laptop, forwarded], "nothing else");
        key_files::assert_owner_only_file(&file(&folder));
        assert!(!folder.path().join(FRESH).exists());

        // Left as it is: a file that were written again would replace this.
        let text = written(&folder);
        key_files::hand_made_file(&file(&folder), text.as_bytes());
        let was = fs::metadata(file(&folder)).unwrap().permissions();
        assert_eq!(
            rename(folder.path(), ID_OF_BASE, &new, &mut || false)
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            rename(folder.path(), "Laptop", &new, &mut || false).unwrap(),
            [],
            "no name"
        );
        assert_eq!(rename(folder.path(), "", &new, &mut || false).unwrap(), []);
        assert_eq!(fs::metadata(file(&folder)).unwrap().permissions(), was);
        assert_eq!(read(folder.path()).unwrap(), kept);

        crate::key_files::owner_only_file_anew(file(&folder), "{");
        let failed = rename(folder.path(), ID_OF_BASE, &new, &mut || false).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::InvalidData);
        assert_eq!(written(&folder), "{");
    }

    /// D16, P14: the last use of the pairings that are named is saved, in
    /// whole seconds, and nothing else of the file changes. A pairing that
    /// the file does not hold is not put there. A browser that is paired
    /// again starts anew: its pairing is its first use.
    #[test]
    fn a_last_use_is_saved_for_the_pairings_named_and_no_other() {
        let folder = crate::key_files::private_tempdir();
        let (phone, laptop) = (browser(BASE_POINT, "Phone"), browser(DOUBLED, "Laptop"));
        let forwarded = elsewhere("Phone");
        for added in [&phone, &laptop, &forwarded] {
            add(folder.path(), added, THEN).unwrap();
        }
        let then = THEN.as_secs();
        let [phone, laptop, forwarded] =
            [phone, laptop, forwarded].map(|browser| Paired::at(browser, then));
        let stranger = Paired::at(browser(RFC_6979, "Stranger"), then);
        let hour = Duration::from_secs(3600);
        // Under another name, as one that was renamed since it signed in.
        let renamed = Paired::at(browser(DOUBLED, "Renamed"), 7);
        let uses = [
            (&phone, THEN + hour),
            (&stranger, THEN + hour),
            (&renamed, THEN + hour * 2),
        ];
        used(folder.path(), &uses).unwrap();
        let kept = read(folder.path()).unwrap();
        assert_eq!(kept.len(), 3, "nobody is added and nobody removed");
        let last = kept.iter().map(Paired::last_used).collect::<Vec<_>>();
        assert_eq!(last, [then + 3600, then + 7200, then]);
        let mut same = kept.clone();
        for (one, was) in same.iter_mut().zip([&phone, &laptop, &forwarded]) {
            one.used = was.used;
        }
        assert_eq!(same, [phone.clone(), laptop, forwarded], "nothing else");
        key_files::assert_owner_only_file(&file(&folder));
        assert!(!folder.path().join(FRESH).exists());
        assert!(written(&folder).contains(&format!("\"used\":{}", then + 3600)));
        // Left as it is: a file that were written again would replace this.
        let text = written(&folder);
        key_files::hand_made_file(&file(&folder), text.as_bytes());
        let was = fs::metadata(file(&folder)).unwrap().permissions();
        used(folder.path(), &[(&phone, THEN + hour)]).unwrap();
        used(folder.path(), &[]).unwrap();
        assert_eq!(fs::metadata(file(&folder)).unwrap().permissions(), was);
        // Paired again, a day later.
        let day = Duration::from_secs(86_400);
        add(folder.path(), &phone.browser, THEN + day).unwrap();
        let anew = read(folder.path()).unwrap().pop().unwrap();
        assert_eq!(
            (anew.paired, anew.last_used()),
            (then + 86_400, then + 86_400)
        );
    }

    /// A last use is saved under the file's lock and to a whole file
    /// only: where either fails, the file is left as it was.
    #[test]
    fn a_last_use_is_not_saved_to_a_damaged_file_or_without_the_lock() {
        let folder = crate::key_files::private_tempdir();
        let phone = Paired::at(browser(BASE_POINT, "Phone"), THEN.as_secs());
        let uses = [(&phone, THEN + Duration::from_secs(60))];
        crate::key_files::owner_only_file_anew(file(&folder), "{");
        let failed = used(folder.path(), &uses).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::InvalidData);
        assert_eq!(written(&folder), "{");
        fs::remove_file(file(&folder)).unwrap();
        add(folder.path(), &phone.browser, THEN).unwrap();
        let was = written(&folder);
        fs::remove_file(folder.path().join(LOCK)).unwrap();
        fs::create_dir(folder.path().join(LOCK)).unwrap();
        assert!(used(folder.path(), &uses).is_err());
        assert_eq!(written(&folder), was);
    }

    /// An entry that names no last use was never used since it was
    /// paired: its last use is its pairing. One whose last use is no
    /// whole number that is not negative is damage.
    #[test]
    fn an_entry_with_no_last_use_counts_from_its_pairing() {
        let folder = crate::key_files::private_tempdir();
        let entry = |used: &str| {
            format!(
                "{{\"version\":1,\"browsers\":[{{\"key\":\"{}\",\"name\":\"Phone\",\
                 \"address\":\"http://localhost:7280\",\"paired\":5{used}}}]}}",
                key_text(BASE_POINT)
            )
        };
        let last_used = |used: &str| {
            crate::key_files::owner_only_file_anew(file(&folder), entry(used));
            let read = read(folder.path());
            read.map(|read| (read[0].paired, read[0].last_used()))
        };
        assert_eq!(last_used("").unwrap(), (5, 5));
        assert_eq!(last_used(",\"used\":9").unwrap(), (5, 9));
        for damaged in ["\"9\"", "-9", "9.5", "null", "[9]"] {
            let failed = last_used(&format!(",\"used\":{damaged}")).unwrap_err();
            assert_eq!(failed.kind(), io::ErrorKind::InvalidData, "{damaged}");
        }
    }

    /// WREV-03 (P13): a pairing ends when it was not used for its life,
    /// in days: at the bound and not a second before, counted from its
    /// last use in whole seconds. One that was used at a date that is
    /// still to come has not ended.
    #[test]
    fn wrev_03_a_pairing_ends_when_it_was_not_used_for_its_days() {
        let day = Duration::from_secs(86_400);
        let (second, milli) = (Duration::from_secs(1), Duration::from_millis(1));
        let paired = Paired::at(browser(BASE_POINT, "Phone"), THEN.as_secs());
        let start = Duration::from_secs(THEN.as_secs());
        for days in [1, 30, 365] {
            let (life, bound) = (Life::days(days), start + day * u32::from(days));
            assert!(!paired.ended(life, start), "{days}");
            assert!(!paired.ended(life, bound - second), "{days}");
            assert!(!paired.ended(life, bound - milli), "{days}");
            assert!(paired.ended(life, bound), "{days}");
            assert!(paired.ended(life, bound + day * 400), "{days}");
        }
        assert!(!paired.ended(Life::days(1), Duration::ZERO), "used later");
        // Counted from its last use, not from its pairing.
        let folder = crate::key_files::private_tempdir();
        add(folder.path(), &paired.browser, THEN).unwrap();
        used(folder.path(), &[(&paired, start + day * 3)]).unwrap();
        let used = read(folder.path()).unwrap().remove(0);
        assert!(!used.ended(Life::days(2), start + day * 5 - second));
        assert!(used.ended(Life::days(2), start + day * 5));
    }

    /// The pairings that are judged to end go from the file, each one
    /// that is judged so and no other, and are given. Where none is, the
    /// file is left as it was.
    #[test]
    fn the_pairings_that_end_go_from_the_file_and_no_other() {
        let folder = crate::key_files::private_tempdir();
        let nobody = end(folder.path(), &mut || false, |_| true).unwrap();
        assert_eq!(nobody, []);
        assert!(!file(&folder).exists(), "nothing to change makes no file");
        let (phone, laptop) = (browser(BASE_POINT, "Phone"), browser(DOUBLED, "Laptop"));
        for added in [&phone, &laptop, &elsewhere("Phone, forwarded")] {
            add(folder.path(), added, THEN).unwrap();
        }
        let forwarded = |paired: &Paired| paired.browser.address == "http://localhost:9000";
        let gone = end(folder.path(), &mut || false, forwarded).unwrap();
        let names: Vec<_> = gone.iter().map(|gone| gone.browser.name.text()).collect();
        assert_eq!(names, ["Phone, forwarded"]);
        let kept = [phone, laptop].map(|browser| Paired::at(browser, THEN.as_secs()));
        assert_eq!(read(folder.path()).unwrap(), kept);
        assert_eq!(end(folder.path(), &mut || false, |_| false).unwrap(), []);
        assert_eq!(read(folder.path()).unwrap(), kept);
        assert_eq!(end(folder.path(), &mut || false, |_| true).unwrap(), kept);
        assert_eq!(read(folder.path()).unwrap(), []);
    }

    /// A damaged file loses nobody's pairing to a revocation either: it
    /// fails, and the file is left exactly as it was.
    #[test]
    fn revoking_from_a_damaged_file_fails_and_leaves_it() {
        let folder = crate::key_files::private_tempdir();
        crate::key_files::owner_only_file_anew(file(&folder), "{");
        let failed = remove(folder.path(), ID_OF_BASE, &mut || false).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::InvalidData);
        assert_eq!(written(&folder), "{");
    }

    /// Whoever changes the file holds its lock first: where the lock
    /// cannot be held, nothing is added and nothing removed.
    #[test]
    fn nothing_is_changed_without_the_lock() {
        let folder = crate::key_files::private_tempdir();
        add(folder.path(), &browser(BASE_POINT, "Phone"), THEN).unwrap();
        key_files::assert_owner_only_file(&folder.path().join(LOCK));
        let was = written(&folder);
        fs::remove_file(folder.path().join(LOCK)).unwrap();
        fs::create_dir(folder.path().join(LOCK)).unwrap();
        assert!(add(folder.path(), &browser(DOUBLED, "Laptop"), THEN).is_err());
        assert!(remove(folder.path(), ID_OF_BASE, &mut || false).is_err());
        assert_eq!(written(&folder), was);
    }

    /// A lock that another program goes on holding keeps no turn of the
    /// web monitor waiting: what a turn does fails after its few tries,
    /// names the lock and changes nothing. What a command does too gives
    /// up when its caller's wait says so.
    #[test]
    fn a_lock_that_is_never_let_go_fails_each_change_and_changes_nothing() {
        let folder = crate::key_files::private_tempdir();
        let phone = Paired::at(browser(BASE_POINT, "Phone"), THEN.as_secs());
        add(folder.path(), &phone.browser, THEN).unwrap();
        let was = written(&folder);
        let _held = climon2_platform::home_lock::wait(&folder.path().join(LOCK)).unwrap();
        let laptop = browser(DOUBLED, "Laptop");
        let life = Life::days(30);
        let new = Supplied::name("Desk").unwrap();
        let mut waited = 0;
        let mut twice = || {
            waited += 1;
            waited % 2 == 1
        };
        let failed = [
            pair(folder.path(), &laptop, true, life, THEN).unwrap_err(),
            used(folder.path(), &[(&phone, THEN + Duration::from_secs(60))]).unwrap_err(),
            end(folder.path(), &mut twice, |_| true).unwrap_err(),
            remove(folder.path(), ID_OF_BASE, &mut twice).unwrap_err(),
            rename(folder.path(), ID_OF_BASE, &new, &mut twice).unwrap_err(),
        ];
        let said = format!(
            "{}: another program holds it",
            folder.path().join(LOCK).display()
        );
        for failed in failed {
            assert_eq!(failed.to_string(), said);
        }
        assert_eq!(waited, 6, "each waited once and was told to stop");
        assert_eq!(written(&folder), was);
    }

    /// C2: a browser is named by its browser ID or by its name. A name
    /// that browsers with different IDs share names none of them, and
    /// their IDs are given. An ID is found before any name is looked at.
    #[test]
    fn a_browser_is_named_by_its_id_or_by_a_name_that_is_its_alone() {
        let paired = |browser: Browser| Paired::at(browser, 5);
        let other = ID_OF_DOUBLED;
        let browsers = [
            paired(browser(BASE_POINT, "Phone")),
            paired(browser(DOUBLED, "Laptop")),
            paired(elsewhere("Phone")),
            paired(elsewhere("Shared")),
            paired(browser(DOUBLED, "Shared")),
            // A browser that was given another's browser ID as its name.
            paired(browser(DOUBLED, ID_OF_BASE)),
        ];
        let id = |text: &str| Ok(text.to_owned());
        assert_eq!(named(&browsers, ID_OF_BASE), id(ID_OF_BASE));
        assert_eq!(named(&browsers, other), id(other));
        assert_eq!(named(&browsers, "Laptop"), id(other));
        assert_eq!(named(&browsers, "Phone"), id(ID_OF_BASE), "one browser");
        let mut both = vec![other.to_owned(), ID_OF_BASE.to_owned()];
        both.sort();
        assert_eq!(named(&browsers, "Shared"), Err(Unnamed::Shared(both)));
        for nobody in ["", "phone", "Phone ", "Tablet", &ID_OF_BASE[..7]] {
            assert_eq!(named(&browsers, nobody), Err(Unnamed::Nobody), "{nobody}");
        }
        assert_eq!(named(&[], ID_OF_BASE), Err(Unnamed::Nobody));
    }
}
