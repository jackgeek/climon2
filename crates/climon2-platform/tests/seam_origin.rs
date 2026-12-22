//! The contract of `origin` (#133) every platform passes: this process's
//! origin can be read, and it is the same place at every read.
use climon2_platform::origin;

/// A process never changes machine or PID namespace, so every read of its
/// origin is the same place, and names its machine or its PID namespace.
#[test]
fn issue133_this_processs_origin_is_one_place_at_every_read() {
    let first = origin::current().unwrap();
    let again = origin::current().unwrap();
    assert_eq!(first, again);
    assert!(first.is_same_place(&again));
    assert!(first.machine_id.is_some() || first.pid_namespace.is_some());
}
