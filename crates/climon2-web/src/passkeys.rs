//! The passkeys a web monitor keeps (resolution #236, item 10; #1134,
//! item 14): one owner-only file in the home's `web` folder, read and
//! written through the platform's key storage. It holds each passkey's
//! credential ID, public key, name, address and the date it was added,
//! and nothing that proves anything: whoever reads it can check a passkey
//! and cannot use one.
//!
//! The file also holds the 16 bytes a device knows this climon2 home's
//! user by. They are drawn once, when the first passkey is begun, and
//! name nobody.
//!
//! A file that is missing means that no passkey was added. One that is
//! not a whole, valid file is damage: a failure, never read as empty and
//! never repaired, so a damaged file loses nobody's passkey and admits
//! nobody.
//!
//! At most [`MOST`] passkeys are kept. One more is refused when it is
//! begun and again when it is added, and nothing is removed to make room.
//!
//! The file is changed by the web monitor, which adds a passkey and
//! removes one that a web view revokes, and by `c2 web revoke`, which
//! works whether a web monitor runs or not. So whoever changes it holds
//! a lock of its own meanwhile, `passkeys.lock`, and no change of one is
//! lost to another's. It is not the lock of the paired browsers: nothing
//! changes both files in one step, so neither change waits for the other
//! and no two locks are ever held at once.
//!
//! Nothing here remembers what the file holds. Whatever asks reads it
//! again, so a passkey that was removed, by whichever process, is known
//! to nobody from the moment the file is replaced.
use crate::{json, key::PublicKey, lock, supplied::Supplied};
use attested::CHALLENGE_BYTES;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use climon2_platform::{home_lock::Held, key_storage::KeyStore, patience::Patience};
use serde_json::{Value, json};
use std::{
    io,
    path::{Path, PathBuf},
};

pub(crate) mod asserted;
pub(crate) mod attested;
pub(crate) mod challenge;

/// The file of passkeys.
pub(crate) const FILE: &str = "passkeys.json";
/// The empty file that whoever changes the passkeys holds a lock on.
const LOCK: &str = "passkeys.lock";
/// The one version of the file so far.
const VERSION: u64 = 1;
/// The most passkeys that are kept (resolution #1134, item 14).
pub(crate) const MOST: usize = 32;
/// The bytes a device knows the user of one climon2 home by.
const USER_BYTES: usize = 16;

/// What gives random bytes: the operating system, or a test.
pub(crate) type Random = fn(&mut [u8]) -> io::Result<()>;

/// A passkey, as the file holds it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Passkey {
    /// Its credential ID, which its device knows it by.
    pub(crate) credential: Vec<u8>,
    /// Its public key.
    pub(crate) key: PublicKey,
    pub(crate) name: Supplied,
    /// The address it was added at, such as `http://localhost:7280`.
    pub(crate) address: String,
    /// When it was added, in seconds since the Unix epoch.
    pub(crate) added: u64,
}

impl Passkey {
    /// Its passkey ID, which the user knows it by.
    pub(crate) fn id(&self) -> String {
        self.key.passkey_id()
    }

    fn written(&self) -> Value {
        json!({
            "credential": URL_SAFE_NO_PAD.encode(&self.credential),
            "key": self.key.text(),
            "name": self.name.text(),
            "address": self.address,
            "added": self.added,
        })
    }

    /// The credential ID and the public key that `entry` holds.
    fn public(entry: &Value) -> Option<(Vec<u8>, PublicKey)> {
        let [credential, key] = json::texts(entry, ["credential", "key"])?;
        Some((attested::credential(credential)?, PublicKey::read(key)?))
    }

    fn read(entry: &Value) -> Option<Self> {
        let (credential, key) = Self::public(entry)?;
        let [name, address] = json::texts(entry, ["name", "address"])?;
        Some(Self {
            credential,
            key,
            name: Supplied::name(name)?,
            address: address.to_owned(),
            added: json::number(entry, "added")?,
        })
    }
}

/// What the file holds.
#[derive(Debug, Eq, PartialEq)]
struct Kept {
    /// What a device knows this home's user by.
    user: [u8; USER_BYTES],
    /// The passkeys, in the order they were added.
    passkeys: Vec<Passkey>,
}

