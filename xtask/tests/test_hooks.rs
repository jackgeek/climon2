//! The end-to-end tests run twice: on the test build, whose binaries have
//! the `test-hooks` feature, and against a release archive
//! (`CLIMON2_E2E_ARCHIVE`), whose binaries have none and so ignore every
//! hook variable. A test that sets a hook and has no archive path passes
//! on the test build and fails only in CI's Final archive job, as #504's
//! LOSS-07 and #506's PAIR-08 and AUTH-03 did (5ce07dcc, ef4a51d5). This
//! finds every such test.

#[path = "support/sources.rs"]
mod sources;
#[path = "test_hooks/suite.rs"]
mod suite;

use sources::{
    module_base, module_files, path_attribute, repository, requires_test, strings, test_only,
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use suite::{Suite, end_to_end_suite, unhandled_hooks};

/// Whether a `cfg` predicate holds in a build with the `test-hooks`
/// feature, or the `test-clock` it turns on, that would not hold without it.
fn enables_hooks(predicate: &syn::Meta) -> bool {
    match predicate {
        syn::Meta::NameValue(pair) => {
            pair.path.is_ident("feature")
                && matches!(&pair.value, syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(feature),
                    ..
                }) if ["test-hooks", "test-clock"].contains(&feature.value().as_str()))
        }
        syn::Meta::List(list) if list.path.is_ident("all") || list.path.is_ident("any") => list
            .parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            )
            .is_ok_and(|parts| parts.iter().any(enables_hooks)),
        _ => false,
    }
}

/// Whether `attrs` compile their item only with `test-hooks`.
fn hooks_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<syn::Meta>()
                .is_ok_and(|predicate| enables_hooks(&predicate))
    })
}

/// Whether `text` is a whole climon2 environment variable name.
fn variable_name(text: &str) -> bool {
    text.strip_prefix("CLIMON2_").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
    })
}

/// The climon2 variable names one crate's module files hold, as code that
/// only a `test-hooks` build compiles (`hooked`) and as code every build
/// compiles (`shipped`). Unit tests, attributes and comments are not read.
#[derive(Default)]
struct Names {
    hooked: BTreeSet<String>,
    shipped: BTreeSet<String>,
}

impl Names {
    /// Reads the module file at `file`, which `by_path` says a `#[path]`
    /// loaded, and every module file it declares. `hooked` says only a
    /// `test-hooks` build compiles it.
    fn read(&mut self, file: &Path, by_path: bool, hooked: bool) {
        let source = std::fs::read_to_string(file)
            .unwrap_or_else(|error| panic!("read {}: {error}", file.display()));
        let parsed = syn::parse_file(&source).expect("crate source is Rust");
        let folder = file.parent().expect("a source file has a folder");
        let base = module_base(file, by_path);
        self.items(&parsed.items, (folder, &base), hooked);
    }

    fn items(&mut self, items: &[syn::Item], (folder, base): (&Path, &Path), hooked: bool) {
        for item in items {
            let attrs = item_attrs(item);
            if test_only(attrs) {
                continue;
            }
            let hooked = hooked || hooks_only(attrs);
            match item {
                syn::Item::Mod(module) => {
                    let name = module.ident.to_string();
                    let path = path_attribute(&module.attrs);
                    match &module.content {
                        Some((_, inner)) => {
                            let base = base.join(path.as_deref().unwrap_or(&name));
                            self.items(inner, (&base, &base), hooked);
                        }
                        None => {
                            for (file, by_path) in
                                module_files((folder, base), &name, &module.attrs)
                            {
                                self.read(&file, by_path, hooked);
                            }
                        }
                    }
                }
                other => self.tokens(quote::ToTokens::to_token_stream(other), hooked),
            }
        }
    }

