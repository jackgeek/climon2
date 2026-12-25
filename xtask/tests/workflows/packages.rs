//! #1865: a slow package mirror held main's ubuntu test job for 33 minutes.
//! Workflows reach apt only through tools/apt-install.sh, in a step that has
//! a time limit and the name by which the merge loop knows to rerun it.
//!
//! #2193: a slow mirror used up that limit. A step names only commands the
//! runner image has, and the script asks the mirror for none of those.

use std::{fs, path::Path};

const NAME: &str = "Install Linux packages";
const SCRIPT: &str = "tools/apt-install.sh";
/// Such a step takes a few seconds, and about 23 when it needs the mirror.
const LONGEST_MINUTES: u32 = 10;
/// Commands that GitHub's ubuntu-24.04 image has, each in a package of its own
/// name. A step may name only these, so that it needs no mirror. Before adding
/// one, see that the image has it.
const ON_THE_IMAGE: [&str; 4] = ["clang", "shellcheck", "vim", "less"];

fn repo_file(path: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
        .replace("\r\n", "\n")
}

/// Every YAML file under `.github`: the workflows and the actions they use.
fn github_files() -> Vec<(String, String)> {
    let mut folders = vec![".github".to_owned()];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for entry in fs::read_dir(root.join(&folder)).unwrap() {
            let entry = entry.unwrap();
            let path = format!("{folder}/{}", entry.file_name().to_str().unwrap());
            if entry.file_type().unwrap().is_dir() {
                folders.push(path);
            } else if path.ends_with(".yml") || path.ends_with(".yaml") {
                let text = repo_file(&path);
                files.push((path, text));
            }
        }
    }
    files
}

/// What is wrong with how `text`, the file at `path`, installs Ubuntu packages.
fn faults(path: &str, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect();
    let mut faults = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if ["apt-get", "apt install", "apt update"]
            .iter()
            .any(|direct| line.contains(direct))
        {
            faults.push(format!("{path}: use {SCRIPT}: {}", line.trim()));
        }
        if !line.contains(SCRIPT) {
            continue;
        }
        let named = line.split(SCRIPT).nth(1).unwrap_or_default();
        for name in named.split_whitespace() {
            if !ON_THE_IMAGE.contains(&name) {
                faults.push(format!("{path}: the runner image has no command {name}"));
            }
        }
        let starts = |line: &&str| line.starts_with("      - ");
        let first = lines[..=at].iter().rposition(starts).unwrap_or(0);
        let length = lines[at + 1..].iter().position(starts);
        let step = &lines[first..length.map_or(lines.len(), |length| at + 1 + length)];
        if step[0] != format!("      - name: {NAME}") {
            faults.push(format!("{path}: the step must be named {NAME}: {step:#?}"));
        }
        // An action's own steps can have no limit, so this refuses the script there too.
        let limit = step
            .iter()
            .find_map(|line| line.strip_prefix("        timeout-minutes: "))
            .and_then(|minutes| minutes.parse::<u32>().ok());
        if !limit.is_some_and(|minutes| (1..=LONGEST_MINUTES).contains(&minutes)) {
            faults.push(format!(
                "{path}: the step needs `timeout-minutes:` of at most {LONGEST_MINUTES}: {step:#?}"
            ));
        }
    }
    faults
}

#[test]
fn every_step_that_installs_linux_packages_has_a_time_limit() {
    let files = github_files();
    let faults: Vec<String> = files
        .iter()
        .flat_map(|(path, text)| faults(path, text))
        .collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    assert!(
        files.iter().any(|(_, text)| text.contains(SCRIPT)),
        "no workflow calls {SCRIPT}"
    );
}

#[test]
fn a_step_without_the_limit_the_name_or_the_script_is_refused() {
    let limited = format!(
        "    steps:\n      - name: {NAME}\n        timeout-minutes: 5\n        run: bash {SCRIPT} vim\n      - name: Next\n        run: true\n"
    );
    assert_eq!(faults("w", &limited), [""; 0]);
    for (from, to, fault) in [
        ("        timeout-minutes: 5\n", "", "timeout-minutes"),
        ("minutes: 5", "minutes: 60", "timeout-minutes"),
        (NAME, "Install vim", "must be named"),
        ("sh vim", "sh vim libclang-dev", "no command libclang-dev"),
        (
            "bash tools/apt-install.sh vim",
            "sudo apt-get install -y vim",
            "use tools/apt-install.sh",
        ),
    ] {
        let text = limited.replacen(from, to, 1);
        // The next step's limit is not this one's.
        let text = format!("{text}        timeout-minutes: 5\n");
        let found = faults("w", &text);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].contains(fault), "{found:#?}");
    }
}

/// The script gives apt's own network limits; the merge loop's rerun rule
/// names the step (tools/agents/tests/ci-failure-test.sh tests the rerun).
#[test]
fn apt_has_network_limits_and_the_merge_loop_knows_the_steps_name() {
    let script = repo_file(SCRIPT);
    for option in ["Acquire::Retries=", "Acquire::http::Timeout="] {
        assert!(script.contains(option), "{option}");
    }
    let calls: Vec<&str> = script
        .lines()
        .filter(|line| line.starts_with("sudo apt-get "))
        .collect();
    assert_eq!(calls.len(), 2, "{script}");
    for call in calls {
        assert!(call.contains("\"${options[@]}\""), "{call}");
    }
    let rerun = format!("The action '{NAME}' has timed out after");
    assert!(repo_file("tools/agents/ci-failure.sh").contains(&rerun));
}

/// Runs the script for `names` on a machine that has only the command
/// `present`. Returns what it printed and the commands it gave `sudo`.
#[cfg(unix)]
fn install(names: &[&str]) -> (String, String) {
    use std::{env, os::unix::fs::PermissionsExt, process::Command};

    let fake = tempfile::tempdir().unwrap();
    let asked = fake.path().join("asked");
    for (name, body) in [
        ("present", "echo present 1.2"),
        ("sudo", "echo \"$*\" >> \"$ASKED\""),
    ] {
        let file = fake.path().join(name);
        fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", fake.path().display(), env::var("PATH").unwrap());
    let output = Command::new("bash")
        .arg(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(SCRIPT),
        )
        .args(names)
        .env("PATH", path)
        .env("ASKED", &asked)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    (
        String::from_utf8(output.stdout).unwrap(),
        fs::read_to_string(asked).unwrap_or_default(),
    )
}

#[cfg(unix)]
#[test]
fn a_command_the_image_has_is_named_with_its_version_and_needs_no_mirror() {
    let (printed, asked) = install(&["present"]);
    assert_eq!(asked, "");
    assert!(printed.contains("/present"), "{printed}");
    assert!(printed.contains("present 1.2"), "{printed}");
}

#[cfg(unix)]
#[test]
fn only_a_command_the_image_lacks_comes_from_the_mirror() {
    let (_, asked) = install(&["present", "climon2-absent"]);
    let calls: Vec<&str> = asked.lines().collect();
    assert_eq!(calls.len(), 2, "{asked}");
    assert!(calls[0].ends_with(" update -qq"), "{asked}");
    assert!(calls[1].ends_with(" install -y climon2-absent"), "{asked}");
}
