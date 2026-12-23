//! The paired browsers a web monitor remembers (resolution #236, items 1
//! and 14): one owner-only file in the home's `web` folder, which holds
//! each browser's public key, name, address and pairing date, and nothing
//! that proves a pairing. Whoever reads it can check a browser and cannot
//! pose as one.
//!
//! A file that is missing means that no browser is paired. Anything else
//! that is not a whole, valid file is damage: it is a failure, never read
//! as empty and never repaired, so a damaged file can lose nobody's
//! pairing and admit nobody. It is opened only when it is a plain file,
//! never through a link, and replaced whole under a new name.
use crate::{json, key::PublicKey, pairing::Browser, state, supplied::Supplied};
use climon2_platform::private;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

/// The file of paired browsers.
const FILE: &str = "browsers.json";
/// Where a new one is written before it takes the file's name.
const FRESH: &str = "browsers.json.new";
/// The one version of the file so far.
const VERSION: u64 = 1;
/// The most bytes of the file that are read: far more than the browsers a
/// web monitor may pair take.
const FILE_MOST: u64 = 1024 * 1024;

/// A paired browser, as the file holds it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Paired {
    pub(crate) browser: Browser,
    /// When it was paired, in seconds since the Unix epoch.
    pub(crate) paired: u64,
}

impl Paired {
    fn written(&self) -> Value {
        json!({
            "key": self.browser.key.text(),
            "name": self.browser.name.text(),
            "address": self.browser.address,
            "paired": self.paired,
        })
    }

    fn read(entry: &Value) -> Option<Self> {
        let [key, name, address] = json::texts(entry, ["key", "name", "address"])?;
        let browser = Browser {
            key: PublicKey::read(key)?,
            name: Supplied::name(name)?,
            address: address.to_owned(),
        };
        let paired = json::number(entry, "paired")?;
        Some(Self { browser, paired })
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
/// were paired.
pub(crate) fn read(folder: &Path) -> io::Result<Vec<Paired>> {
    let file = match private::open_plain_file(&folder.join(FILE)) {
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

/// Adds `browser`, paired at the wall-clock time `now`, to the paired
/// browsers of `folder`. A browser that was already paired at that
/// address is paired anew: its earlier entry goes. The file is written
/// whole under a new name, owner-only, and renamed into place, so it is
/// never seen half written. The caller holds the folder's lock.
pub(crate) fn add(folder: &Path, browser: &Browser, now: Duration) -> io::Result<()> {
    let mut browsers = read(folder)?;
    browsers.retain(|paired| {
        (paired.browser.key, &paired.browser.address) != (browser.key, &browser.address)
    });
    browsers.push(Paired {
        browser: browser.clone(),
        paired: now.as_secs(),
    });
    let fresh = folder.join(FRESH);
    write(&fresh, &text(&browsers))?;
    fs::rename(&fresh, folder.join(FILE))
}

/// Writes `text` to a new owner-only file at `fresh`, in place of any that
/// an interrupted write left, and has the system store it.
fn write(fresh: &Path, text: &str) -> io::Result<()> {
    state::cleared(fs::remove_file(fresh))?;
    let mut file = private::create_private_file(fresh)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        key::tests::{BASE_POINT, DOUBLED, text as key_text},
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
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(read(folder.path()).unwrap(), []);
        assert!(!file(&folder).exists(), "reading makes no file");
        let phone = browser(BASE_POINT, "My \"phone\"");
        add(folder.path(), &phone, THEN).unwrap();
        let expected = format!(
            "{{\"browsers\":[{{\"address\":\"http://localhost:7280\",\"key\":\"{}\",\
             \"name\":\"My \\\"phone\\\"\",\"paired\":1797498720}}],\"version\":1}}\n",
            key_text(BASE_POINT)
        );
        assert_eq!(written(&folder), expected);
        key_files::assert_owner_only_file(&file(&folder));
        assert!(!folder.path().join(FRESH).exists());
        let paired = Paired {
            browser: phone,
            paired: 1_797_498_720,
        };
        assert_eq!(read(folder.path()).unwrap(), [paired]);
    }

    /// Browsers are kept in the order they were paired. One paired again
    /// at the same address takes a new entry in place of its old one; the
    /// same key at another address is another paired browser (P12).
    #[test]
    fn a_browser_paired_again_replaces_its_own_entry_alone() {
        let folder = tempfile::tempdir().unwrap();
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
        let expected =
            [(laptop, THEN), (elsewhere, THEN), (renamed, later)].map(|(browser, at)| Paired {
                browser,
                paired: at.as_secs(),
            });
        assert_eq!(kept, expected);
    }

    /// A file left by an earlier write that did not finish, whatever its
    /// permissions, is replaced by the new one.
    #[test]
    fn a_half_written_file_is_replaced() {
        let folder = tempfile::tempdir().unwrap();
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
        let folder = tempfile::tempdir().unwrap();
        let key = key_text(BASE_POINT);
        let entry = |key: &str, name: &str, address: &str, paired: &str| {
            format!(
                "{{\"version\":1,\"browsers\":[{{\"key\":\"{key}\",\"name\":{name},\
                 \"address\":{address},\"paired\":{paired}}}]}}"
            )
        };
        let good = entry(&key, "\"Phone\"", "\"http://localhost:7280\"", "5");
        fs::write(file(&folder), &good).unwrap();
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
            fs::write(file(&folder), &text).unwrap();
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

    /// A file larger than any that this web monitor writes is damage, and
    /// one of exactly the most bytes read is still read whole.
    #[test]
    fn a_file_over_the_most_bytes_read_is_damage() {
        let folder = tempfile::tempdir().unwrap();
        let whole = "{\"version\":1,\"browsers\":[]}";
        let padded = |bytes: u64| format!("{whole}{}", " ".repeat(bytes as usize - whole.len()));
        fs::write(file(&folder), padded(FILE_MOST)).unwrap();
        assert_eq!(read(folder.path()).unwrap(), []);
        fs::write(file(&folder), padded(FILE_MOST + 1)).unwrap();
        assert_eq!(
            read(folder.path()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    /// What is at the file's name and is no plain file is never read, and
    /// a folder that cannot be written fails the pairing.
    #[test]
    fn what_is_no_plain_file_is_never_read() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(file(&folder)).unwrap();
        assert!(read(folder.path()).is_err());
        assert!(add(folder.path(), &browser(BASE_POINT, "Phone"), THEN).is_err());
        let missing = folder.path().join("no such folder");
        assert_eq!(read(&missing).unwrap(), []);
        let failed = add(&missing, &browser(BASE_POINT, "Phone"), THEN).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::NotFound);
        // A folder where the new file goes cannot be cleared as a file.
        let blocked = tempfile::tempdir().unwrap();
        fs::create_dir(blocked.path().join(FRESH)).unwrap();
        assert!(add(blocked.path(), &browser(BASE_POINT, "Phone"), THEN).is_err());
        assert!(!file(&blocked).exists());
    }
}
