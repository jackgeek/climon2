//! An address nothing answers at (#1178). It lives in `climon2-test-net`,
//! which the monitor's own tests can depend on too (#1180); this name
//! stays for the harness's users.

pub use climon2_test_net::Refusing;
