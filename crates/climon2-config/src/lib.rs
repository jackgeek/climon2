//! The checks of `config.toml` that need more than `climon2-core` (#1056):
//! the monitor's limits must hold one session's terminal model, a link's
//! least record and its least first credit. The monitor checks its
//! snapshot here, and `c2 config` makes the same check here, so the CLI
//! never depends on the monitor library.
use climon2_core::{
    config::{
        ConfigError, LINK_CREDIT_LEAST, LINK_RECORD_LEAST, MandatoryAllocation, MonitorConfig,
    },
    protocol::TerminalSize,
};
use climon2_vt::{Geometry, Mandatory, Model, Parser};

/// The snapshot, if its limits hold the mandatory allocation of one session
/// at the largest geometry a session can have and an event queue of the
/// least first credit an Open stream may give, as a remote session's stream
/// is credited the session's whole event queue (#862), and its record
/// ceiling is one a link's Hello may state. Limits the file leaves unset
/// give way to hold them (#970).
pub fn admissible(config: MonitorConfig) -> Result<MonitorConfig, ConfigError> {
    let rows = config.settings().limits.history_rows();
    let config = config.hold(largest_mandatory_allocation(rows), LINK_CREDIT_LEAST)?;
    receivable(config.settings().limits.library().wire_frame_bytes).map(|()| config)
}

/// Refuses `payload.wire_frame_bytes`, `largest`, the longest record the
/// hub monitor's Hello says it accepts, when it is below the least link
/// revision 1 allows a Hello to state (#514; the owner's decision of
/// 2026-11-29), as the relay refuses its own.
fn receivable(largest: u32) -> Result<(), ConfigError> {
    if largest < LINK_RECORD_LEAST {
        return Err(ConfigError::Invalid(format!(
            "monitor.limits.payload.wire_frame_bytes ({largest}) must be at least \
             {LINK_RECORD_LEAST}, the least record ceiling a link allows"
        )));
    }
    Ok(())
}

/// The mandatory allocation `climon2-vt` charges a model keeping
/// `history_rows` rows at the largest session geometry: the current model,
/// and the first history chunk, which holds the recent page and is admitted
/// at the first scroll; beside them the monitor's one shared parser.
fn largest_mandatory_allocation(history_rows: u32) -> MandatoryAllocation {
    let largest = Geometry::LARGEST;
    let Mandatory {
        current_model,
        recent_page,
    } = Model::mandatory(largest, history_rows as usize);
    MandatoryAllocation {
        size: TerminalSize {
            cols: largest.cols(),
            rows: largest.rows(),
        },
        parser: Parser::BYTES as u64,
        current_model: current_model as u64,
        recent_page: recent_page as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configured(setting: &str) -> MonitorConfig {
        let text = format!("monitor.limits.{setting}");
        MonitorConfig::parse(text.as_bytes()).unwrap()
    }

    /// An event queue of `bytes`, with the smaller queues within it.
    fn queue(bytes: u32) -> String {
        format!(
            "queues.event_bytes = {bytes}\nmonitor.limits.queues.progress_bytes = 8192\n\
             monitor.limits.transfer.chunk_bytes = 4096\n\
             monitor.limits.payload.metadata_record_bytes = 4096"
        )
    }

    /// LIM-14 (Monitor): a record ceiling below the least a link's Hello
    /// may state is refused at start, naming the setting, and so is an
    /// event queue below the least first credit an Open stream may give,
    /// as a remote session's stream is credited its whole queue. Both
    /// leasts, 16,384, are accepted.
    #[test]
    fn lim_14_a_ceiling_or_event_queue_below_16384_is_refused_at_start() {
        let refused = admissible(configured("payload.wire_frame_bytes = 16383")).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "config.toml is invalid: monitor.limits.payload.wire_frame_bytes (16383) \
             must be at least 16384, the least record ceiling a link allows"
        );
        let refused = admissible(configured(&queue(16383))).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "config.toml is invalid: monitor.limits.queues.event_bytes (16383) \
             must be at least 16384, the least first credit a link allows"
        );
        assert!(admissible(configured("payload.wire_frame_bytes = 16384")).is_ok());
        assert!(admissible(configured(&queue(16384))).is_ok());
    }

    /// The limits hold the largest session's terminal model: a client
    /// budget too small for its current model, recent page and library
    /// share is refused, naming the budget, and one that holds them is
    /// accepted.
    #[test]
    fn the_client_budget_holds_the_largest_terminal_model() {
        let short = configured("memory.client_bytes = 16777216");
        let refused = admissible(short).unwrap_err().to_string();
        assert!(
            refused.ends_with("may not exceed monitor.limits.memory.client_bytes (16777216)"),
            "{refused}"
        );
        assert!(admissible(configured("memory.client_bytes = 33554432")).is_ok());
    }
}
