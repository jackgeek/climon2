//! Library layer (#75, #84): the installed client library
//! (`libclimon2_client.dylib` on macOS, `libclimon2_client.so` on Linux),
//! loaded by the `climon2-library-host` fixture through the shared validated
//! loader (`climon2_platform::library`), which opens it with
//! `dlopen(RTLD_NOW | RTLD_LOCAL)`, and observed through the frozen
//! revision-1 C ABI, never through Rust calls, static linking or a mock
//! table. In archive mode this is the exact release archive's library.

#[allow(dead_code)]
mod support;

use climon2_core::{
    config::{Admission, Limits, RelayLimits},
    native::{self, Requirements},
};
use climon2_embed::admission::{self, Amount, Capacity, Holder, Ledger};
use climon2_test_term::{copy_executable, output_within};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};
use support::{
    LIBRARY, Package, TIMEOUT,
    library::{VERSION, archive, home, host, library, observe},
};

const SUCCESS: u64 = 0;
const UNSUPPORTED_REVISION: u64 = 1;
const INVALID_ARGUMENT: u64 = 2;
const ORIGIN_LIBRARY: u64 = 1;
const MIB: u64 = 1024 * 1024;

/// The version folder name, which is the library's release identity.
fn version_folder(library: &Path) -> &str {
    library
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
}

/// LIB-01 Library case (absolute exact-release load; same-release instances
/// share one load): the loader accepts the installed library, loaded by
/// absolute path with eager local resolution, which returns revision 1's
/// immutable description. Its release text is exactly the version folder name,
/// it advertises exactly the families it relays (#93: core, passive monitor
/// entry and titles; #94: focus; #95: status; #98: notifications and
/// progress, so every revision-1 family), its requirements are present and within the
/// default reservations, and a second bootstrap returns the same description.
/// A second load of the version shares the first, and the process has loaded
/// that one client library file.
#[test]
fn installed_library_describes_revision_one_with_its_version_identity() {
    let package = Package::new();
    let home = home(&package);
    let library = library(&home, VERSION);
    let report = observe(host(&home, VERSION, package.isolation.home()));
    assert_eq!(report["status"], SUCCESS, "{report:#}");
    assert_eq!(report["output"], "set");
    assert_eq!(report["image"], library.to_str().unwrap());
    assert_eq!(report["description_image"], library.to_str().unwrap());
    assert_eq!(report["stable"], true);
    assert_eq!(report["shared"], true);
    assert_eq!(report["images"], json!([library]));
    let description = &report["description"];
    assert_eq!(description["revision"], 1);
    assert_eq!(description["reserved"], 0);
    assert_eq!(description["release"], version_folder(&library));
    assert_eq!(
        description["capabilities"],
        json!({
            "null": false,
            "count": 10,
            "tokens": ["daemon-wire-v1", "monitor-v1", "title-v1", "status-v1",
                       "notification-v1", "progress-v1", "focus-v1", "break-v1",
                       "clipboard-v1", "annotations-v1"],
        })
    );
    assert_within_default_reservations(&description["requirements"]);
    package.assert_clean();
}

/// Present, and within the default reservations: every requirement fits the
/// default `monitor.limits` reservations
/// (docs/for-humans/behaviour/monitor/operational-limits.md), so a default-configured monitor
/// admits the release without raising a reservation. Resources every
/// instance needs (owner stack, local allocation, notification descriptor)
/// are nonzero; workers need stacks, and a release starts none (#1222).
fn assert_within_default_reservations(requirements: &Value) {
    let field = |name: &str| requirements[name].as_u64().unwrap();
    assert!(field("release_bytes") <= 64 * MIB, "{requirements}");
    assert!(
        (1..=64 * MIB).contains(&field("instance_bytes")),
        "{requirements}"
    );
    assert!(
        (1..=2 * MIB).contains(&field("owner_stack_bytes")),
        "{requirements}"
    );
    assert_eq!(field("workers"), 0, "{requirements}");
    assert!(field("worker_stack_bytes") <= 2 * MIB, "{requirements}");
    // Windows' measured 9 each (#388) with 25% headroom, which the default
    // reservations hold, on every platform (#679).
    assert_eq!(field("instance_descriptors"), 12, "{requirements}");
    assert_eq!(field("load_descriptors"), 12, "{requirements}");
    assert_eq!(field("reserved"), 0, "{requirements}");
}

