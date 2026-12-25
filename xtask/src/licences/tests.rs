use super::*;
use serde_json::json;

const MIT: &str = "Copyright 2020 A Holder\n\nPermission is hereby granted, free of charge, to any\n\
                   person obtaining a copy of this software\n";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

/// Whether `text` lists a crate `name` at some version.
fn names(text: &str, name: &str) -> bool {
    text.lines().any(|line| {
        let version = line
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix(' '));
        version.is_some_and(|version| version.starts_with(|first: char| first.is_ascii_digit()))
    })
}

/// #2084: the check that every crate in every archive has its licence text,
/// whichever system runs it, so a new dependency without one fails a pull
/// request.
#[test]
fn every_archive_has_the_licence_text_of_each_crate_built_into_it() {
    use release::{LINUX_TARGETS, MACOS_TARGETS, PACKAGES, WINDOWS_PACKAGES, WINDOWS_TARGET};
    let make = |packages, targets| text(root(), packages, targets).unwrap();
    let linux = make(PACKAGES, LINUX_TARGETS);
    let macos = make(PACKAGES, MACOS_TARGETS);
    let windows = make(WINDOWS_PACKAGES, &[WINDOWS_TARGET]);
    for text in [&linux, &macos, &windows] {
        for shipped in ["ratatui", "serde", "sha2", "tracing"] {
            assert!(names(text, shipped), "{shipped}");
        }
        // A procedural macro and what it needs, a build and a test dependency.
        for tool in ["serde_derive", "syn", "autocfg", "saphyr-parser"] {
            assert!(!names(text, tool), "{tool}");
        }
        assert!(!text.contains("climon2-core"));
    }
    for (name, on) in [
        ("nix", [true, true, false]),
        ("windows-sys", [false, false, true]),
    ] {
        assert_eq!([&linux, &macos, &windows].map(|text| names(text, name)), on);
    }
    assert_eq!(linux, make(PACKAGES, LINUX_TARGETS));
}

#[test]
fn the_file_shows_no_path_of_the_machine_and_only_lf_line_endings() {
    let text = text(root(), release::PACKAGES, release::LINUX_TARGETS).unwrap();
    assert!(!text.contains('\r'));
    assert!(!text.contains(root().to_str().unwrap()));
    assert!(!text.contains(".cargo"));
}

