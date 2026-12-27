//! The first exchange (#905, items 7 to 11; #938, item 13): what the host
//! says in `hello`, and whether the plugin's reply is one it goes on with.
use crate::{
    AtHello, Metadata, NotLoaded, Options, Role, Serving,
    envelope::{Code, Fault},
    metadata::end_named,
    sentence::said,
};
use climon2_core::plugin::PluginName;
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeSet, fmt};

/// The contract versions this host speaks.
const VERSIONS: [u64; 1] = [1];

/// What a plugin was started as: under which name, for which role or end
/// and port, what its metadata file says it supports, and the options its
/// host read for it when the host itself started.
#[derive(Clone, Debug)]
pub struct Started {
    pub name: PluginName,
    pub serving: Serving,
    pub metadata: Metadata,
    pub options: Options,
}

/// Why a plugin is `Not loaded`: it failed a check before its start, or
/// was stopped at `hello` or at `start`. The host's sentence, then the
/// plugin's own words if it sent an error with any.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Unloaded {
    pub why: NotLoaded,
    pub says: Option<String>,
}

impl From<AtHello> for Unloaded {
    fn from(why: AtHello) -> Self {
        Self {
            why: NotLoaded::AtHello(why),
            says: None,
        }
    }
}

impl fmt::Display for Unloaded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&said(&self.why.to_string(), self.says.as_deref()))
    }
}

/// What `hello` carries. The host has no capability to announce yet.
#[derive(Serialize)]
pub(crate) struct Params {
    versions: [u64; 1],
    role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    end: Option<&'static str>,
    capabilities: [&'static str; 0],
}

pub(crate) fn params(role: Role) -> Params {
    let (role, end) = match role {
        Role::Web => ("web", None),
        Role::Hub => ("link", Some("hub")),
        Role::Relay => ("link", Some("relay")),
    };
    Params {
        versions: VERSIONS,
        role,
        end,
        capabilities: [],
    }
}

/// The roles and ends offered by the plugin that gave `answer`, if the host
/// goes on with it. An error is a refusal whatever its code;
/// `unsupported-version` has its own sentence.
pub(crate) fn check(
    answer: Result<Value, Fault>,
    started: &Started,
) -> Result<BTreeSet<Role>, Unloaded> {
    let reply = answer.map_err(|fault| Unloaded {
        why: NotLoaded::AtHello(match fault.code {
            Code::UnsupportedVersion => AtHello::NoVersion,
            _ => AtHello::Failed,
        }),
        says: fault.says,
    })?;
    accept(&reply, started).map_err(|why| Unloaded { why, says: None })
}

/// The reply's own checks, in order. A field that is missing or of another
/// type is read as the refusal it would hide, never as "any".
fn accept(reply: &Value, started: &Started) -> Result<BTreeSet<Role>, NotLoaded> {
    let picked = reply["version"].as_u64();
    if !picked.is_some_and(|version| VERSIONS.contains(&version)) {
        return Err(AtHello::NoVersion.into());
    }
    if reply["name"].as_str() != Some(started.name.as_str()) {
        return Err(AtHello::AnotherName.into());
    }
    let offered = offered(reply);
    let needed = std::iter::once(started.serving.role()).chain(started.metadata.roles());
    let lacking = needed.into_iter().find(|role| !offered.contains(role));
    lacking.map_or(Ok(offered), |role| Err(NotLoaded::Lacks(role)))
}

/// The roles and ends a reply offers, in the metadata file's own words.
fn offered(reply: &Value) -> BTreeSet<Role> {
    let web = (reply["web"] == true).then_some(Role::Web);
    let ends = reply["link"].as_array().into_iter().flatten();
    let ends = ends.filter_map(|end| end_named(end.as_str()?));
    web.into_iter().chain(ends).collect()
}
