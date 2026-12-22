//! #133 / ADR 0014 on Windows: a claim's owner record is a file only its
//! user can reach, by the private descriptor (ADR 0003, "Private files and
//! folders"). `seam_owner.rs` holds what every platform promises.
#![cfg(windows)]

#[path = "support/key_files.rs"]
mod key_files;

use climon2_core::{metadata::SessionOrigin, owner::OWNER_FILE};
use climon2_platform::owner::check_as;

#[test]
fn issue133_the_first_check_writes_an_owner_only_record() {
    let home = tempfile::tempdir().unwrap();
    let here = SessionOrigin {
        machine_id: Some("aaaa".parse().unwrap()),
        pid_namespace: Some(1),
    };
    check_as(home.path(), Ok(here)).unwrap();
    key_files::assert_owner_only_file(&home.path().join(OWNER_FILE));
}
