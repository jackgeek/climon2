//! A Windows access list as the file system holds it, read for the plugin
//! file check (#2440). Only Windows has one to read. The reading is here,
//! apart from the Windows calls, so that every platform's tests prove it.
//!
//! What cannot be read in full is never passed over: it is `None`, and the
//! check then refuses the file.
use super::{Grant, Sid};

/// The bytes of a list before its first entry, and of an entry before its
/// account.
const BEFORE: usize = 8;

/// The flag of an entry that is only handed on to what is created in a
/// folder, and says nothing of the folder itself.
const INHERIT_ONLY: u8 = 0x08;

/// The kinds of entry that only take access away: plain, for one kind of
/// object, and each of the two with a condition.
const DENIES: [u8; 4] = [1, 6, 10, 12];

/// The kinds of entry that grant access and are laid out as [`grant`]
/// reads them: plain, and with a condition, which is taken as met.
const GRANTS: [u8; 2] = [0, 9];

/// What the access list `list` grants on the file or folder it is of.
pub(super) fn grants(list: &[u8]) -> Option<Vec<Grant>> {
    let count = u16_at(list, 4)?;
    let mut rest = list.get(BEFORE..)?;
    let entries: Option<Vec<_>> = (0..count).map(|_| granted_next(&mut rest)).collect();
    Some(entries?.into_iter().flatten().collect())
}

/// Takes the entry `rest` begins with off it, and says what it grants here,
/// if anything.
fn granted_next(rest: &mut &[u8]) -> Option<Option<Grant>> {
    let size = usize::from(u16_at(rest, 2)?);
    let (entry, after) = rest.split_at_checked(size)?;
    *rest = after;
    if says_something(entry)? {
        grant(entry).map(Some)
    } else {
        Some(None)
    }
}

/// Whether `entry` grants anything here, or is one to leave out.
fn says_something(entry: &[u8]) -> Option<bool> {
    let (kind, flags) = (entry.first()?, entry.get(1)?);
    Some(!DENIES.contains(kind) && flags & INHERIT_ONLY == 0)
}

fn grant(entry: &[u8]) -> Option<Grant> {
    if !GRANTS.contains(entry.first()?) {
        return None;
    }
    Some(Grant {
        rights: u32_at(entry, 4)?,
        account: entry.get(BEFORE..).and_then(sid)?,
    })
}

/// The security identifier `bytes` begin with, written as Windows writes it.
pub(super) fn sid(bytes: &[u8]) -> Option<Sid> {
    let (revision, parts) = (bytes.first()?, bytes.get(1)?);
    let authority = bytes.get(2..8)?;
    let authority = authority
        .iter()
        .fold(0u64, |value, byte| value << 8 | u64::from(*byte));
    let mut text = format!("S-{revision}-{authority}");
    for part in 0..usize::from(*parts) {
        text.push_str(&format!("-{}", u32_at(bytes, 8 + 4 * part)?));
    }
    Some(Sid(text))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..)?.first_chunk()?;
    Some(u16::from_le_bytes(*bytes))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_le_bytes(*bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
    const ADMINISTRATORS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0];

    /// One entry, with its size as it is.
    fn entry(kind: u8, flags: u8, rights: u32, account: &[u8]) -> Vec<u8> {
        let size = 8 + account.len() as u16;
        let mut entry = vec![kind, flags];
        entry.extend(size.to_le_bytes());
        entry.extend(rights.to_le_bytes());
        entry.extend(account);
        entry
    }

    fn list(entries: &[Vec<u8>]) -> Vec<u8> {
        let entries_size: usize = entries.iter().map(Vec::len).sum();
        let mut list = vec![2, 0];
        list.extend((8 + entries_size as u16).to_le_bytes());
        list.extend((entries.len() as u16).to_le_bytes());
        list.extend([0, 0]);
        list.extend(entries.concat());
        list
    }

    fn granted(account: &str, rights: u32) -> Grant {
        let account = Sid(account.to_owned());
        Grant { account, rights }
    }

    #[test]
    fn an_account_is_written_as_windows_writes_it() {
        let user = [
            1, 5, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0, 1, 2, 3, 4, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0,
            0xe9, 3, 0, 0,
        ];
        for (bytes, text) in [
            (&SYSTEM[..], "S-1-5-18"),
            (&ADMINISTRATORS, "S-1-5-32-544"),
            (&user, "S-1-5-21-67305985-4294967295-0-1001"),
            (&[1, 0, 0, 0, 0, 1, 2, 3], "S-1-66051"),
        ] {
            assert_eq!(sid(bytes), Some(Sid(text.to_owned())));
            assert_eq!(sid(&bytes[..bytes.len() - 1]), None, "{text} cut short");
        }
        assert_eq!(sid(&[]), None);
    }

    /// A plain entry and one with a condition grant what they say.
    #[test]
    fn every_entry_that_grants_is_read_in_order() {
        assert_eq!(grants(&list(&[])), Some(vec![]));
        let entries = [
            entry(0, 0x13, 0x001F_01FF, &SYSTEM),
            entry(
                9,
                0,
                0x0012_00A9,
                &[&ADMINISTRATORS[..], b"condition"].concat(),
            ),
            entry(0, 0x07, 2, &SYSTEM),
        ];
        let expected = vec![
            granted("S-1-5-18", 0x001F_01FF),
            granted("S-1-5-32-544", 0x0012_00A9),
            granted("S-1-5-18", 2),
        ];
        assert_eq!(grants(&list(&entries)), Some(expected));
    }

    #[test]
    fn entries_that_deny_or_are_only_handed_on_are_left_out() {
        let left_out = [
            entry(1, 0, u32::MAX, &SYSTEM),
            entry(6, 0, u32::MAX, b"no account"),
            entry(10, 0, u32::MAX, &SYSTEM),
            entry(12, 0, u32::MAX, b""),
            entry(0, 0x08, u32::MAX, &SYSTEM),
            entry(0, 0x1B, u32::MAX, &SYSTEM),
            entry(0, 0, 1, &ADMINISTRATORS),
        ];
        let expected = vec![granted("S-1-5-32-544", 1)];
        assert_eq!(grants(&list(&left_out)), Some(expected));
    }

    /// An entry of a kind that grants in another layout, or of a kind this
    /// climon2 does not know, is never passed over.
    #[test]
    fn an_entry_of_another_kind_makes_the_list_unreadable() {
        for kind in [2, 3, 4, 5, 7, 8, 11, 13, 17, 255] {
            let entries = [entry(0, 0, 1, &SYSTEM), entry(kind, 0, 1, &SYSTEM)];
            assert_eq!(grants(&list(&entries)), None, "{kind}");
        }
    }

    #[test]
    fn a_list_that_does_not_hold_what_it_says_is_unreadable() {
        let whole = list(&[entry(0, 0, 1, &SYSTEM), entry(0, 0, 1, &ADMINISTRATORS)]);
        assert!(grants(&whole).is_some());
        for length in 0..whole.len() {
            assert_eq!(grants(&whole[..length]), None, "{length}");
        }
        // An entry that says it has no size, or less than an account needs.
        for size in [0, 1, 4, 8, 19] {
            let mut short = whole.clone();
            short[10] = size;
            assert_eq!(grants(&short), None, "{size}");
        }
    }
}
