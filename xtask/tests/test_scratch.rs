//! Tests keep their scratch folders out of the source tree (#1020).
//!
//! Cargo runs an integration test in its crate's folder, and a test that made
//! its temporary folders there (`binaries-*`, `exec-*`, `tests/daemon-*`)
//! left them behind whenever it was killed: by a mutation timeout, or by
//! Ctrl-C. A mutation worker links the crate folders it does not mutate to the
//! real ones, so its tests wrote into the real source tree too, and one squash
//! committed 99 MB of them (#999). A test makes its scratch folders in the
//! temporary folder, which a test run's xtask removes, or in
//! `CARGO_TARGET_TMPDIR`, which Git ignores, never under
//! `CARGO_MANIFEST_DIR` or the current folder.
//!
//! Two checks hold the rule. Test code names no source-tree folder as the
//! place a scratch folder or file is made. And the names those tests left
//! are neither tracked nor committable: `.gitignore` ignores them, so a
//! branch still running an older test cannot commit them again.

#[path = "support/sources.rs"]
mod sources;

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use sources::repository;
use std::{
    path::{Path, PathBuf},
    process::Command,
};
use syn::{spanned::Spanned, visit::Visit};

/// The calls that make a folder or file in the folder an argument names.
const MAKERS: [&str; 5] = [
    "tempdir_in",
    "tempfile_in",
    "new_in",
    "create_dir",
    "create_dir_all",
];

/// What names a folder of the source tree in a test: its crate's folder, or
/// the folder Cargo runs it in, which is the same.
const SOURCE_FOLDERS: [&str; 2] = ["CARGO_MANIFEST_DIR", "current_dir"];

/// A path in each place an older test made its scratch folders, which
/// `.gitignore` must ignore.
const LEFT_BEHIND: [&str; 8] = [
    "crates/c/binaries-a1B2c3/climon2-cli",
    "crates/c/exec-a1B2c3/data",
    "crates/c/packaged-a1B2c3/data",
    "crates/c/tests/daemon-a1B2c3/home",
    "crates/c/.dra1B2c3/socket",
    "crates/c/.tmpa1B2c3/source",
    "crates/c/target/install tests/c2",
    "xtask/.tmpa1B2c3/releases",
];

/// The identifiers and string contents in `tokens`, macro bodies included.
fn words(tokens: TokenStream, found: &mut Vec<String>) {
    for token in tokens {
        match token {
            TokenTree::Group(group) => words(group.stream(), found),
            TokenTree::Ident(ident) => found.push(ident.to_string()),
            TokenTree::Literal(literal) => found.push(literal.to_string().replace('"', "")),
            TokenTree::Punct(_) => {}
        }
    }
}

/// Whether `node` names a source-tree folder, itself or through a name in
/// `tainted`.
fn names_source(node: &impl ToTokens, tainted: &[String]) -> bool {
    let mut found = Vec::new();
    words(node.to_token_stream(), &mut found);
    found
        .iter()
        .any(|word| SOURCE_FOLDERS.contains(&word.as_str()) || tainted.contains(word))
}

/// Each call in a file that makes a folder or file in a source-tree folder,
/// with the names each function binds to such a folder.
#[derive(Default)]
struct SourceScratch {
    tainted: Vec<String>,
    found: Vec<String>,
}

impl SourceScratch {
    fn function(&mut self, visit: impl FnOnce(&mut Self)) {
        let outer = std::mem::take(&mut self.tainted);
        visit(self);
        self.tainted = outer;
    }

    fn call(&mut self, name: &str, args: &impl ToTokens, line: usize) {
        if MAKERS.contains(&name) && names_source(args, &self.tainted) {
            self.found.push(format!("{line}: {name}"));
        }
    }
}

impl<'ast> Visit<'ast> for SourceScratch {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.function(|this| syn::visit::visit_item_fn(this, item));
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.function(|this| syn::visit::visit_impl_item_fn(this, item));
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let (syn::Pat::Ident(binding), Some(init)) = (&local.pat, &local.init)
            && names_source(&init.expr, &self.tainted)
        {
            self.tainted.push(binding.ident.to_string());
        }
        syn::visit::visit_local(self, local);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(function) = &*call.func
            && let Some(last) = function.path.segments.last()
        {
            let line = call.span().start().line;
            self.call(&last.ident.to_string(), &call.args, line);
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let line = call.method.span().start().line;
        self.call(&call.method.to_string(), &call.args, line);
        syn::visit::visit_expr_method_call(self, call);
    }
}

/// Each line of `source` that makes a scratch folder or file in the source
/// tree, with the call that makes it.
fn source_scratch(source: &str) -> Vec<String> {
    let file = syn::parse_file(source).expect("parse source");
    let mut visitor = SourceScratch::default();
    visitor.visit_file(&file);
    visitor.found
}

