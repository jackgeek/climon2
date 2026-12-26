//! `start` (#905, item 17; #977, item 11): the host hands a loaded plugin
//! the port it is to make reachable and its user's options, and the plugin
//! acknowledges. Nothing else of the host goes with it.
use crate::{Code, Fault, NotLoaded, Options, Role, START_WITHIN, Started, Unloaded, sentence};
use climon2_core::plugin::PluginName;
use serde::Serialize;
use std::fmt;

/// What a plugin is started for, with the port it makes reachable: the web
/// monitor's own on loopback, or the one its relay listens on. The hub end
/// has none.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Serving {
    Web { port: u16 },
    Hub,
    Relay { port: u16 },
}

impl Serving {
    pub fn role(self) -> Role {
        match self {
            Self::Web { .. } => Role::Web,
            Self::Hub => Role::Hub,
            Self::Relay { .. } => Role::Relay,
        }
    }

    fn port(self) -> Option<u16> {
        match self {
            Self::Web { port } | Self::Relay { port } => Some(port),
            Self::Hub => None,
        }
    }
}

/// Why a loaded plugin was stopped before it acknowledged `start`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AtStart {
    /// It did not acknowledge in time.
    NoAnswer,
    /// It closed its output before it acknowledged.
    Exited,
    /// It answered with an error: `bad-options` for options it does not
    /// accept.
    Refused { code: Code, name: PluginName },
}

impl fmt::Display for AtStart {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer => {
                formatter.write_str(&sentence::timed(sentence::NO_ANSWER, START_WITHIN))
            }
            Self::Exited => formatter.write_str(sentence::EXITED),
            Self::Refused { code, name } => formatter.write_str(&code.sentence(name)),
        }
    }
}

impl From<AtStart> for Unloaded {
    fn from(why: AtStart) -> Self {
        Self {
            why: NotLoaded::AtStart(why),
            says: None,
        }
    }
}

/// What `start` carries.
#[derive(Serialize)]
pub(crate) struct Params<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
    options: &'a Options,
}

pub(crate) fn params(started: &Started) -> Params<'_> {
    Params {
        port: started.serving.port(),
        options: &started.options,
    }
}

/// The refusal an error answer to `start` is, whatever its code.
pub(crate) fn refused(fault: Fault, name: &PluginName) -> Unloaded {
    let (code, name) = (fault.code, name.clone());
    Unloaded {
        why: NotLoaded::AtStart(AtStart::Refused { code, name }),
        says: fault.says,
    }
}