/// The requirements `package`'s installed library describes, with `fault`
/// selecting the hooked library's `CLIMON2_LIBRARY_FAULT`.
fn described(package: &Package, fault: Option<&str>) -> Requirements {
    let mut command = host(&home(package), VERSION, package.isolation.home());
    if let Some(fault) = fault {
        command.env("CLIMON2_LIBRARY_FAULT", fault);
    }
    let report = observe(command);
    let requirements = &report["description"]["requirements"];
    let field = |name: &str| requirements[name].as_u64().unwrap();
    let count = |name: &str| u32::try_from(field(name)).unwrap();
    Requirements {
        release_bytes: field("release_bytes"),
        instance_bytes: field("instance_bytes"),
        owner_stack_bytes: field("owner_stack_bytes"),
        worker_stack_bytes: field("worker_stack_bytes"),
        workers: count("workers"),
        instance_descriptors: count("instance_descriptors"),
        load_descriptors: count("load_descriptors"),
        reserved: count("reserved"),
    }
}

/// How many sessions of one release with `requirements` fit `settings`,
/// each client created with `limits`, beside what the program holds
/// `outside` admission and within an operating system's limit of
/// `descriptors`; and what the next one is short of.
fn admitted(
    settings: &Admission,
    limits: &native::Limits,
    requirements: &Requirements,
    outside: Amount,
    descriptors: u64,
) -> (u32, String) {
    let headroom = u64::from(settings.descriptor_headroom);
    let capacity = Capacity {
        bytes: settings.total_bytes - outside.bytes,
        descriptors: descriptors - headroom - outside.descriptors,
    };
    let mut ledger = Ledger::<u32>::default();
    let release = Holder::Release(VERSION.parse().unwrap());
    let shared = admission::qualified(settings, requirements);
    ledger.hold(&[(release, shared)], capacity).unwrap();
    let client = admission::instance(settings, requirements, limits).unwrap();
    for sessions in 0.. {
        let held = ledger.hold(&[(Holder::Instance(sessions), client.amount)], capacity);
        if let Err(short) = held {
            assert!(ledger.bytes() <= capacity.bytes);
            return (sessions, short);
        }
    }
    unreachable!("some session is refused")
}

/// LIM-04 (#1222): how many sessions the installed library's requirements
/// let the default limits admit, and which limit the next one meets, beside
/// the same library needing the two workers it reserved before. Everything
/// reserved stays within `memory.total_bytes`. Memory is short first,
/// unless the monitor's soft descriptor limit is below what 97 sessions
/// take, as a limit of 1,024 is.
#[test]
fn default_limits_admit_97_sessions_where_reserved_workers_admitted_55() {
    const PLENTY: u64 = 1 << 20;
    let package = Package::new();
    let now = described(&package, None);
    let before = Requirements { workers: 2, ..now };

    // The monitor holds its parser beside its reservations.
    let parser = Amount {
        bytes: 2 * MIB,
        descriptors: 0,
    };
    let limits = Limits::default();
    let monitor = |requirements: &Requirements, descriptors: u64| {
        let (settings, library) = (limits.admission(), limits.library());
        admitted(&settings, &library, requirements, parser, descriptors)
    };
    let memory = |needed: u64, available: u64| {
        format!("not enough memory: {needed} bytes needed, {available} bytes available")
    };
    assert_eq!(monitor(&before, PLENTY), (55, memory(9_699_328, 1_310_720)));
    assert_eq!(monitor(&now, PLENTY), (97, memory(5_505_024, 786_432)));
    // 64 of headroom, 12 for the release and 12 for each session.
    assert_eq!(monitor(&now, 64 + 12 + 97 * 12).0, 97);
    let descriptors = "not enough file descriptors: 12 needed, 0 available";
    assert_eq!(
        monitor(&now, 64 + 12 + 97 * 12 - 12),
        (96, descriptors.into())
    );
    assert_eq!(monitor(&before, 1024).0, 55);
    assert_eq!(monitor(&now, 1024), (79, descriptors.into()));

    // A relay holds its listener and, for one hub monitor, the connection's
    // socket, one read and its largest record.
    let link = Amount {
        bytes: 16_384 + MIB,
        descriptors: 2,
    };
    let limits = RelayLimits::default();
    let relay = |requirements: &Requirements| {
        let (settings, library) = (limits.admission(), limits.library());
        admitted(&settings, &library, requirements, link, PLENTY)
    };
    assert_eq!(relay(&before), (20, memory(9_699_328, 6_275_072)));
    assert_eq!(relay(&now), (36, memory(5_505_024, 2_080_768)));
    package.assert_clean();
}