/// Every Rust file under `folder`.
fn rust_files(folder: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// Every Rust file of every crate's `src` and `tests`, and of xtask's.
fn workspace_sources(repository: &Path) -> Vec<PathBuf> {
    let mut crates: Vec<PathBuf> = std::fs::read_dir(repository.join("crates"))
        .expect("read crates")
        .map(|entry| entry.expect("crate entry").path())
        .collect();
    crates.push(repository.join("xtask"));
    let mut files = Vec::new();
    for folder in crates {
        rust_files(&folder.join("src"), &mut files);
        rust_files(&folder.join("tests"), &mut files);
    }
    files.sort();
    files
}

#[test]
fn no_test_makes_scratch_in_the_source_tree() {
    let repository = repository();
    let found: Vec<String> = workspace_sources(&repository)
        .iter()
        .flat_map(|file| {
            let source = std::fs::read_to_string(file).expect("read source");
            let relative = file.strip_prefix(&repository).expect("a repository file");
            source_scratch(&source)
                .into_iter()
                .map(move |fault| format!("{}:{fault}", relative.display()))
        })
        .collect();
    assert_eq!(
        found,
        Vec::<String>::new(),
        "make scratch folders with tempfile's default folder or in \
         env!(\"CARGO_TARGET_TMPDIR\"), not in the crate's folder"
    );
}

#[test]
fn source_scratch_names_each_call_that_makes_scratch_in_a_source_folder() {
    let source = r#"
        fn in_the_crate() {
            let built = tempfile::Builder::new()
                .prefix("binaries-")
                .tempdir_in(std::env::current_dir().unwrap())
                .unwrap();
            let file = tempfile::NamedTempFile::new_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        }

        fn through_a_name() {
            let root = std::env::current_dir().unwrap().join("target/scratch");
            let nested = root.join("deeper");
            fs::create_dir_all(&nested).unwrap();
        }

        fn elsewhere() {
            let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("scratch");
            fs::create_dir_all(&root).unwrap();
            let directory = tempfile::tempdir().unwrap();
            fs::create_dir(directory.path().join("data")).unwrap();
            let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/goldens");
            let text = fs::read_to_string(golden.join("one")).unwrap();
        }

        impl Layout {
            fn new() -> Self {
                Self(tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap())
            }

            fn root() -> PathBuf {
                let root = tempfile::tempdir().unwrap();
                fs::create_dir(&root).unwrap();
            }
        }
    "#;
    assert_eq!(
        source_scratch(source),
        [
            "5: tempdir_in",
            "7: new_in",
            "13: create_dir_all",
            "27: tempdir_in",
        ]
    );
}

fn git(directory: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .args(args)
        .current_dir(directory)
        .output()
        .expect("run git")
}

/// The top of the Git work tree that holds `folder`. A mutation worker's
/// overlay is no repository of its own: it sits in the real one's ignored
/// `target/mutation-workers`, with no `.git`, and links its `.gitignore` and
/// the folders it does not mutate to the real ones (#1034). Git finds the real
/// work tree from it, and that tree's `.gitignore` and index are the ones the
/// overlay's sources come from.
fn work_tree(folder: &Path) -> PathBuf {
    let top = git(folder, &["rev-parse", "--show-toplevel"]);
    assert!(top.status.success(), "{top:?}");
    PathBuf::from(
        String::from_utf8(top.stdout)
            .expect("a UTF-8 path")
            .trim_end(),
    )
}

/// A new repository holding a copy of each `.gitignore` in the work tree of
/// the one at `repository`, at the same place. Git refuses to check a path that passes
/// through a symbolic link, so the rules are asked in the copy, where none is.
fn ignore_rules(repository: &Path) -> tempfile::TempDir {
    let copy = tempfile::tempdir().expect("ignore rules folder");
    let init = git(copy.path(), &["init", "-q"]);
    assert!(init.status.success(), "{init:?}");
    let listed = git(
        repository,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            ":(glob)**/.gitignore",
        ],
    );
    assert!(listed.status.success(), "{listed:?}");
    for file in listed
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
    {
        let file = Path::new(std::str::from_utf8(file).expect("a UTF-8 path"));
        let target = copy.path().join(file);
        std::fs::create_dir_all(target.parent().expect("a folder")).expect("make folder");
        std::fs::copy(repository.join(file), target).expect("copy .gitignore");
    }
    copy
}

