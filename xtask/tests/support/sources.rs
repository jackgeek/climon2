//! What the source-convention tests share: the repository, and reading
//! crate sources as the module system does.
// Each test crate that includes this module uses only part of it.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

pub fn repository() -> PathBuf {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    normal(xtask.parent().expect("xtask sits in the repository"))
}

/// The crates that exist only for tests, all of whose `src` is test code:
/// no shipped crate depends on one outside its own tests (`test_timing.rs`
/// checks that). The tools `climon2-measure`, whose job is measuring real
/// time, and `xtask`, the build tool, are not among them.
pub const TEST_SUPPORT: [&str; 9] = [
    "climon2-e2e",
    "climon2-fixtures",
    "climon2-link-peers",
    "climon2-plugin-stand-in",
    "climon2-provider-stand-in",
    "climon2-second-release",
    "climon2-test-home",
    "climon2-test-net",
    "climon2-test-term",
];

/// Whether a `cfg` predicate holds only when `test` does.
pub fn requires_test(predicate: &syn::Meta) -> bool {
    match predicate {
        syn::Meta::Path(path) => path.is_ident("test"),
        syn::Meta::List(list) => {
            let parts = list
                .parse_args_with(
                    syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
                )
                .unwrap_or_default();
            if list.path.is_ident("all") {
                parts.iter().any(requires_test)
            } else if list.path.is_ident("any") {
                !parts.is_empty() && parts.iter().all(requires_test)
            } else {
                false
            }
        }
        syn::Meta::NameValue(_) => false,
    }
}

/// Whether `attrs` compile their item only in a unit-test build.
pub fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<syn::Meta>()
                .is_ok_and(|predicate| requires_test(&predicate))
    })
}

/// The operating systems a platform file's suffix names (ADR 0003).
const PLATFORM_SUFFIXES: [&str; 4] = ["linux", "macos", "windows", "unix"];

/// Whether a module file is test code by its path: a `tests.rs`, a
/// one-platform test file `<source>.<os>.tests.rs` (#1586 point 11), or a
/// file in a `tests` folder.
pub fn tests_path(path: &Path) -> bool {
    path.file_stem().is_some_and(|stem| stem == "tests")
        || platform_tests_path(path)
        || path
            .parent()
            .is_some_and(|parent| parent.components().any(|part| part.as_os_str() == "tests"))
}

/// Whether `path` names a one-platform test file, `<source>.<os>.tests.rs`.
pub fn platform_tests_path(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    name.strip_suffix(".tests.rs")
        .and_then(|stem| stem.rsplit_once('.'))
        .is_some_and(|(source, os)| !source.is_empty() && PLATFORM_SUFFIXES.contains(&os))
}

/// The `#[path = "..."]` an item carries, or the first path a
/// `#[cfg_attr(<predicate>, path = "...")]` can give it.
pub fn path_attribute(attrs: &[syn::Attribute]) -> Option<String> {
    path_attributes(attrs).into_iter().next()
}

/// Every path an item's `#[path = "..."]` and its
/// `#[cfg_attr(<predicate>, path = "...")]` attributes can give it: a module
/// each platform loads from its own file is the same module in each.
pub fn path_attributes(attrs: &[syn::Attribute]) -> Vec<String> {
    attrs
        .iter()
        .filter_map(|attribute| match &attribute.meta {
            syn::Meta::NameValue(pair) if pair.path.is_ident("path") => literal(&pair.value),
            syn::Meta::List(list) if list.path.is_ident("cfg_attr") => list
                .parse_args_with(
                    syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
                )
                .ok()?
                .iter()
                .skip(1)
                .find_map(|meta| match meta {
                    syn::Meta::NameValue(pair) if pair.path.is_ident("path") => {
                        literal(&pair.value)
                    }
                    _ => None,
                }),
            _ => None,
        })
        .collect()
}

fn literal(value: &syn::Expr) -> Option<String> {
    match value {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(path),
            ..
        }) => Some(path.value()),
        _ => None,
    }
}

/// `path` with each `.` and `name/..` taken out, as the module system
/// reads it.
pub fn normal(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

/// The file an out-of-line `mod name;` names: its `#[path]`, read from
/// `folder`, or `name.rs` or `name/mod.rs` in `base`.
pub fn module_file((folder, base): (&Path, &Path), name: &str, path: Option<&str>) -> PathBuf {
    match path {
        Some(path) => normal(&folder.join(path)),
        None if base.join(name).join("mod.rs").exists() => base.join(name).join("mod.rs"),
        None => base.join(format!("{name}.rs")),
    }
}

/// Each file an out-of-line module `name` with `attrs` can be read from,
/// and whether a path attribute chose it: one per path its attributes can
/// give, or the file the module system finds without one.
pub fn module_files(
    (folder, base): (&Path, &Path),
    name: &str,
    attrs: &[syn::Attribute],
) -> Vec<(PathBuf, bool)> {
    let paths = path_attributes(attrs);
    if paths.is_empty() {
        return vec![(module_file((folder, base), name, None), false)];
    }
    paths
        .iter()
        .map(|path| (module_file((folder, base), name, Some(path)), true))
        .collect()
}

/// The folder a module file's own out-of-line modules are read from: its
/// own for a crate root, a `mod.rs` or a file a `#[path]` loaded, and
/// otherwise the folder named after it.
pub fn module_base(file: &Path, by_path: bool) -> PathBuf {
    let folder = file.parent().expect("a source file has a folder");
    let stem = file.file_stem().expect("a source file has a name");
    let root = ["lib", "main", "mod"].iter().any(|name| stem == *name)
        || folder.file_name().is_some_and(|name| name == "bin");
    if root || by_path {
        folder.to_path_buf()
    } else {
        folder.join(stem)
    }
}

/// Each string literal in `tokens`, macro bodies included.
pub fn strings(tokens: proc_macro2::TokenStream, found: &mut Vec<String>) {
    for token in tokens {
        match token {
            proc_macro2::TokenTree::Group(group) => strings(group.stream(), found),
            proc_macro2::TokenTree::Literal(literal) => {
                if let Ok(text) = syn::parse_str::<syn::LitStr>(&literal.to_string()) {
                    found.push(text.value());
                }
            }
            _ => {}
        }
    }
}
