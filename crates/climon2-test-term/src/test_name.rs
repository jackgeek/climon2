//! The name of the running test, as `--exact` needs it to pick the test out
//! again (#811).

/// The full path of the test running on this thread, from the test
/// binary's root (`module::test`): libtest names each test's thread with
/// it. A test can then never give a name `--exact` would match nothing
/// with, as a bare name in a module does ('running 0 tests').
///
/// Panics on a thread libtest did not name for a test, such as a thread the
/// test started or a binary's `main` thread.
pub fn current_test_name() -> String {
    let thread = std::thread::current();
    match thread.name() {
        Some(name) if name != "main" => name.to_owned(),
        other => panic!("thread {other:?} is not a test's thread, so it names no test"),
    }
}

#[cfg(test)]
mod tests {
    use super::current_test_name;
    use std::process::Command;

    #[test]
    fn the_name_is_the_tests_full_path_in_its_binary() {
        assert_eq!(
            current_test_name(),
            "test_name::tests::the_name_is_the_tests_full_path_in_its_binary"
        );
    }

    #[test]
    fn an_exact_run_of_the_name_picks_out_this_test_alone() {
        let listed = Command::new(std::env::current_exe().unwrap())
            .args(["--list", "--exact", &current_test_name()])
            .output()
            .unwrap();
        let listed = String::from_utf8(listed.stdout).unwrap();
        assert!(listed.contains("\n1 test, "), "{listed}");
    }

    #[test]
    fn a_thread_libtest_did_not_name_for_a_test_has_no_test_name() {
        let main = std::thread::Builder::new()
            .name("main".into())
            .spawn(|| std::panic::catch_unwind(current_test_name).unwrap_err())
            .unwrap()
            .join()
            .unwrap();
        let unnamed =
            std::thread::spawn(|| std::panic::catch_unwind(current_test_name).unwrap_err())
                .join()
                .unwrap();
        for (panic, thread) in [(main, "Some(\"main\")"), (unnamed, "None")] {
            let message = panic.downcast_ref::<String>().unwrap();
            assert!(message.contains(thread), "{message}");
            assert!(message.contains("not a test's thread"), "{message}");
        }
    }
}
