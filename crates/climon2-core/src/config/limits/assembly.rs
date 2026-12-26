//! The session daemon's notification assembly limits, and the memory one
//! session must be able to hold.
use super::{
    ClipboardLimit, ConfigError, Groups, Limits, MILLIS, MONITOR, Named, POSITIVE_32, POSITIVE_64,
    Rule, at_least, at_most, fit,
};
use crate::protocol::TerminalSize;

/// The session daemon's notification assembly limits:
/// `payload.assembly_records` incomplete assemblies, holding at most
/// `payload.assembly_bytes` together, each living `deadlines.assembly_ms`
/// from its creation. `exec` passes the values it validated to the daemon
/// it starts, which keeps them for the session's lifetime; no monitor
/// reconfigures a running daemon.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Assembly {
    records: u32,
    bytes: u64,
    lifetime_ms: u32,
}

impl Assembly {
    /// Limits within their settings' ranges: a positive count and byte
    /// budget, and a lifetime of 1 through 3,600,000 ms.
    pub fn new(records: u32, bytes: u64, lifetime_ms: u32) -> Option<Self> {
        let within = POSITIVE_32.contains(records.into())
            && POSITIVE_64.contains(bytes)
            && MILLIS.contains(lifetime_ms.into());
        within.then_some(Self {
            records,
            bytes,
            lifetime_ms,
        })
    }

    pub fn records(self) -> u32 {
        self.records
    }

    pub fn bytes(self) -> u64 {
        self.bytes
    }

    pub fn lifetime_ms(self) -> u32 {
        self.lifetime_ms
    }
}

/// The documented defaults.
impl Default for Assembly {
    fn default() -> Self {
        Limits::default().assembly()
    }
}

/// One session's mandatory allocation, as the monitor's terminal model of it
/// is charged: the current model, and the history holding its recent page,
/// beside the parser the monitor shares among all its models. The monitor
/// cannot admit a session its limits cannot hold this for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MandatoryAllocation {
    /// The session geometry the bytes are charged at.
    pub size: TerminalSize,
    /// Bytes of the monitor's one parser, which every session's model shares
    /// and the aggregate budget holds once.
    pub parser: u64,
    /// Bytes of the current model alone.
    pub current_model: u64,
    /// Bytes of the history that holds the recent page.
    pub recent_page: u64,
}

impl Limits {
    /// The daemon's notification assembly limits these settings give.
    pub fn assembly(&self) -> Assembly {
        let Groups {
            payload, deadlines, ..
        } = &self.0;
        Assembly {
            records: payload.assembly_records,
            bytes: payload.assembly_bytes,
            lifetime_ms: deadlines.assembly_ms,
        }
    }

    /// The most rows of local history a session's terminal model keeps.
    pub fn history_rows(&self) -> u32 {
        self.0.history.max_rows
    }

    /// These limits, fitted to hold one session's `mandatory` allocation
    /// and an event queue of at least `least_event_bytes`, the least first
    /// credit a link allows (#862). A total, client budget or history budget
    /// the file leaves unset rises to hold the allocation, and nothing in the
    /// allocation is lowered (#970). The total must hold the parser and the
    /// session's current model, recent page and client library share
    /// together, then the client budget the model, page and library share,
    /// the history total, then the per-session history budget, the page.
    /// Each total comes before the budgets it contains, so a refusal names
    /// the limit to raise.
    pub fn hold(
        &self,
        mandatory: MandatoryAllocation,
        least_event_bytes: u64,
    ) -> Result<Limits, ConfigError> {
        let held = |groups: &Groups| groups.held(mandatory, least_event_bytes);
        fit::refit(self.0, self.1.clone(), held)
            .map(|(groups, fitting)| Limits(groups, fitting))
            .map_err(ConfigError::Invalid)
    }

    /// These limits, fitted to hold one web view, which reserves `web_view`
    /// bytes, beside everything one local session needs to be shown: its
    /// `mandatory` allocation, its client library's share and that
    /// client's stack, the release it loads, the parser and the room for
    /// one clipboard copy (resolution #1134, item 6). They hold the session
    /// already ([`Self::hold`]). A total the file leaves unset rises.
    pub fn hold_web_view(
        &self,
        mandatory: MandatoryAllocation,
        web_view: u64,
    ) -> Result<Limits, ConfigError> {
        let held = |groups: &Groups| vec![groups.held_beside(mandatory, web_view)];
        fit::refit(self.0, self.1.clone(), held)
            .map(|(groups, fitting)| Limits(groups, fitting))
            .map_err(ConfigError::Invalid)
    }
}

