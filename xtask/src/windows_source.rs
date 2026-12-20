//! Which changes must run the Windows jobs whatever `CLIMON2_WINDOWS_TESTS`
//! says (docs/for-humans/windows/quality.md). Where platform code may live is
//! `xtask/tests/platform_files.rs`'s to check.
use crate::quality::{self, native_source_os};
use std::{io, path::Path, process::Command};

/// Paths outside the registered Windows files whose changes run the Windows
/// jobs regardless of the switch: the harness's Windows host and its tests,
/// the installer's Windows tests, the relay's packaged tests, the link peers the
/// Windows link suites drive (#549, #550), the Windows dist and
/// download script whose zip the Archive job tests, the pinned downloads, the
/// workflows and xtask's quality code, including what the Windows gate builds xtask from and its
/// probes' fixtures.
const WINDOWS_TRIGGERS: &[&str] = &[
    ".github/",
    "crates/climon2-cli/tests/attach_deadline_windows.rs",
    "crates/climon2-cli/tests/exec_windows.rs",
    "crates/climon2-cli/tests/monitor_windows.rs",
    "crates/climon2-cli/tests/monitor_links_windows.rs",
    "crates/climon2-cli/tests/packaged_windows.rs",
    "crates/climon2-cli/tests/relay_windows.rs",
    // The Pair layer's Windows suites (#550), and its content fixtures (#552).
    "crates/climon2-cli/tests/authority_windows.rs",
    "crates/climon2-cli/tests/capture_content_windows.rs",
    "crates/climon2-cli/tests/commands_windows.rs",
    "crates/climon2-cli/tests/content_windows.rs",
    "crates/climon2-cli/tests/dialog_windows.rs",
    "crates/climon2-cli/tests/forget_windows.rs",
    "crates/climon2-cli/tests/gaps_windows.rs",
    "crates/climon2-cli/tests/hostile_windows.rs",
    "crates/climon2-cli/tests/limits_windows.rs",
    "crates/climon2-cli/tests/loss_windows.rs",
    "crates/climon2-cli/tests/pair_windows.rs",
    "crates/climon2-cli/tests/records_windows.rs",
    "crates/climon2-cli/tests/remote_windows.rs",
    "crates/climon2-cli/tests/revisions_windows.rs",
    "crates/climon2-cli/tests/security_windows.rs",
    "crates/climon2-cli/tests/streams_windows.rs",
    "crates/climon2-cli/tests/upgrade_windows.rs",
    "crates/climon2-cli/tests/support/",
    "crates/climon2-install/tests/archive_windows.rs",
    "crates/climon2-install/tests/windows.rs",
    "crates/climon2-link-peers/",
    "crates/climon2-relay/tests/",
    "crates/climon2-cli/tests/host_models_windows.rs",
    "crates/climon2-cli/tests/sessions_windows.rs",
    "crates/climon2-cli/tests/fullscreen_windows.rs",
    "crates/climon2-cli/tests/shells_windows.rs",
    "crates/climon2-test-term/src/windows",
    "crates/climon2-test-term/tests/windows_host.rs",
    "install.ps1",
    "pins/",
    "tools/",
    "xtask/Cargo.toml",
    "xtask/src/coverage.rs",
    "xtask/src/main.rs",
    "xtask/src/mutation_plan.rs",
    "xtask/src/native-sources.txt",
    "xtask/src/quality.rs",
    "xtask/src/windows_dist.rs",
    "xtask/src/windows_source.rs",
    "xtask/tests/fixtures/mutation-isolation/",
    "xtask/tests/fixtures/mutation-sentinel/",
];

fn is_registered_windows(path: &Path) -> bool {
    native_source_os(path) == Some("windows")
}

/// Whether a change to `path`, relative to the workspace root, must run the
/// Windows Test and Quality jobs whatever `CLIMON2_WINDOWS_TESTS` says.
pub(crate) fn triggers_windows_jobs(path: &str) -> bool {
    is_registered_windows(Path::new(path))
        || WINDOWS_TRIGGERS
            .iter()
            .any(|trigger| path.starts_with(trigger))
}

