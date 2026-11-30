//! LLIM-07 (docs/for-humans/behaviour/monitor-link/acceptance.md; resolution
//! #412, items 2, 5, 6 and 11): what a relay flood shows of the relay. The
//! relay stays within `relay.limits`, and the hub monitor's measured totals
//! count remote sessions as local ones. No latency or throughput target is
//! set, so these are a relay flood's only findings. Everything here is pure.

use crate::{evaluate::Finding, sample::Usage};
use climon2_core::config::RelayLimits;

/// What a relay's general log says of its session streams over a run.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Streams {
    pub opened: usize,
    /// Left deliberately once their events had waited for credit for three
    /// quarters of `deadlines.delivery_stall_ms`.
    pub fell_behind: usize,
    pub ended: usize,
}

impl Streams {
    /// The streams `log`, a relay's general log, says were opened, fell
    /// behind and ended.
    pub fn of(log: &str) -> Self {
        let count = |message: &str| log.matches(&format!("{message} session=")).count();
        Self {
            opened: count("session stream opened"),
            fell_behind: count("session stream fell behind"),
            ended: count("session stream ended"),
        }
    }
}

/// The relay's side of one relay flood.
#[derive(Clone, Debug, PartialEq)]
pub struct Relayed {
    /// The relay's process tree over the window.
    pub usage: Usage,
    /// Its `relay.limits.memory.total_bytes`.
    pub total_bytes: u64,
    /// The bytes a second the link carried from the relay to the hub
    /// monitor: how slowly the hub monitor read.
    pub link_rate: u32,
    /// The bytes the link carried from the relay to the hub monitor.
    pub link_bytes: u64,
    /// Remote sessions offered.
    pub offered: u32,
    /// Remote sessions with a client once the hub monitor was ready.
    pub admitted: u32,
    pub streams: Streams,
}

impl Relayed {
    /// The relay's resident memory above its memory total, and a flood
    /// in which no remote session was measured at all.
    pub fn findings(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        if self.usage.resident_max > self.total_bytes {
            findings.push(Finding::RelayMemory {
                resident_max: self.usage.resident_max,
                total_bytes: self.total_bytes,
            });
        }
        if self.admitted == 0 {
            findings.push(Finding::NoRemote {
                offered: self.offered,
            });
        }
        findings
    }
}

/// `memory.total_bytes` of `limits`, as `relay.limits` spells it.
pub fn total_bytes(limits: &RelayLimits) -> u64 {
    let limits = serde_json::to_value(limits).unwrap_or_default();
    limits["memory"]["total_bytes"].as_u64().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each stream message counts once per stream, by its session field;
    /// another message that starts alike does not count.
    #[test]
    fn the_relay_log_counts_streams_opened_fallen_behind_and_ended() {
        let log = "\
2026-11-29 INFO session stream opened session=a stream=1
2026-11-29 INFO session stream opened session=b stream=3
2026-11-29 WARN session stream fell behind session=a stream=1
2026-11-29 INFO session stream ended session=a stream=1
2026-11-29 WARN session stream record not sent stream=3
2026-11-29 INFO session stream opened session=a stream=5
";
        assert_eq!(
            Streams::of(log),
            Streams {
                opened: 3,
                fell_behind: 1,
                ended: 1
            }
        );
        assert_eq!(Streams::of(""), Streams::default());
    }

    fn relayed(resident_max: u64, admitted: u32) -> Relayed {
        Relayed {
            usage: Usage {
                resident_max,
                ..Usage::default()
            },
            total_bytes: 1000,
            link_rate: 262_144,
            link_bytes: 0,
            offered: 5,
            admitted,
            streams: Streams::default(),
        }
    }

    /// LLIM-07: resident memory up to the memory total is within it, a byte
    /// more is not; a flood with no remote session measured is a finding.
    #[test]
    fn the_relay_is_held_to_its_memory_total_and_remote_sessions_are_measured() {
        assert_eq!(relayed(1000, 1).findings(), []);
        assert_eq!(
            relayed(1001, 5).findings(),
            [Finding::RelayMemory {
                resident_max: 1001,
                total_bytes: 1000
            }]
        );
        assert_eq!(relayed(0, 0).findings(), [Finding::NoRemote { offered: 5 }]);
        assert_eq!(
            Finding::RelayMemory {
                resident_max: 1001,
                total_bytes: 1000
            }
            .to_string(),
            "the relay's resident memory reached 1001 bytes, above its \
             relay.limits.memory.total_bytes of 1000"
        );
        assert_eq!(
            Finding::NoRemote { offered: 5 }.to_string(),
            "none of the 5 remote sessions had a client once the hub monitor was ready"
        );
    }

    /// The default memory total is 256 MiB (#412, item 6); a configured
    /// one is read as configured.
    #[test]
    fn the_memory_total_is_read_from_the_relay_limits() {
        assert_eq!(total_bytes(&RelayLimits::default()), 268_435_456);
        let configured: RelayLimits =
            serde_json::from_str(r#"{"memory": {"total_bytes": 536870912}}"#).unwrap();
        assert_eq!(total_bytes(&configured), 536_870_912);
    }
}
