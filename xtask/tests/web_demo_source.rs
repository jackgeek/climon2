use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};
use tempfile::TempDir;
use xtask::web_demo::SelectedSource;

const PAGE: &str = "crates/climon2-web/page";

struct Repository {
    _temporary: TempDir,
    root: PathBuf,
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .expect("run fixture git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn write(root: &Path, path: &str, bytes: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

impl Repository {
    fn new() -> Self {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("climon2");
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-b", "main"]);
        git(&root, &["config", "user.name", "Demo fixture"]);
        git(&root, &["config", "user.email", "demo@example.invalid"]);
        git(&root, &["config", "commit.gpgsign", "false"]);
        for path in [
            "build.ts",
            "src/index.html",
            "src/main.ts",
            "src/web-view.ts",
            "src/connection.ts",
            "src/requests.ts",
        ] {
            write(
                &root,
                &format!("{PAGE}/{path}"),
                "original product source\n",
            );
        }
        write(
            &root,
            &format!("{PAGE}/package.json"),
            r#"{"dependencies":{"@xterm/xterm":"6.0.0"}}"#,
        );
        write(&root, &format!("{PAGE}/bun.lock"), "original lock\n");
        for path in [
            "bun.txt",
            "xterm.txt",
            "jetbrains-mono.txt",
            "page-tests.txt",
        ] {
            write(&root, &format!("pins/{path}"), format!("original {path}\n"));
        }
        git(&root, &["add", "."]);
        git(&root, &["commit", "-m", "Initial product"]);
        git(&root, &["branch", "product"]);
        Self {
            _temporary: temporary,
            root,
        }
    }

    fn worktrees(&self) -> PathBuf {
        self.root.parent().unwrap().join("climon2.worktrees")
    }
}

#[test]
fn tagged_product_is_distinct_from_the_tooling_checkout() {
    let repo = Repository::new();
    let original = git(&repo.root, &["rev-parse", "HEAD"]);
    git(
        &repo.root,
        &["tag", "-a", "preview", "-m", "Product preview"],
    );
    git(
        &repo.root,
        &["commit", "--allow-empty", "-m", "Tooling revision"],
    );
    let tooling = git(&repo.root, &["rev-parse", "HEAD"]);
    for reference in ["preview", &original] {
        let selected = SelectedSource::resolve(&repo.root, reference).unwrap();
        assert_eq!(selected.product_sha(), original);
        assert_eq!(selected.tooling_sha(), tooling);
    }
}

#[test]
fn selected_commit_and_dependency_identity_do_not_follow_a_moving_reference() {
    let repo = Repository::new();
    let original = git(&repo.root, &["rev-parse", "HEAD"]);
    let selected = SelectedSource::resolve(&repo.root, "product").unwrap();
    write(&repo.root, &format!("{PAGE}/bun.lock"), "new lock\n");
    git(&repo.root, &["add", "."]);
    git(&repo.root, &["commit", "-m", "Move product"]);
    git(&repo.root, &["branch", "-f", "product", "HEAD"]);

    let prepared = selected.prepare().unwrap();
    assert_eq!(git(prepared.root(), &["rev-parse", "HEAD"]), original);
    assert_eq!(
        fs::read_to_string(prepared.root().join(format!("{PAGE}/bun.lock"))).unwrap(),
        "original lock\n"
    );
    let report = selected.report();
    assert_eq!(report["product_sha"], original);
    assert_eq!(report["tooling_sha"], original);
    assert_eq!(
        report["inputs"][format!("{PAGE}/bun.lock")],
        format!("{:x}", Sha256::digest(b"original lock\n"))
    );
    assert_eq!(report["qualification"], "pending");
    assert_eq!(selected.product_sha(), original);
    assert_eq!(selected.tooling_sha(), original);
    prepared.close().unwrap();
}

#[test]
fn concurrent_preparations_from_a_linked_checkout_preserve_operator_work() {
    let repo = Repository::new();
    fs::create_dir(repo.worktrees()).unwrap();
    let operator = repo.worktrees().join("operator");
    git(
        &repo.root,
        &[
            "worktree",
            "add",
            "-b",
            "operator",
            operator.to_str().unwrap(),
        ],
    );
    write(
        &operator,
        &format!("{PAGE}/src/main.ts"),
        "operator draft\n",
    );
    write(&operator, "untracked", "keep me\n");
    let before = git(&operator, &["status", "--porcelain"]);
    let selected = Arc::new(SelectedSource::resolve(&operator, "product").unwrap());
    let jobs: Vec<_> = (0..2)
        .map(|_| {
            let selected = Arc::clone(&selected);
            std::thread::spawn(move || selected.prepare().unwrap())
        })
        .collect();
    let first = jobs
        .into_iter()
        .map(|job| job.join().unwrap())
        .collect::<Vec<_>>();
    assert_ne!(first[0].root(), first[1].root());
    for prepared in &first {
        assert_eq!(prepared.root().parent().unwrap(), repo.worktrees());
        let branch = git(prepared.root(), &["branch", "--show-current"]);
        assert!(branch.starts_with("demo/source-"));
        assert_eq!(
            git(prepared.root(), &["rev-parse", "HEAD"]),
            selected.product_sha()
        );
    }
    write(first[0].root(), "target/demo-output", "first run");
    assert!(!first[1].root().join("target/demo-output").exists());
    let paths: Vec<_> = first
        .iter()
        .map(|prepared| prepared.root().to_owned())
        .collect();
    drop(first);
    assert!(paths.iter().all(|path| !path.exists()));
    assert_eq!(git(&operator, &["status", "--porcelain"]), before);
    assert_eq!(git(&operator, &["branch", "--show-current"]), "operator");
    assert_eq!(git(&repo.root, &["branch", "--list", "demo/source-*"]), "");
    let registered = git(&repo.root, &["worktree", "list", "--porcelain"]);
    assert!(registered.contains(operator.to_str().unwrap()));
    for path in paths {
        assert!(!registered.contains(path.to_str().unwrap()));
    }
    git(
        &repo.root,
        &["worktree", "remove", "--force", operator.to_str().unwrap()],
    );
}

#[test]
fn invalid_references_and_missing_product_inputs_fail_before_creating_worktrees() {
    let repo = Repository::new();
    for reference in [
        "",
        "--help",
        "missing",
        "HEAD:crates/climon2-web/page/bun.lock",
    ] {
        assert!(SelectedSource::resolve(&repo.root, reference).is_err());
    }
    let missing = format!("{PAGE}/src/connection.ts");
    git(&repo.root, &["rm", &missing]);
    git(&repo.root, &["commit", "-m", "Remove connection seam"]);
    let error = SelectedSource::resolve(&repo.root, "HEAD").err().unwrap();
    assert!(error.to_string().contains(&missing), "{error}");
    assert!(!repo.worktrees().exists());
}

#[test]
fn failed_preparation_leaves_no_branch_and_successful_cleanup_keeps_siblings() {
    let repo = Repository::new();
    let selected = SelectedSource::resolve(&repo.root, "product").unwrap();
    fs::write(repo.worktrees(), "not a directory").unwrap();
    assert!(selected.prepare().is_err());
    assert_eq!(git(&repo.root, &["branch", "--list", "demo/source-*"]), "");
    fs::remove_file(repo.worktrees()).unwrap();
    fs::create_dir(repo.worktrees()).unwrap();
    let sibling = repo.worktrees().join("unrelated");
    fs::create_dir(&sibling).unwrap();
    fs::write(sibling.join("draft"), "keep").unwrap();
    let prepared = selected.prepare().unwrap();
    let root = prepared.root().to_owned();
    prepared.close().unwrap();
    assert!(!root.exists());
    assert_eq!(fs::read_to_string(sibling.join("draft")).unwrap(), "keep");
}

#[cfg(unix)]
#[test]
fn a_checkout_failure_does_not_leave_a_registered_worktree_or_branch() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repository::new();
    let selected = SelectedSource::resolve(&repo.root, "product").unwrap();
    let hooks = repo.root.join(".git/demo-hooks");
    git(
        &repo.root,
        &["config", "core.hooksPath", hooks.to_str().unwrap()],
    );
    write(&hooks, "post-checkout", "#!/bin/sh\nexit 1\n");
    fs::set_permissions(
        hooks.join("post-checkout"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let before = git(&repo.root, &["worktree", "list", "--porcelain"]);
    assert!(selected.prepare().is_err());
    assert_eq!(
        git(&repo.root, &["worktree", "list", "--porcelain"]),
        before
    );
    assert_eq!(git(&repo.root, &["branch", "--list", "demo/source-*"]), "");
}

#[cfg(unix)]
#[test]
fn product_inputs_must_be_regular_files_not_symlinks() {
    let repo = Repository::new();
    let path = repo.root.join(format!("{PAGE}/src/connection.ts"));
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink("../../../../outside", &path).unwrap();
    git(&repo.root, &["add", "."]);
    git(&repo.root, &["commit", "-m", "Symlink a source input"]);
    let error = SelectedSource::resolve(&repo.root, "HEAD").err().unwrap();
    assert!(error.to_string().contains("regular file"), "{error}");
}