impl Kept {
    /// What the file's `bytes` hold.
    fn parsed(bytes: &[u8]) -> Option<Self> {
        let file = json::object(bytes)?;
        let known = json::number(&file, "version") == Some(VERSION);
        let kept = Self {
            user: Self::user(&file)?,
            passkeys: Self::passkeys(&file)?,
        };
        known.then_some(kept)
    }

    /// What a device knows this home's user by, as `file` holds it.
    fn user(file: &Value) -> Option<[u8; USER_BYTES]> {
        let [user] = json::texts(file, ["user"])?;
        URL_SAFE_NO_PAD.decode(user).ok()?.try_into().ok()
    }

    /// The passkeys that `file` holds.
    fn passkeys(file: &Value) -> Option<Vec<Passkey>> {
        let entries = file.get("passkeys")?.as_array()?;
        entries.iter().map(Passkey::read).collect()
    }

    /// Whether `passkey` may be added: there is room, and none with its
    /// credential ID is kept.
    fn takes(&self, passkey: &Passkey) -> Result<(), Refused> {
        let known = |kept: &Passkey| kept.credential == passkey.credential;
        if self.passkeys.len() >= MOST {
            Err(Refused::Full)
        } else if self.passkeys.iter().any(known) {
            Err(Refused::Known)
        } else {
            Ok(())
        }
    }

    /// The file's content.
    fn text(&self) -> String {
        let passkeys: Vec<_> = self.passkeys.iter().map(Passkey::written).collect();
        let user = URL_SAFE_NO_PAD.encode(self.user);
        json!({ "version": VERSION, "user": user, "passkeys": passkeys }).to_string()
    }
}

