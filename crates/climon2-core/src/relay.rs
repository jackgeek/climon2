//! What `c2 relay` is told: its flags, the address a relay listens on and
//! where that address comes from (spec #488), and its transport (#2408). Pure data: nothing here opens
//! a socket or reads a file.
use crate::{cli::UsageError, plugin::TransportChoice};
use std::{
    ffi::OsString,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
};

/// Where a relay listens when neither the flag nor a remembered address
/// says: loopback, so nothing is reachable from the network until its user
/// chooses an address.
pub const DEFAULT_LISTEN: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 7222));

const LISTEN_FLAG: &str = crate::cli::flags::LISTEN.long;
const TRANSPORT_FLAG: &str = crate::cli::flags::RELAY_TRANSPORT.long;

/// A listen value: an IP literal and a port, such as `127.0.0.1:7222`,
/// `[::1]:7222` or `0.0.0.0:0`. A host name or a missing port is none, so
/// what a relay binds is always exactly what was written.
pub fn listen_address(text: &str) -> Option<SocketAddr> {
    text.parse().ok()
}

/// The arguments of `c2 relay`, and of the relay executable the CLI hands
/// them to.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RelayArgs {
    /// Each `--listen <ip>:<port>` given, in order, none twice; empty when
    /// none was.
    pub listen: Vec<SocketAddr>,
    /// What `--transport` chose for this run, if it was given (#2408).
    pub transport: Option<TransportChoice>,
}

impl RelayArgs {
    /// Any number of `--listen` with its value, no address twice, and at
    /// most one `--transport` with its value. Anything else is a usage error.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, UsageError> {
        let arguments: Vec<_> = arguments.into_iter().collect();
        let mut parsed = Self::default();
        for pair in arguments.chunks(2) {
            let [flag, value] = pair else {
                return Err(UsageError);
            };
            parsed
                .take(flag, value.to_str().ok_or(UsageError)?)
                .ok_or(UsageError)?;
        }
        Ok(parsed)
    }

    /// Takes one flag and its value; none when they are not ones to take.
    fn take(&mut self, flag: &OsString, value: &str) -> Option<()> {
        if flag == LISTEN_FLAG {
            let address = listen_address(value).filter(|new| !self.listen.contains(new))?;
            self.listen.push(address);
            return Some(());
        }
        let first = flag == TRANSPORT_FLAG && self.transport.is_none();
        first.then(|| self.transport = Some(TransportChoice::parse(value)))
    }

    /// These arguments as [`RelayArgs::parse`] reads them back.
    pub fn arguments(&self) -> Vec<OsString> {
        let listen = self.listen.iter();
        let listen = listen.map(|address| (LISTEN_FLAG, address.to_string()));
        let transport = self.transport.iter();
        let transport = transport.map(|choice| (TRANSPORT_FLAG, choice.as_str().to_owned()));
        listen
            .chain(transport)
            .flat_map(|(flag, value)| [flag.into(), value.into()])
            .collect()
    }

    /// The transport of this run: the flag's, else the setting's,
    /// `configured`.
    pub fn transport(&self, configured: &TransportChoice) -> TransportChoice {
        self.transport.as_ref().unwrap_or(configured).clone()
    }

    /// The addresses to listen on: the flags', else those the relay last
    /// listened on, `remembered`, else [`DEFAULT_LISTEN`] alone.
    pub fn listen(&self, remembered: Option<Vec<SocketAddr>>) -> Vec<SocketAddr> {
        if !self.listen.is_empty() {
            return self.listen.clone();
        }
        remembered.unwrap_or_else(|| vec![DEFAULT_LISTEN])
    }
}

/// The addresses a relay's remembered-address file holds, if it holds
/// some: listen values one to a line, none twice, with surrounding white
/// space. Anything else is none, so a damaged file falls back to the
/// default rather than stopping the relay.
pub fn remembered_listen(bytes: &[u8]) -> Option<Vec<SocketAddr>> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    let mut addresses = Vec::new();
    for line in text.lines() {
        let address = listen_address(line.trim())?;
        if addresses.contains(&address) {
            return None;
        }
        addresses.push(address);
    }
    (!addresses.is_empty()).then_some(addresses)
}

/// What the remembered-address file holds for `addresses`: one to a line.
pub fn remembered_text(addresses: &[SocketAddr]) -> String {
    addresses
        .iter()
        .map(|address| format!("{address}\n"))
        .collect()
}
