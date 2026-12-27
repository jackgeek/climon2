//! The limit of paired browsers, where a pairing with a code meets it
//! (resolution #236, item 13; #1134, item 13): when the pairing is
//! started, and again when its browser is approved and saved, so that
//! pairings which were started with room cannot together make one more
//! than may be. Nothing is removed to make room, and a pairing that
//! ended without use does not count ([`browsers`]).
use super::Site;
use crate::{
    browsers::{self, Pairs},
    clock::Now,
    code::Code,
    pairing::{Begun, PairingAddress, Starter},
    records,
    supplied::Supplied,
};
use std::io;

/// Why a pairing was not started at an address that is served.
#[derive(Debug)]
pub(crate) enum Unstarted {
    /// As many browsers are paired as may be: one must be revoked first.
    Full,
    /// The file of paired browsers could not be read, or the system gave
    /// no random bytes for a code.
    Failed(io::Error),
}

impl From<io::Error> for Unstarted {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

/// What became of an approval.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Approved {
    /// The browser was saved, and so is paired.
    Paired,
    /// As many browsers were paired as may be by then: nobody is paired.
    Full,
    /// The browser could not be saved: nobody is paired.
    NotSaved,
}

impl Site {
    /// `starter` starts a pairing for `address` at `now`. `by` is its
    /// name when it is a paired browser. Gives the code and what its
    /// place is told of the start, or none when `address` is not one
    /// a browser can reach this web monitor at ([`PairingAddress`]). Refused when as many browsers are
    /// paired as may be. Nothing is started unless a code is given, and
    /// a pairing that is under way goes on then.
    pub(crate) fn start(
        &mut self,
        starter: Starter,
        by: Option<Supplied>,
        address: &str,
        now: Now,
    ) -> Result<Option<(Code, Begun)>, Unstarted> {
        let Some(address) = PairingAddress::of(address, &self.addresses) else {
            return Ok(None);
        };
        if browsers::filled(&self.folder, self.life, now.wall)? {
            records::pairing_full(address.text());
            return Err(Unstarted::Full);
        }
        let code = Code::draw(self.random)?;
        let now = now.monotonic;
        let begun = self.pairing.start(starter, by, code, address, now);
        Ok(Some((code, begun)))
    }

    /// `starter` approves the browser that waits, under `name` when that
    /// names anything, at `now`: the browser is saved to the file of
    /// paired browsers, when that has room for it, and only then
    /// admitted. None when no browser waits for this place's approval;
    /// otherwise what became of the approval. The pairing has ended
    /// then, whatever became of it.
    pub(crate) fn approve(&mut self, starter: &Starter, name: &str, now: Now) -> Option<Approved> {
        let browser = self.pairing.approve(starter, Supplied::name(name))?;
        let pairs = browsers::pair(&self.folder, &browser, true, self.life, now.wall);
        Some(match pairs {
            Ok(Pairs::Full) => {
                self.pairing.full();
                Approved::Full
            }
            Ok(Pairs::Anew | Pairs::Already) => {
                self.pairing.saved(browser, Ok(()));
                Approved::Paired
            }
            Err(error) => {
                self.pairing.saved(browser, Err(error.to_string()));
                Approved::NotSaved
            }
        })
    }
}

#[cfg(test)]
mod tests {
    // WLIM-03 of the web monitor acceptance documents, at Contract: the
    // limit of 32 paired browsers where a pairing with a code meets it.
    // Each expectation is written from that row and from resolutions
    // #236, item 13, and #1134, item 13.
    use super::*;
    use crate::{
        browsers::{
            Life,
            tests::{fill, numbered},
        },
        key::tests::BASE_POINT,
        pairing::{Ending, Happened, Why},
        request::Addresses,
        site::tests::{AT, COMMAND, HERE, LIFE, ok, pair, site, status, zeros},
    };
    use std::{fs, time::Duration};

    fn held(folder: &tempfile::TempDir) -> String {
        fs::read_to_string(folder.path().join("browsers.json")).unwrap()
    }

    /// WLIM-03 (P13, M13): with 31 browsers paired a pairing starts, and
    /// with 32 it does not: it is refused as full, nothing is told of
    /// it, no code is good, and the file is left as it was to its last
    /// byte.
    #[test]
    fn wlim_03_a_33rd_pairing_is_refused_when_it_is_started() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        fill(folder.path(), 31, AT.wall);
        assert!(site.start(COMMAND, None, HERE, AT).unwrap().is_some());
        site.events();
        assert!(site.cancel(&COMMAND));
        site.events();

