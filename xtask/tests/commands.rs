use std::process::Command;

fn xtask(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .output()
        .expect("run xtask")
}

fn page(args: &[&str]) -> String {
    let output = xtask(args);
    assert!(output.status.success(), "{args:?}");
    String::from_utf8(output.stdout).expect("UTF-8 help")
}

#[test]
fn help_reports_local_and_distribution_gate_scope() {
    let help = page(&["--help"]);
    assert_eq!(page(&[]), help);
    assert_eq!(page(&["help"]), help);
    assert!(help.contains("install [--dir <directory>]"));
    assert!(help.contains("measure --archive <archive> --out <directory>"));
    assert!(help.contains("release-timing --archive <archive>"));
    assert!(help.contains("--native-only"));
    let test = page(&["help", "test"]);
    assert!(test.contains("fmt, clippy and workspace tests"));
    assert!(test.contains("including packaged acceptance"));
    assert!(
        page(&["help", "dist"]).contains("dist builds verified universal macOS release artifacts")
    );
    let mutate = page(&["help", "mutate"]);
    assert!(mutate.contains("--native-only"));
    assert!(mutate.contains("excludes shared source"));
    let install = page(&["help", "install"]);
    assert!(install.contains("install [--dir <directory>]"));
    assert!(install.contains("install builds verified production artifacts"));
    let measure = page(&["help", "measure"]);
    assert!(measure.contains("measure --archive <archive> --out <directory>"));
    assert!(measure.contains("a missed target is a failed Measure case in the report"));
    let timing = page(&["help", "release-timing"]);
    assert!(timing.contains("release-timing --archive <archive>"));
    assert!(timing.contains("run it only on a quiet machine"));
}

#[test]
fn demo_inspection_requires_an_explicit_product_and_cannot_publish() {
    let help = page(&["help", "build-web-demo"]);
    assert!(help.contains("--inspect --product-ref <ref>"));
    assert!(help.contains("does not build or publish"));
    for args in [
        vec!["build-web-demo", "--inspect"],
        vec!["build-web-demo", "--inspect", "--product-ref", ""],
        vec!["build-web-demo", "--product-ref", "HEAD"],
        vec![
            "build-web-demo",
            "--inspect",
            "--product-ref",
            "HEAD",
            "--publish",
        ],
    ] {
        let output = xtask(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn help_on_an_unknown_command_fails_with_the_overview() {
    let output = xtask(&["help", "unknown"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.starts_with("xtask: error: unknown command unknown\n\n"));
    assert!(error.contains(&page(&["--help"])));
}

#[test]
fn invalid_arguments_fail_before_running_checks() {
    for args in [
        vec!["dist", "unexpected"],
        vec!["check", "unexpected"],
        vec!["install", "unexpected"],
        vec!["install", "--dir"],
        vec!["install", "--dir", ""],
        vec!["install", "--dir", "somewhere", "unexpected"],
    ] {
        let output = xtask(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("unknown arguments"));
        assert!(error.contains("Run cargo xtask help <command> for a command's details."));
    }
}
