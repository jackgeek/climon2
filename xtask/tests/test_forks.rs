//! Test code forks the way product code does: every function of test code
//! that forks, or installs a `pre_exec` hook that makes `spawn` fork, or
//! starts a PTY child with `spawn_command`, calls
//! `climon2_platform::process::unix::before_fork` (#1802).
//!
//! On macOS a child forked while another thread of the process is
//! initialising libnotify dies in libnotify's fork handler before it execs,
//! and says nothing: a test that waits for it sees an empty pipe or a child
//! that never started (5e73859e, c7df19db). `before_fork` initialises
//! libnotify first, so no fork lands in the middle of it; on Linux it does
//! nothing.
//!
//! A fork is a call of `fork` or `forkpty`, by itself or through `libc`,
//! `unistd` or `pty`; a `pre_exec` call, as a method or by path; and a
//! `spawn_command` call (portable-pty's spawn installs a `pre_exec` hook).
//! It is prepared when a call whose path ends in `before_fork` comes before
//! it in the same function, closures included. A `pre_exec` hook makes the
//! fork of a `spawn` that follows it, in the same function or after the
//! function returns the command, so a hook is prepared by a `before_fork`
//! anywhere in the function that sets it.
//!
//! Test code is every file under a crate's `tests` folder or named
//! `tests.rs`, every `mod tests` and `cfg(test)` module of a crate's `src`,
//! and all of the `src` of a crate that exists only for tests
//! ([`TEST_SUPPORT`]), but the single-threaded fixture programs of
//! [`SINGLE_THREADED`]. Product code is held to the same rule by review: it
//! often sets the hook in one function and forks in another.

#[path = "support/sources.rs"]
mod sources;

use sources::{TEST_SUPPORT, repository, test_only, tests_path};
use std::path::{Path, PathBuf};
use syn::visit::Visit;

/// The files allowed one fork without `before_fork`, and why: the race
/// needs a second thread in the forking process, and a program of one
/// thread has none. Each must still have its fork, so an entry nothing uses
/// is taken out.
const SINGLE_THREADED: [(&str, &str); 1] = [(
    "crates/climon2-fixtures/src/bin/terminal.rs",
    "the fixture terminal is a program of one thread; its `detach` forks",
)];

/// The calls that fork through these modules, or by a name a `use` brought.
const FORKING_MODULES: [&str; 3] = ["libc", "unistd", "pty"];

/// The calls that make a later `spawn` fork, by method or by path.
const HOOKS: [&str; 2] = ["pre_exec", "spawn_command"];

/// Each fork of test code in `source` that no `before_fork` prepares, as
/// `<line>: <call>`. `all_test` says the whole file is test code.
fn unprepared(source: &str, all_test: bool) -> Vec<String> {
    let parsed = syn::parse_file(source).expect("source is Rust");
    let mut forks = Forks {
        testing: all_test,
        functions: Vec::new(),
        found: Vec::new(),
    };
    forks.visit_file(&parsed);
    forks.found
}

/// Walks a file, keeping for each function it is inside whether that
/// function has called `before_fork` yet, and the `pre_exec` hooks it set
/// before then.
struct Forks {
    testing: bool,
    functions: Vec<Function>,
    found: Vec<String>,
}

#[derive(Default)]
struct Function {
    prepared: bool,
    hooks: Vec<String>,
}

impl Forks {
    fn within(&mut self, attrs: &[syn::Attribute], visit: impl FnOnce(&mut Self)) {
        let testing = self.testing;
        self.testing |= test_only(attrs);
        self.functions.push(Function::default());
        visit(self);
        let function = self.functions.pop().expect("the function just entered");
        if !function.prepared {
            self.found.extend(function.hooks);
        }
        self.testing = testing;
    }

    /// A fork, or the `pre_exec` hook of a fork to come, at `name`.
    fn fork(&mut self, name: &syn::Ident) {
        if !self.testing {
            return;
        }
        let fork = format!("{}: {name}", name.span().start().line);
        match self.functions.last_mut() {
            Some(function) if function.prepared => {}
            Some(function) if name == "pre_exec" => function.hooks.push(fork),
            _ => self.found.push(fork),
        }
    }

    fn prepare(&mut self) {
        if let Some(function) = self.functions.last_mut() {
            function.prepared = true;
        }
    }
}

/// Whether a call of `path` forks.
fn forks(path: &syn::Path) -> bool {
    let mut segments = path.segments.iter().rev();
    let Some(last) = segments.next() else {
        return false;
    };
    let by = segments.next().map(|segment| segment.ident.to_string());
    match last.ident.to_string().as_str() {
        name if HOOKS.contains(&name) => true,
        "fork" | "forkpty" => by.is_none_or(|by| FORKING_MODULES.contains(&by.as_str())),
        _ => false,
    }
}

