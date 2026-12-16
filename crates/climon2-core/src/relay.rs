//! What `c2 relay` is told: its one flag, the address a relay listens on and
//! where that address comes from (spec #488). Pure data: nothing here opens
//! a socket or reads a file.
use crate::cli::UsageError;
use std::{
    ffi::OsString,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
};

/// Where a relay listens when neither the flag nor a remembered address
/// says: loopback, so nothing is reachable from the network until its user
/// chooses an address.
pub const DEFAULT_LISTEN: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 7222));

const LISTEN_FLAG: &str = crate::cli::flags::LISTEN.long;

/// A listen value: an IP literal and a port, such as `127.0.0.1:7222`,
/// `[::1]:7222` or `0.0.0.0:0`. A host name or a missing port is none, so
/// what a relay binds is always exactly what was written.
pub fn listen_address(text: &str) -> Option<SocketAddr> {
    text.parse().ok()
}

/// The arguments of `c2 relay`, and of the relay executable the CLI hands
/// them to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RelayArgs {
    /// Each `--listen <ip>:<port>` given, in order, none twice; empty when
    /// none was.
    pub listen: Vec<SocketAddr>,
}

impl RelayArgs {
    /// Nothing, or `--listen` and its value, as many times as there are
    /// addresses, no address twice. Anything else is a usage error.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, UsageError> {
        let arguments: Vec<_> = arguments.into_iter().collect();
        let mut listen = Vec::new();
        for pair in arguments.chunks(2) {
            let [flag, value] = pair else {
                return Err(UsageError);
            };
            let address = value.to_str().and_then(listen_address);
            match address {
                Some(address) if flag == LISTEN_FLAG && !listen.contains(&address) => {
                    listen.push(address);
                }
                _ => return Err(UsageError),
            }
        }
        Ok(Self { listen })
    }

    /// These arguments as [`RelayArgs::parse`] reads them back.
    pub fn arguments(&self) -> Vec<OsString> {
        self.listen
            .iter()
            .flat_map(|address| [LISTEN_FLAG.into(), address.to_string().into()])
            .collect()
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
