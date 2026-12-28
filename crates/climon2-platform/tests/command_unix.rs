//! On Unix the exec finds the command, so nothing is refused but a NUL,
//! which no exec can pass: each string it is given ends at its first.
#![cfg(unix)]
use climon2_platform::command::{self, Refusal};
use std::{ffi::OsString, path::Path};

#[test]
fn a_command_that_no_folder_holds_is_left_to_the_exec() {
    let missing = OsString::from("climon2-no-such-command");
    let cwd = Path::new("/");
    assert!(command::launch(&missing, &[], cwd).is_ok());
    assert!(command::representable(
        &missing,
        &[OsString::from("a\nb")],
        cwd
    ));
}

#[test]
fn a_nul_in_the_command_or_an_argument_is_unrepresentable() {
    let cwd = Path::new("/");
    let plain = OsString::from("sh");
    let nul = OsString::from("a\0b");
    for (command, arguments) in [
        (&nul, vec![]),
        (&plain, vec![OsString::from("fine"), nul.clone()]),
    ] {
        let refused = command::launch(command, &arguments, cwd).err();
        assert_eq!(refused, Some(Refusal::Unrepresentable));
        assert!(!command::representable(command, &arguments, cwd));
    }
}