    /// Sorts each name in `tokens`, an item other than a module, by whether
    /// a `#[cfg]` inside it limits that part to `test-hooks`.
    fn tokens(&mut self, tokens: proc_macro2::TokenStream, hooked: bool) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        let mut at = 0;
        while at < tokens.len() {
            // An attribute: `#` and a bracketed group, perhaps after `!`.
            if let proc_macro2::TokenTree::Punct(pound) = &tokens[at]
                && pound.as_char() == '#'
            {
                let inner = matches!(&tokens.get(at + 1),
                    Some(proc_macro2::TokenTree::Punct(bang)) if bang.as_char() == '!');
                let group = at + 1 + usize::from(inner);
                if let Some(proc_macro2::TokenTree::Group(attribute)) = tokens.get(group)
                    && attribute.delimiter() == proc_macro2::Delimiter::Bracket
                {
                    let gate = syn::parse2::<syn::Meta>(attribute.stream()).ok();
                    let is = |test: fn(&syn::Meta) -> bool| {
                        gate.as_ref().is_some_and(|meta| match meta {
                            syn::Meta::List(list) if list.path.is_ident("cfg") => list
                                .parse_args::<syn::Meta>()
                                .is_ok_and(|inner| test(&inner)),
                            _ => false,
                        })
                    };
                    let (hooks, test) = (is(enables_hooks), is(requires_test));
                    // What the attribute applies to is the next token tree
                    // and the trees up to its end: a statement or item ends
                    // at a `;` or after a braced group.
                    let mut end = group + 1;
                    while end < tokens.len() {
                        let stop = match &tokens[end] {
                            proc_macro2::TokenTree::Punct(punct) => {
                                punct.as_char() == ';' || punct.as_char() == ','
                            }
                            proc_macro2::TokenTree::Group(braced) => {
                                braced.delimiter() == proc_macro2::Delimiter::Brace
                                    && !matches!(tokens.get(end + 1),
                                        Some(proc_macro2::TokenTree::Ident(word))
                                            if word == "else")
                            }
                            _ => false,
                        };
                        end += 1;
                        if stop {
                            break;
                        }
                    }
                    if !test {
                        let gated: proc_macro2::TokenStream =
                            tokens[group + 1..end].iter().cloned().collect();
                        self.tokens(gated, hooked || hooks);
                    }
                    at = end;
                    continue;
                }
            }
            match &tokens[at] {
                proc_macro2::TokenTree::Group(group) => self.tokens(group.stream(), hooked),
                proc_macro2::TokenTree::Literal(_) => {
                    let mut found = Vec::new();
                    strings(std::iter::once(tokens[at].clone()).collect(), &mut found);
                    let names = found.into_iter().filter(|text| variable_name(text));
                    if hooked {
                        self.hooked.extend(names);
                    } else {
                        self.shipped.extend(names);
                    }
                }
                _ => {}
            }
            at += 1;
        }
    }
}

