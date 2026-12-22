//! The records every link connection carries on stream 0 whatever else it
//! does: Hello, the first record each way, and Close, the last. The layouts
//! are those of the protocol's Hello and Close pages.

use crate::layout::{self, Field, layout};
use std::collections::BTreeSet;
use std::fmt;

/// The tag of a Hello record.
pub(crate) const HELLO: u8 = 0x01;
/// The tag of a Close record.
pub(crate) const CLOSE: u8 = 0x02;
/// The longest Hello record, tag included.
pub(crate) const HELLO_MOST: usize = 4_096;
/// The smallest "largest record" an end may state: room for the largest
/// annotations record, 8,494 bytes, with its framing (#862).
pub(crate) const CEILING_LEAST: u32 = 16_384;
/// The longest release version, name or capability token, in bytes.
const TEXT_MOST: usize = 64;
/// The most capability tokens one Hello lists.
const TOKENS_MOST: usize = 64;

/// A monitor instance ID: the 16 bytes that tell one monitor process of a
/// hub home from the home's other monitors. Any 16 bytes are valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorInstance([u8; 16]);

impl MonitorInstance {
    /// What a relay states in its Hello, which a hub monitor neither
    /// checks nor uses: 16 zero bytes.
    pub const RELAY: Self = Self([0; 16]);

    /// The monitor instance ID with these bytes.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// All 32 hexadecimal digits: the name of the monitor's status file
    /// (#712).
    pub fn hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Its first 8 hexadecimal digits, as a log names a monitor.
    pub fn short(&self) -> String {
        self.0[..4]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// What each end states in its Hello: its release, its suggested name, its
/// link capability tokens, the longest record it accepts and its monitor
/// instance ID. Link revision 1 publishes no capability token yet: a Hello
/// lists none unless [`Hello::listing`] says otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    release: String,
    name: String,
    capabilities: BTreeSet<String>,
    largest_record: u32,
    monitor_instance: MonitorInstance,
}

impl Hello {
    /// A relay's Hello, or nothing when it breaks a limit: `release` is 1
    /// to 64 bytes, `name` at most 64 bytes and `largest_record` at least
    /// 16,384. A hub monitor's Hello is this [`Hello::from_monitor`].
    pub fn new(release: &str, name: &str, largest_record: u32) -> Option<Self> {
        let valid = !release.is_empty()
            && release.len() <= TEXT_MOST
            && name.len() <= TEXT_MOST
            && largest_record >= CEILING_LEAST;
        valid.then(|| Self {
            release: release.to_owned(),
            name: name.to_owned(),
            capabilities: BTreeSet::new(),
            largest_record,
            monitor_instance: MonitorInstance::RELAY,
        })
    }

    /// This Hello as the monitor process `instance` states it.
    pub fn from_monitor(self, instance: MonitorInstance) -> Self {
        Self {
            monitor_instance: instance,
            ..self
        }
    }

    /// This Hello listing the link capability tokens `tokens`, each once,
    /// or nothing when they break a limit: at most 64 tokens of at most 64
    /// bytes, in a Hello record of at most 4,096 bytes.
    pub fn listing<'a>(self, tokens: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let capabilities: BTreeSet<String> = tokens.into_iter().map(str::to_owned).collect();
        let listed = Self {
            capabilities,
            ..self
        };
        let valid = within(listed.capabilities.iter()) && listed.encode().len() <= HELLO_MOST;
        valid.then_some(listed)
    }

    /// The link capability tokens the sender lists, each once. Hostile
    /// text when received: a token this end does not list means nothing.
    pub fn capabilities(&self) -> &BTreeSet<String> {
        &self.capabilities
    }

    /// The link capabilities in use between the end that states this
    /// Hello and the end that states `theirs`: the tokens both list.
    pub fn shared(&self, theirs: &Hello) -> BTreeSet<String> {
        self.capabilities
            .intersection(&theirs.capabilities)
            .cloned()
            .collect()
    }

    /// The sender's monitor instance ID; a relay's is
    /// [`MonitorInstance::RELAY`].
    pub fn monitor_instance(&self) -> MonitorInstance {
        self.monitor_instance
    }

    /// The sender's climon2 release version. Hostile text when received.
    pub fn release(&self) -> &str {
        &self.release
    }

    /// The sender's suggested display name. Hostile text when received.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The longest record, tag included, that the sender accepts.
    pub fn largest_record(&self) -> u32 {
        self.largest_record
    }

    /// The Hello record: its tag, then its body.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut record = vec![HELLO];
        HelloLayout {
            release: self.release.clone(),
            name: self.name.clone(),
            capabilities: self.capabilities.iter().cloned().collect(),
            largest_record: self.largest_record,
            monitor_instance: self.monitor_instance.0,
        }
        .put(&mut record);
        record
    }

    /// The Hello whose body is `body`, or nothing when the body breaks the
    /// layout or a limit in any way. A token listed twice is kept once.
    pub(crate) fn decode(body: &[u8]) -> Option<Self> {
        let hello = layout::decode(body, HelloLayout::take)?;
        let instance = MonitorInstance(hello.monitor_instance);
        let valid = within(hello.capabilities.iter());
        let capabilities = hello.capabilities.into_iter().collect();
        valid
            .then(|| Hello::new(&hello.release, &hello.name, hello.largest_record))
            .flatten()
            .map(|stated| Self {
                capabilities,
                ..stated.from_monitor(instance)
            })
    }
}

