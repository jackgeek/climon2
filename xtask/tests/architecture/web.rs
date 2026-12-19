//! ADR 0024: the third-party crates the web monitor may link.

use super::{Dependency, HEADLESS, Package, interface_violations, metadata, sample_crate};

/// The web monitor's package (ADR 0011), in the workspace since #1325.
const WEB: &str = "climon2-web";

/// ADR 0024: every third-party crate the web monitor's shipped code and
/// build script may depend on, each from crates.io, with what it is trusted
/// for. A crate new to the workspace is added only by amending the ADR. A
/// crate the workspace already links elsewhere is added here and to the
/// ADR's second table by the ticket that needs it, where a reviewer sees it.
const WEB_ALLOWLIST: &[&str] = &[
    // HTTP: reads a request's first line and headers. The web monitor
    // writes its own answers.
    "httparse",
    // WebSocket: everything after the upgrade.
    "tungstenite",
    // The web monitor's own cryptography, RustCrypto's: checking a
    // browser's and a passkey's ECDSA P-256 signature, signing for a push
    // service, and Web Push's key agreement and AES-128-GCM.
    "p256",
    "aes-gcm",
    // The outbound HTTPS request to a push service, with rustls and the
    // certificate roots compiled in. TLS's cryptography library, AWS-LC,
    // comes with it and is never named by the web monitor itself.
    "ureq",
    // A passkey's attestation object and public key.
    "ciborium",
    "coset",
    // The pairing QR code, drawn in the terminal.
    "qrcode",
    // Already linked elsewhere in the workspace: JSON, and the base64url
    // text that carries bytes inside it.
    "serde",
    "serde_json",
    "base64",
    // Already linked elsewhere in the workspace: the records of the web
    // monitor's log, written as every other climon2 program writes its own.
    "tracing",
    // Already linked elsewhere in the workspace: RustCrypto's key
    // derivation, HMAC-SHA-256 and SHA-256, and random bytes from the
    // operating system.
    "hkdf",
    "hmac",
    "sha2",
    "getrandom",
];

/// The crates ADR 0024 brings into the workspace for the web monitor alone:
/// its first table.
const WEB_ONLY: &[&str] = &[
    "httparse",
    "tungstenite",
    "p256",
    "aes-gcm",
    "ureq",
    "ciborium",
    "coset",
    "qrcode",
];

/// ADR 0024: the features a crate is built with, where the record fixes
/// them: these alone, and no default feature.
const WEB_FEATURES: &[(&str, &[&str])] = &[
    // No TLS of its own.
    ("tungstenite", &["handshake"]),
    // Signatures, key agreement and keys drawn from the operating system.
    // No reader of key files, no serialisation.
    ("p256", &["ecdsa", "ecdh", "getrandom"]),
    // AES alone. It draws no randomness of its own.
    ("aes-gcm", &["aes"]),
    // No other TLS library or certificate check, no compression, no cookies.
    ("ureq", &["rustls"]),
    // No image library.
    ("qrcode", &[]),
];

fn recorded_features(name: &str) -> Option<&'static [&'static str]> {
    let fixed = WEB_FEATURES.iter().find(|(fixed, _)| *fixed == name);
    fixed.map(|(_, features)| *features)
}

/// The record of the decision, which names the same crates in two tables.
const RECORD: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../docs/adr/0024-web-monitor-links-a-closed-list-of-crates.md"
);

/// Where a crate from crates.io comes from, as `cargo metadata` names it.
const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// ADR 0024: each third-party crate `package` depends on that is outside
/// `allowlist`, that does not come from crates.io, or that is built with
/// other features than the record fixes for it. Build dependencies count,
/// because they run on the machine that builds a release. Dev-dependencies
/// link only into its tests.
fn web_violations(package: &Package, allowlist: &[&str]) -> Vec<String> {
    let shipped = |dependency: &&Dependency| {
        dependency.path.is_none() && dependency.kind.as_deref() != Some("dev")
    };
    let broken = |dependency: &Dependency| {
        if !allowlist.contains(&dependency.name.as_str()) {
            Some("outside the list")
        } else if dependency.source.as_deref() != Some(CRATES_IO) {
            Some("not from crates.io")
        } else if recorded_features(&dependency.name).is_some_and(|features| {
            // A manifest may name the same features in any order.
            let named = |feature| dependency.features.iter().any(|built| built == feature);
            let same = dependency.features.len() == features.len() && features.iter().all(named);
            dependency.uses_default_features || !same
        }) {
            Some("not built with the recorded features alone")
        } else {
            None
        }
    };
    package
        .dependencies
        .iter()
        .filter(shipped)
        .filter_map(|dependency| Some((dependency, broken(dependency)?)))
        .map(|(dependency, rule)| format!("{} -> {}: {rule}", package.name, dependency.name))
        .collect()
}

