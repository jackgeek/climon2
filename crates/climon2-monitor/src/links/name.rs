//! The names a relay can be remembered by (#1199). A relay's name is its
//! machine's, which tells its sessions from this machine's, so [`usable`]
//! alone decides what one may be, for a name typed and a name suggested.

use super::Unchanged;
use crate::registry::LOCAL;
use climon2_core::pairing::Relay;
use climon2_link::{PublicKey, display_name};
use unicode_width::UnicodeWidthChar;

/// The name suggested for a relay whose own suggestion is not usable.
const STAND_IN: &str = "relay";

/// `text` as a relay's name: a display name without surrounding spaces.
/// Refused when it shows as nothing, or as this machine's name in any
/// letter case.
pub(super) fn usable(text: &str) -> Result<String, Unchanged> {
    let name = display_name(text.trim()).trim().to_owned();
    let shown: String = name.chars().filter(takes_room).collect();
    match shown.trim() {
        "" => Err(Unchanged::Unnamed),
        shown if shown.eq_ignore_ascii_case(LOCAL) => Err(Unchanged::Local),
        _ => Ok(name),
    }
}

/// Whether `character` takes a cell on the screen. One that takes none,
/// such as a zero-width space, does not make a name look like another.
fn takes_room(character: &char) -> bool {
    character.width() != Some(0)
}

/// The name a relay is taken to suggest when it sends `text`: that name
/// when it is usable, and otherwise `relay`, so that a suggestion can
/// always be kept.
pub(super) fn suggested(text: &str) -> String {
    usable(text).unwrap_or_else(|_| STAND_IN.to_owned())
}

/// Whether a remembered relay of `relays` other than `relay` is named
/// `name`.
pub(super) fn taken(relays: &[Relay], name: &str, relay: &PublicKey) -> bool {
    let other = |record: &&Relay| record.relay_public_key.as_bytes() != relay.as_bytes();
    relays
        .iter()
        .filter(other)
        .any(|record| record.name == name)
}

/// `name`, or with the first free suffix (`buildbox-2`) when a relay of
/// `relays` already has it (CM12).
pub(super) fn free(relays: &[Relay], name: &str) -> String {
    let used = |candidate: &String| relays.iter().any(|record| &record.name == candidate);
    (1..)
        .map(|count| suffixed(name, count))
        .find(|candidate| !used(candidate))
        .expect("a store of 64 relays leaves a suffix free")
}

/// The `count`th choice of name for a relay that suggests `name`: `name`
/// itself, then `name-2`, `name-3` and on, `name` shortened so that the
/// suffix stays whole in a display name.
fn suffixed(name: &str, count: u32) -> String {
    if count == 1 {
        return name.to_owned();
    }
    let suffix = format!("-{count}");
    let mut base = name.to_owned();
    while display_name(&format!("{base}{suffix}")).len() < base.len() + suffix.len() {
        base.pop();
    }
    format!("{base}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::tests::relay;

    /// CM12: a suggested name another relay has takes the first free
    /// suffix, and one that fills a display name is shortened so that the
    /// suffix stays whole.
    #[test]
    fn a_taken_name_takes_the_first_free_suffix() {
        let kept = [
            relay("buildbox", 1),
            relay("buildbox-2", 2),
            relay("yak-3", 3),
        ];
        assert_eq!(free(&kept, "buildbox"), "buildbox-3");
        assert_eq!(free(&kept, "yak"), "yak");
        assert_eq!(free(&kept, "yak-3"), "yak-3-2");
        let long = "é".repeat(32);
        let kept = [relay(&long, 1)];
        let freed = free(&kept, &long);
        assert_eq!(freed, format!("{}-2", "é".repeat(31)));
        assert!(freed.len() <= 64);
        assert_eq!(suffixed("pi", 1), "pi");
        assert_eq!(suffixed("pi", 12), "pi-12");
    }

    /// D9: a name is taken only by another relay.
    #[test]
    fn a_name_is_taken_only_by_another_relay() {
        let kept = [relay("buildbox", 1), relay("yak", 2)];
        let first = PublicKey::from_bytes([1; 32]);
        assert!(taken(&kept, "yak", &first));
        assert!(!taken(&kept, "buildbox", &first));
        assert!(!taken(&kept, "pi", &first));
    }
}
