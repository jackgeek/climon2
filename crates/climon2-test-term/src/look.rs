//! What the monitor draws, found in a host's screen text (#1920). The
//! readers live in `climon2-test-net`, which the monitor's terminal
//! interface can depend on too, so its unit tests hold them to the frames it
//! draws; this name stays for the harness's users.

pub use climon2_test_net::look::*;
