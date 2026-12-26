//! #2126: `tools/std-licences.py` collects the licence texts of the standard
//! library that `xtask/src/licences.rs` puts into every archive. It runs here
//! against a small made-up toolchain, with stand-ins for `cargo` and `rustc`.
#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const TARGETS: [&str; 4] = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
];
const NOTICES: &str = r#"<html><head><title>Notices</title></head>
<h2>In-tree files</h2>
<p><b>File/Directory:</b> <code>unicode.rs</code></p>
<p><b>License:</b> Unicode-3.0</p>
<p><b>Copyright:</b> Unicode &#38; others</p>
<h2 id="out-of-tree-dependencies">Out-of-tree dependencies</h2>
<p><b>License:</b> GPL-2.0-only</p>"#;

fn write(path: impl AsRef<Path>, text: &str) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A made-up toolchain whose `std` is built from its own source and, except on
/// Windows, from the crate `reader`.
struct Toolchain {
    scratch: tempfile::TempDir,
}

impl Toolchain {
    fn new() -> Self {
        let toolchain = Self {
            scratch: tempfile::tempdir().unwrap(),
        };
        let at = |path: &str| toolchain.path(path);
        for target in TARGETS {
            let mut crates = vec!["std", "test"];
            let mut tree = format!("std v0.0.0 ({})\n", at("library/std").display());
            if !target.contains("windows") {
                crates.push("reader");
                tree += "reader v1.0.0\nreader v1.0.0 (*)\n";
            }
            for name in crates {
                let file = format!("sysroot/lib/rustlib/{target}/lib/lib{name}-0123abcd.rlib");
                write(at(&file), "");
            }
            write(at(&format!("tree-{target}")), &tree);
        }
        let library = "sysroot/lib/rustlib/src/rust/library";
        write(
            at(&format!("{library}/std/src/lib.rs")),
            "// Copyright 2015 Somebody\n// Their terms\n\nfn code() {}\n// Another comment\n",
        );
        write(
            at(&format!("{library}/std/src/more.rs")),
            "/* An aside */\nfn code() {}\n    // Copyright 2015 Somebody\n    // Their terms\n",
        );
        write(
            at(&format!("{library}/std/tests/a.rs")),
            "// Copyright of a test\n",
        );
        write(at(&format!("{library}/math/LICENSE.txt")), "Math terms\n");
        write(at("sysroot/share/doc/rust/COPYRIGHT-library.html"), NOTICES);
        write(
            at("sysroot/share/doc/rust/licenses/Unicode-3.0.txt"),
            "Unicode terms\n",
        );
        write(
            at("registry/reader/LICENSE-MIT"),
            "Reader terms\r\nMore\r\n",
        );
        write(at("registry/reader/src/license.rs"), "fn licence() {}\n");
        for file in ["COPYRIGHT", "LICENSE-APACHE", "LICENSE-MIT"] {
            write(
                at(&format!("upstream/c0ffee/{file}")),
                &format!("Rust's {file}\n"),
            );
        }
        let package = |name: &str, version: &str, source: Value, manifest: PathBuf| {
            json!({"name": name, "version": version, "license": "MIT OR Apache-2.0",
                   "source": source, "manifest_path": manifest})
        };
        let registry = || json!("registry+https://github.com/rust-lang/crates.io-index");
        let packages = [
            package(
                "std",
                "0.0.0",
                Value::Null,
                at(&format!("{library}/std/Cargo.toml")),
            ),
            package(
                "reader",
                "1.0.0",
                registry(),
                at("registry/reader/Cargo.toml"),
            ),
            package(
                "unused",
                "1.0.0",
                registry(),
                at("registry/unused/Cargo.toml"),
            ),
        ];
        write(at("metadata"), &json!({ "packages": packages }).to_string());
        toolchain.program(
            "rustc",
            r#"case "$*" in
--version) echo 'rustc 1.2.3 (c0ffee 2026-01-01)' ;;
-vV) echo 'commit-hash: c0ffee' ;;
*) echo "$HERE/sysroot" ;;
esac"#,
        );
        toolchain.program(
            "cargo",
            r#"if [ "$1" = metadata ]; then exec cat "$HERE/metadata"; fi
while [ "$1" != --target ]; do shift; done
exec cat "$HERE/tree-$2""#,
        );
        toolchain
    }

    fn path(&self, path: &str) -> PathBuf {
        self.scratch.path().join(path)
    }

    fn program(&self, name: &str, script: &str) {
        let path = self.path("bin").join(name);
        write(&path, &format!("#!/bin/sh\n{script}\n"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn collect(&self) -> Output {
        let path = std::env::var("PATH").unwrap();
        Command::new("python3")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/std-licences.py"))
            .arg("--upstream")
            .arg(format!("file://{}", self.path("upstream").display()))
            .arg("--out")
            .arg(self.path("texts"))
            .env("PATH", format!("{}:{path}", self.path("bin").display()))
            .env("HERE", self.scratch.path())
            .output()
            .unwrap()
    }

    /// What the tool says when it refuses to collect.
    fn refusal(&self) -> String {
        let output = self.collect();
        assert!(!output.status.success());
        assert!(!self.path("texts").exists());
        String::from_utf8(output.stderr).unwrap()
    }

    /// Every file under the folder it wrote, sorted, but the index.
    fn texts(&self) -> Vec<(String, String)> {
        let root = self.path("texts");
        let mut folders = vec![root.clone()];
        let mut texts = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if !path.ends_with("index.json") {
                    let name = path.strip_prefix(&root).unwrap().to_str().unwrap();
                    texts.push((name.to_owned(), fs::read_to_string(&path).unwrap()));
                }
            }
        }
        texts.sort();
        texts
    }
}