/// An item's attributes; none for the kinds that never carry a module.
fn item_attrs(item: &syn::Item) -> &[syn::Attribute] {
    match item {
        syn::Item::Const(item) => &item.attrs,
        syn::Item::Enum(item) => &item.attrs,
        syn::Item::ExternCrate(item) => &item.attrs,
        syn::Item::Fn(item) => &item.attrs,
        syn::Item::ForeignMod(item) => &item.attrs,
        syn::Item::Impl(item) => &item.attrs,
        syn::Item::Macro(item) => &item.attrs,
        syn::Item::Mod(item) => &item.attrs,
        syn::Item::Static(item) => &item.attrs,
        syn::Item::Struct(item) => &item.attrs,
        syn::Item::Trait(item) => &item.attrs,
        syn::Item::TraitAlias(item) => &item.attrs,
        syn::Item::Type(item) => &item.attrs,
        syn::Item::Union(item) => &item.attrs,
        syn::Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

/// Each crate root under crates/*/src: a library, a main and every binary.
fn crate_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for entry in std::fs::read_dir(repository().join("crates")).expect("read crates") {
        let source = entry.expect("crate entry").path().join("src");
        roots.extend(
            ["lib.rs", "main.rs"]
                .iter()
                .map(|name| source.join(name))
                .filter(|root| root.is_file()),
        );
        let Ok(binaries) = std::fs::read_dir(source.join("bin")) else {
            continue;
        };
        for binary in binaries {
            let binary = binary.expect("binary entry").path();
            let main = binary.join("main.rs");
            if binary
                .extension()
                .is_some_and(|extension| extension == "rs")
            {
                roots.push(binary);
            } else if main.is_file() {
                roots.push(main);
            }
        }
    }
    roots.sort();
    roots
}

/// The test hooks: each climon2 variable name that crate code holds only
/// where a `test-hooks` build compiles it. A release archive is built
/// without the feature, so its binaries never read one.
fn hook_variables() -> BTreeSet<String> {
    let mut names = Names::default();
    for root in crate_roots() {
        names.read(&root, false, false);
    }
    &names.hooked - &names.shipped
}

#[test]
fn end_to_end_tests_that_set_a_test_hook_take_an_archive_path() {
    let tests = repository().join("crates/climon2-e2e/tests");
    let broken = unhandled_hooks(&end_to_end_suite(&tests), &hook_variables());
    assert!(broken.is_empty(), "{broken:#?}");
}

#[test]
fn hook_guard_reads_tests_in_module_folders() {
    let tests = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tests.path().join("support")).unwrap();
    std::fs::create_dir_all(tests.path().join("shared_home/deeper")).unwrap();
    let files = [
        ("support/mod.rs", ""),
        (
            "shared_home.rs",
            r#"
            mod support;
            #[path = "shared_home/faults.rs"]
            mod faults;
            "#,
        ),
        (
            "shared_home/faults.rs",
            r#"
            #[test]
            fn hooked() { command.env("CLIMON2_HOOK", "1"); }
            "#,
        ),
        (
            "shared_home/deeper/more.rs",
            r#"#[test] fn deep() { command.env("CLIMON2_HOOK", "1"); }"#,
        ),
    ];
    for (name, text) in files {
        std::fs::write(tests.path().join(name), text).unwrap();
    }
    let hooks = BTreeSet::from(["CLIMON2_HOOK".to_owned()]);
    assert_eq!(
        unhandled_hooks(&end_to_end_suite(tests.path()), &hooks),
        [
            "shared_home/faults.rs: hooked sets CLIMON2_HOOK",
            "shared_home/deeper/more.rs: deep sets CLIMON2_HOOK",
        ]
    );
}

#[test]
fn hook_variables_include_the_known_hooks_and_no_shipped_name() {
    let hooks = hook_variables();
    for hook in [
        "CLIMON2_MONITOR_LINK_CLOCK",
        "CLIMON2_DAEMON_CLOCK",
        "CLIMON2_LIBRARY_FAULT",
        // #1327: the web monitor's clock.
        "CLIMON2_WEB_CLOCK",
        // #1387: the web monitor's transport.
        "CLIMON2_WEB_TRANSPORT",
    ] {
        assert!(hooks.contains(hook), "{hook}: {hooks:#?}");
    }
    for shipped in ["CLIMON2_HOME", "CLIMON2_LOG", "CLIMON2_CLIENT_STARTUP"] {
        assert!(!hooks.contains(shipped), "{shipped}: {hooks:#?}");
    }
}

#[test]
fn hook_variables_are_the_names_only_test_hooks_code_holds() {
    let sample = tempfile::tempdir().unwrap();
    let source = sample.path().join("src");
    std::fs::create_dir_all(source.join("relay")).unwrap();
    std::fs::create_dir_all(source.join("host")).unwrap();
    let files = [
        (
            "lib.rs",
            r#"
            #[cfg(all(unix, feature = "test-hooks"))]
            mod hooks;
            #[cfg_attr(unix, path = "host/unix.rs")]
            #[cfg_attr(windows, path = "host/windows.rs")]
            mod host;
            mod relay;
            #[cfg(test)]
            mod tests {
                const UNIT: &str = "CLIMON2_UNIT_ONLY";
            }
            /// `CLIMON2_IN_A_COMMENT` is not read.
            pub fn home() -> Option<String> {
                std::env::var("CLIMON2_HOME").ok()
            }
            "#,
        ),
        (
            "hooks.rs",
            r#"pub fn clock() { std::env::var_os("CLIMON2_GATED_MODULE"); }"#,
        ),
        (
            "host/unix.rs",
            r#"#[cfg(feature = "test-hooks")] pub fn on() { let _ = "CLIMON2_GATED_UNIX"; }"#,
        ),
        (
            "host/windows.rs",
            r#"#[cfg(feature = "test-hooks")] pub fn on() { let _ = "CLIMON2_GATED_WINDOWS"; }"#,
        ),
        (
            "relay.rs",
            r#"
            #[cfg(feature = "test-hooks")]
            pub fn most() -> usize { most_of(std::env::var("CLIMON2_GATED_FN").ok()) }
            #[cfg(not(feature = "test-hooks"))]
            pub fn most() -> usize { let _ = "CLIMON2_RELEASE_PATH"; 128 }
            pub fn start() {
                #[cfg(feature = "test-hooks")]
                if std::env::var_os("CLIMON2_GATED_STATEMENT").is_some() {
                    panic!("CLIMON2_GATED_MACRO");
                }
                #[cfg(any(test, feature = "test-hooks"))]
                let _ = "CLIMON2_HOME";
                let _ = "CLIMON2_SHIPPED";
            }
            "#,
        ),
    ];
    for (name, text) in files {
        std::fs::write(source.join(name), text).unwrap();
    }
    let mut names = Names::default();
    names.read(&source.join("lib.rs"), false, false);
    let hooks: Vec<String> = (&names.hooked - &names.shipped).into_iter().collect();
    assert_eq!(
        hooks,
        [
            "CLIMON2_GATED_FN",
            "CLIMON2_GATED_MACRO",
            "CLIMON2_GATED_MODULE",
            "CLIMON2_GATED_STATEMENT",
            "CLIMON2_GATED_UNIX",
            "CLIMON2_GATED_WINDOWS",
        ]
    );
}

