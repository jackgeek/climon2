//! What a surface shows of the transport plugin a relay's record names
//! (#2404; spec #2370, What the user sees; #938, items 22 to 24): its name,
//! its state and why, and where the relay's link goes. The links dialog
//! draws it as one line, `Transport <name> · <state>: <why> · <ending>`,
//! and any other surface shows the same words. Pure.
use crate::{
    redial::{self, Ending},
    registry::truncate,
    remote::{Known, Standing},
    transports::{Stands, Stood},
};
use climon2_core::{
    monitor_status::Through,
    plugin::{Condition, PluginName},
};
use climon2_platform::link_socket;
use std::{borrow::Cow, fmt};
use unicode_width::UnicodeWidthStr;

/// The transport of a remembered relay whose record names one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportView {
    /// The plugin's name.
    pub name: String,
    /// The plugin's state: none while nothing of this monitor needs it.
    pub state: Option<Condition>,
    /// Why it is in that state, if there is anything to say: climon2's own
    /// sentence, then the plugin's words in quotes. Plain text.
    pub why: Option<String>,
    /// While the relay is linked, what the link goes through.
    pub linked_through: Option<Through>,
    /// Whether the relay is dialled at its stored address because the
    /// plugin is not loaded.
    pub dials_stored: bool,
}

/// The transport of `known`, its link standing as `standing` says and the
/// monitor's plugins as `stands` does: none when its record names none.
pub(crate) fn view(known: &Known, standing: Standing, stands: &Stands) -> Option<TransportView> {
    let name = known.transport.as_ref()?;
    let stood = stands.get(name);
    let state = stood.map(|stood| stood.condition);
    let linked = standing == Standing::Linked;
    let not_loaded = state == Some(Condition::NotLoaded);
    Some(TransportView {
        name: name.to_string(),
        state,
        why: stood.and_then(|stood| stood.why.clone()),
        linked_through: known.linked_through().filter(|_| linked).cloned(),
        dials_stored: not_loaded && dialled(standing) && link_socket::dialable(&known.address),
    })
}

/// Why a relay's link is down after `ending`, as every surface says it. One
/// that nothing but its plugin `named` could reach needs that transport,
/// for `why` that plugin is not loaded if that is known (#938, item 25).
/// Every other ending says it itself.
pub(crate) fn down(
    ending: Ending,
    named: Option<&PluginName>,
    why: Option<&str>,
) -> Cow<'static, str> {
    let Some(name) = named.filter(|_| ending == redial::NO_TRANSPORT) else {
        return Cow::Borrowed(ending.why);
    };
    let why = why.map(|why| format!(": {why}")).unwrap_or_default();
    Cow::Owned(format!("needs transport {name}{why}"))
}

/// [`down`] for the link of `known`, the monitor's plugins standing as
/// `stands` says.
pub(crate) fn known_down(known: &Known, ending: Ending, stands: &Stands) -> Cow<'static, str> {
    let named = known.transport.as_ref();
    let stood = named.and_then(|name| stands.get(name));
    down(ending, named, stood.and_then(Stood::unloaded))
}

/// Whether a relay whose link stands as `standing` is being dialled, or
/// will be.
fn dialled(standing: Standing) -> bool {
    matches!(
        standing,
        Standing::Dialling | Standing::Down { next: Some(_), .. }
    )
}

impl TransportView {
    /// The line within `cells` display cells. What does not fit is cut from
    /// the reason, whose words may be the plugin's: they never push where
    /// the link goes off the line.
    pub fn within(&self, cells: usize) -> String {
        let ending = self.ending();
        let room = cells.saturating_sub(ending.width());
        let line = format!("{}{ending}", truncate(&self.start(), room));
        truncate(&line, cells).into_owned()
    }

    /// The line up to its ending: the plugin's name, its state and why.
    fn start(&self) -> String {
        let state = self.state.map(|state| format!(" · {state}"));
        let why = self.why.as_ref().map(|why| format!(": {why}"));
        let [state, why] = [state, why].map(Option::unwrap_or_default);
        format!("Transport {}{state}{why}", self.name)
    }

    /// Where the link goes, or the dial: the line's ending, if it has one.
    fn ending(&self) -> String {
        match &self.linked_through {
            Some(through) => format!(" · linked through {through}"),
            None if self.dials_stored => " · dialling the stored address".to_owned(),
            None => String::new(),
        }
    }
}