impl<'ast> Visit<'ast> for Forks {
    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        let testing = self.testing;
        self.testing |= module.ident == "tests" || test_only(&module.attrs);
        syn::visit::visit_item_mod(self, module);
        self.testing = testing;
    }

    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        self.within(&function.attrs, |forks| {
            syn::visit::visit_item_fn(forks, function);
        });
    }

    fn visit_impl_item_fn(&mut self, function: &'ast syn::ImplItemFn) {
        self.within(&function.attrs, |forks| {
            syn::visit::visit_impl_item_fn(forks, function);
        });
    }

    fn visit_trait_item_fn(&mut self, function: &'ast syn::TraitItemFn) {
        self.within(&function.attrs, |forks| {
            syn::visit::visit_trait_item_fn(forks, function);
        });
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(called) = &*call.func {
            let last = called.path.segments.last().map(|segment| &segment.ident);
            if let Some(name) = last.filter(|_| forks(&called.path)) {
                self.fork(name);
            } else if last.is_some_and(|name| name == "before_fork") {
                self.prepare();
            }
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if HOOKS.iter().any(|hook| call.method == hook) {
            self.fork(&call.method);
        }
        syn::visit::visit_expr_method_call(self, call);
    }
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

#[test]
fn every_test_side_fork_calls_before_fork_first() {
    let repository = repository();
    let mut crates: Vec<PathBuf> = std::fs::read_dir(repository.join("crates"))
        .expect("read crates")
        .map(|entry| entry.expect("crate entry").path())
        .collect();
    crates.push(repository.join("xtask"));
    let mut found = Vec::new();
    for folder in crates {
        let support = folder
            .file_name()
            .is_some_and(|name| TEST_SUPPORT.iter().any(|support| name == *support));
        let mut files = Vec::new();
        rust_files(&folder.join("src"), &mut files);
        rust_files(&folder.join("tests"), &mut files);
        for file in files {
            let relative = file.strip_prefix(&repository).unwrap();
            let all_test = support || tests_path(relative);
            let source = std::fs::read_to_string(&file).expect("read source");
            let relative = relative.to_string_lossy().replace('\\', "/");
            for fork in unprepared(&source, all_test) {
                found.push(format!("{relative}:{fork}"));
            }
        }
    }
    found.sort();
    for (file, _) in SINGLE_THREADED {
        let forks = found
            .iter()
            .filter(|fork| fork.starts_with(&format!("{file}:")));
        assert_eq!(forks.count(), 1, "{file} forks once without before_fork");
    }
    found.retain(|fork| {
        !SINGLE_THREADED
            .iter()
            .any(|(file, _)| fork.starts_with(&format!("{file}:")))
    });
    assert!(
        found.is_empty(),
        "call climon2_platform::process::unix::before_fork() before each of these \
         test-side forks (#1802): {found:#?}"
    );
}

#[test]
fn fork_guard_names_each_test_side_fork_no_before_fork_prepares() {
    let source = r#"
        fn raw() { unsafe { libc::fork() }; }
        fn nix() { match unsafe { unistd::fork() } {} }
        fn imported() { unsafe { fork() }; }
        fn terminal() { unsafe { pty::forkpty(None, None) }; }
        fn hooked(command: &mut Command) {
            unsafe { command.pre_exec(|| Ok(())) };
        }
        fn by_path(command: &mut Command) {
            unsafe { CommandExt::pre_exec(command, || Ok(())) };
        }
        fn pty(pair: Pair) { pair.slave.spawn_command(command); }
        fn late() {
            unsafe { libc::fork() };
            process::unix::before_fork();
        }
        fn prepared(command: &mut Command) {
            process::unix::before_fork();
            unsafe { command.pre_exec(|| Ok(())) };
            unsafe { libc::fork() };
        }
        fn in_a_loop() {
            loop {
                climon2_platform::process::unix::before_fork();
                unsafe { libc::fork() };
            }
        }
        fn outer() {
            before_fork();
            fn inner() { unsafe { libc::fork() }; }
        }
        fn closure() {
            thread::spawn(|| {
                super::before_fork();
                unsafe { libc::fork() };
            });
        }
        fn helper(holder: Holder) { Holder::fork(1); holder.fork(); }
        fn hook_first(command: &mut Command) {
            unsafe { command.pre_exec(|| Ok(())) };
            process::unix::before_fork();
        }
        impl Holder {
            fn fork() -> Self { unsafe { libc::fork() }; }
        }
    "#;
    let mut lines: Vec<usize> = unprepared(source, true)
        .iter()
        .map(|fork| fork.split(':').next().unwrap().parse().unwrap())
        .collect();
    lines.sort_unstable();
    assert_eq!(lines, [2, 3, 4, 5, 7, 10, 12, 14, 30, 44]);
    let named = unprepared("fn f() { unsafe { libc::fork() }; }", true);
    assert_eq!(named, ["1: fork"]);
}

#[test]
fn fork_guard_reads_only_the_test_code_of_a_product_file() {
    let source = r#"
        fn shipped(command: &mut Command) { unsafe { command.pre_exec(|| Ok(())) }; }
        #[cfg(test)]
        mod helpers {
            fn helper(command: &mut Command) { unsafe { command.pre_exec(|| Ok(())) }; }
        }
        mod tests {
            fn leader(command: &mut Command) { unsafe { command.pre_exec(|| Ok(())) }; }
        }
        #[cfg(test)]
        fn alone() { unsafe { libc::fork() }; }
    "#;
    let found = unprepared(source, false);
    assert_eq!(found, ["5: pre_exec", "8: pre_exec", "11: fork"]);
}
