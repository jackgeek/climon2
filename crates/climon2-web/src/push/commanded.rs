//! What `c2 web edit` and `c2 web revoke` do to the home's subscriptions
//! (resolution #927, items 22 and 23; resolution #1142, items 3 and 5),
//! whether a web monitor runs or not.
//!
//! - They change the file themselves, under the lock of the file of paired
//!   browsers ([`subscriptions::changed`]), and a web monitor that runs
//!   takes the file as it is when it is asked to read its files again.
//! - A command turns notifications off and never on: nothing here adds a
//!   subscription.
//! - A home that has no `web` folder has nothing to change, and no folder
//!   is made for the asking.
use super::subscriptions;
use crate::browsers::Paired;
use climon2_platform::key_storage::KeyStore;
use std::{io, path::Path};

/// Turns the notifications of each of `browsers` off in the home whose
/// `web` folder is `folder`: nothing is kept of them. Those of `browsers`
/// for which something was kept. The lock is waited for as `waits` says,
/// and nothing is changed without it.
pub(crate) fn mute(
    folder: &Path,
    browsers: &[Paired],
    waits: &mut dyn FnMut() -> bool,
) -> io::Result<Vec<Paired>> {
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let store = KeyStore::open(folder)?;
    let muted = |kept: &mut subscriptions::Kept| {
        let had = |paired: &&Paired| kept.forgets(&paired.browser.whose());
        browsers.iter().filter(had).cloned().collect()
    };
    let (muted, _) = subscriptions::changed(&store, waits, muted)?;
    Ok(muted)
}

/// Deletes each subscription of the home whose `web` folder is `folder`
/// whose browser is paired no more: what follows a revocation. The lock is
/// waited for as `waits` says, and nothing is changed without it.
pub(crate) fn follow(folder: &Path, waits: &mut dyn FnMut() -> bool) -> io::Result<()> {
    if !folder.exists() {
        return Ok(());
    }
    let store = KeyStore::open(folder)?;
    subscriptions::changed(&store, waits, |_| ()).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        browsers,
        push::subscriptions::{
            FILE,
            tests::{HERE, entry, file, paired},
        },
    };
    use climon2_platform::home_lock;
    use serde_json::{Value, json};
    use std::fs;

    const THERE: &str = "https://c2.example.org";

    /// A home in which the browser of these tests is paired at each of
    /// `addresses`, and whose file of subscriptions holds `entries`.
    fn home(addresses: &[&str], entries: &[Value]) -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = crate::key_files::private_tempdir();
        let web = folder.path().join("web");
        let store = KeyStore::open(&web).unwrap();
        for address in addresses {
            browsers::add(
                &web,
                &paired(address).browser,
                std::time::Duration::from_secs(5),
            )
            .unwrap();
        }
        store.store(FILE, &file(entries)).unwrap();
        (folder, web)
    }

    /// The addresses of the subscriptions that the file of `web` holds.
    fn held(web: &Path) -> Vec<String> {
        let file: Value = serde_json::from_slice(&fs::read(web.join(FILE)).unwrap()).unwrap();
        let held = file["subscriptions"].as_array().unwrap().iter();
        held.map(|one| one["address"].as_str().unwrap().to_owned())
            .collect()
    }

    /// WCMD-04 (N23, C3): the command turns the notifications of the
    /// browsers it names off, in the file, and of no other; it says which of
    /// them had them on, and one that had none stays as it is.
    #[test]
    fn wcmd_04_a_command_turns_the_notifications_of_the_browsers_named_off() {
        let (_folder, web) = home(&[HERE, THERE], &[entry(HERE), entry(THERE)]);
        let muted = mute(&web, &[paired(HERE)], &mut || false).unwrap();
        assert_eq!(muted, [paired(HERE)]);
        assert_eq!(held(&web), [THERE]);
        let before = fs::read(web.join(FILE)).unwrap();
        let again = mute(&web, &[paired(HERE)], &mut || false).unwrap();
        assert_eq!(again, [], "it had none");
        assert_eq!(fs::read(web.join(FILE)).unwrap(), before);
        let both = mute(&web, &[paired(HERE), paired(THERE)], &mut || false).unwrap();
        assert_eq!(both, [paired(THERE)]);
        assert_eq!(held(&web), [] as [&str; 0]);
    }

    /// That a browser's subscription ended at its push service is forgotten
    /// too: the browser makes no other by itself.
    #[test]
    fn wcmd_04_a_subscription_that_ended_is_not_made_again_once_turned_off() {
        let (_folder, web) = home(&[HERE], &[]);
        let ended = json!({
            "version": 1, "subscriptions": [],
            "ended": [{ "browser": entry(HERE)["browser"], "address": HERE, "hide_names": false }],
        });
        fs::write(web.join(FILE), ended.to_string()).unwrap();
        let muted = mute(&web, &[paired(HERE)], &mut || false).unwrap();
        assert_eq!(muted, [paired(HERE)]);
        let file: Value = serde_json::from_slice(&fs::read(web.join(FILE)).unwrap()).unwrap();
        assert_eq!(file, json!({ "version": 1, "subscriptions": [] }));
    }

    /// WPUSH-07 (N22): after a revocation only the subscriptions of the
    /// browsers that are still paired are left, at the address each was
    /// paired at.
    #[test]
    fn wpush_07_a_command_deletes_the_subscriptions_of_browsers_paired_no_more() {
        let (_folder, web) = home(&[THERE], &[entry(HERE), entry(THERE)]);
        follow(&web, &mut || false).unwrap();
        assert_eq!(held(&web), [THERE]);
        browsers::remove(&web, &paired(THERE).id(), &mut || false).unwrap();
        follow(&web, &mut || false).unwrap();
        assert_eq!(held(&web), [] as [&str; 0]);
    }

    /// Nothing is changed without the lock, which is a failure that names
    /// it, and a home with no `web` folder has nothing to change and gets
    /// no folder.
    #[test]
    fn wpush_07_a_command_changes_nothing_without_the_lock_or_in_no_home() {
        let (folder, web) = home(&[THERE], &[entry(HERE), entry(THERE)]);
        let before = fs::read(web.join(FILE)).unwrap();
        let held = home_lock::wait(&browsers::lock(&web)).unwrap();
        let mut tries = 0;
        let mut waits = || {
            tries += 1;
            tries < 3
        };
        let failed = follow(&web, &mut waits).unwrap_err();
        assert!(failed.to_string().contains("browsers.lock"), "{failed}");
        assert_eq!(tries, 3, "it waited as it was told");
        let failed = mute(&web, &[paired(THERE)], &mut || false).unwrap_err();
        assert!(crate::lock::late(&failed).is_some(), "{failed}");
        assert_eq!(fs::read(web.join(FILE)).unwrap(), before);
        drop(held);

        let none = folder.path().join("none");
        follow(&none, &mut || false).unwrap();
        assert_eq!(mute(&none, &[paired(HERE)], &mut || false).unwrap(), []);
        assert!(!none.exists());
    }

    /// A file of paired browsers that cannot be read says nothing of who is
    /// paired: nothing is deleted by it.
    #[test]
    fn wpush_07_a_damaged_file_of_paired_browsers_deletes_nothing() {
        let (_folder, web) = home(&[THERE], &[entry(HERE), entry(THERE)]);
        let before = fs::read(web.join(FILE)).unwrap();
        crate::key_files::owner_only_file_anew(web.join("browsers.json"), "{");
        assert!(follow(&web, &mut || false).is_err());
        assert!(mute(&web, &[paired(THERE)], &mut || false).is_err());
        assert_eq!(fs::read(web.join(FILE)).unwrap(), before);
    }
}
