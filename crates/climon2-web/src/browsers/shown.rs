//! The session each paired browser showed last (#1370; resolution #239,
//! item 5): where a page that its user opens goes. It is kept here, in the
//! browser's entry of the file of paired browsers, and never in the
//! browser. So it goes with the pairing, when that is revoked or ends
//! without use, and a browser that is paired anew has none.
//!
//! It is a session reference and nothing more of the session: no title,
//! no text. A session that has ended or was removed is not looked for
//! here: whoever goes to it finds that out.
use super::{Paired, changed, lock, read};
use serde_json::Value;
use std::{io, path::Path};

impl Paired {
    /// The session shown last that `entry` names, which may be none. None
    /// at all for an entry that is not as the file has them.
    pub(super) fn shown(entry: &Value) -> Option<Option<String>> {
        match entry.get("shown") {
            None | Some(Value::Null) => Some(None),
            Some(shown) => shown.as_str().map(|shown| Some(shown.to_owned())),
        }
    }
}

/// The session reference of the session that `paired` showed last, as the
/// file of `folder` has it now. None when it showed none, and for a
/// pairing that the file does not hold.
pub(crate) fn last_shown(folder: &Path, paired: &Paired) -> io::Result<Option<String>> {
    let browsers = read(folder)?;
    let its = browsers.into_iter().find(|one| one.is(paired));
    Ok(its.and_then(|one| one.shown))
}

/// Saves that `paired` showed the session with the reference `session`
/// last. Nothing else of the pairing changes, and one that `folder` does
/// not hold is not put there.
pub(crate) fn shows(folder: &Path, paired: &Paired, session: &str) -> io::Result<()> {
    changed(folder, &mut lock::briefly(), |browsers| {
        let its = browsers.iter_mut().filter(|one| one.is(paired));
        its.for_each(|one| one.shown = Some(session.to_owned()));
    })
}

#[cfg(test)]
mod tests {
    // WSEL-03 of the web monitor acceptance documents, in the crate: what
    // is remembered of a paired browser, and when it is forgotten. Each
    // expectation is written from that row and from resolution #239, item
    // 5.
    use super::super::{Life, add, end, pair, remove, rename, used};
    use super::*;
    use crate::{
        key::tests::{BASE_POINT, DOUBLED},
        pairing::tests::browser,
        supplied::Supplied,
    };
    use std::{fs, time::Duration};

    const THEN: Duration = Duration::from_secs(1_797_498_720);

    /// A folder whose file holds the pairings of "Phone" and "Laptop",
    /// and those pairings.
    fn folder() -> (tempfile::TempDir, [Paired; 2]) {
        let folder = crate::key_files::private_tempdir();
        let paired =
            [(BASE_POINT, "Phone"), (DOUBLED, "Laptop")].map(|(key, name)| browser(key, name));
        for browser in &paired {
            add(folder.path(), browser, THEN).unwrap();
        }
        let paired = paired.map(|browser| Paired::at(browser, THEN.as_secs()));
        (folder, paired)
    }

    fn last(folder: &tempfile::TempDir, paired: &Paired) -> Option<String> {
        last_shown(folder.path(), paired).unwrap()
    }

    /// Each paired browser has its own, the last that it showed, and it
    /// outlives a last use and a new name. A browser that is not paired
    /// has none and gets none.
    #[test]
    fn wsel_03_each_paired_browser_has_the_session_it_showed_last() {
        let (folder, [phone, laptop]) = folder();
        assert_eq!(last(&folder, &phone), None);
        shows(folder.path(), &phone, "0b7c").unwrap();
        shows(folder.path(), &laptop, "0b7d").unwrap();
        shows(folder.path(), &phone, "0b7e").unwrap();
        let later = THEN + Duration::from_secs(60);
        used(folder.path(), &[(&phone, later)]).unwrap();
        let name = Supplied::name("Mine").unwrap();
        rename(folder.path(), &phone.id(), &name, &mut || false).unwrap();
        assert_eq!(last(&folder, &phone).as_deref(), Some("0b7e"));
        assert_eq!(last(&folder, &laptop).as_deref(), Some("0b7d"));

        let elsewhere = Paired {
            browser: crate::pairing::Browser {
                address: "https://elsewhere.example".to_owned(),
                ..phone.browser.clone()
            },
            ..phone.clone()
        };
        shows(folder.path(), &elsewhere, "0b7f").unwrap();
        assert_eq!(last(&folder, &elsewhere), None);
        assert_eq!(read(folder.path()).unwrap().len(), 2);
    }

    /// It goes with the pairing: when that is revoked, when it ended, and
    /// when the browser is paired anew.
    #[test]
    fn wsel_03_what_was_shown_last_goes_with_the_pairing() {
        type Goes = fn(&Path, &Paired);
        let goes: [Goes; 3] = [
            |folder, paired| {
                remove(folder, &paired.id(), &mut || false).unwrap();
            },
            |folder, paired| {
                end(folder, &mut || false, |one| one.is(paired)).unwrap();
            },
            |folder, paired| {
                pair(folder, &paired.browser, true, Life::days(30), THEN).unwrap();
            },
        ];
        for goes in goes {
            let (folder, [phone, laptop]) = folder();
            shows(folder.path(), &phone, "0b7c").unwrap();
            shows(folder.path(), &laptop, "0b7d").unwrap();
            goes(folder.path(), &phone);
            assert_eq!(last(&folder, &phone), None);
            let text = fs::read_to_string(folder.path().join("browsers.json")).unwrap();
            assert!(!text.contains("0b7c"), "{text}");
            assert_eq!(last(&folder, &laptop).as_deref(), Some("0b7d"));
        }
    }

    /// An entry that names no session showed none. One whose `shown` is
    /// no text is damage, and so is the file.
    #[test]
    fn an_entry_whose_shown_is_no_text_is_damage() {
        let (folder, [phone, _]) = folder();
        let file = folder.path().join("browsers.json");
        let whole = fs::read_to_string(&file).unwrap();
        assert!(whole.contains(r#""shown":null"#), "{whole}");
        fs::write(&file, whole.replace(r#","shown":null"#, "")).unwrap();
        assert_eq!(last(&folder, &phone), None);
        fs::write(&file, whole.replace(r#""shown":null"#, r#""shown":7"#)).unwrap();
        let refused = last_shown(folder.path(), &phone).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    }
}
