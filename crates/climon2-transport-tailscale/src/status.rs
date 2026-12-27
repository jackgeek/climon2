//! What `tailscale status --json` prints: the few fields this plugin reads,
//! every other ignored.
use climon2_plugin_base::{Code, Trouble};
use serde::{Deserialize, de::IgnoredAny};
use std::{collections::BTreeMap, net::IpAddr};

/// Tailscale on this machine, as it was when it was asked.
#[derive(Debug, Deserialize)]
pub struct Status {
    #[serde(rename = "BackendState")]
    backend: String,
    #[serde(rename = "Self")]
    this: Option<Machine>,
    /// The tailnet's other machines, by their keys.
    #[serde(rename = "Peer")]
    peers: Option<BTreeMap<String, Machine>>,
    /// The names Tailscale can get this machine an HTTPS certificate for.
    /// None while the tailnet has HTTPS certificates turned off.
    #[serde(rename = "CertDomains")]
    certificates: Option<Vec<String>>,
}

/// One machine of the tailnet.
#[derive(Debug, Deserialize)]
struct Machine {
    /// Its full name, which ends in a dot. It is there with MagicDNS off
    /// too.
    #[serde(rename = "DNSName", default)]
    name: String,
    #[serde(rename = "TailscaleIPs")]
    addresses: Option<Vec<IpAddr>>,
    /// Whether its key has expired. Absent when it has not.
    #[serde(rename = "Expired", default)]
    expired: bool,
    /// What the tailnet's policy allows it, in the older of Tailscale's two
    /// forms and in the newer.
    #[serde(rename = "Capabilities")]
    allowed: Option<Vec<String>>,
    #[serde(rename = "CapMap")]
    allowed_with: Option<BTreeMap<String, IgnoredAny>>,
}

/// What a machine must be allowed for Tailscale to open Funnel on it.
const FUNNEL: &str = "funnel";

/// How Tailscale stands on this machine.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Standing {
    Running,
    /// Nobody is signed in: `tailscale login` is the way on.
    SignedOut,
    /// This machine's key has expired.
    Expired,
    /// Signed in, and an administrator of the tailnet has yet to approve
    /// this machine.
    Unapproved,
    /// Not up for another reason, which the user is told.
    NotUp(Trouble),
}

impl Status {
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    /// How Tailscale stands while its status is this.
    pub fn standing(&self) -> Standing {
        match self.backend.as_str() {
            "NeedsLogin" => Standing::SignedOut,
            "NeedsMachineAuth" => Standing::Unapproved,
            "Running" => self.running(),
            other => Standing::NotUp(Trouble::new(Code::ProviderError, why_not_up(other))),
        }
    }

    /// Tailscale runs, which is of use while this machine's key is good.
    fn running(&self) -> Standing {
        let expired = self.this.as_ref().is_some_and(|machine| machine.expired);
        if expired {
            Standing::Expired
        } else {
            Standing::Running
        }
    }

    /// This machine's full name in its tailnet, as a hub dials it.
    pub fn name(&self) -> Option<String> {
        let name = self.this.as_ref().map(|machine| plain(&machine.name));
        name.filter(|name| !name.is_empty())
    }

    /// Whether Tailscale can get this machine an HTTPS certificate.
    pub fn has_certificates(&self) -> bool {
        let mut names = self.certificates.iter().flatten();
        names.any(|name| !name.is_empty())
    }

    /// Whether the tailnet's policy lets this machine use Funnel.
    pub fn may_funnel(&self) -> bool {
        self.this.as_ref().is_some_and(Machine::may_funnel)
    }

    /// This machine's addresses in its tailnet.
    pub fn own_addresses(&self) -> &[IpAddr] {
        self.this.as_ref().map_or(&[], Machine::addresses)
    }

    /// The addresses of the tailnet's machine that `host` is, IPv4 first:
    /// its full name, its name in this machine's own tailnet, or one of its
    /// addresses. None when no machine is.
    pub fn addresses(&self, host: &str) -> Vec<IpAddr> {
        let address = host.parse::<IpAddr>().ok();
        let name = self.full_name(host);
        let is_it = |machine: &&Machine| match address {
            Some(address) => machine.addresses().contains(&address),
            None => plain(&machine.name) == name,
        };
        let peers = self.peers.iter().flat_map(BTreeMap::values);
        let machine = self.this.iter().chain(peers).find(is_it);
        let mut addresses = machine.map_or_else(Vec::new, |machine| machine.addresses().to_vec());
        // `IpAddr` orders every IPv4 address before any IPv6 one, but the
        // order within each is Tailscale's.
        addresses.sort_by_key(IpAddr::is_ipv6);
        addresses
    }

    /// `host` as a machine's full name: one of a single word is in this
    /// machine's own tailnet.
    fn full_name(&self, host: &str) -> String {
        let host = plain(host);
        let this = self.this.as_ref().map(|machine| plain(&machine.name));
        match this.as_ref().and_then(|name| name.split_once('.')) {
            Some((_, tailnet)) if !host.contains('.') => format!("{host}.{tailnet}"),
            _ => host,
        }
    }
}

/// What the user is told while Tailscale is in the state `backend`.
fn why_not_up(backend: &str) -> &'static str {
    match backend {
        "Stopped" => {
            "Tailscale is turned off on this machine; \
             turn it on in its app or with: tailscale up"
        }
        "Starting" | "NoState" => "Tailscale is still starting",
        _ => "Tailscale is in a state this plugin does not know",
    }
}

impl Machine {
    fn addresses(&self) -> &[IpAddr] {
        self.addresses.as_deref().unwrap_or_default()
    }

    fn may_funnel(&self) -> bool {
        let older = self.allowed.iter().flatten();
        let newer = self.allowed_with.iter().flat_map(BTreeMap::keys);
        older.chain(newer).any(|allowed| allowed == FUNNEL)
    }
}

/// A DNS name as it is compared.
fn plain(name: &str) -> String {
    name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase()
}