/// The [`unhandled_hooks`] of sample end-to-end sources, each a file
/// relative to the tests folder, with `CLIMON2_HOOK` the one hook.
fn sample_unhandled(files: &[(&str, &str)]) -> Vec<String> {
    let mut suite = Suite::default();
    for (file, source) in files {
        suite.read(Path::new(file), source);
    }
    unhandled_hooks(&suite, &BTreeSet::from(["CLIMON2_HOOK".to_owned()]))
}

#[test]
fn hook_guard_names_each_test_that_sets_a_hook_with_no_archive_path() {
    let support = r#"
        pub fn archive() -> bool { std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() }
        pub fn hooked(command: &mut Command) { command.env("CLIMON2_HOOK", "1"); }
        pub fn maybe(command: &mut Command, hook: Option<&str>) {
            if let Some(hook) = hook {
                command.env("CLIMON2_HOOK", hook);
            }
        }
        pub fn passed_on(command: &mut Command, hook: Option<&str>) { maybe(command, hook) }
        pub fn steady(command: &mut Command) {
            if !archive() {
                command.env("CLIMON2_HOOK", "0");
            }
        }
    "#;
    let tests = r#"
        const HOOK: &str = "CLIMON2_HOOK";
        fn local(command: &mut Command) { command.env(HOOK, "2"); }
        #[test]
        fn direct() { command.env("CLIMON2_HOOK", "1"); }
        #[test]
        fn shell_line() { outer(&package, "CLIMON2_HOOK=1 c2 monitor"); }
        #[test]
        fn through_a_helper() { hooked(&mut command); }
        #[test]
        fn through_a_local_helper_and_constant() { local(&mut command); }
        #[test]
        fn inside_a_macro() { assert!(run(hooked(&mut command))); }
        #[test]
        fn given_some() { maybe(&mut command, Some("1")); }
        #[test]
        fn given_some_through_a_wrapper() { passed_on(&mut command, Some("1")); }
        #[test]
        fn given_none() { maybe(&mut command, None); passed_on(&mut command, None); }
        #[test]
        fn handled() {
            if archive() {
                return;
            }
            hooked(&mut command);
        }
        #[test]
        fn handled_by_reading_the_variable() {
            if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
                return;
            }
            command.env("CLIMON2_HOOK", "1");
        }
        #[test]
        fn through_a_helper_that_handles_it() { steady(&mut command); }
        #[test]
        fn names_another_variable() { command.env("CLIMON2_HOOKS", "1"); }
    "#;
    assert_eq!(
        sample_unhandled(&[("support/mod.rs", support), ("suite.rs", tests)]),
        [
            "suite.rs: direct sets CLIMON2_HOOK",
            "suite.rs: shell_line sets CLIMON2_HOOK",
            "suite.rs: through_a_helper sets CLIMON2_HOOK (via hooked)",
            "suite.rs: through_a_local_helper_and_constant sets CLIMON2_HOOK (via local, HOOK)",
            "suite.rs: inside_a_macro sets CLIMON2_HOOK (via hooked)",
            "suite.rs: given_some sets CLIMON2_HOOK (via maybe)",
            "suite.rs: given_some_through_a_wrapper sets CLIMON2_HOOK (via passed_on, maybe)",
        ]
    );
}

