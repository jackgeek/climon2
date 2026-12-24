//! What the browser filter passes ([`crate::filter`]), written down for the
//! page's own tests (WTERM-02). The pinned emulator of the page reads each
//! line of `page/tests/filtered.txt` in `page/tests/emulator.test.ts`, which
//! holds that it never comes to read a string sequence. So the filter is
//! judged by the program that it protects, and not only by a model of it.
//!
//! The file is generated: `CLIMON2_FILTERED=write cargo test -p climon2-web
//! filtered` writes it anew.
use crate::filter::Filter;
use std::{collections::BTreeSet, fmt::Write as _, fs, path::Path};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/page/tests/filtered.txt");

/// Bytes of each kind that a terminal reads differently after an Escape,
/// and bytes that begin and end strings, and characters of two bytes.
const KINDS: &[u8] = b"\x07\x18\x1b\n]P[\\a\xc2\x9d";

/// What passes of every run of three of [`KINDS`], each followed by what
/// would be a string if an Escape were still waiting: each once, in
/// hexadecimal.
fn passed() -> String {
    let mut runs: Vec<Vec<u8>> = vec![Vec::new()];
    for _ in 0..3 {
        let longer = runs
            .iter()
            .flat_map(|run| KINDS.iter().map(move |kind| [&run[..], &[*kind]].concat()));
        runs = longer.collect();
    }
    let passed: BTreeSet<Vec<u8>> = runs
        .iter()
        .map(|run| Filter::default().pass(&[&run[..], b"]0;t\x07_\\x"].concat()))
        .collect();
    passed.iter().fold(String::new(), |mut lines, bytes| {
        for byte in bytes {
            write!(lines, "{byte:02x}").unwrap();
        }
        lines + "\n"
    })
}

#[test]
fn wterm_02_the_pages_tests_have_what_the_filter_passes() {
    let passed = passed();
    if std::env::var("CLIMON2_FILTERED").as_deref() == Ok("write") {
        fs::write(FILE, &passed).unwrap();
    }
    let written = fs::read_to_string(Path::new(FILE)).unwrap_or_default();
    assert!(
        written == passed,
        "page/tests/filtered.txt is not what the filter passes: write it anew with \
         CLIMON2_FILTERED=write cargo test -p climon2-web filtered"
    );
}