/// What is wrong with the scratch folders older tests left, in the Git
/// work tree that holds `repository`: each tracked file in one, and each place
/// one was left that the work tree's own root `.gitignore` does not ignore.
fn left_behind_problems(repository: &Path) -> Vec<String> {
    let repository = &work_tree(repository);
    let patterns = [
        ":(glob)crates/*/binaries-*/**",
        ":(glob)crates/*/exec-*/**",
        ":(glob)crates/*/packaged-*/**",
        ":(glob)crates/*/tests/daemon-*/**",
        ":(glob)crates/*/target/**",
    ];
    let mut args = vec!["ls-files", "-z", "--"];
    args.extend(patterns);
    let tracked = git(repository, &args);
    assert!(tracked.status.success(), "{tracked:?}");
    let mut problems: Vec<String> = tracked
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| format!("tracked: {}", String::from_utf8_lossy(path)))
        .collect();
    let rules = ignore_rules(repository);
    for probe in LEFT_BEHIND {
        // `--no-index` asks the ignore rules alone; the rule must be the
        // repository's own `.gitignore`, not a clone's `info/exclude`.
        let ignored = git(rules.path(), &["check-ignore", "-v", "--no-index", probe]);
        assert!(
            matches!(ignored.status.code(), Some(0 | 1)),
            "git check-ignore: {ignored:?}"
        );
        let rule = String::from_utf8_lossy(&ignored.stdout);
        let (source, pattern) = rule
            .split_once(':')
            .map(|(source, rest)| (source, rest.split_once(':').map_or("", |(_, rest)| rest)))
            .unwrap_or_default();
        if source != ".gitignore" || pattern.starts_with('!') {
            problems.push(format!(".gitignore does not ignore {probe}"));
        }
    }
    problems
}

#[test]
fn no_left_scratch_folder_is_tracked_and_every_one_is_ignored() {
    assert_eq!(left_behind_problems(&repository()), Vec::<String>::new());
}

#[test]
fn left_scratch_guard_names_a_tracked_file_and_each_missing_ignore_rule() {
    let sample = tempfile::tempdir().unwrap();
    let init = git(sample.path(), &["init", "-q"]);
    assert!(init.status.success(), "{init:?}");
    let left = sample.path().join("crates/c/tests/daemon-Xy12ab");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("log"), "left").unwrap();
    let added = git(sample.path(), &["add", "crates/c/tests/daemon-Xy12ab/log"]);
    assert!(added.status.success(), "{added:?}");
    let missing = |probes: &[&str]| -> Vec<String> {
        let mut expected = vec!["tracked: crates/c/tests/daemon-Xy12ab/log".to_owned()];
        expected.extend(
            probes
                .iter()
                .map(|probe| format!(".gitignore does not ignore {probe}")),
        );
        expected
    };
    assert_eq!(left_behind_problems(sample.path()), missing(&LEFT_BEHIND));

    std::fs::write(
        sample.path().join(".gitignore"),
        "/crates/*/binaries-*/\n/crates/*/exec-*/\n",
    )
    .unwrap();
    assert_eq!(
        left_behind_problems(sample.path()),
        missing(&LEFT_BEHIND[2..])
    );
}

/// Links `link` to `target`, as a mutation worker links what it does not copy.
#[cfg(unix)]
fn link(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// #1034: the guard run in a mutation worker's overlay, laid out as the
/// mutator's `workers.py` makes it: a folder under the repository's ignored
/// `target/mutation-workers` with no `.git`, the root `.gitignore` and each
/// top folder it does not mutate linked to the real ones, and the mutated
/// file's folders real, with their other children linked.
#[cfg(unix)]
#[test]
fn left_scratch_guard_reads_the_real_repository_from_a_mutation_worker() {
    let real = tempfile::tempdir().unwrap();
    let init = git(real.path(), &["init", "-q"]);
    assert!(init.status.success(), "{init:?}");
    std::fs::copy(
        repository().join(".gitignore"),
        real.path().join(".gitignore"),
    )
    .unwrap();
    for folder in ["crates/c/src", "crates/d", "xtask"] {
        std::fs::create_dir_all(real.path().join(folder)).unwrap();
    }
    std::fs::write(real.path().join("crates/c/src/lib.rs"), "").unwrap();
    let left = real.path().join("crates/d/tests/daemon-Xy12ab");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("log"), "left").unwrap();
    let added = git(real.path(), &["add", "-f", ".gitignore", "crates"]);
    assert!(added.status.success(), "{added:?}");

    let worker = real.path().join("target/mutation-workers/run-1/worker-0");
    std::fs::create_dir_all(worker.join("crates/c/src")).unwrap();
    for linked in [".gitignore", "xtask", "crates/d"] {
        link(&real.path().join(linked), &worker.join(linked));
    }
    std::fs::write(worker.join("crates/c/src/lib.rs"), "").unwrap();

    assert_eq!(
        left_behind_problems(&worker),
        vec!["tracked: crates/d/tests/daemon-Xy12ab/log".to_owned()]
    );
}