/// The whole line.
impl fmt::Display for TransportView {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}{}", self.start(), self.ending())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::Reached;
    use climon2_link::PublicKey;
    use std::time::Instant;

    fn name(text: &str) -> PluginName {
        PluginName::parse(text).unwrap()
    }

    fn known(address: &str) -> Known {
        Known {
            key: PublicKey::from_bytes([7; 32]),
            name: "yak".to_owned(),
            address: address.to_owned(),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
            release: None,
            transport: Some(name("foo")),
            reached: Some(Reached {
                plugin: name("foo"),
                through: Through::Candidate("127.0.0.1:49152".to_owned()),
            }),
        }
    }

    fn stands(condition: Condition, why: Option<&str>) -> Stands {
        let why = why.map(str::to_owned);
        Stands::from([(
            name("foo"),
            Stood {
                condition,
                why,
                prompt: None,
            },
        )])
    }

    fn down(next: Option<Instant>) -> Standing {
        let ending = redial::LOST;
        Standing::Down { ending, next }
    }

    fn line(known: &Known, standing: Standing, stands: &Stands) -> String {
        view(known, standing, stands).unwrap().to_string()
    }

    /// #2404 (#938, items 3, 22 and 24): the line names the plugin, its
    /// state and why, and while the relay is linked, and only then, what the
    /// link goes through.
    #[test]
    fn the_line_says_how_the_plugin_stands_and_what_the_link_goes_through() {
        let mut relay = known("yak.tailnet.example");
        let up = stands(Condition::Up, None);
        assert_eq!(
            line(&relay, Standing::Linked, &up),
            "Transport foo · Up · linked through 127.0.0.1:49152"
        );
        assert_eq!(line(&relay, down(None), &up), "Transport foo · Up");
        let retrying = stands(Condition::Retrying, Some("not ready yet"));
        assert_eq!(
            line(&relay, Standing::Dialling, &retrying),
            "Transport foo · Retrying: not ready yet"
        );
        let none = Stands::new();
        assert_eq!(line(&relay, Standing::Dialling, &none), "Transport foo");

        // Its record names another plugin than the link was made through.
        relay.transport = Some(name("bar"));
        assert_eq!(line(&relay, Standing::Linked, &up), "Transport bar");
        relay.transport = None;
        assert_eq!(view(&relay, Standing::Linked, &up), None);
    }

    /// #938, item 22: a relay whose plugin is not loaded is dialled at its
    /// stored address, which the line says while it is dialled there: not
    /// when only a plugin can use the address, nor when it is linked or not
    /// dialled at all.
    #[test]
    fn a_plugin_not_loaded_leaves_the_stored_address_to_dial() {
        let unloaded = stands(Condition::NotLoaded, Some("not installed"));
        let relay = known("127.0.0.1:9");
        let said = "Transport foo · Not loaded: not installed";
        let dialling = format!("{said} · dialling the stored address");
        let soon = Some(climon2_platform::clock::epoch());
        for standing in [Standing::Dialling, down(soon)] {
            assert_eq!(line(&relay, standing, &unloaded), dialling);
        }
        assert_eq!(line(&relay, down(None), &unloaded), said);
        let linked = format!("{said} · linked through 127.0.0.1:49152");
        assert_eq!(line(&relay, Standing::Linked, &unloaded), linked);
        let only_a_plugins = known("yak.tailnet.example");
        assert_eq!(line(&only_a_plugins, Standing::Dialling, &unloaded), said);
        let failed = stands(Condition::Failed, Some("the plugin failed"));
        assert_eq!(
            line(&relay, Standing::Dialling, &failed),
            "Transport foo · Failed: the plugin failed"
        );
    }

    /// #2404: a line too long for its room is cut in the reason, and says
    /// where the link goes whole while there is room for that.
    #[test]
    fn a_line_cut_to_its_room_keeps_what_the_link_goes_through() {
        let why = "x".repeat(500);
        let failed = stands(Condition::Failed, Some(&why));
        let shown = view(&known("a:1"), Standing::Linked, &failed).unwrap();
        assert_eq!(
            shown.within(60),
            "Transport foo · Failed: xx… · linked through 127.0.0.1:49152"
        );
        assert_eq!(shown.within(10).width(), 10);
        assert_eq!(shown.within(600), shown.to_string());
    }
}
