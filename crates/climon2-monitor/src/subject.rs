//! What a session's client is started for (#503): a local session, by the
//! metadata discovery found, or a remote one, by what its relay
//! advertised. The client supervisor schedules, admits and retries both
//! alike; only how an instance starts differs.
use crate::machine::SessionAt;
use climon2_core::{SessionId, Timestamp, VersionName, metadata::SessionMetadata};
use climon2_link::{PublicKey, Session};

/// One session a client is started for. Both are boxed: the metadata is
/// many times the size of anything else here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Subject {
    Local(Box<SessionMetadata>),
    /// A session the relay with this key advertised.
    Remote(PublicKey, Box<Session>),
}

impl Subject {
    /// Which session it is, on which machine.
    pub(crate) fn at(&self) -> SessionAt {
        match self {
            Self::Local(metadata) => SessionAt::local(metadata.session_id.clone()),
            Self::Remote(relay, session) => {
                SessionAt::remote(*relay, SessionId::from_bytes(session.id))
            }
        }
    }

    /// The release whose client library it needs: a remote session needs
    /// none of this machine's (V12).
    pub(crate) fn version(&self) -> Option<&VersionName> {
        match self {
            Self::Local(metadata) => Some(&metadata.climon2_version),
            Self::Remote(..) => None,
        }
    }

    /// When the session was created, as start scheduling orders it; none
    /// when a relay advertised a time that is not one.
    pub(crate) fn created(&self) -> Option<Timestamp> {
        match self {
            Self::Local(metadata) => Some(metadata.created_at.clone()),
            Self::Remote(_, session) => std::str::from_utf8(&session.created_at)
                .ok()
                .and_then(|text| text.parse().ok()),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn session(last: u8, created_at: [u8; 24]) -> Session {
        Session {
            id: SessionAt::local(id(last)).id.bytes(),
            encoding: 1,
            command: b"vim".to_vec(),
            arguments: Vec::new(),
            working_directory: b"/".to_vec(),
            depth: 1,
            created_at,
            release: "9.9.9".into(),
        }
    }

    fn id(last: u8) -> SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    fn metadata(last: u8) -> SessionMetadata {
        serde_json::from_value(serde_json::json!({
            "format_version": 1, "session_id": id(last).as_str(), "socket_path": "/tmp/s",
            "daemon_pid": 1, "daemon_start_time": 0, "command": "vim", "args": [],
            "cwd": "/", "depth": 1, "created_at": "2026-11-13T10:00:00.000Z",
            "climon2_version": "0.1.0"
        }))
        .unwrap()
    }

    /// A local session is its own ID, needs its own release and was
    /// created when its metadata says; a remote one is its relay's key and
    /// its ID there, needs no release here, and was created when its relay
    /// says, unless that is no time.
    #[test]
    fn a_subject_names_its_session_release_and_creation() {
        let local = Subject::Local(Box::new(metadata(1)));
        assert_eq!(local.at(), SessionAt::local(id(1)));
        assert_eq!(local.version().map(VersionName::as_str), Some("0.1.0"));
        assert_eq!(
            local.created().unwrap().as_str(),
            "2026-11-13T10:00:00.000Z"
        );
        let relay = PublicKey::from_bytes([3; 32]);
        let remote = Subject::Remote(relay, Box::new(session(2, *b"2026-11-27T09:30:00.000Z")));
        assert_eq!(remote.at(), SessionAt::remote(relay, id(2)));
        assert_eq!(remote.version(), None);
        assert_eq!(
            remote.created().unwrap().as_str(),
            "2026-11-27T09:30:00.000Z"
        );
        let garbled = Subject::Remote(relay, Box::new(session(2, [b'x'; 24])));
        assert_eq!(garbled.created(), None);
        let invalid = Subject::Remote(relay, Box::new(session(2, [0xff; 24])));
        assert_eq!(invalid.created(), None);
    }
}