#[test]
fn hook_guard_reads_a_name_in_the_callers_own_file_first() {
    let support = r#"pub fn start(command: &mut Command) { command.env("CLIMON2_HOOK", "1"); }"#;
    let own = r#"
        fn start(command: &mut Command) {}
        #[test]
        fn own_start() { start(&mut command); }
    "#;
    let other = r#"
        #[test]
        fn support_start() { start(&mut command); }
    "#;
    assert_eq!(
        sample_unhandled(&[
            ("support/mod.rs", support),
            ("own.rs", own),
            ("other.rs", other)
        ]),
        ["other.rs: support_start sets CLIMON2_HOOK (via start)"]
    );
}

#[test]
fn hook_guard_follows_imports_and_module_paths() {
    let quiet = r#"pub fn kept(package: &Package) {}"#;
    let hooked = r#"
        use super::scripted_with;
        pub fn kept(package: &Package) { scripted_with(&[("CLIMON2_HOOK", "1")]); }
        pub fn watched(package: &Package) { super::quiet::kept(package) }
    "#;
    let support = r#"
        pub mod hooked;
        pub mod quiet;
        pub fn scripted_with(env: &[(&str, &str)]) {}
        pub fn indirect() { hooked::kept(&package) }
    "#;
    let suite = r#"
        mod support;
        use support::{quiet::kept, hooked::{self, watched}};
        #[test]
        fn imported_quiet() { kept(&package); watched(&package); }
        #[test]
        fn through_a_module_alias() { hooked::kept(&package); }
        #[test]
        fn through_a_full_path() { support::hooked::kept(&package); }
        #[test]
        fn through_the_support_root() { support::indirect(); }
    "#;
    assert_eq!(
        sample_unhandled(&[
            ("support/quiet.rs", quiet),
            ("support/hooked.rs", hooked),
            ("support/mod.rs", support),
            ("suite.rs", suite),
        ]),
        [
            "suite.rs: through_a_module_alias sets CLIMON2_HOOK (via kept)",
            "suite.rs: through_a_full_path sets CLIMON2_HOOK (via kept)",
            "suite.rs: through_the_support_root sets CLIMON2_HOOK (via indirect, kept)",
        ]
    );
}

#[test]
fn hook_guard_follows_a_module_folder_to_the_file_that_declares_it() {
    let support = r#"
        pub fn hooked(command: &mut Command) { command.env("CLIMON2_HOOK", "1"); }
        pub fn quiet(command: &mut Command) {}
    "#;
    let parent = r#"
        mod support;
        #[path = "shared_home/faults.rs"]
        mod faults;
        use support::hooked as started;
        fn local(command: &mut Command) { command.env("CLIMON2_HOOK", "2"); }
        fn quiet(command: &mut Command) { command.env("CLIMON2_HOOK", "3"); }
    "#;
    let child = r#"
        use super::*;
        fn quiet(command: &mut Command) {}
        #[test]
        fn through_the_parent() { local(&mut command); }
        #[test]
        fn through_the_parents_import() { started(&mut command); }
        #[test]
        fn through_super() { super::local(&mut command); }
        #[test]
        fn through_super_and_support() { super::support::hooked(&mut command); }
        #[test]
        fn own_file_first() { quiet(&mut command); }
    "#;
    assert_eq!(
        sample_unhandled(&[
            ("support/mod.rs", support),
            ("shared_home.rs", parent),
            ("shared_home/faults.rs", child),
        ]),
        [
            "shared_home/faults.rs: through_the_parent sets CLIMON2_HOOK (via local)",
            "shared_home/faults.rs: through_the_parents_import sets CLIMON2_HOOK (via started)",
            "shared_home/faults.rs: through_super sets CLIMON2_HOOK (via local)",
            "shared_home/faults.rs: through_super_and_support sets CLIMON2_HOOK (via hooked)",
        ]
    );
}
