//! What this monitor tells `c2 monitor list` of its own links (#712; spec
//! #705, S3): the live state, release and reason of each relay's link, in
//! its status file (`status.rs`), written whenever they change. A monitor
//! whose home has no `links/` folder as it starts writes nothing until it
//! remembers a relay.
use super::{Known, Remote, Standing};
use crate::status::Own;
use climon2_core::pairing::{LinkStatus, PublicKey as StoredKey};
use std::path::Path;

/// This monitor's status file, as far as it has one.
#[derive(Debug)]
pub(super) enum Status {
    /// Not started: the home had no `links/` folder.
    Waiting,
    Writing(Own),
    /// It could not be started, and is not tried again.
    Broken,
}

impl Status {
    /// The status file of a monitor starting in the home whose links
    /// folder is `links`, named `name`, its instance ID: started now if
    /// the folder is there.
    pub(super) fn starting(links: &Path, name: &str) -> Self {
        if links.exists() {
            return Self::started(links, name);
        }
        Self::Waiting
    }

    fn started(links: &Path, name: &str) -> Self {
        Own::start(links, name.to_owned()).map_or_else(
            |error| {
                tracing::warn!(%error, "links status not written");
                Self::Broken
            },
            Self::Writing,
        )
    }

    /// Writes `statuses`, starting the file first if it waits and they
    /// tell of a relay.
    fn write(&mut self, links: &Path, name: &str, statuses: Vec<LinkStatus>) {
        if matches!(self, Self::Waiting) && !statuses.is_empty() {
            *self = Self::started(links, name);
        }
        if let Self::Writing(own) = self {
            own.write(statuses);
        }
    }
}

impl Remote {
    /// Writes each remembered relay's live state to this monitor's status
    /// file, when it changed since the last write.
    pub(crate) fn publish(&mut self) {
        let statuses = self.statuses();
        let name = self.shared.dialling.greeting.instance();
        self.status.write(&self.home.links(), &name, statuses);
    }

    /// Each remembered relay's live state, in the store's order.
    fn statuses(&self) -> Vec<LinkStatus> {
        let status = |known: &Known| {
            let standing = self.standing(&known.key)?;
            let why = match standing {
                Standing::Down { ending, .. } => Some(ending.why.to_owned()),
                _ => None,
            };
            Some(LinkStatus {
                relay_public_key: StoredKey::new(*known.key.as_bytes()),
                state: crate::relays::state(standing).to_owned(),
                release: known.release.clone(),
                why,
            })
        };
        self.relays.iter().filter_map(status).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::redial;
    use climon2_link::PublicKey;
    use std::sync::Arc;

    const INSTANCE: &str = "0123456789abcdef0123456789abcdef";

    fn known(key: u8, release: Option<&str>) -> Known {
        Known {
            key: PublicKey::from_bytes([key; 32]),
            name: format!("relay {key}"),
            address: "127.0.0.1:1".to_owned(),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
            release: release.map(str::to_owned),
        }
    }

    fn status(key: u8, state: &str, release: Option<&str>, why: Option<&str>) -> LinkStatus {
        LinkStatus {
            relay_public_key: StoredKey::new([key; 32]),
            state: state.to_owned(),
            release: release.map(str::to_owned),
            why: why.map(str::to_owned),
        }
    }

    /// A monitor's remote side in the home at `root`, knowing relays 1 to
    /// 3: linked, down and dialling. Relay 4 is known with no standing.
    fn remote(root: &Path) -> Remote {
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = climon2_core::layout::HomeLayout::at(root).unwrap();
        remote.relays = vec![
            known(1, Some("1.2.3")),
            known(2, None),
            known(3, None),
            known(4, None),
        ];
        let down = Standing::Down {
            ending: redial::DISCONNECTED,
            next: None,
        };
        let standings = [(1, Standing::Linked), (2, down), (3, Standing::Dialling)];
        for (key, standing) in standings {
            remote
                .states
                .insert(PublicKey::from_bytes([key; 32]), standing);
        }
        remote
    }

    /// CMD-04 (S2, S3): each relay with a standing is written with its
    /// state as the dialog names it, the release its relay last named and
    /// why its link is down, in the store's order, once the home has a
    /// `links/` folder, though it had none as the monitor started.
    #[test]
    fn cmd_04_each_relays_state_release_and_reason_are_written() {
        let directory = tempfile::tempdir().unwrap();
        let mut remote = remote(directory.path());
        remote.status = Status::starting(&remote.home.links(), INSTANCE);
        assert!(matches!(remote.status, Status::Waiting));
        // A pairing made since the monitor started made the folder.
        std::fs::create_dir(remote.home.links()).unwrap();

        remote.publish();
        let written = crate::status::live(&remote.home.links()).unwrap();
        assert_eq!(
            written,
            [vec![
                status(1, "Linked", Some("1.2.3"), None),
                status(2, "Disconnected", None, Some("disconnected")),
                status(3, "Dialling", None, None),
            ]]
        );
    }

    /// A monitor whose home has no `links/` folder writes nothing, and
    /// makes no folder, while it remembers no relay.
    #[test]
    fn nothing_is_written_while_no_relay_is_remembered() {
        let directory = tempfile::tempdir().unwrap();
        let mut remote = remote(directory.path());
        remote.relays.clear();
        remote.status = Status::starting(&remote.home.links(), INSTANCE);
        remote.publish();
        assert!(matches!(remote.status, Status::Waiting));
        assert!(!remote.home.links().exists());
    }

    /// A status file that cannot be started is not tried again: the
    /// monitor runs on without one.
    #[test]
    fn a_status_file_that_cannot_be_started_is_not_tried_again() {
        let directory = tempfile::tempdir().unwrap();
        let mut remote = remote(directory.path());
        let links = remote.home.links();
        std::fs::write(&links, "not a folder").unwrap();
        remote.status = Status::starting(&links, INSTANCE);
        assert!(matches!(remote.status, Status::Broken));

        std::fs::remove_file(&links).unwrap();
        remote.publish();
        assert!(matches!(remote.status, Status::Broken));
        assert!(!links.exists());
    }

    /// A monitor whose home has its `links/` folder as it starts holds its
    /// lock from then on, before it writes.
    #[test]
    fn a_monitor_holds_its_lock_from_its_start() {
        let directory = tempfile::tempdir().unwrap();
        let remote = remote(directory.path());
        std::fs::create_dir(remote.home.links()).unwrap();
        let status = Status::starting(&remote.home.links(), INSTANCE);
        assert!(matches!(status, Status::Writing(_)));
        let folder = remote.home.links().join(crate::status::FOLDER);
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 1);
    }
}
