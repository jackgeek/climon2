//! The session daemon's notification assembly limits, and the memory one
//! session must be able to hold.
use super::{
    ConfigError, Groups, Limits, MILLIS, MONITOR, Named, POSITIVE_32, POSITIVE_64, at_most,
    first_broken,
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

    /// Refuses limits that cannot hold one session's `mandatory` allocation:
    /// the total must hold the parser and the session's current model,
    /// recent page and client library share together, then the client
    /// budget the model, page and library share, the history total, then
    /// the per-session history budget, the page. Each total comes before the
    /// budgets it contains, so a refusal names the limit to raise.
    pub fn hold(&self, mandatory: MandatoryAllocation) -> Result<(), ConfigError> {
        let memory = &self.0.memory;
        let TerminalSize { cols, rows } = mandatory.size;
        let session = format!("a {cols}x{rows} session");
        let model_and_page = format!(
            "the current model and recent page of {session}, its client library's share and its clipboard copy"
        );
        let with_parser = format!("the parser and {model_and_page}");
        let recent_page = format!("the recent page of {session}");
        let model_and_page = Named {
            value: mandatory.current_model + mandatory.recent_page + self.0.session_share(),
            name: model_and_page,
        };
        let with_parser = Named {
            name: with_parser,
            value: mandatory.parser + model_and_page.value,
        };
        let recent_page = Named {
            name: recent_page,
            value: mandatory.recent_page,
        };
        first_broken([
            at_most(&with_parser, &named!(MONITOR, memory.total_bytes)),
            at_most(&model_and_page, &named!(MONITOR, memory.client_bytes)),
            at_most(&recent_page, &named!(MONITOR, memory.history_bytes_total)),
            at_most(
                &recent_page,
                &named!(MONITOR, memory.history_bytes_per_session),
            ),
        ])
        .map_or(Ok(()), |detail| Err(ConfigError::Invalid(detail)))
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