        fill(folder.path(), 32, AT.wall);
        let before = held(&folder);
        let refused = site.start(COMMAND, None, HERE, AT);
        assert!(matches!(refused, Err(Unstarted::Full)), "{refused:?}");
        assert_eq!(site.events(), []);
        assert_eq!(
            pair(&mut site, "22222222", BASE_POINT, "Phone"),
            ok("{\"result\":\"refused\"}")
        );
        assert_eq!(held(&folder), before);
        // An address that is not served is still told as that.
        assert!(matches!(
            site.start(COMMAND, None, "https://web.example.com", AT),
            Ok(None)
        ));
    }

    /// A pairing that is refused as full takes nobody's place: the one
    /// under way goes on, with its code and its browser.
    #[test]
    fn a_pairing_refused_as_full_leaves_the_one_under_way() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        fill(folder.path(), 31, AT.wall);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        site.events();
        fill(folder.path(), 32, AT.wall);
        let other = Starter::Command(2);
        assert!(matches!(
            site.start(other, None, HERE, AT),
            Err(Unstarted::Full)
        ));
        assert_eq!(site.events(), [], "it was not replaced");
        assert!(
            pair(&mut site, "22222222", BASE_POINT, "Phone")
                .1
                .contains("waiting")
        );
    }

    /// WLIM-03 (M13): the limit is judged again when the browser is
    /// saved. Two pairings that were started with one place left cannot
    /// both pair: the browser that is approved once 32 are paired is not
    /// admitted, its pairing ends as full, and nobody is removed.
    #[test]
    fn wlim_03_a_browser_approved_when_32_are_paired_is_not_paired() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        fill(folder.path(), 31, AT.wall);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        pair(&mut site, "22222222", BASE_POINT, "Phone");
        site.events();
        // Another pairing of the same moment got the last place.
        fill(folder.path(), 32, AT.wall);
        let before = held(&folder);

        assert_eq!(site.approve(&COMMAND, "Phone", AT), Some(Approved::Full));
        assert_eq!(held(&folder), before);
        assert_eq!(status(&mut site, BASE_POINT), "{\"result\":\"ended\"}");
        let events = site.events();
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].happened,
            Happened::Ended(Ending::Unpaired(Why::FULL))
        );
        assert_eq!(site.approve(&COMMAND, "Phone", AT), None, "it has ended");
    }

    /// A browser that is one of the 32 pairs anew at its own address
    /// when it is approved: it takes its own place.
    #[test]
    fn one_of_the_32_is_paired_anew_in_its_own_place() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        fill(folder.path(), 31, AT.wall);
        site.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        pair(&mut site, "22222222", BASE_POINT, "Phone");
        assert_eq!(site.approve(&COMMAND, "Phone", AT), Some(Approved::Paired));
        assert_eq!(browsers::read(folder.path()).unwrap().len(), 32);
        // 32 are paired now, so its next pairing must have been started
        // before: the one of another site over the same folder.
        let mut other = Site::new(folder.path(), Addresses::new(7280, &[]), zeros, LIFE);
        let last = browsers::read(folder.path()).unwrap()[31].clone();
        assert_eq!(
            browsers::end(folder.path(), &mut || false, |paired| paired.is(&last))
                .unwrap()
                .len(),
            1
        );
        other.start(COMMAND, None, HERE, AT).unwrap().unwrap();
        pair(&mut other, "22222222", BASE_POINT, "Phone");
        browsers::add(folder.path(), &last.browser, AT.wall).unwrap();
        assert_eq!(
            other.approve(&COMMAND, "Phone again", AT),
            Some(Approved::Paired)
        );
        let kept = browsers::read(folder.path()).unwrap();
        assert_eq!(kept.len(), 32);
        assert_eq!(kept[31].browser.name.text(), "Phone again");
        assert_eq!(status(&mut other, BASE_POINT), "{\"result\":\"paired\"}");
        // And a stranger is refused there.
        assert!(matches!(
            other.start(COMMAND, None, HERE, AT),
            Err(Unstarted::Full)
        ));
    }

    /// A pairing that ended without use does not count: with 32 in the
    /// file of which one was not used for its days, a pairing starts and
    /// its browser is paired, from the bound on and not a second before.
    #[test]
    fn a_pairing_that_ended_makes_room_without_being_removed() {
        let folder = crate::key_files::private_tempdir();
        let day = Duration::from_secs(86_400);
        let life = Life::days(2);
        let mut site = Site::new(folder.path(), Addresses::new(7280, &[]), zeros, life);
        fill(folder.path(), 32, AT.wall);
        browsers::add(folder.path(), &numbered(7), AT.wall - day).unwrap();
        let at = |wall: Duration| crate::clock::Now {
            monotonic: AT.monotonic,
            wall,
        };
        let bound = AT.wall + day;
        let early = at(bound - Duration::from_secs(1));
        assert!(matches!(
            site.start(COMMAND, None, HERE, early),
            Err(Unstarted::Full)
        ));
        site.start(COMMAND, None, HERE, at(bound)).unwrap().unwrap();
        pair(&mut site, "22222222", BASE_POINT, "Phone");
        assert_eq!(
            site.approve(&COMMAND, "Phone", at(bound)),
            Some(Approved::Paired)
        );
        assert_eq!(browsers::read(folder.path()).unwrap().len(), 33);
    }

    /// A file of paired browsers that cannot be read starts no pairing:
    /// it is a failure, with its reason.
    #[test]
    fn a_damaged_file_starts_no_pairing() {
        let folder = crate::key_files::private_tempdir();
        let mut site = site(&folder);
        crate::key_files::owner_only_file_anew(folder.path().join("browsers.json"), "damaged");
        let failed = site.start(COMMAND, None, HERE, AT);
        let reason = "browsers.json is damaged: no browser was added or removed";
        assert!(
            matches!(&failed, Err(Unstarted::Failed(error)) if error.to_string() == reason),
            "{failed:?}"
        );
        assert_eq!(site.events(), []);
    }
}
