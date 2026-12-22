//! The `command` seam's contract on every platform: a program named by its
//! full path, with plain arguments, launches and is representable.
use climon2_platform::command;
use std::ffi::OsString;

#[test]
fn a_program_named_by_its_path_with_plain_arguments_launches() {
    let program = std::env::current_exe().unwrap();
    let cwd = std::env::temp_dir();
    let arguments = ["--list", "with space", ""].map(OsString::from);
    assert!(command::launch(program.as_os_str(), &arguments, &cwd).is_ok());
    assert!(command::representable(
        program.as_os_str(),
        &arguments,
        &cwd
    ));
}
