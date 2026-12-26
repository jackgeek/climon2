//! What the monitor's consumer reserves for buffers of its own (#1384;
//! resolution #1134, items 3 to 5): a web monitor reserves here all that
//! its web views may ever hold. It is one number, in the same account as
//! everything else that `memory.total_bytes` bounds, so it is taken from
//! what sessions may have: their clients, their history and the snapshots
//! of them.
//!
//! When more is asked for than is free, history yields first, by the
//! pressure order that it always yields in ([`crate::pressure`]), and only
//! as much as is needed. A session that is connected yields nothing.
use super::{Monitor, within};

/// By how many bytes `memory.total_bytes` is too small for what a consumer
/// asked for, with all the history given up that may be.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Short(pub usize);

impl Monitor {
    /// The consumer's own buffers may take `bytes` of `memory.total_bytes`
    /// from now on, in place of what it reserved before. Fewer than before
    /// are always granted. When more do not fit, what it had stays.
    pub fn reserve(&mut self, bytes: usize) -> Result<(), Short> {
        let more = bytes.saturating_sub(within(self.supervisor.consumers()));
        if more > 0 {
            self.relieve_beside(more);
            self.fits(more)?;
        }
        self.supervisor.reserve(bytes as u64);
        Ok(())
    }

    /// Whether `more` bytes fit beside everything the monitor tracks.
    fn fits(&self, more: usize) -> Result<(), Short> {
        let needed = self.tracked().saturating_add(more);
        match needed.saturating_sub(within(self.memory.total_bytes)) {
            0 => Ok(()),
            short => Err(Short(short)),
        }
    }
}

#[cfg(test)]
mod tests {
    // WLIM-02 of the web monitor acceptance documents, at Contract. Each
    // expectation is written from that row, from resolution #1134 (items 4
    // and 5) and from the operational limits' "Memory, history and
    // admission".
    use super::super::{choosing::tests::*, showing::tests::*, *};
    use super::Short;

    /// Two sessions that printed 2,500 rows each, three chunks of history:
    /// Alpha's connection was lost, and Beta is connected. The supervisor's
    /// thread is over, so that what it reserves changes no more.
    fn printed() -> (Two, [SessionAt; 2]) {
        let mut two = two(Returning::Retake);
        let ids = two.showing();
        let rows: String = (1..=2500).map(|row| format!("row{row}\r\n")).collect();
        for (at, period) in ids.iter().zip([5, 10]) {
            two.controls(at, period, &rows);
        }
        two.monitor
            .report(&ids[0], ClientEvent::Ended, AT, &two.views);
        two.monitor.supervisor.stop();
        (two, ids)
    }

    fn history(two: &Two, ids: &[SessionAt; 2]) -> [usize; 2] {
        ids.clone()
            .map(|at| two.monitor.terminals[&at].history_bytes())
    }

    /// Between two steps, before anything yields, no session's restoration
    /// holds more history than `memory.history_bytes_per_session` (#2485):
    /// 9,000 rows arrive for each, and at the default 16 MiB, 200 columns
    /// keep three chunks of them.
    #[test]
    fn a_restoration_is_staged_within_the_history_of_its_session() {
        use crate::terminal::Presentation;
        let mut two = two(Returning::Retake);
        let ids = two.showing();
        let budget = two.monitor.memory.history_bytes_per_session as usize;
        let rows: String = (1..=9000).map(|row| format!("row{row}\r\n")).collect();
        let geometry = climon2_vt::Geometry::for_host(200, 60).unwrap();
        for (at, period) in ids.iter().zip([5, 10]) {
            let held = authority(period);
            for presentation in [
                Presentation::Granted(held, geometry),
                Presentation::Begin(held, geometry),
                Presentation::Display(rows.as_bytes().to_vec()),
            ] {
                two.hears(at, presentation);
            }
            let terminal = &two.monitor.terminals[at];
            let blank = climon2_vt::Model::mandatory(geometry, 1).current_model;
            // The staged model beside the blank one it is to replace.
            let staged = terminal.history_bytes() - blank;
            assert!(staged <= budget, "{staged} > {budget}");
            assert!(staged > budget / 2, "{staged}");
        }
    }

    /// What fits is granted to the byte, and yields nothing. It counts in
    /// what the monitor tracks until less is reserved, and what is reserved
    /// takes the place of what was.
    #[test]
    fn wlim_02_what_is_free_is_reserved_to_the_byte() {
        let (mut two, ids) = printed();
        let full = history(&two, &ids);
        let tracked = two.monitor.tracked();
        two.monitor.memory.total_bytes = (tracked + 1000) as u64;
        for bytes in [400, 1000, 1000, 10, 1000] {
            assert_eq!(two.monitor.reserve(bytes), Ok(()));
            assert_eq!(two.monitor.tracked(), tracked + bytes);
        }
        two.monitor.relieve();
        assert_eq!(history(&two, &ids), full);
    }

    /// One byte more than is free has the lost session give up its oldest
    /// history, no more than one chunk of it, and the connected one
    /// nothing.
    #[test]
    fn wlim_02_history_yields_what_is_needed_and_no_more() {
        let (mut two, ids) = printed();
        let [lost, connected] = history(&two, &ids);
        two.monitor.memory.total_bytes = (two.monitor.tracked() + 1000) as u64;
        assert_eq!(two.monitor.reserve(1001), Ok(()));
        let [less, same] = history(&two, &ids);
        assert!(less < lost, "{less} {lost}");
        assert_eq!(same, connected);
        assert_eq!(two.monitor.reserve(1001 + lost - less - 1), Ok(()));
        assert_eq!(history(&two, &ids), [less, same], "one chunk was enough");
    }

    /// Once no history is left to give up, more is refused, saying how much
    /// is missing. What was reserved before stays, and no more than that.
    #[test]
    fn wlim_02_past_what_history_gives_a_reservation_is_refused() {
        let (mut two, ids) = printed();
        two.monitor.memory.total_bytes = (two.monitor.tracked() + 1000) as u64;
        assert_eq!(two.monitor.reserve(600), Ok(()));
        let Err(Short(short)) = two.monitor.reserve(1 << 30) else {
            panic!("more than there is was reserved");
        };
        let [least, _] = history(&two, &ids);
        assert!(least > 0, "the newest page stays");
        assert_eq!(two.monitor.supervisor.consumers(), 600);
        let most = (1 << 30) - short;
        assert_eq!(two.monitor.reserve(most + 1), Err(Short(1)));
        assert_eq!(two.monitor.reserve(most), Ok(()));
        assert_eq!(two.monitor.reserve(most + 1), Err(Short(1)));
        // Fewer are granted however little there is.
        two.monitor.memory.total_bytes = 0;
        assert_eq!(two.monitor.reserve(most - 1), Ok(()));
        assert_eq!(two.monitor.supervisor.consumers(), (most - 1) as u64);
    }
}