/// LIB-02 Fault (#1222; hooked library only): a process whose fault makes
/// `run` start a worker is told of that one worker, and one with any other
/// fault of none, so the library never starts a worker it did not state.
#[test]
fn installed_library_states_the_worker_a_fault_starts() {
    if archive() {
        return;
    }
    let package = Package::new();
    for (fault, workers) in [
        ("worker", 1),
        ("stall-cleanup", 1),
        ("joined-worker", 1),
        ("wire-ids:1", 0),
    ] {
        let stated = described(&package, Some(fault)).workers;
        assert_eq!(stated, workers, "{fault}");
    }
    package.assert_clean();
}

/// LIB-02 Library case (unsupported revision): any revision other than 1 is
/// rejected with `CM1_UNSUPPORTED_REVISION` and a null description, and null
/// output storage is `CM1_INVALID_ARGUMENT`, before any instance exists.
#[test]
fn installed_library_rejects_other_revisions_without_a_description() {
    let package = Package::new();
    let report = observe(host(&home(&package), VERSION, package.isolation.home()));
    for revision in [0u64, 2, u32::MAX.into()] {
        assert!(
            report["other_revisions"]
                .as_array()
                .unwrap()
                .contains(&json!({
                    "revision": revision,
                    "status": UNSUPPORTED_REVISION,
                    "output": "null",
                })),
            "{report:#}"
        );
    }
    assert_eq!(report["null_output_status"], INVALID_ARGUMENT);
    package.assert_clean();
}

/// DOC-01 named case (implemented table versus the frozen call rules): all
/// eleven function-table entries exist. A null handle or output pointer, the
/// one invalid address the library can detect, fails with
/// `CM1_INVALID_ARGUMENT`, library origin, zero reserved fields and a
/// nonempty stable error code and message; failed calls clear their output
/// structs and notification writes -1.
#[test]
fn installed_library_table_rejects_null_arguments() {
    let package = Package::new();
    let report = observe(host(&home(&package), VERSION, package.isolation.home()));
    let functions = &report["description"]["functions"];
    let entries = functions["entries"].as_object().unwrap();
    let names = [
        "create",
        "run",
        "destroy",
        "submit",
        "drain",
        "release_delivery",
        "shutdown",
        "release_communication",
        "release_control",
        "notification",
        "snapshot",
    ];
    assert_eq!(entries.len(), names.len(), "{functions:#}");
    for name in names {
        let entry = &entries[name];
        assert_eq!(entry["code"], INVALID_ARGUMENT, "{name}: {entry}");
        assert_eq!(entry["reserved"], 0, "{name}: {entry}");
        assert_eq!(entry["origin"], ORIGIN_LIBRARY, "{name}: {entry}");
        assert_eq!(entry["error_reserved"], 0, "{name}: {entry}");
        assert_eq!(entry["error_code"], "invalid_argument", "{name}");
        assert!(!entry["message"].as_str().unwrap().is_empty(), "{name}");
    }
    for name in ["create", "run", "drain", "snapshot"] {
        assert_eq!(entries[name]["output"], "zeroed", "{name}");
    }
    assert_eq!(entries["notification"]["descriptor"], -1);
    assert_eq!(
        functions["null_outputs"],
        json!({
            "create": INVALID_ARGUMENT,
            "run": INVALID_ARGUMENT,
            "drain": INVALID_ARGUMENT,
            "notification": INVALID_ARGUMENT,
            "snapshot": INVALID_ARGUMENT,
        })
    );
    package.assert_clean();
}