/// The damage that a file which is not a whole, valid one is.
fn damaged() -> io::Error {
    let message = format!("{FILE} is damaged: no passkey was added or removed");
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// The failure that a file which went since a passkey was begun is: its
/// passkeys were removed meanwhile, and the one being added goes with
/// them.
fn gone() -> io::Error {
    let message = format!("{FILE} is gone: no passkey was added");
    io::Error::new(io::ErrorKind::NotFound, message)
}

/// Why a passkey was not begun or not added.
#[derive(Debug)]
pub(crate) enum Refused {
    /// As many passkeys are kept as may be.
    Full,
    /// A passkey with that credential ID is kept already.
    Known,
    /// The file could not be read or written, or the system gave no
    /// random bytes.
    Failed(io::Error),
}

impl From<io::Error> for Refused {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

/// What a browser needs to have its device make a passkey.
pub(crate) struct Begun {
    /// The challenge the passkey must be made for.
    pub(crate) challenge: [u8; CHALLENGE_BYTES],
    /// What the device knows this home's user by.
    pub(crate) user: [u8; USER_BYTES],
    /// The credential IDs of the passkeys that are kept, so that a device
    /// that holds one makes no second.
    pub(crate) exclude: Vec<Vec<u8>>,
}

/// The passkeys of one climon2 home.
#[derive(Debug)]
pub(crate) struct Passkeys {
    /// The home's `web` folder.
    folder: PathBuf,
    random: Random,
}

impl Passkeys {
    /// The passkeys of the home whose `web` folder is `folder`, with
    /// random bytes from `random`.
    pub(crate) fn of(folder: &Path, random: Random) -> Self {
        let folder = folder.to_path_buf();
        Self { folder, random }
    }

    /// The folder's key files, when only the user can reach it.
    fn store(&self) -> io::Result<KeyStore> {
        KeyStore::open(&self.folder)
    }

    /// What the file holds. None when there is no file.
    fn read(&self) -> io::Result<Option<Kept>> {
        let Some(bytes) = self.store()?.load(FILE)? else {
            return Ok(None);
        };
        Kept::parsed(&bytes).map(Some).ok_or_else(damaged)
    }

    /// Makes `kept` what the file holds: it is replaced whole, owner-only.
    fn write(&self, kept: &Kept) -> io::Result<()> {
        self.store()?.store(FILE, kept.text().as_bytes())
    }

    /// The lock that whoever changes the file holds, for as long as the
    /// value lives, in the folder that only the user can reach. Only one
    /// process at a time is past here, so what it reads then is what its
    /// change replaces. A lock that somebody holds is waited for as
    /// `waits` says ([`lock::had`]), and nobody is past here without it.
    fn alone(&self, waits: &mut dyn FnMut() -> bool) -> io::Result<Held> {
        self.store()?;
        lock::had(&self.folder.join(LOCK), waits)
    }

    /// The passkeys that are kept, in the order they were added: none
    /// without a file. A home that has no `web` folder has none either,
    /// and no folder is made for the asking.
    pub(crate) fn all(&self) -> io::Result<Vec<Passkey>> {
        if !self.folder.exists() {
            return Ok(Vec::new());
        }
        let kept = self.read()?;
        Ok(kept.map_or_else(Vec::new, |kept| kept.passkeys))
    }

    /// The lock, waited for as `waits` says, and what the file holds
    /// while it is held. None when there is no file.
    fn held(&self, waits: &mut dyn FnMut() -> bool) -> io::Result<(Held, Option<Kept>)> {
        let alone = self.alone(waits)?;
        Ok((alone, self.read()?))
    }

    /// A new file, which holds no passkey and newly drawn bytes for a
    /// device to know the user by.
    fn made(&self) -> io::Result<Kept> {
        let mut user = [u8::default(); USER_BYTES];
        (self.random)(&mut user)?;
        let passkeys = Vec::new();
        let kept = Kept { user, passkeys };
        self.write(&kept)?;
        Ok(kept)
    }

    /// What the file holds. With no file, one is made: alone, so that no
    /// two processes draw different bytes for the user. Only a turn of
    /// the web monitor asks, and waits for the lock as a turn may.
    fn kept(&self) -> io::Result<Kept> {
        let (_alone, kept) = self.held(&mut lock::briefly())?;
        kept.map_or_else(|| self.made(), Ok)
    }

    /// Begins a passkey: a new challenge, and what the file holds for a
    /// device. The first time, the bytes a device knows this home's user
    /// by are drawn and the file is made. Refused when [`MOST`] passkeys
    /// are kept.
    pub(crate) fn begin(&self) -> Result<Begun, Refused> {
        let kept = self.kept()?;
        if kept.passkeys.len() >= MOST {
            return Err(Refused::Full);
        }
        let mut challenge = [u8::default(); CHALLENGE_BYTES];
        (self.random)(&mut challenge)?;
        let exclude = kept.passkeys.into_iter().map(|passkey| passkey.credential);
        Ok(Begun {
            challenge,
            user: kept.user,
            exclude: exclude.collect(),
        })
    }

    /// Adds `passkey` after those that are kept. Refused when [`MOST`]
    /// are kept, when one with its credential ID is, and when no passkey
    /// was begun in this home, which has no file then. Only a turn of
    /// the web monitor adds one, and waits for the lock as a turn may.
    pub(crate) fn add(&self, passkey: Passkey) -> Result<(), Refused> {
        let (_alone, kept) = self.held(&mut lock::briefly())?;
        let mut kept = kept.ok_or_else(gone)?;
        kept.takes(&passkey)?;
        kept.passkeys.push(passkey);
        Ok(self.write(&kept)?)
    }

    /// Removes every passkey with the passkey ID `id`, and gives what was
    /// removed. Nothing, when no passkey has that ID: the file is left as
    /// it was then, and none is made. Once this returns, the file holds
    /// none of them. The file's lock is waited for as `waits` says.
    pub(crate) fn remove(
        &self,
        id: &str,
        waits: &mut dyn FnMut() -> bool,
    ) -> io::Result<Vec<Passkey>> {
        let (_alone, Some(mut kept)) = self.held(waits)? else {
            return Ok(Vec::new());
        };
        let all = std::mem::take(&mut kept.passkeys);
        let (gone, stay): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|passkey| passkey.id() == id);
        kept.passkeys = stay;
        if !gone.is_empty() {
            self.write(&kept)?;
        }
        Ok(gone)
    }

    /// Removes the file whole, whatever it holds, a damaged one too: no
    /// passkey is kept from then on, and the bytes a device knew this
    /// home's user by are gone with them. It goes under the file's lock,
    /// and without it, as a failure, once `waits` says so
    /// ([`crate::state::remove`]). Another program that holds the file is
    /// waited for with `patience`. True when there was a file. A home that
    /// has no `web` folder has none, and no folder is made for the asking.
    pub(crate) fn clear(
        &self,
        waits: &mut dyn FnMut() -> bool,
        patience: &mut Patience,
    ) -> io::Result<bool> {
        if !self.folder.exists() {
            return Ok(false);
        }
        let (file, lock) = (self.folder.join(FILE), self.folder.join(LOCK));
        crate::state::remove(&file, &lock, waits, patience)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // Each expectation is written from resolution #236, item 10, and
    // #1134, item 14, and from the web view protocol's Adding a passkey.
    use super::*;
    use crate::{
        key::tests::{
            BASE_POINT, DOUBLED, PASSKEY_OF_BASE, PASSKEY_OF_DOUBLED, key, text as key_text,
        },
        key_files,
    };

    /// Random bytes that count up from 1, in each draw.
    pub(crate) fn counted(bytes: &mut [u8]) -> io::Result<()> {
        for (byte, count) in bytes.iter_mut().zip(1..) {
            *byte = count;
        }
        Ok(())
    }

    fn dry(_: &mut [u8]) -> io::Result<()> {
        Err(io::Error::other("no random bytes"))
    }

    /// The `user` that [`counted`] gives, as the file and a `result`
    /// hold it.
    pub(crate) const USER: &str = "AQIDBAUGBwgJCgsMDQ4PEA";

    struct Home {
        folder: tempfile::TempDir,
        passkeys: Passkeys,
    }

    fn home() -> Home {
        let folder = crate::key_files::private_tempdir();
        let passkeys = Passkeys::of(&folder.path().join("web"), counted);
        Home { folder, passkeys }
    }

    impl Home {
        fn file(&self) -> std::path::PathBuf {
            self.folder.path().join("web").join(FILE)
        }

        fn written(&self) -> String {
            std::fs::read_to_string(self.file()).unwrap()
        }

        fn write(&self, text: &str) {
            self.passkeys
                .store()
                .unwrap()
                .store(FILE, text.as_bytes())
                .unwrap();
        }
    }

    /// The passkey with the credential ID `credential` and the key of
    /// the private key 2.
    pub(crate) fn passkey(credential: &[u8], name: &str) -> Passkey {
        Passkey {
            credential: credential.to_vec(),
            key: key(DOUBLED),
            name: Supplied::name(name).unwrap(),
            address: "http://localhost:7280".to_owned(),
            added: 1_797_498_720,
        }
    }

    /// The names of `passkeys`, in order.
    fn names(passkeys: &[Passkey]) -> Vec<&str> {
        passkeys.iter().map(|passkey| passkey.name.text()).collect()
    }

    /// The passkey with the credential ID `credential` and the key of
    /// the private key 1.
    fn other(credential: &[u8], name: &str) -> Passkey {
        Passkey {
            key: key(BASE_POINT),
            ..passkey(credential, name)
        }
    }

    fn refused<T>(result: Result<T, Refused>) -> String {
        match result {
            Ok(_) => "done".to_owned(),
            Err(Refused::Full) => "full".to_owned(),
            Err(Refused::Known) => "known".to_owned(),
            Err(Refused::Failed(error)) => error.to_string(),
        }
    }

    /// P10: the first passkey that is begun makes the file, owner-only,
    /// with the bytes a device knows the user by and no passkey. Each
    /// later one is given the same bytes, a challenge of 32 bytes, and the
    /// credential IDs that are kept.
    #[test]
    fn beginning_gives_a_challenge_the_user_and_the_kept_credential_ids() {
        let home = home();
        assert!(!home.file().exists());
        let begun = home.passkeys.begin().unwrap();
        let counted: Vec<u8> = (1..=32).collect();
        assert_eq!(begun.challenge.to_vec(), counted);
        assert_eq!(begun.user.to_vec(), counted[..16]);
        assert_eq!(begun.exclude, Vec::<Vec<u8>>::new());
        let empty = format!("{{\"passkeys\":[],\"user\":\"{USER}\",\"version\":1}}");
        assert_eq!(home.written(), empty);
        key_files::assert_owner_only_file(&home.file());

        home.passkeys.add(passkey(&[1, 2], "One")).unwrap();
        home.passkeys.add(passkey(&[3], "Two")).unwrap();
        // The bytes of the user are the file's from now on, never drawn
        // again.
        let later = Passkeys::of(&home.folder.path().join("web"), |bytes| {
            bytes.fill(9);
            Ok(())
        });
        let begun = later.begin().unwrap();
        assert_eq!(begun.challenge, [9; 32]);
        assert_eq!(begun.user.to_vec(), counted[..16]);
        assert_eq!(begun.exclude, [vec![1, 2], vec![3]]);
    }

    /// P10: the file holds a passkey's credential ID, public key, name,
    /// address and date, and nothing else, in the order they were added.
    #[test]
    fn the_file_holds_the_public_part_of_each_passkey() {
        let home = home();
        home.passkeys.begin().unwrap();
        let first = passkey(&[0xfb, 0xff], "My \"key\"");
        let second = Passkey {
            key: key(BASE_POINT),
            address: "https://buildbox.example.net".to_owned(),
            added: 5,
            ..passkey(&[3], "Two")
        };
        home.passkeys.add(first.clone()).unwrap();
        home.passkeys.add(second.clone()).unwrap();
        let expected = format!(
            "{{\"passkeys\":[{{\"added\":1797498720,\"address\":\"http://localhost:7280\",\
             \"credential\":\"-_8\",\"key\":\"{}\",\"name\":\"My \\\"key\\\"\"}},\
             {{\"added\":5,\"address\":\"https://buildbox.example.net\",\"credential\":\"Aw\",\
             \"key\":\"{}\",\"name\":\"Two\"}}],\"user\":\"{USER}\",\"version\":1}}",
            key_text(DOUBLED),
            key_text(BASE_POINT)
        );
        assert_eq!(home.written(), expected);
        key_files::assert_owner_only_file(&home.file());
        let kept = home.passkeys.read().unwrap().unwrap();
        assert_eq!(kept.passkeys, [first, second]);
    }

    /// A passkey whose credential ID is kept already is not added again,
    /// and one that was never begun in this home is not added.
    #[test]
    fn a_passkey_is_added_once_and_only_after_one_was_begun() {
        let home = home();
        let never = refused(home.passkeys.add(passkey(&[1], "One")));
        assert_eq!(never, "passkeys.json is gone: no passkey was added");
        assert!(!home.file().exists());
        home.passkeys.begin().unwrap();
        home.passkeys.add(passkey(&[1], "One")).unwrap();
        let before = home.written();
        let again = Passkey {
            key: key(BASE_POINT),
            ..passkey(&[1], "Other")
        };
        assert_eq!(refused(home.passkeys.add(again)), "known");
        assert_eq!(home.written(), before);
        home.passkeys.add(passkey(&[1, 0], "Longer")).unwrap();
    }

    /// WLIM-03 (M14): 32 passkeys are kept. A 33rd is refused when it is
    /// begun, and when it is added, and nothing is removed to make room.
    #[test]
    fn wlim_03_a_33rd_passkey_is_refused_and_nothing_is_removed() {
        let home = home();
        for count in 0..32_u8 {
            assert_eq!(
                home.passkeys.begin().unwrap().exclude.len(),
                usize::from(count)
            );
            home.passkeys.add(passkey(&[count], "One")).unwrap();
        }
        let before = home.written();
        assert_eq!(refused(home.passkeys.begin()), "full");
        assert_eq!(refused(home.passkeys.add(passkey(&[32], "More"))), "full");
        assert_eq!(home.written(), before);
        let kept = home.passkeys.read().unwrap().unwrap();
        let credentials: Vec<_> = kept
            .passkeys
            .iter()
            .map(|kept| kept.credential[0])
            .collect();
        assert_eq!(credentials, (0..32).collect::<Vec<u8>>());
    }

    /// Without random bytes nothing is begun: no file is made for the
    /// user's bytes, and with a file no challenge is given.
    #[test]
    fn without_random_bytes_nothing_is_begun() {
        let home = home();
        let dry = Passkeys::of(&home.folder.path().join("web"), dry);
        assert_eq!(refused(dry.begin()), "no random bytes");
        assert!(!home.file().exists());
        home.passkeys.begin().unwrap();
        assert_eq!(refused(dry.begin()), "no random bytes");
    }

    /// A file that is not a whole, valid one is damage: nothing is begun
    /// or added, and the file stays as it is.
    #[test]
    fn a_damaged_file_is_a_failure_and_is_left_alone() {
        let entry = json!({ "credential": "AQ", "key": key_text(DOUBLED), "name": "One",
            "address": "http://localhost:7280", "added": 5 });
        let file = |entries: Value| json!({ "version": 1, "user": USER, "passkeys": entries });
        let whole = file(json!([entry]));
        let without = |name: &str| {
            let mut entry = entry.clone();
            entry.as_object_mut().unwrap().remove(name);
            file(json!([entry])).to_string()
        };
        let with = |name: &str, value: Value| {
            let mut entry = entry.clone();
            entry[name] = value;
            file(json!([entry])).to_string()
        };
        let long = URL_SAFE_NO_PAD.encode([1; 1024]);
        let home = home();
        home.write(&whole.to_string());
        assert_eq!(home.passkeys.begin().unwrap().exclude, [vec![1]]);
        home.write(&with(
            "credential",
            json!(URL_SAFE_NO_PAD.encode([1; 1023])),
        ));
        assert_eq!(home.passkeys.begin().unwrap().exclude, [vec![1; 1023]]);
        for damaged in [
            "{".to_owned(),
            "[]".to_owned(),
            whole.to_string().replace("\"version\":1", "\"version\":2"),
            whole
                .to_string()
                .replace("\"version\":1", "\"version\":1,\"version\":1"),
            whole.to_string().replace(",\"version\":1", ""),
            whole.to_string().replace(USER, &USER[..20]),
            whole.to_string().replace(USER, &format!("{USER}AA")),
            whole
                .to_string()
                .replace(&format!("\"user\":\"{USER}\","), ""),
            json!({ "version": 1, "user": USER }).to_string(),
            file(json!({})).to_string(),
            file(json!([1])).to_string(),
            without("credential"),
            without("key"),
            without("name"),
            without("address"),
            without("added"),
            with("credential", json!("")),
            with("credential", json!(long)),
            with("credential", json!("AQ==")),
            with("key", json!("AQ")),
            with("name", json!(" ")),
            with("added", json!(-1)),
            with("added", json!("5")),
        ] {
            home.write(&damaged);
            let message = "passkeys.json is damaged: no passkey was added or removed";
            assert_eq!(refused(home.passkeys.begin()), message, "{damaged}");
            let added = home.passkeys.add(passkey(&[2], "Two"));
            assert_eq!(refused(added), message, "{damaged}");
            assert_eq!(home.written(), damaged);
        }
    }

    /// A file that cannot be read fails the passkey that would be begun or
    /// added, and it is left as it is.
    #[test]
    fn a_file_that_cannot_be_read_begins_and_adds_nothing() {
        let home = home();
        std::fs::create_dir_all(home.file().join("kept")).unwrap();
        assert!(!["done", "full"].contains(&refused(home.passkeys.begin()).as_str()));
        let added = refused(home.passkeys.add(passkey(&[1], "One")));
        assert!(
            !["done", "full", "known"].contains(&added.as_str()),
            "{added}"
        );
        assert!(home.file().join("kept").is_dir());
    }

    /// A passkey is removed by its passkey ID: every one with that ID
    /// goes and no other, the bytes a device knows the user by stay, and
    /// the file is still owner-only. An ID that no passkey has, a name
    /// among it, changes nothing and makes no file.
    #[test]
    fn removing_takes_the_passkeys_with_that_id_and_no_other() {
        let home = home();
        assert_eq!(
            home.passkeys
                .remove(PASSKEY_OF_BASE, &mut || false)
                .unwrap(),
            []
        );
        assert!(!home.file().exists(), "nothing to change makes no file");
        home.passkeys.begin().unwrap();
        let laptop = passkey(&[2], "Laptop key");
        for added in [
            other(&[1], "Phone key"),
            laptop.clone(),
            other(&[3], "Twin"),
        ] {
            home.passkeys.add(added).unwrap();
        }
        assert_eq!(laptop.id(), PASSKEY_OF_DOUBLED);
        let gone = home
            .passkeys
            .remove(PASSKEY_OF_BASE, &mut || false)
            .unwrap();
        assert_eq!(names(&gone), ["Phone key", "Twin"]);
        assert_eq!(home.passkeys.all().unwrap(), std::slice::from_ref(&laptop));
        assert!(home.written().contains(&format!("\"user\":\"{USER}\"")));
        key_files::assert_owner_only_file(&home.file());

        let written = home.written();
        // Left as it is: a file that were written again would replace this.
        key_files::hand_made_file(&home.file(), written.as_bytes());
        let was = std::fs::metadata(home.file()).unwrap().permissions();
        assert_eq!(
            home.passkeys
                .remove(PASSKEY_OF_BASE, &mut || false)
                .unwrap(),
            []
        );
        assert_eq!(
            home.passkeys.remove("Laptop key", &mut || false).unwrap(),
            [],
            "no name"
        );
        assert_eq!(std::fs::metadata(home.file()).unwrap().permissions(), was);
        assert_eq!(home.passkeys.all().unwrap(), [laptop]);
    }

    /// A damaged file loses nobody's passkey to a removal either: it
    /// fails, and the file is left exactly as it was.
    #[test]
    fn removing_from_a_damaged_file_fails_and_leaves_it() {
        let home = home();
        home.write("{");
        let failed = home
            .passkeys
            .remove(PASSKEY_OF_BASE, &mut || false)
            .unwrap_err();
        let message = "passkeys.json is damaged: no passkey was added or removed";
        assert_eq!(failed.to_string(), message);
        assert_eq!(home.passkeys.all().unwrap_err().to_string(), message);
        assert_eq!(home.written(), "{");
    }

    /// The passkeys that are kept are read without making anything: a
    /// home with no `web` folder has none and gets no folder, and one
    /// with no file has none and gets no file.
    #[test]
    fn asking_for_the_passkeys_makes_nothing() {
        let home = home();
        let web = home.folder.path().join("web");
        assert_eq!(home.passkeys.all().unwrap(), []);
        assert!(!web.exists());
        climon2_platform::private::private_directory(&web).unwrap();
        assert_eq!(home.passkeys.all().unwrap(), []);
        assert!(!home.file().exists());
    }

    /// Whoever changes the file holds its lock first, an owner-only file
    /// beside it: where the lock cannot be taken, no user is drawn, and
    /// nothing is begun, added or removed.
    #[test]
    fn nothing_is_changed_without_the_lock() {
        let blocked = home();
        let lock = blocked.folder.path().join("web").join(LOCK);
        std::fs::create_dir_all(&lock).unwrap();
        assert!(blocked.passkeys.begin().is_err());
        assert!(!blocked.file().exists(), "no user was drawn");

        let home = home();
        let lock = home.folder.path().join("web").join(LOCK);
        home.passkeys.begin().unwrap();
        key_files::assert_owner_only_file(&lock);
        home.passkeys.add(passkey(&[1], "One")).unwrap();
        let was = home.written();
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
        assert!(home.passkeys.add(other(&[2], "Two")).is_err());
        assert!(
            home.passkeys
                .remove(PASSKEY_OF_DOUBLED, &mut || false)
                .is_err()
        );
        assert_eq!(home.written(), was);
    }

    /// A lock that another program goes on holding keeps no turn of the
    /// web monitor waiting: beginning and adding fail after a turn's few
    /// tries, and removing when its caller's wait says so. Each names the
    /// lock, and nothing is drawn or changed.
    #[test]
    fn a_lock_that_is_never_let_go_fails_each_change_and_changes_nothing() {
        let fresh = home();
        let web = fresh.folder.path().join("web");
        climon2_platform::private::private_directory(&web).unwrap();
        let held = climon2_platform::home_lock::wait(&web.join(LOCK)).unwrap();
        let said = format!("{}: another program holds it", web.join(LOCK).display());
        assert_eq!(refused(fresh.passkeys.begin()), said);
        assert!(!fresh.file().exists(), "no user was drawn");
        drop(held);

        let home = home();
        home.passkeys.begin().unwrap();
        home.passkeys.add(passkey(&[1], "One")).unwrap();
        let was = home.written();
        let web = home.folder.path().join("web");
        let _held = climon2_platform::home_lock::wait(&web.join(LOCK)).unwrap();
        let said = format!("{}: another program holds it", web.join(LOCK).display());
        assert_eq!(refused(home.passkeys.begin()), said);
        assert_eq!(refused(home.passkeys.add(other(&[2], "Two"))), said);
        let mut waited = 0;
        let mut once = || {
            waited += 1;
            waited == 1
        };
        let removed = home.passkeys.remove(PASSKEY_OF_DOUBLED, &mut once);
        assert_eq!(removed.unwrap_err().to_string(), said);
        assert_eq!(waited, 2);
        assert_eq!(home.written(), was);
    }

    /// C14, P16: the file goes whole, whatever it holds, under its lock:
    /// no passkey is kept, and the next one begun draws the user's bytes
    /// anew. With no file, and in a home without a `web` folder, there is
    /// nothing to remove, and nothing is made.
    #[test]
    fn clearing_removes_the_file_whole_under_its_lock() {
        let fresh = home();
        assert!(
            !fresh
                .passkeys
                .clear(&mut || false, &mut Patience::default())
                .unwrap()
        );
        assert!(!fresh.folder.path().join("web").exists(), "no folder made");

        let home = home();
        home.passkeys.begin().unwrap();
        home.passkeys.add(passkey(&[1], "One")).unwrap();
        assert!(
            home.passkeys
                .clear(&mut || false, &mut Patience::default())
                .unwrap()
        );
        assert!(!home.file().exists());
        assert_eq!(home.passkeys.all().unwrap(), []);
        assert!(
            !home
                .passkeys
                .clear(&mut || false, &mut Patience::default())
                .unwrap(),
            "nothing was there"
        );

        home.write("{");
        assert!(home.passkeys.all().is_err(), "it is damaged");
        assert!(
            home.passkeys
                .clear(&mut || false, &mut Patience::default())
                .unwrap(),
            "a damaged file goes too"
        );
        assert!(!home.file().exists());

        // Without the lock it goes too, and that is a failure.
        home.passkeys.begin().unwrap();
        let lock = home.folder.path().join("web").join(LOCK);
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
        assert!(
            home.passkeys
                .clear(&mut || false, &mut Patience::default())
                .is_err()
        );
        assert!(!home.file().exists());
    }

    /// A removed passkey is known to nobody at once: a web monitor that
    /// runs remembers nothing of the file, so what another process
    /// removed is not among its passkeys the next time it is asked, and
    /// the same passkey can be added anew.
    ///
    /// What pairs a browser with a passkey reads the passkeys through
    /// [`Passkeys::all`] too, and its refusal of a removed passkey is
    /// tested where it is (`src/site/passkey.rs`).
    #[test]
    fn a_removed_passkey_is_known_to_nobody_at_once() {
        let home = home();
        let running = &home.passkeys;
        let command = Passkeys::of(&home.folder.path().join("web"), dry);
        running.begin().unwrap();
        running.add(passkey(&[1], "One")).unwrap();
        assert_eq!(running.begin().unwrap().exclude, [vec![1]]);
        assert_eq!(
            names(&command.remove(PASSKEY_OF_DOUBLED, &mut || false).unwrap()),
            ["One"]
        );
        assert_eq!(running.all().unwrap(), []);
        assert_eq!(running.begin().unwrap().exclude, Vec::<Vec<u8>>::new());
        running.add(passkey(&[1], "One")).unwrap();
        assert_eq!(names(&running.all().unwrap()), ["One"]);
    }
}
