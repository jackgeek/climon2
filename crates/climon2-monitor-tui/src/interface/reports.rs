//! What the interface hands its host of the attention state and its
//! title (#1504), and when (#1905): only once the host has taken
//! everything handed to it before, as it is handed frames.
use super::*;

impl Interface {
    /// Hands the host the newest attention state and its title, where they
    /// differ from what it was last handed. Called only once the host has
    /// taken everything handed to it before, and once more as the monitor
    /// ends ([`Interface::owed`]), so what waits of them never grows with the
    /// changes (#1905).
    pub(super) fn report(&mut self) {
        let state = self.reports.hand_on();
        self.output.queue(&state);
    }

    /// What the host has yet to take as the monitor ends, with the newest
    /// state it was not handed last: the release writes it all, so the host
    /// hears that state before the root clear.
    pub(super) fn owed(&mut self) -> Output {
        self.report();
        std::mem::take(&mut self.output)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Stopping, started};
    use super::{Interface, attention, library, title};

    /// A host that takes nothing: every write to it would block.
    struct Stopped;

    impl std::io::Write for Stopped {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::WouldBlock.into())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// NOT-04 (Monitor supplement, #1905): while the host takes nothing,
    /// any number of changes of the attention state and its count leaves
    /// waiting only what waited before them. Once the host has taken that,
    /// it is handed the last state alone, before the frame, and nothing
    /// when the state is what it last heard. As the monitor ends, a state
    /// the host has yet to be handed follows what waits.
    #[test]
    fn not_04_a_stopped_host_is_owed_only_the_newest_attention_state() {
        use library::Event::{Attention, AttentionCount};
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().canonicalize().unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let none = [attention::WORKING, &title::set(0)].concat();
        let changes = |interface: &mut Interface, last: usize| {
            for count in 1..=1000 {
                interface.deliver(vec![Attention(true), AttentionCount(count)]);
                interface.deliver(vec![Attention(false), AttentionCount(0)]);
                interface.output.write(&mut Stopped).unwrap();
                assert!(!interface.hand_on().unwrap());
            }
            interface.deliver(vec![Attention(last > 0), AttentionCount(last)]);
        };
        changes(interface, 7);
        assert_eq!(interface.output.pending(), none);
        // The host takes everything.
        interface.output.write(&mut Vec::new()).unwrap();
        assert!(interface.hand_on().unwrap());
        let seven = [attention::BLOCKED, &title::set(7)].concat();
        let handed = interface.output.pending().to_vec();
        assert_eq!(handed[..seven.len()], seven);
        assert!(handed.len() > seven.len(), "the first frame follows");
        // Back to the state it last heard: nothing more is owed.
        changes(interface, 7);
        assert_eq!(interface.output.pending(), handed);
        interface.output.write(&mut Vec::new()).unwrap();
        assert!(!interface.hand_on().unwrap());
        // A change the host was not handed before the monitor ends.
        interface.output.queue(b"waiting");
        changes(interface, 2);
        assert_eq!(interface.output.pending(), b"waiting");
        let two = [b"waiting", &title::set(2)[..]].concat();
        assert_eq!(interface.owed().pending(), two);
    }
}