/// LIB-01 Library case: `current` names another version folder, and valid
/// copies of the library sit there, in the working directory and on
/// `LD_LIBRARY_PATH` (Linux) and `DYLD_FALLBACK_LIBRARY_PATH` (macOS).
/// Loading by absolute version path still maps the requested file, and only
/// that one: the system loader's lookup, which the library relies on but
/// cannot change, so only a loader or host change fails it; the Linux release
/// checks reject the library properties through which a lookup could bind
/// another release. The library's own part is its identity: it answers from
/// its own image with its own folder's release, not the one `current` names.
#[test]
fn installed_library_loads_by_absolute_version_path_whatever_current_cwd_and_search_paths() {
    let package = Package::private();
    let home = home(&package);
    let library = library(&home, VERSION);
    let misplaced = self::library(&home, "0.0.1");
    let private = home.path().parent().unwrap();
    let directory = private.join("working directory");
    let search = private.join("search path");
    for decoy in [&misplaced, &directory.join(LIBRARY), &search.join(LIBRARY)] {
        fs::create_dir_all(decoy.parent().unwrap()).unwrap();
        copy_executable(&library, decoy);
    }
    fs::write(home.path().join("current"), "0.0.1\n").unwrap();
    let mut ambient = host(&home, VERSION, &directory);
    ambient
        .env("DYLD_FALLBACK_LIBRARY_PATH", &search)
        .env("LD_LIBRARY_PATH", &search);
    let report = observe(ambient);
    assert_eq!(report["status"], SUCCESS, "{report:#}");
    assert_eq!(report["image"], library.to_str().unwrap());
    assert_eq!(report["description_image"], library.to_str().unwrap());
    assert_eq!(report["description"]["release"], version_folder(&library));
    assert_eq!(report["images"], json!([library]));
    package.assert_clean();
}

/// LIB-02 Library case (wrong release; missing library; no substituted
/// release): `current` names 0.0.1, whose folder holds a copy of the
/// installed library, which describes its own compiled-in release, not
/// 0.0.1. Loading 0.0.1 is refused as the wrong release, naming the release
/// the copy describes, and that refused copy stays loaded; the installed
/// library of the release it describes is not loaded instead. A version
/// folder without a library is refused as a missing library, and nothing is
/// loaded.
#[test]
fn installed_library_of_another_release_or_none_is_refused_without_substitution() {
    let package = Package::private();
    let home = home(&package);
    let library = library(&home, VERSION);
    let misplaced = self::library(&home, "0.0.1");
    fs::create_dir(misplaced.parent().unwrap()).unwrap();
    copy_executable(&library, &misplaced);
    let missing = self::library(&home, "0.0.2");
    fs::create_dir(missing.parent().unwrap()).unwrap();
    fs::write(home.path().join("current"), "0.0.1\n").unwrap();
    let report = observe(host(&home, "0.0.1", package.isolation.home()));
    assert_eq!(report["error"]["failure"], "WrongRelease", "{report:#}");
    let message = report["error"]["message"].as_str().unwrap();
    let described = format!("release \"{}\", not 0.0.1", version_folder(&library));
    assert!(message.contains(&described), "{message}");
    assert_eq!(report["images"], json!([misplaced]));
    let report = observe(host(&home, "0.0.2", package.isolation.home()));
    assert_eq!(report["error"]["failure"], "MissingLibrary", "{report:#}");
    let message = report["error"]["message"].as_str().unwrap();
    assert!(message.contains(missing.to_str().unwrap()), "{message}");
    assert_eq!(report["images"], json!([]));
    package.assert_clean();
}

/// A private directory beside the build's other test scratch.
fn scratch() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("library-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap()
}

/// LIB-01 Library case on Linux (the user's loader environment, library
/// embedding): `LD_PRELOAD` and `LD_AUDIT` name an audit library that accepts
/// every interface version, `LD_LIBRARY_PATH` names a directory and
/// `GLIBC_TUNABLES` sets a malloc tunable. The installed library still loads
/// from its absolute version path, and the four variables are exactly as they
/// were: the loader neither clears them nor refuses to load because they are
/// set.
#[cfg(target_os = "linux")]
#[test]
fn installed_library_loads_under_the_users_loader_environment() {
    let package = Package::new();
    let home = home(&package);
    let library = library(&home, VERSION);
    let scratch = scratch();
    let directory = scratch.path().canonicalize().unwrap();
    let source = directory.join("audit.c");
    fs::write(
        &source,
        "unsigned la_version(unsigned version) { return version; }\n",
    )
    .unwrap();
    let audit = directory.join("libclimon2_audit.so");
    let output = output_within(
        Command::new("cc")
            .args(["-shared", "-fPIC", "-o"])
            .arg(&audit)
            .arg(&source),
        TIMEOUT,
    );
    assert!(output.status.success(), "{output:?}");
    let audit = audit.to_str().unwrap();
    let variables = [
        ("LD_PRELOAD", audit),
        ("LD_AUDIT", audit),
        ("LD_LIBRARY_PATH", directory.to_str().unwrap()),
        ("GLIBC_TUNABLES", "glibc.malloc.tcache_count=7"),
    ];
    let mut host = host(&home, VERSION, &directory);
    host.envs(variables);
    let report = observe(host);
    assert_eq!(report["status"], SUCCESS, "{report:#}");
    assert_eq!(report["images"], json!([library]));
    for (name, value) in variables {
        assert_eq!(report["environment"][name], value, "{name}");
    }
    package.assert_clean();
}

