//! The timing of a real host the harness models, not of a test: the one
//! file of test code that may pause in real time, named in
//! `xtask/tests/test_timing.rs`. A pause here stands for what the host
//! itself does; no test waits on it for an effect, and none can fail for
//! it being slow.

use std::{thread, time::Duration};

/// How long VS Code's integrated terminal waits, as it closes a tab, before
/// it closes the pseudoconsole and ends the shell.
const VS_CODE_CLOSE_WAIT: Duration = Duration::from_millis(250);

/// VS Code's wait as it closes a tab.
pub(super) fn vs_code_close_wait() {
    thread::sleep(VS_CODE_CLOSE_WAIT);
}
