//! A family a daemon does not offer (#943): the second-release fixture's
//! daemon, which is never shipped, withholds `annotations-v1`, as a release
//! from before the family would, so that a session behind a relay can lack
//! it (STR-10). The shipped daemon withholds nothing. A test build's daemon
//! withholds the family its test hook names, so that a test meets a daemon
//! without `yield-v1` (ADR 0019).
use climon2_core::wire::Family;
use std::sync::OnceLock;

static WITHHELD: OnceLock<Family> = OnceLock::new();

/// Leaves `family` out of every hello this process's daemon sends from
/// now on, so that no Open selects it. Only the first call counts.
pub fn withhold(family: Family) {
    let _ = WITHHELD.set(family);
}

/// `families` without the one this process withholds, if any.
pub(crate) fn offered(families: impl IntoIterator<Item = Family>) -> Vec<Family> {
    without(families, WITHHELD.get().copied().or_else(hooked))
}

/// `CLIMON2_DAEMON_WITHHOLD=<token>`: the daemon withholds that family, as
/// a release from before it would.
#[cfg(feature = "test-hooks")]
fn hooked() -> Option<Family> {
    let token = std::env::var("CLIMON2_DAEMON_WITHHOLD").ok()?;
    Some(Family::from_token(&token).expect("CLIMON2_DAEMON_WITHHOLD names a family"))
}

/// The shipped daemon has no hook.
#[cfg(not(feature = "test-hooks"))]
fn hooked() -> Option<Family> {
    None
}

fn without(families: impl IntoIterator<Item = Family>, withheld: Option<Family>) -> Vec<Family> {
    families
        .into_iter()
        .filter(|family| Some(*family) != withheld)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAMILIES: [Family; 3] = [Family::TitleV1, Family::AnnotationsV1, Family::ClipboardV1];

    /// STR-10 (pure supplement, #943): a withheld family is left out and
    /// every other kept in order; withholding nothing keeps them all.
    #[test]
    fn str_10_a_withheld_family_is_not_offered() {
        assert_eq!(
            without(FAMILIES, Some(Family::AnnotationsV1)),
            [Family::TitleV1, Family::ClipboardV1]
        );
        assert_eq!(without(FAMILIES, None), FAMILIES);
    }
}