/// Whether `tokens` keep to a Hello's limits on capability tokens: at
/// most 64, each at most 64 bytes.
fn within<'a>(tokens: impl ExactSizeIterator<Item = &'a String>) -> bool {
    tokens.len() <= TOKENS_MOST && tokens.into_iter().all(|t| t.len() <= TEXT_MOST)
}

layout! {
    /// A Hello body as it crosses the link.
    struct HelloLayout {
        release: String,
        name: String,
        capabilities: Vec<String>,
        largest_record: u32,
        monitor_instance: [u8; 16],
    }
}

/// The reason in a Close record, as one end may send it.
pub(crate) trait Reason: Copy + 'static {
    /// "Protocol violation", which either end sends, and which stands for
    /// every code this end's peer may not send.
    const VIOLATION: Self;

    /// Every reason this end may send.
    const ALL: &'static [Self];

    /// The reason's code on the wire.
    fn code(self) -> u16;

    /// The reason with this code, when the end may send it.
    fn from_code(code: u16) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|reason| reason.code() == code)
    }

    /// The Close record that gives this reason: its tag, then its body.
    fn encode(self) -> Vec<u8> {
        let [high, low] = self.code().to_be_bytes();
        vec![CLOSE, high, low]
    }

    /// The reason a Close record with the body `body` gives, or nothing
    /// when the body is not one code. A code the sender may not send is
    /// handled as "protocol violation".
    fn decode(body: &[u8]) -> Option<Self> {
        let code = u16::from_be_bytes(body.try_into().ok()?);
        Some(Self::from_code(code).unwrap_or(Self::VIOLATION))
    }
}

/// Why a relay ends or refuses a link. Each reason's value is its code on
/// the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum RelayClose {
    /// Cut by the relay's user.
    Cut = 1,
    /// The relay is stopping.
    Stopping = 2,
    /// The relay is restarting for an upgrade.
    Restarting = 3,
    /// The relay does not remember the hub monitor's key.
    NotPaired = 4,
    /// The relay is on hold.
    OnHold = 5,
    /// The relay is busy with another hub home.
    Busy = 6,
    /// A new pairing replaced this hub home's link.
    Replaced = 7,
    /// The other end broke the protocol.
    ProtocolViolation = 8,
    /// A newer connection of the same monitor instance is the link now.
    Superseded = 9,
    /// The relay has as many linked monitors of the hub home as it takes.
    Full = 10,
}

impl Reason for RelayClose {
    const VIOLATION: Self = Self::ProtocolViolation;

    const ALL: &'static [Self] = &[
        Self::Cut,
        Self::Stopping,
        Self::Restarting,
        Self::NotPaired,
        Self::OnHold,
        Self::Busy,
        Self::Replaced,
        Self::ProtocolViolation,
        Self::Superseded,
        Self::Full,
    ];

    fn code(self) -> u16 {
        self as u16
    }
}

/// How each relay reason reads, as the Close page names it, by code from 1.
const RELAY_NAMES: [&str; 10] = [
    "cut by the relay's user",
    "relay stopping",
    "relay restarting for an upgrade",
    "not paired",
    "on hold",
    "busy with another hub monitor",
    "replaced by a newly paired hub monitor",
    VIOLATION,
    "superseded by its own new connection",
    "relay full",
];

/// The reason as the Close page names it.
impl fmt::Display for RelayClose {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(RELAY_NAMES[usize::from(self.code()) - 1])
    }
}

/// How "protocol violation" reads, from either end.
const VIOLATION: &str = "protocol violation";

/// Why a hub monitor ends a link. Each reason's value is its code on the
/// wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum HubClose {
    /// The other end broke the protocol.
    ProtocolViolation = 8,
    /// The hub monitor's user disconnected the relay.
    Disconnected = 32,
    /// The hub monitor forgot the relay.
    Forgotten = 33,
    /// The hub monitor stopped.
    Stopped = 34,
}

impl Reason for HubClose {
    const VIOLATION: Self = Self::ProtocolViolation;

    const ALL: &'static [Self] = &[
        Self::ProtocolViolation,
        Self::Disconnected,
        Self::Forgotten,
        Self::Stopped,
    ];

    fn code(self) -> u16 {
        self as u16
    }
}

/// The reason as the Close page names it.
impl fmt::Display for HubClose {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ProtocolViolation => VIOLATION,
            Self::Disconnected => "hub monitor disconnected by its user",
            Self::Forgotten => "forgotten by the hub monitor",
            Self::Stopped => "hub monitor stopped",
        })
    }
}