/// `windows-changed <base>`: prints `true` when the changes since the merge
/// base of `base` and `HEAD` include one that runs the Windows jobs, else
/// `false`.
pub(crate) fn changed(root: &Path, base: &str) -> io::Result<()> {
    let diff = quality::output(Command::new("git").current_dir(root).args([
        "diff",
        "--name-only",
        &format!("{base}...HEAD"),
    ]))?;
    let names = String::from_utf8(diff.stdout).map_err(io::Error::other)?;
    println!("{}", names.lines().any(triggers_windows_jobs));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_files_workflows_and_quality_code_trigger_the_windows_jobs() {
        for path in [
            "crates/climon2-platform/src/home/windows.rs",
            "crates/climon2-test-term/src/windows.rs",
            "crates/climon2-test-term/src/windows/host.rs",
            "crates/climon2-test-term/tests/windows_host.rs",
            "crates/climon2-cli/tests/attach_deadline_windows.rs",
            "crates/climon2-cli/tests/exec_windows.rs",
            "crates/climon2-cli/tests/monitor_windows.rs",
            "crates/climon2-cli/tests/packaged_windows.rs",
            "crates/climon2-cli/tests/relay_windows.rs",
            "crates/climon2-cli/tests/authority_windows.rs",
            "crates/climon2-cli/tests/commands_windows.rs",
            "crates/climon2-cli/tests/dialog_windows.rs",
            "crates/climon2-cli/tests/forget_windows.rs",
            "crates/climon2-cli/tests/hostile_windows.rs",
            "crates/climon2-cli/tests/limits_windows.rs",
            "crates/climon2-cli/tests/pair_windows.rs",
            "crates/climon2-cli/tests/records_windows.rs",
            "crates/climon2-cli/tests/remote_windows.rs",
            "crates/climon2-cli/tests/security_windows.rs",
            "crates/climon2-cli/tests/streams_windows.rs",
            "crates/climon2-cli/tests/support/mod.rs",
            "crates/climon2-link-peers/src/stand_in.rs",
            "crates/climon2-install/src/windows.rs",
            "crates/climon2-install/src/user_path/windows.rs",
            "crates/climon2-install/tests/windows.rs",
            "crates/climon2-install/tests/archive_windows.rs",
            "crates/climon2-relay/src/windows.rs",
            "crates/climon2-relay/tests/relay.rs",
            "crates/climon2-cli/tests/host_models_windows.rs",
            "crates/climon2-cli/tests/sessions_windows.rs",
            "crates/climon2-cli/tests/fullscreen_windows.rs",
            "crates/climon2-cli/tests/shells_windows.rs",
            "pins/vim.txt",
            "pins/edit.txt",
            "install.ps1",
            "xtask/src/windows_dist.rs",
            "pins/conpty.txt",
            ".github/workflows/check.yml",
            ".github/actions/controlled-bash/action.yml",
            "tools/test-mutation.py",
            "xtask/src/quality.rs",
            "xtask/src/coverage.rs",
            "xtask/src/mutation_plan.rs",
            "xtask/src/windows_source.rs",
            "xtask/src/main.rs",
            "xtask/Cargo.toml",
            "xtask/tests/fixtures/mutation-sentinel/src/lib.rs",
            "xtask/tests/fixtures/mutation-isolation/cli/src/main.rs",
        ] {
            assert!(triggers_windows_jobs(path), "{path}");
        }
        for path in [
            "crates/climon2-platform/src/home.rs",
            "crates/climon2-other/src/windows.rs",
            "crates/climon2-test-term/src/terminal.rs",
            "crates/climon2-test-term/tests/received.rs",
            "crates/climon2-platform/src/runtime/linux.rs",
            "crates/climon2-install/src/unix.rs",
            "crates/climon2-install/tests/install.rs",
            "install.sh",
            "xtask/src/dist.rs",
            "README.md",
            "x.github/workflows/check.yml",
        ] {
            assert!(!triggers_windows_jobs(path), "{path}");
        }
    }
}
