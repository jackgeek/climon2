//! The large sessions drawer as a host shows it (#858): the parsing is
//! `climon2-test-term`'s, shared with `climon2-measure` (#946); the waits,
//! which give up after [`super::TIMEOUT`], are the suites' own.
use climon2_test_term::Terminal;
#[allow(unused_imports)]
pub use climon2_test_term::drawer::{any, highlighted, large, open};

/// Waits until `terminal` shows the large drawer drawn whole.
pub fn wait_open(terminal: &mut Terminal) {
    let open = |screen: &str| large(screen).is_some();
    if terminal.wait_for_screen(super::TIMEOUT, open).is_err() {
        panic!("no large drawer:\n{}", terminal.screen());
    }
}

/// Waits until `terminal` shows no large drawer.
pub fn wait_closed(terminal: &mut Terminal) {
    let closed = |screen: &str| !any(screen);
    if terminal.wait_for_screen(super::TIMEOUT, closed).is_err() {
        panic!("the large drawer stayed:\n{}", terminal.screen());
    }
}
