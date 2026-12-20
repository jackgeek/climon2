//! Give-up code for a hosted program's exit: like `crate::give_up`, the
//! limit is minutes long and only ends a hung test, so a program that is
//! merely slow on a loaded machine is waited for (#1729).

use std::time::Duration;

/// How long a hosted program may take to exit before its test is given up
/// as hung: the same five minutes as every other give-up.
const LIMIT: Duration = Duration::from_secs(300);

impl super::Terminal {
    /// The hosted program's exit code, once it has exited and closed its
    /// terminal.
    ///
    /// # Panics
    ///
    /// When the program has not exited after five minutes, or its terminal
    /// fails.
    pub fn exit_code(&mut self) -> i32 {
        self.wait_exit(LIMIT)
            .expect("the terminal's program exited")
    }
}
