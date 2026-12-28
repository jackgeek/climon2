//! #133 / ADR 0014 on Unix: a claim's owner record is a file only its user
//! can read and write, by its mode. `seam_owner.rs` holds what every
//! platform promises.
#![cfg(unix)]

use climon2_core::{metadata::SessionOrigin, owner::OWNER_FILE};
use climon2_platform::owner::check_as;
use std::{fs, os::unix::fs::PermissionsExt};

#[test]
fn issue133_the_first_check_writes_an_owner_only_record() {
    let home = tempfile::tempdir().unwrap();
    let here = SessionOrigin {
        machine_id: Some("aaaa".parse().unwrap()),
        pid_namespace: Some(1),
    };
    check_as(home.path(), Ok(here)).unwrap();
    let mode = fs::metadata(home.path().join(OWNER_FILE))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}
