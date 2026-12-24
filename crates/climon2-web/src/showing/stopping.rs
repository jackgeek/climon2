//! The web monitor stops (#1414; resolution #238, items 4 and 7). The loop
//! says so here before it closes its web views, and the library's thread
//! finds it at its next turn. From that moment a web view is neither gone
//! nor away for the library's thread, whatever becomes of its line: no
//! session passes to another web view and none is yielded because the web
//! monitor closed its web views itself. What a web view asked before is
//! still there to be read, and its sessions are left by the monitor's own
//! rules.
use super::Exchange;

impl Exchange {
    /// The web monitor stops. Saying so again changes nothing.
    pub(crate) fn stops(&self) {
        self.slots().stopping = true;
    }

    /// Whether the web monitor stops.
    pub(crate) fn stopping(&self) -> bool {
        self.slots().stopping
    }
}

#[cfg(test)]
mod tests {
    // Each expectation is written from resolution #238, item 7: a stop
    // leaves the sessions by the monitor's rules, and has none of its own.
    use super::super::{Ask, Drew, tests::VIEWED};
    use super::*;

    /// Once the web monitor stops, a web view whose line goes and one
    /// whose connection was lost are named as any other, with what they
    /// asked before, once.
    #[test]
    fn wlife_02_no_web_view_goes_or_is_away_once_the_web_monitor_stops() {
        let exchange = Exchange::default();
        let [closed, lost] = [(); 2].map(|()| exchange.line(VIEWED));
        exchange.asked();
        let drew = Ask::Drew(Drew::Whole(1));
        closed.ask(drew.clone());
        lost.lingers();
        assert!(!exchange.stopping());
        exchange.stops();
        exchange.stops();
        assert!(exchange.clone().stopping(), "every clone says it");
        drop(closed);
        let named = || {
            let asked = exchange.asked().into_iter();
            asked
                .map(|asked| (asked.asks, asked.gone, asked.away))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            named(),
            [(vec![drew], false, false), (vec![], false, false)]
        );
    }
}