impl Groups {
    /// The rule [`Limits::hold_web_view`] adds.
    fn held_beside(&self, mandatory: MandatoryAllocation, web_view: u64) -> Rule {
        let Self {
            memory,
            history,
            resources,
            payload,
            ..
        } = self;
        let TerminalSize { cols, rows } = mandatory.size;
        let together = [
            mandatory.parser,
            mandatory.current_model,
            mandatory.recent_page,
            self.shared().library_share(),
            resources.stack_bytes,
            resources.release_bytes,
            ClipboardLimit(payload.clipboard_kib).pull_bytes(),
            web_view,
        ];
        let causes = [
            named!(MONITOR, history.max_rows),
            named!(MONITOR, resources.stack_bytes),
            named!(MONITOR, resources.release_bytes),
            named!(MONITOR, payload.clipboard_kib),
        ];
        let causes = causes.map(|named| named.name).to_vec();
        let needed = Named::sum(
            format!("what a {cols}x{rows} session and a web view need together"),
            together.into_iter().fold(0, u64::saturating_add),
            [causes, self.shared().library_causes(MONITOR)].concat(),
        );
        at_most(&needed, &named!(MONITOR, memory.total_bytes))
    }

    /// The rules [`Limits::hold`] adds, in its order.
    fn held(&self, mandatory: MandatoryAllocation, least_event_bytes: u64) -> Vec<Rule> {
        let Self {
            memory,
            history,
            queues,
            ..
        } = self;
        let TerminalSize { cols, rows } = mandatory.size;
        let session = format!("a {cols}x{rows} session");
        let page_causes = vec![named!(MONITOR, history.max_rows).name];
        let causes = [page_causes.clone(), self.shared().library_causes(MONITOR)].concat();
        let model_and_page = Named::sum(
            format!(
                "the current model and recent page of {session} and its client library's share"
            ),
            mandatory.current_model + mandatory.recent_page + self.shared().library_share(),
            causes.clone(),
        );
        let with_parser = Named::sum(
            format!("the parser and {}", model_and_page.name),
            mandatory.parser + model_and_page.value,
            causes,
        );
        let recent_page = Named::sum(
            format!("the recent page of {session}"),
            mandatory.recent_page,
            page_causes,
        );
        vec![
            at_most(&with_parser, &named!(MONITOR, memory.total_bytes)),
            at_most(&model_and_page, &named!(MONITOR, memory.client_bytes)),
            at_most(&recent_page, &named!(MONITOR, memory.history_bytes_total)),
            at_most(
                &recent_page,
                &named!(MONITOR, memory.history_bytes_per_session),
            ),
            at_least(
                &named!(MONITOR, queues.event_bytes),
                least_event_bytes,
                "the least first credit a link allows",
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::Assembly;

    /// LIM-01 (pure, exec-provided assembly limits): the documented
    /// defaults are 32 assemblies, 65,536 bytes and 5,000 ms; each limit
    /// is accepted at its bounds and refused one past them.
    #[test]
    fn assembly_limits_hold_their_settings_ranges() {
        let defaults = Assembly::default();
        assert_eq!(
            (defaults.records(), defaults.bytes(), defaults.lifetime_ms()),
            (32, 65_536, 5_000)
        );
        let lowest = Assembly::new(1, 1, 1).unwrap();
        assert_eq!(
            (lowest.records(), lowest.bytes(), lowest.lifetime_ms()),
            (1, 1, 1)
        );
        assert!(Assembly::new(u32::MAX, i64::MAX as u64, 3_600_000).is_some());
        assert_eq!(Assembly::new(1, i64::MAX as u64 + 1, 1), None);
        for (records, bytes, lifetime_ms) in [(0, 1, 1), (1, 0, 1), (1, 1, 0), (1, 1, 3_600_001)] {
            assert_eq!(Assembly::new(records, bytes, lifetime_ms), None);
        }
    }
}