/// The crates each table of `record` names, table by table: a row names
/// its crate in backticks in its first cell.
fn recorded_crates(record: &str) -> Vec<Vec<String>> {
    let mut tables: Vec<Vec<String>> = Vec::new();
    // Whether the table being read has named a crate yet.
    let mut named = false;
    for line in record.lines() {
        if !line.starts_with('|') {
            named = false;
        } else if let Some((name, _)) = line
            .strip_prefix("| `")
            .and_then(|rest| rest.split_once('`'))
        {
            if !named {
                tables.push(Vec::new());
                named = true;
            }
            tables.last_mut().expect("a table").push(name.to_owned());
        }
    }
    tables
}

/// ADR 0024: the guard's list and the record cannot drift apart. The record
/// is where the owner approves a crate, so one added here alone fails.
#[test]
fn the_guard_and_the_record_name_the_same_crates() {
    let record = std::fs::read_to_string(RECORD).expect("ADR 0024");
    let tables = recorded_crates(&record);
    let [new, already] = tables.as_slice() else {
        panic!("ADR 0024 has two tables of crates: {tables:?}");
    };
    assert_eq!(new, WEB_ONLY);
    assert_eq!([new.as_slice(), already.as_slice()].concat(), WEB_ALLOWLIST);
}

#[test]
fn recorded_crates_are_the_first_cells_of_each_table() {
    let record = "# Title\n\nProse names `tokio` and `hyper`.\n\n\
        | Crate | Version | Why |\n|---|---|---|\n\
        | `one` | 1.0 | Not `other`. |\n| `two` | 0.2 | |\n\n\
        - A list names `three`.\n\n\
        | Crate | Trusted for |\n|---|---|\n| `four` | JSON. |\n\n\
        | Setting | Default |\n|---|---|\n| plain | `five` |\n";
    assert_eq!(recorded_crates(record), [vec!["one", "two"], vec!["four"]]);
    assert_eq!(recorded_crates("No table.\n"), [[""; 0]; 0]);
}

/// ADR 0024: the web monitor links only the recorded crates. The package
/// joined the workspace with #1325.
#[test]
fn the_web_monitor_links_only_the_recorded_crates() {
    let packages = metadata().packages;
    let web = packages.iter().find(|package| package.name == WEB);
    let web = web.expect("the web monitor's package");
    assert_eq!(web_violations(web, WEB_ALLOWLIST), [""; 0]);
}

/// ADR 0024: a sample crate that breaks one rule is rejected for that rule
/// and for no other.
#[test]
fn web_guard_rejects_each_sample_crate_for_its_own_rule() {
    const CLEAN: &[(&str, &str)] = &[("src/lib.rs", "")];
    const SAMPLE_LIST: &[&str] = &[
        "httparse",
        "qrcode",
        "ureq",
        "tungstenite",
        "p256",
        "aes-gcm",
    ];
    for (manifest, violation) in [
        (
            "[dependencies]\ntokio = \"1\"\n",
            "sample -> tokio: outside the list",
        ),
        (
            "[dependencies]\nhttparse = \"1\"\nhyper = \"1\"\n",
            "sample -> hyper: outside the list",
        ),
        // Spec #1300, Programs and crates (#1325): the web monitor never
        // depends on Ratatui, in a terminal or out of one.
        (
            "[dependencies]\nratatui = \"0.30\"\n",
            "sample -> ratatui: outside the list",
        ),
        (
            "[dependencies]\nhttparse = \"1\"\nratatui = { version = \"0.30\", default-features = false }\n",
            "sample -> ratatui: outside the list",
        ),
        // TLS's own cryptography library reaches the web monitor through
        // `ureq` alone: the web monitor never names it.
        (
            "[dependencies]\nhttparse = \"1\"\nrenamed = { package = \"aws-lc-rs\", version = \"1\" }\n",
            "sample -> aws-lc-rs: outside the list",
        ),
        (
            "[dependencies]\nring = { version = \"0.17\", optional = true }\n",
            "sample -> ring: outside the list",
        ),
        (
            "[build-dependencies]\nflate2 = \"1\"\n",
            "sample -> flate2: outside the list",
        ),
        (
            "[target.'cfg(windows)'.dependencies]\nschannel = \"0.1\"\n",
            "sample -> schannel: outside the list",
        ),
        (
            "[dependencies]\nhttparse = { git = \"https://example.invalid/httparse\" }\n",
            "sample -> httparse: not from crates.io",
        ),
        (
            "[dependencies]\nhttparse = { version = \"1\", registry-index = \"https://example.invalid/index\" }\n",
            "sample -> httparse: not from crates.io",
        ),
        // Its default features bring an image library.
        (
            "[dependencies]\nqrcode = \"0.15\"\n",
            "sample -> qrcode: not built with the recorded features alone",
        ),
        (
            "[dependencies]\nqrcode = { version = \"0.15\", default-features = false, features = [\"svg\"] }\n",
            "sample -> qrcode: not built with the recorded features alone",
        ),
        (
            "[dependencies]\nureq = { version = \"3\", default-features = false, features = [\"rustls\", \"platform-verifier\"] }\n",
            "sample -> ureq: not built with the recorded features alone",
        ),
        (
            "[dependencies]\nureq = { version = \"3\", features = [\"rustls\"] }\n",
            "sample -> ureq: not built with the recorded features alone",
        ),
        (
            "[dependencies]\ntungstenite = { version = \"0.30\", default-features = false }\n",
            "sample -> tungstenite: not built with the recorded features alone",
        ),
        // Its default features bring readers of key files.
        (
            "[dependencies]\np256 = \"0.14\"\n",
            "sample -> p256: not built with the recorded features alone",
        ),
        (
            "[dependencies]\np256 = { version = \"0.14\", default-features = false, features = [\"ecdsa\", \"ecdh\", \"getrandom\", \"pem\"] }\n",
            "sample -> p256: not built with the recorded features alone",
        ),
        // Fewer features than the record names is another build too.
        (
            "[dependencies]\np256 = { version = \"0.14\", default-features = false, features = [\"ecdsa\", \"ecdh\"] }\n",
            "sample -> p256: not built with the recorded features alone",
        ),
        // As many features as the record names, and another TLS library.
        (
            "[dependencies]\nureq = { version = \"3\", default-features = false, features = [\"native-tls\"] }\n",
            "sample -> ureq: not built with the recorded features alone",
        ),
        (
            "[dependencies]\naes-gcm = \"0.11\"\n",
            "sample -> aes-gcm: not built with the recorded features alone",
        ),
    ] {
        let (_directory, package) = sample_crate(manifest, CLEAN);
        assert_eq!(
            web_violations(&package, SAMPLE_LIST),
            [violation],
            "{manifest}"
        );
    }
}

