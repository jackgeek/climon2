//! Where the CLI rests between looks at what it waits for: a pace, never a
//! deadline. A deadline reads `climon2_platform::clock::monotonic`, which a
//! test can stand still, and what a loop waits for comes from elsewhere, so
//! no test waits on this rest's length.
use std::time::Duration;

/// How long a loop rests before it looks again.
const LOOK: Duration = Duration::from_millis(10);

/// Rests before a loop looks again at what it waits on.
pub(crate) fn rest() {
    std::thread::sleep(LOOK);
}