/// LIB-01 Library case on macOS (exact lookup prevails over
/// `DYLD_LIBRARY_PATH`; owner decision on #84): dyld looks for the library's
/// file name in every `DYLD_LIBRARY_PATH` directory before it opens an
/// absolute path, so a copy of the library there is what it loads. The loader
/// finds with `dladdr` that the loaded image is not the requested file and
/// refuses the substitute, naming it; the substitute it opened stays loaded.
#[cfg(target_os = "macos")]
#[test]
fn installed_library_substituted_through_dyld_library_path_is_refused() {
    let package = Package::new();
    let home = home(&package);
    let library = library(&home, VERSION);
    let scratch = scratch();
    let search = scratch.path().canonicalize().unwrap();
    let decoy = search.join(LIBRARY);
    copy_executable(&library, &decoy);
    let mut substituted = host(&home, VERSION, &search);
    substituted.env("DYLD_LIBRARY_PATH", &search);
    let report = observe(substituted);
    assert_eq!(report["error"]["failure"], "SubstitutedImage", "{report:#}");
    let message = report["error"]["message"].as_str().unwrap();
    assert!(message.contains(library.to_str().unwrap()), "{message}");
    assert!(message.contains(decoy.to_str().unwrap()), "{message}");
    assert_eq!(report["images"], json!([decoy]));
    package.assert_clean();
}

/// LIB-01 Fault case on macOS (an adversarial decoy without the bootstrap;
/// owner decision on #84): when the file dyld loaded through `DYLD_LIBRARY_PATH`
/// lacks `climon2_client_get_interface`, `dladdr` cannot name it, so the
/// refusal lists every loaded image with the library's file name, the main
/// executable included. The host runs as a copy named like the library
/// outside the search path, so the refusal names that copy first, then the
/// decoy, in dyld's load order.
#[cfg(target_os = "macos")]
#[test]
fn substitute_without_a_bootstrap_is_refused_naming_every_loaded_image_of_its_name() {
    use climon2_test_term::bin_path;
    use support::library::host_at;
    let package = Package::new();
    let home = home(&package);
    let library = library(&home, VERSION);
    let scratch = scratch();
    let scratch = scratch.path().canonicalize().unwrap();
    let search = scratch.join("search");
    let hosts = scratch.join("host");
    fs::create_dir(&search).unwrap();
    fs::create_dir(&hosts).unwrap();
    let source = scratch.join("decoy.c");
    fs::write(&source, "int climon2_decoy_without_a_bootstrap;\n").unwrap();
    let decoy = search.join(LIBRARY);
    let output = output_within(
        Command::new("cc")
            .arg("-dynamiclib")
            .arg("-o")
            .arg(&decoy)
            .arg(&source),
        TIMEOUT,
    );
    assert!(output.status.success(), "{output:?}");
    let named_host = hosts.join(LIBRARY);
    copy_executable(&bin_path("climon2-library-host"), &named_host);
    let mut substituted = host_at(&named_host, &home, VERSION, &scratch);
    substituted.env("DYLD_LIBRARY_PATH", &search);
    let report = observe(substituted);
    assert_eq!(report["error"]["failure"], "SubstitutedImage", "{report:#}");
    let message = report["error"]["message"].as_str().unwrap();
    assert!(message.contains(library.to_str().unwrap()), "{message}");
    let expected = format!(
        "loaded a file of the same name ({}, {}) instead",
        named_host.display(),
        decoy.display()
    );
    assert!(message.contains(&expected), "{message}");
    assert_eq!(report["images"], json!([named_host, decoy]));
    package.assert_clean();
}