/// ADR 0024: the guard accepts every recorded crate, the workspace's own
/// crates and whatever the tests alone link, so that it fails only for a
/// broken rule.
#[test]
fn web_guard_accepts_the_recorded_crates_and_test_only_ones() {
    let listed: String = WEB_ALLOWLIST
        .iter()
        .map(|name| match recorded_features(name) {
            // In another order than the record's, which is no other build.
            Some(features) => format!(
                "{name} = {{ version = \"*\", default-features = false, features = {:?} }}\n",
                features.iter().rev().collect::<Vec<_>>()
            ),
            None => format!("{name} = \"*\"\n"),
        })
        .collect();
    let manifest = format!(
        "[dependencies]\n{listed}climon2-platform = {{ path = \"platform\" }}\n\
         [build-dependencies]\nserde_json = \"1\"\n\
         [dev-dependencies]\naws-lc-rs = \"1\"\ntempfile = \"3\"\n"
    );
    let files = [
        ("src/lib.rs", ""),
        (
            "platform/Cargo.toml",
            "[package]\nname = \"climon2-platform\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        ),
        ("platform/src/lib.rs", ""),
    ];
    let (_directory, package) = sample_crate(&manifest, &files);
    assert_eq!(
        package.dependencies.len(),
        WEB_ALLOWLIST.len() + 4,
        "every dependency of the sample is read"
    );
    assert_eq!(web_violations(&package, WEB_ALLOWLIST), [""; 0]);
}

/// ADR 0024 and ADR 0011, rule 1: the monitor library and client embedding
/// may still link none of the crates brought in for the web monitor.
#[test]
fn headless_packages_may_link_none_of_the_web_monitors_crates() {
    for name in WEB_ONLY {
        assert!(WEB_ALLOWLIST.contains(name), "{name} is recorded");
    }
    let listed: String = WEB_ONLY
        .iter()
        .map(|name| format!("{name} = \"*\"\n"))
        .collect();
    let (_directory, mut package) =
        sample_crate(&format!("[dependencies]\n{listed}"), &[("src/lib.rs", "")]);
    for (headless, allowed) in HEADLESS {
        for name in WEB_ONLY {
            assert!(!allowed.contains(name), "{headless} allows {name}");
        }
        package.name = (*headless).to_owned();
        let mut rejected = interface_violations(&package);
        rejected.sort();
        let mut expected: Vec<_> = WEB_ONLY
            .iter()
            .map(|name| format!("{headless} -> {name}"))
            .collect();
        expected.sort();
        assert_eq!(rejected, expected);
    }
}