#[test]
fn it_collects_the_texts_of_the_library_and_of_the_crates_it_is_built_from() {
    let toolchain = Toolchain::new();
    // What an earlier toolchain left goes.
    write(toolchain.path("texts/old-1.0.0/LICENSE"), "Old terms\n");
    let output = toolchain.collect();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let notices = "In-tree files\nFile/Directory: unicode.rs\nLicense: Unicode-3.0\n\
                   Copyright: Unicode & others\n";
    let in_source = "std/src/lib.rs:\n// Copyright 2015 Somebody\n// Their terms\n\n\
                     std/src/more.rs:\n// Copyright 2015 Somebody\n    // Their terms\n";
    let expected = [
        ("reader-1.0.0/LICENSE-MIT", "Reader terms\nMore\n"),
        ("std-1.2.3/COPYRIGHT", "Rust's COPYRIGHT\n"),
        ("std-1.2.3/COPYRIGHT-in-source.txt", in_source),
        ("std-1.2.3/COPYRIGHT-library.txt", notices),
        ("std-1.2.3/LICENSE-APACHE", "Rust's LICENSE-APACHE\n"),
        ("std-1.2.3/LICENSE-MIT", "Rust's LICENSE-MIT\n"),
        ("std-1.2.3/library/math/LICENSE.txt", "Math terms\n"),
        ("std-1.2.3/licenses/Unicode-3.0.txt", "Unicode terms\n"),
    ];
    let expected = expected.map(|(name, text)| (name.to_owned(), text.to_owned()));
    assert_eq!(toolchain.texts(), expected);
    let index = fs::read_to_string(toolchain.path("texts/index.json")).unwrap();
    let reader = json!({"name": "reader", "version": "1.0.0", "license": "MIT OR Apache-2.0",
        "targets": [TARGETS[0], TARGETS[1], TARGETS[3]]});
    let std = json!({"name": "std", "version": "1.2.3",
        "license": "(Apache-2.0 OR MIT) AND Unicode-3.0", "targets": TARGETS});
    assert_eq!(
        serde_json::from_str::<Value>(&index).unwrap(),
        json!({"rustc": "rustc 1.2.3 (c0ffee 2026-01-01)", "crates": [reader, std]})
    );
}

/// The library's own lock file says what it is built from. The installed
/// library says whether that was read with the features it was built with.
#[test]
fn it_refuses_a_list_that_is_not_the_installed_library_s() {
    let toolchain = Toolchain::new();
    let folder = "sysroot/lib/rustlib/x86_64-unknown-linux-gnu/lib";
    write(toolchain.path(folder).join("libzlib_rs-0123.rlib"), "");
    let refusal = toolchain.refusal();
    assert!(
        refusal.contains(
            "for x86_64-unknown-linux-gnu the library holds ['reader', 'std', 'zlib_rs'], \
             not ['reader', 'std']"
        ),
        "{refusal}"
    );
}

#[test]
fn it_says_which_part_of_the_toolchain_is_not_installed() {
    let toolchain = Toolchain::new();
    let rustlib = toolchain.path("sysroot/lib/rustlib");
    fs::remove_dir_all(rustlib.join("x86_64-apple-darwin")).unwrap();
    assert!(
        toolchain
            .refusal()
            .contains("rustup target add x86_64-apple-darwin")
    );
    fs::remove_dir_all(rustlib.join("src")).unwrap();
    assert!(
        toolchain
            .refusal()
            .contains("rustup component add rust-src")
    );
}