/// A crate's folder in `scratch` that holds `files`, and its metadata.
fn package(scratch: &Path, licence: &str, files: &[(&str, &str)]) -> Value {
    let folder = scratch.join("crate");
    for (name, text) in files {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    json!({"license": licence, "manifest_path": folder.join("Cargo.toml")})
}

fn sample() -> Crate {
    Crate {
        name: "sample".into(),
        version: "1.2.3".into(),
    }
}

fn no_library() -> Standard {
    Standard {
        compiler: "rustc 0.0.0".into(),
        crates: BTreeMap::new(),
        runtime: BTreeMap::new(),
    }
}

/// `licensed` on a crate that declares `licence` and holds `files`, with
/// `supplied` as the text the repository supplies, rendered.
fn made(licence: &str, files: &[(&str, &str)], supplied: Option<&str>) -> Result<String, String> {
    let scratch = tempfile::tempdir().unwrap();
    let package = package(scratch.path(), licence, files);
    if let Some(text) = supplied {
        fs::write(scratch.path().join("sample-1.2.3.txt"), text).unwrap();
    }
    licensed(&package, &sample(), scratch.path())
        .map(|licensed| render(&[(sample(), licensed)].into(), &no_library()))
        .map_err(|error| error.to_string())
}

fn refused(licence: &str) -> Result<String, String> {
    Err(format!(
        "sample 1.2.3 ships no full text of its licence, {licence}. If it does and the licence \
         is new here, add its words to FULL_TEXTS in xtask/src/licences.rs. If not, put the text \
         its upstream repository has in pins/crate-licences/sample-1.2.3.txt, under a first line \
         `Source: https://…`"
    ))
}

#[test]
fn a_crate_without_the_full_text_of_its_licence_is_refused() {
    let source = ("src/license.rs", MIT);
    assert_eq!(made("MIT", &[source], None), refused("MIT"));
    // A file that only names the licence, as typenum's `LICENSE` does.
    let stub = ("LICENSE", "MIT OR Apache-2.0");
    assert_eq!(
        made("MIT OR Apache-2.0", &[stub], None),
        refused("MIT OR Apache-2.0")
    );
    let one = ("LICENSE", MIT);
    assert_eq!(
        made("(MIT OR Apache-2.0) AND Unicode-3.0", &[one], None),
        refused("Unicode-3.0")
    );
    // A licence whose words the check does not know yet.
    let list = ("LICENSE", "Community Data License Agreement");
    assert_eq!(
        made("CDLA-Permissive-2.0", &[list], None),
        refused("CDLA-Permissive-2.0")
    );
}

#[test]
fn a_supplied_text_stands_in_and_names_its_source() {
    let source = "https://example.invalid/LICENSE";
    let text = made("MIT", &[], Some(&format!("Source: {source}\n\n{MIT}"))).unwrap();
    assert!(text.contains(&format!("\nsample 1.2.3\n    MIT\n    {source}: text 1\n")));
    assert!(text.ends_with(&format!("\nText 1\n\n{MIT}")), "{text}");
    let error = made("MIT", &[], Some(MIT)).unwrap_err();
    assert!(
        error.ends_with("sample-1.2.3.txt does not begin with a line `Source: https://…`"),
        "{error}"
    );
}

#[test]
fn every_text_of_a_crate_is_kept_once_and_with_lf_line_endings() {
    let crlf = format!("\u{feff}{}", MIT.replace('\n', "\r\n"));
    let files = [
        ("LICENSE-MIT", MIT),
        ("COPYRIGHT", "Copyright 2020 A Holder"),
        ("src/theirs/License.txt", crlf.as_str()),
        ("LICENSES/Other.txt", "Other terms"),
    ];
    let text = made("MIT/Apache-2.0", &files, None).unwrap();
    let list = "\nsample 1.2.3\n    MIT/Apache-2.0\n    COPYRIGHT: text 1\n    \
                LICENSE-MIT: text 2\n    LICENSES/Other.txt: text 3\n    \
                src/theirs/License.txt: text 2\n";
    assert!(text.contains(list), "{text}");
    assert_eq!(text.matches("Permission is hereby granted").count(), 1);
}

/// Cargo's message that it compiled `id` into the file `path`.
fn message(id: &str, path: &Path) -> String {
    json!({"reason": "compiler-artifact", "package_id": id, "filenames": [path]}).to_string() + "\n"
}

#[test]
fn a_crate_the_build_compiled_must_be_in_the_file() {
    let target = Path::new("build").join("target");
    let registry = "registry+https://github.com/rust-lang/crates.io-index";
    let messages = [
        message(
            &format!("{registry}#sample@1.2.3"),
            &target.join("libsample.rlib"),
        ),
        // For the build host, the workspace's own, and no file at all.
        message(
            &format!("{registry}#syn@2.0.0"),
            Path::new("build/release/libsyn.rlib"),
        ),
        message(
            "path+file:///w/crates/climon2-core#0.1.0",
            &target.join("libcore.rlib"),
        ),
        "{\"reason\":\"build-finished\",\"success\":true}\n".into(),
    ]
    .concat();
    let text = made("MIT", &[("LICENSE", MIT)], None).unwrap();
    verify_crates(&text, &messages, &target).unwrap();
    let other = text.replace("sample 1.2.3", "sample 1.2.30");
    assert_eq!(
        verify_crates(&other, &messages, &target)
            .unwrap_err()
            .to_string(),
        "THIRD-PARTY-LICENSES.txt lacks sample 1.2.3, which the release build compiled"
    );
    let elsewhere = Path::new("elsewhere");
    assert_eq!(
        verify_crates(&text, &messages, elsewhere)
            .unwrap_err()
            .to_string(),
        "the build reported no third-party crate in elsewhere"
    );
}

/// #2126: every archive also holds the texts of the standard library, and of
/// the crates it is built from for the archive's own targets. This fails on a
/// pull request that changes the pinned toolchain and not the texts.
#[test]
fn every_archive_has_the_texts_of_the_standard_library_it_links() {
    use release::{LINUX_TARGETS, MACOS_TARGETS, PACKAGES, WINDOWS_PACKAGES, WINDOWS_TARGET};
    let library = |packages, targets| {
        let text = text(root(), packages, targets).unwrap();
        let (_, library) = text.split_once("The programs also hold the Rust").unwrap();
        library.to_owned()
    };
    let linux = library(PACKAGES, LINUX_TARGETS);
    let macos = library(PACKAGES, MACOS_TARGETS);
    let windows = library(WINDOWS_PACKAGES, &[WINDOWS_TARGET]);
    for library in [&linux, &macos, &windows] {
        for linked in ["std", "hashbrown", "rustc-demangle"] {
            assert!(names(library, linked), "{linked}");
        }
        // Of code within the library's own source: Rust's, libm's, Unicode's.
        for notice in [
            "Copyright (c) The Rust Project Contributors",
            "Copyright \u{a9} 2005-2020 Rich Felker, et al.",
            "Copyright (c) 2005 David Schultz <das@FreeBSD.ORG>",
            "Copyright \u{a9} 1991-2024 Unicode, Inc.",
        ] {
            assert!(library.contains(notice), "{notice}");
        }
        // Only the library's own tests, and systems no archive is for, use these.
        for unused in ["getopts", "rand", "wasi"] {
            assert!(!names(library, unused), "{unused}");
        }
    }
    // On Windows the system itself reads the symbols of a backtrace.
    for reader in ["addr2line", "gimli", "miniz_oxide", "object"] {
        let named = [&linux, &macos, &windows].map(|library| names(library, reader));
        assert_eq!(named, [true, true, false], "{reader}");
    }
}

/// #2214: Microsoft's C runtime, which only the Windows programs hold, has code
/// of others in it that asks for its notice. Nothing the linker adds on Linux
/// or macOS does.
#[test]
fn the_windows_archive_has_the_notices_of_others_in_the_c_runtime() {
    use release::{LINUX_TARGETS, MACOS_TARGETS, PACKAGES, WINDOWS_PACKAGES, WINDOWS_TARGET};
    let make = |packages, targets| text(root(), packages, targets).unwrap();
    let windows = make(WINDOWS_PACKAGES, &[WINDOWS_TARGET]);
    let (_, runtime) = windows
        .split_once("parts of Microsoft's C runtime")
        .unwrap();
    for (name, notice) in [
        (
            "win-libm",
            "Copyright (c) 2002-2019 Advanced Micro Devices, Inc.",
        ),
        (
            "vcruntime-strchr",
            "Copyright (C) 2009-2010 Intel Corporation.",
        ),
    ] {
        assert!(names(runtime, name), "{name}");
        assert!(runtime.contains(notice), "{notice}");
    }
    for targets in [LINUX_TARGETS, MACOS_TARGETS] {
        assert!(!make(PACKAGES, targets).contains("C runtime"));
    }
}

/// A repository whose checked-in texts belong to the compiler `rustc 1.2.3`
/// and cover one target, `here`.
fn repository() -> tempfile::TempDir {
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join(STANDARD);
    fs::create_dir_all(folder.join("sample-1.2.3")).unwrap();
    fs::write(folder.join("sample-1.2.3/LICENSE"), MIT).unwrap();
    let sample =
        json!({"name": "sample", "version": "1.2.3", "license": "MIT", "targets": ["here"]});
    let index = json!({"rustc": "rustc 1.2.3", "crates": [sample]});
    fs::write(folder.join("index.json"), index.to_string()).unwrap();
    let runtime = scratch.path().join(RUNTIME);
    fs::create_dir_all(runtime.join("added-4")).unwrap();
    fs::write(runtime.join("added-4/LICENSE"), MIT).unwrap();
    let added = json!({"name": "added", "version": "4", "license": "MIT", "targets": ["here"]});
    let index = json!({"rustc": "rustc 1.2.3", "crates": [added]});
    fs::write(runtime.join("index.json"), index.to_string()).unwrap();
    scratch
}

fn standard_error(root: &Path, compiler: &str, targets: &[&str]) -> String {
    let made = standard(root, compiler, targets);
    made.err().expect("no texts are made").to_string()
}

#[test]
fn texts_of_another_toolchain_than_the_pinned_one_are_refused() {
    let repository = repository();
    let root = repository.path();
    let library = standard(root, "rustc 1.2.3", &["here"]).unwrap();
    assert_eq!(library.crates.keys().collect::<Vec<_>>(), [&sample()]);
    assert_eq!(
        standard_error(root, "rustc 1.2.4", &["here"]),
        "pins/std-licences holds the licence texts for rustc 1.2.3, but the compiler is rustc \
         1.2.4. Collect its texts with `python3 tools/std-licences.py`"
    );
    // #2214: collecting the library's texts alone does not settle the linker's.
    let index = root.join(STANDARD).join("index.json");
    let newer = fs::read_to_string(&index).unwrap();
    fs::write(&index, newer.replace("rustc 1.2.3", "rustc 1.2.4")).unwrap();
    assert_eq!(
        standard_error(root, "rustc 1.2.4", &["here"]),
        "pins/runtime-licences holds the licence texts for rustc 1.2.3, but the compiler is \
         rustc 1.2.4. Read the linker maps again, as docs/for-humans/distribution.md says, then \
         correct that folder and its index.json"
    );
}

#[test]
fn a_target_or_a_crate_of_the_standard_library_without_texts_is_refused() {
    let repository = repository();
    let root = repository.path();
    assert_eq!(
        standard_error(root, "rustc 1.2.3", &["here", "there"]),
        "pins/std-licences holds no texts for there: add it to TARGETS in \
         tools/std-licences.py and run that"
    );
    fs::remove_file(root.join(STANDARD).join("sample-1.2.3/LICENSE")).unwrap();
    assert_eq!(
        Err(standard_error(root, "rustc 1.2.3", &["here"])),
        refused("MIT")
    );
}

#[test]
fn the_texts_of_the_standard_library_follow_the_crates_and_share_their_numbers() {
    let repository = repository();
    let library = standard(repository.path(), "rustc 1.2.3", &["here"]).unwrap();
    let mut own = licensed_mit();
    own.texts[0].1 = MIT.trim_matches('\n').into();
    own.texts
        .insert(0, ("COPYRIGHT".into(), "Copyright 2020 A Holder".into()));
    let text = render(&[(sample(), own)].into(), &library);
    let (crates, rest) = text.split_once("The programs also hold the Rust").unwrap();
    assert!(
        crates.contains("\nsample 1.2.3\n    MIT\n    COPYRIGHT: text 1\n    LICENSE: text 2\n")
    );
    assert!(rest.contains("\nrustc 1.2.3,\n"), "{rest}");
    assert!(
        rest.contains("\nsample 1.2.3\n    MIT\n    LICENSE: text 2\n"),
        "{rest}"
    );
    assert!(
        rest.contains("C runtime. These parts of it are the\nwork of others, as found in the versions named.\n\nadded 4\n    MIT\n    LICENSE: text 2\n"),
        "{rest}"
    );
    assert_eq!(text.matches("Permission is hereby granted").count(), 1);
}

/// `verify` holds the archive's file to the standard library of the compiler
/// that built it, for every target an archive is for.
#[test]
fn a_file_without_the_texts_of_the_standard_library_is_refused() {
    use release::{LINUX_TARGETS, MACOS_TARGETS, WINDOWS_TARGET};
    let build = Path::new("build");
    let id = "registry+https://github.com/rust-lang/crates.io-index#sample@1.2.3";
    let compiler = compiler(root()).unwrap();
    for target in [LINUX_TARGETS, MACOS_TARGETS, &[WINDOWS_TARGET]].concat() {
        let messages = message(id, &build.join(target).join("libsample.rlib"));
        let check = |text: &str| {
            verify(root(), text, &messages, build, target).map_err(|error| error.to_string())
        };
        let library = standard(root(), &compiler, &[target]).unwrap();
        let crates = [(sample(), licensed_mit())].into();
        let whole = render(&crates, &library);
        check(&whole).unwrap();
        let named: Vec<_> = library.crates.keys().map(Crate::to_string).collect();
        let added: Vec<_> = library.runtime.keys().map(Crate::to_string).collect();
        let lacks = |crates: &str| {
            Err(format!(
                "THIRD-PARTY-LICENSES.txt lacks the texts of {crates}, which {compiler} and \
                 its linker put into programs for {target}"
            ))
        };
        assert_eq!(
            check(&render(&crates, &no_library())),
            lacks(&[named.clone(), added].concat().join(", "))
        );
        // It names the crate, but one of its texts was cut.
        let cut = whole.replace("Rich Felker", "");
        assert_eq!(check(&cut), lacks(named.last().unwrap()));
        // It holds the texts, but does not name the crate.
        let unnamed = whole.replace("\nstd 1.", "\nstd 9.");
        assert_eq!(check(&unnamed), lacks(named.last().unwrap()));
        // It lacks one of the build's own crates.
        let other = whole.replace("sample 1.2.3", "sample 1.2.30");
        assert_eq!(
            check(&other),
            Err(
                "THIRD-PARTY-LICENSES.txt lacks sample 1.2.3, which the release build compiled"
                    .into()
            )
        );
    }
}

fn licensed_mit() -> Licensed {
    Licensed {
        expression: "MIT".into(),
        texts: vec![("LICENSE".into(), MIT.into())],
    }
}

#[test]
fn every_crate_without_its_texts_is_named_at_once() {
    let problem = |text: &str| Err(io::Error::other(text.to_owned()));
    let made = [
        problem("one"),
        Ok((sample(), licensed_mit())),
        problem("two"),
    ];
    let error = every(made.into_iter())
        .err()
        .expect("two crates lack a text");
    assert_eq!(error.to_string(), "one\ntwo");
}
