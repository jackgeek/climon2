//! A session's lifetime policy, chosen once when `exec` creates the session,
//! and how `exec` starts it.
use crate::ContractError;
use std::str::FromStr;

/// A session's lifetime policy: whether it is an ordinary or a kept session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lifetime {
    /// `c2 exec`: the leave policy ends the session when nothing attaches
    /// within five seconds of readiness, or when its last attachment is lost
    /// without a detach.
    Ordinary,
    /// `c2 exec --keep` or `--detached`: the session survives with zero
    /// clients until its command completes or it is killed.
    Kept,
}

impl Lifetime {
    const ALL: [Self; 2] = [Self::Ordinary, Self::Kept];

    /// The daemon's `--lifetime` startup argument value.
    pub fn name(self) -> &'static str {
        match self {
            Self::Ordinary => "ordinary",
            Self::Kept => "kept",
        }
    }
}

impl FromStr for Lifetime {
    type Err = ContractError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|lifetime| lifetime.name() == name)
            .ok_or_else(|| ContractError("unknown session lifetime".into()))
    }
}

/// How `exec` starts a session: its lifetime policy, and whether `exec`
/// attaches to it at once. A session that survives zero clients from
/// creation on can be attached at the start or not; an ordinary one always is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Start {
    /// `c2 exec`: an ordinary session, attached at once.
    Ordinary,
    /// `c2 exec --keep`: a kept session, attached at once.
    Kept,
    /// `c2 exec --detached`, which implies `--keep`: a kept session that
    /// `exec` leaves detached, printing its ID.
    Detached,
}

impl Start {
    pub fn lifetime(self) -> Lifetime {
        match self {
            Self::Ordinary => Lifetime::Ordinary,
            Self::Kept | Self::Detached => Lifetime::Kept,
        }
    }

    /// Whether `exec` attaches to the session once it is created, and so
    /// needs a terminal.
    pub fn attaches(self) -> bool {
        self != Self::Detached
    }
}

#[cfg(test)]
mod tests {
    use super::{Lifetime, Start};

    /// #423: `--keep` and `--detached` both start a kept session; only
    /// `--detached` leaves it unattached, and an ordinary session is always
    /// attached at the start.
    #[test]
    fn a_start_gives_the_lifetime_policy_and_whether_exec_attaches() {
        let starts = [Start::Ordinary, Start::Kept, Start::Detached]
            .map(|start| (start.lifetime(), start.attaches()));
        assert_eq!(
            starts,
            [
                (Lifetime::Ordinary, true),
                (Lifetime::Kept, true),
                (Lifetime::Kept, false),
            ]
        );
    }

    /// The daemon's `--lifetime` value names each policy, and only those.
    #[test]
    fn each_lifetime_parses_from_its_name_and_nothing_else_does() {
        for lifetime in [Lifetime::Ordinary, Lifetime::Kept] {
            assert_eq!(lifetime.name().parse::<Lifetime>().unwrap(), lifetime);
        }
        assert_eq!(Lifetime::Kept.name(), "kept");
        for name in ["", "headless", "Kept", "persist"] {
            assert!(name.parse::<Lifetime>().is_err(), "{name:?}");
        }
    }
}
