//! `state` (#905, item 18): a plugin's notice of how its transport is
//! doing. Each replaces the last, so the host keeps one, whatever number a
//! plugin sends. Everything in a notice is checked here before it is kept.
use crate::{Address, Code, Fault, Role, UNUSABLE_ADDRESS, envelope};
use climon2_core::plugin::PluginName;
use serde_json::Value;

/// The most addresses of one notice the host reads.
pub const MOST_ADDRESSES: usize = 4;

/// What a plugin last said of its transport. Until it says anything, a
/// started plugin is [`Report::Starting`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Report {
    Starting,
    /// The whole plugin waits for its user to sign in to its provider.
    SignInNeeded,
    Up(Up),
    /// Not up, and the plugin goes on trying; it may say why.
    Retrying(Option<Fault>),
    /// Not up, and the plugin has given up.
    Failed(Fault),
}

/// What an `up` notice gave.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Up {
    /// The addresses the host can use, in the plugin's order: at most
    /// [`MOST_ADDRESSES`], and none at the hub end.
    pub addresses: Vec<Address>,
    /// Whether the notice held an address outside its shape, which was
    /// dropped.
    pub unusable: bool,
}

impl Report {
    /// The sentence a surface shows beside the state, if this report has
    /// one: an error's, or the one for a dropped address.
    pub fn why(&self, name: &PluginName) -> Option<String> {
        match self {
            Self::Failed(fault) | Self::Retrying(Some(fault)) => Some(fault.shown(name)),
            Self::Up(up) if up.unusable => Some(UNUSABLE_ADDRESS.to_owned()),
            _ => None,
        }
    }
}

/// The report in the `params` of a `state` notice to a host serving
/// `role`. A notice without a state the host knows gives none.
pub(crate) fn read(params: &Value, role: Role) -> Option<Report> {
    let state = params.get("state")?.as_str()?;
    stated(state, params, role)
}

/// The report of a notice whose state is `word`.
fn stated(word: &str, params: &Value, role: Role) -> Option<Report> {
    match word {
        "up" => Some(Report::Up(up(params, role))),
        "retrying" => Some(Report::Retrying(fault(params))),
        "failed" => Some(Report::Failed(fault(params).unwrap_or(UNEXPLAINED))),
        word => waiting(word),
    }
}

/// A `failed` notice without a code reads as `internal` does.
const UNEXPLAINED: Fault = Fault {
    code: Code::Internal,
    says: None,
};

/// A state that carries nothing.
fn waiting(word: &str) -> Option<Report> {
    match word {
        "starting" => Some(Report::Starting),
        "sign-in-needed" => Some(Report::SignInNeeded),
        _ => None,
    }
}

/// The error a notice names, if it names one: its code, and the plugin's
/// words beside it.
fn fault(params: &Value) -> Option<Fault> {
    let code = params.get("code")?.as_str()?;
    Some(envelope::fault(code, params.get("message")))
}

/// The first [`MOST_ADDRESSES`] addresses of an `up` notice, each kept or
/// dropped by the shape `role` has. Any further ones are not looked at.
fn up(params: &Value, role: Role) -> Up {
    let Some(shape) = shape(role) else {
        return Up::default();
    };
    let given = params.get("addresses").and_then(Value::as_array);
    let given = given.into_iter().flatten().take(MOST_ADDRESSES);
    let read: Vec<Option<Address>> = given.map(shape).collect();
    Up {
        unusable: read.iter().any(Option::is_none),
        addresses: read.into_iter().flatten().collect(),
    }
}

/// How an address is read for `role`. The hub end reports none: whatever a
/// notice holds there is never used.
fn shape(role: Role) -> Option<fn(&Value) -> Option<Address>> {
    match role {
        Role::Web => Some(Address::web),
        Role::Relay => Some(Address::relay),
        Role::Hub => None,
    }
}
