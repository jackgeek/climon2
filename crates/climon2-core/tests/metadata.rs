//! ADR 0005 / #26: append-only compatibility fixtures and pure metadata boundary.
use climon2_core::metadata::SessionMetadata;
use std::path::Path;

const FILE: &str = "550e8400-e29b-41d4-a716-446655440000.pty";
const V1: &[u8] = include_bytes!("goldens/metadata-v1.json");

#[test]
fn linux_process_identity_is_additive_and_rejects_malformed_boot_ids() {
    let mut record: serde_json::Value = serde_json::from_slice(V1).unwrap();
    record["daemon_linux_identity"] = serde_json::json!({
        "boot_id": "d56f4c51-46d4-48b3-aeb5-68aa95558389",
        "start_ticks": 12345
    });
    let read = |record: &serde_json::Value| {
        SessionMetadata::from_json(Path::new(FILE), &serde_json::to_vec(record).unwrap())
    };
    let parsed = read(&record).unwrap();
    assert_eq!(
        parsed.daemon_linux_identity.as_ref().unwrap().start_ticks,
        12345
    );
    let written: serde_json::Value = serde_json::from_slice(&parsed.to_json().unwrap()).unwrap();
    assert_eq!(written, record);
    for invalid in [
        "not-a-boot-id",
        "D56F4C51-46D4-48B3-AEB5-68AA95558389",
        "d56f4c5146d448b3aeb568aa95558389",
    ] {
        record["daemon_linux_identity"]["boot_id"] = serde_json::json!(invalid);
        assert!(read(&record).is_err(), "{invalid}");
    }
    record["daemon_linux_identity"]["boot_id"] =
        serde_json::json!("d56f4c51-46d4-48b3-aeb5-68aa95558389");
    record["daemon_linux_identity"]["start_ticks"] = serde_json::json!(-1);
    assert!(read(&record).is_err());
}

/// #157 / ADR 0005, and COM-02 (codec case) for wire GUIDs: a Linux `boot_id`
/// is accepted, exactly as written, only when it is a canonical lowercase
/// hyphenated GUID of any version, the rule session IDs and wire GUIDs share.
/// Each boundary input (case, length, hyphen positions, hex digits, whitespace
/// and the other spellings a GUID parser accepts) has a hand-written verdict
/// that all three must give.
#[test]
fn adr0005_linux_boot_ids_accept_exactly_the_canonical_guids_session_ids_accept() {
    use climon2_core::{SessionId, wire::Guid};
    let boot_id = |value: &str| {
        let mut record: serde_json::Value =
            serde_json::from_slice(include_bytes!("goldens/metadata-linux-v1.json")).unwrap();
        record["daemon_linux_identity"]["boot_id"] = serde_json::json!(value);
        SessionMetadata::from_json(Path::new(FILE), &serde_json::to_vec(&record).unwrap())
            .ok()
            .and_then(|metadata| metadata.daemon_linux_identity)
            .map(|identity| String::from(identity.boot_id))
    };
    let session_id = |value: &str| value.parse::<SessionId>().ok().map(String::from);
    let wire_guid = |value: &str| value.parse::<Guid>().ok().map(String::from);
    for (value, canonical) in [
        ("d56f4c51-46d4-48b3-aeb5-68aa95558389", true),
        ("00000000-0000-0000-0000-000000000000", true),
        ("ffffffff-ffff-ffff-ffff-ffffffffffff", true),
        ("01234567-89ab-cdef-0123-456789abcdef", true),
        ("d56f4c51-46d4-48b3-aeb5-68aa9555838f", true),
        ("d56f4c51-46d4-48b3-aeb5-68aa9555838F", false),
        ("D56F4C51-46D4-48B3-AEB5-68AA95558389", false),
        ("d56f4c51-46d4-48b3-aeb5-68aa9555838", false),
        ("d56f4c51-46d4-48b3-aeb5-68aa955583890", false),
        ("", false),
        ("d56f4c5-146d4-48b3-aeb5-68aa95558389", false),
        ("d56f4c51-46d-448b3-aeb5-68aa95558389", false),
        ("d56f4c51-46d4-48b-3aeb5-68aa95558389", false),
        ("d56f4c51-46d4-48b3-aeb-568aa95558389", false),
        ("d56f4c51-46d4-48b3-aeb568aa95558389", false),
        ("d56f4c51_46d4_48b3_aeb5_68aa95558389", false),
        ("d56f4c5146d448b3aeb568aa95558389", false),
        ("d56f4c51-46d4-48b3-aeb5-68aa9555838g", false),
        ("+56f4c51-46d4-48b3-aeb5-68aa95558389", false),
        ("d56f4c51-46d4-48b3-aeb5-68aa9555838\u{e9}", false),
        ("{d56f4c51-46d4-48b3-aeb5-68aa95558389}", false),
        ("urn:uuid:d56f4c51-46d4-48b3-aeb5-68aa95558389", false),
        ("d56f4c51-46d4-48b3-aeb5-68aa95558389\n", false),
        (" d56f4c51-46d4-48b3-aeb5-68aa95558389", false),
    ] {
        let accepted = canonical.then(|| value.to_owned());
        assert_eq!(boot_id(value), accepted, "boot ID {value:?}");
        assert_eq!(session_id(value), accepted, "session ID {value:?}");
        assert_eq!(wire_guid(value), accepted, "wire GUID {value:?}");
    }
}

/// #133 / ADR 0005: where a daemon was created is optional and additive. A
/// Linux writer records its machine and PID namespace, macOS and Windows
/// writers their machine only, and older records carry neither.
#[test]
fn adr0005_session_origin_is_additive_and_records_machine_and_pid_namespace() {
    use climon2_core::metadata::{MachineId, SessionOrigin};
    let read = |bytes: &[u8]| SessionMetadata::from_json(Path::new(FILE), bytes).unwrap();
    let machine = |id: &str| Some(id.parse::<MachineId>().unwrap());
    for (bytes, origin) in [
        (V1, None),
        (
            include_bytes!("goldens/metadata-origin-linux-v1.json").as_slice(),
            Some(SessionOrigin {
                machine_id: machine("8f2c4d1e9a7b4c3d8e6f5a4b3c2d1e0f"),
                pid_namespace: Some(4_026_531_836),
            }),
        ),
        (
            include_bytes!("goldens/metadata-origin-windows-v1.json").as_slice(),
            Some(SessionOrigin {
                machine_id: machine("6d1f0c2a-5b3e-4f7a-9c8d-1e2f3a4b5c6d"),
                pid_namespace: None,
            }),
        ),
    ] {
        let metadata = read(bytes);
        assert_eq!(metadata.daemon_origin, origin);
        let written: serde_json::Value =
            serde_json::from_slice(&metadata.to_json().unwrap()).unwrap();
        let golden: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(written, golden);
    }
    let mut record: serde_json::Value = serde_json::from_slice(V1).unwrap();
    record["daemon_origin"] = serde_json::json!({"machine_id": null, "pid_namespace": 7});
    let metadata = read(&serde_json::to_vec(&record).unwrap());
    let origin = SessionOrigin {
        machine_id: None,
        pid_namespace: Some(7),
    };
    assert_eq!(metadata.daemon_origin, Some(origin));
    assert_eq!(
        serde_json::to_value(&metadata).unwrap()["daemon_origin"],
        serde_json::json!({"pid_namespace": 7})
    );
    record["daemon_origin"] = serde_json::Value::Null;
    assert_eq!(
        read(&serde_json::to_vec(&record).unwrap()).daemon_origin,
        None
    );
}

/// #133 / ADR 0005: a malformed origin makes the record unreadable, like any
/// malformed known field. A machine ID is ASCII letters, digits and hyphens.
#[test]
fn adr0005_session_origin_rejects_malformed_machine_ids_and_namespaces() {
    use climon2_core::metadata::MachineId;
    for valid in [
        "8f2c4d1e9a7b4c3d8e6f5a4b3c2d1e0f",
        "6d1f0c2a-5b3e-4f7a-9c8d-1e2f3a4b5c6d",
        "6D1F0C2A-5B3E-4F7A-9C8D-1E2F3A4B5C6D",
        "a",
        "-",
    ] {
        assert_eq!(valid.parse::<MachineId>().unwrap().as_str(), valid);
    }
    let original: serde_json::Value =
        serde_json::from_slice(include_bytes!("goldens/metadata-origin-linux-v1.json")).unwrap();
    let read = |record: &serde_json::Value| {
        SessionMetadata::from_json(Path::new(FILE), &serde_json::to_vec(record).unwrap())
    };
    for (field, invalid) in [
        ("machine_id", serde_json::json!("")),
        ("machine_id", serde_json::json!("8f2c 4d1e")),
        ("machine_id", serde_json::json!("8f2c4d1e\n")),
        ("machine_id", serde_json::json!("8f2c_4d1e")),
        ("machine_id", serde_json::json!("8f2c4d1\u{e9}")),
        ("machine_id", serde_json::json!(42)),
        ("pid_namespace", serde_json::json!(-1)),
        ("pid_namespace", serde_json::json!("4026531836")),
    ] {
        let mut record = original.clone();
        record["daemon_origin"][field] = invalid.clone();
        assert!(read(&record).is_err(), "{field} {invalid}");
    }
    let mut record = original;
    record["daemon_origin"] = serde_json::json!("elsewhere");
    assert!(read(&record).is_err());
}

/// #133 / ADR 0014: when both origins have a stable machine ID, it alone
/// decides whether they are one host, whatever their PID namespaces (WSL2,
/// LXC/LXD, systemd-nspawn and Flatpak get a new one at every start). Without
/// one on either side, the PID namespace decides, both ways round.
#[test]
fn issue133_the_machine_id_decides_and_the_pid_namespace_only_without_one() {
    use climon2_core::metadata::SessionOrigin;
    let origin = |machine: Option<&str>, pid_namespace: Option<u64>| SessionOrigin {
        machine_id: machine.map(|machine| machine.parse().unwrap()),
        pid_namespace,
    };
    let host = origin(Some("aaaa"), Some(1));
    for (other, same) in [
        (origin(Some("aaaa"), Some(1)), true),
        (origin(Some("aaaa"), Some(2)), true),
        (origin(Some("aaaa"), None), true),
        (origin(Some("bbbb"), Some(1)), false),
        (origin(Some("bbbb"), Some(2)), false),
        (origin(None, Some(1)), true),
        (origin(None, Some(2)), false),
        (origin(None, None), false),
    ] {
        assert_eq!(host.is_same_place(&other), same, "{other:?}");
        assert_eq!(other.is_same_place(&host), same, "{other:?}");
    }
    let windows = origin(Some("aaaa"), None);
    assert!(windows.is_same_place(&origin(Some("aaaa"), None)));
    assert!(!windows.is_same_place(&origin(Some("bbbb"), None)));
    assert!(origin(None, None).is_same_place(&origin(None, None)));
}
#[test]
fn adr0005_every_checked_in_golden_is_readable_by_the_current_reader() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/goldens");
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|part| part.to_str()) != Some("json") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let fields: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let filename = format!("{}.pty", fields["session_id"].as_str().unwrap());
        SessionMetadata::from_json(Path::new(&filename), &bytes).unwrap();
    }
}

#[test]
fn adr0005_metadata_paths_are_absolute_cross_os_display_strings_not_native_paths() {
    use climon2_core::metadata::MetadataPath;
    for path in [
        "/",
        "/a/b",
        r"C:\Users\example",
        "C:/",
        "z:/example",
        r"\\server\share\path",
    ] {
        assert_eq!(path.parse::<MetadataPath>().unwrap().as_str(), path);
    }
    for bad in [
        "",
        "relative",
        r"C:relative",
        r"\relative",
        "1:/path",
        r"\\server",
        r"\\server\",
        "\0/absolute",
        "/absolute\0",
    ] {
        assert!(bad.parse::<MetadataPath>().is_err(), "{bad:?}");
    }
}

#[test]
fn adr0005_metadata_requires_a_json_object_not_a_positional_array() {
    let record: serde_json::Value = serde_json::from_slice(V1).unwrap();
    let positional = serde_json::json!([
        record["format_version"],
        record["session_id"],
        record["socket_path"],
        record["daemon_pid"],
        record["daemon_start_time"],
        record["command"],
        record["args"],
        record["cwd"],
        record["depth"],
        record["created_at"],
        record["climon2_version"]
    ]);
    assert!(
        SessionMetadata::from_json(Path::new(FILE), &serde_json::to_vec(&positional).unwrap())
            .is_err()
    );
}

#[test]
fn adr0005_frozen_fields_reject_missing_wrong_types_invalid_values_and_filename_mismatch() {
    let original: serde_json::Value = serde_json::from_slice(V1).unwrap();
    for field in original.as_object().unwrap().keys() {
        let mut missing = original.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert!(
            SessionMetadata::from_json(Path::new(FILE), &serde_json::to_vec(&missing).unwrap())
                .is_err(),
            "{field}"
        );
        let mut mistyped = original.clone();
        mistyped[field] = serde_json::Value::Bool(true);
        assert!(
            SessionMetadata::from_json(Path::new(FILE), &serde_json::to_vec(&mistyped).unwrap())
                .is_err(),
            "{field}"
        );
    }
    for (field, invalid) in [
        ("format_version", serde_json::json!(0)),
        ("format_version", serde_json::json!(4_294_967_296_u64)),
        ("depth", serde_json::json!(0)),
        ("depth", serde_json::json!(-1)),
        ("daemon_pid", serde_json::json!(4_294_967_296_u64)),
        ("daemon_start_time", serde_json::json!(-1)),
        ("socket_path", serde_json::json!("relative.sock")),
        ("cwd", serde_json::json!("")),
        (
            "session_id",
            serde_json::json!("550E8400-E29B-41D4-A716-446655440000"),
        ),
        ("climon2_version", serde_json::json!("../0.1.0")),
        ("created_at", serde_json::json!("2026-10-28T07:21:02Z")),
        ("args", serde_json::json!(["valid", 3])),
    ] {
        let mut invalid_record = original.clone();
        invalid_record[field] = invalid;
        assert!(
            SessionMetadata::from_json(
                Path::new(FILE),
                &serde_json::to_vec(&invalid_record).unwrap()
            )
            .is_err(),
            "{field}"
        );
    }
    for filename in [
        "550e8400-e29b-41d4-a716-446655440001.pty",
        "550e8400-e29b-41d4-a716-446655440000.json",
        "not-a-guid.pty",
        "550e8400-e29b-41d4-a716-446655440000.pty.new",
    ] {
        assert!(SessionMetadata::from_json(Path::new(filename), V1).is_err());
    }
    assert!(SessionMetadata::from_json(Path::new(FILE), b"{").is_err());
}

#[test]
fn adr0005_display_is_lossy_only_and_never_used_as_runtime_argv() {
    use climon2_core::metadata::DisplayCommand;
    use std::{ffi::OsString, path::PathBuf};
    let command = OsString::from("command with spaces");
    let args = vec![OsString::from("a\nb"), OsString::from("日本語")];
    let cwd = std::env::current_dir().unwrap().join("some directory");
    let display = DisplayCommand::from_runtime(&command, &args, &cwd).unwrap();
    assert_eq!(display.command, "command with spaces");
    assert_eq!(display.args, ["a\nb", "日本語"]);
    assert_eq!(PathBuf::from(display.cwd.as_str()), cwd);
    assert_eq!(args[1], OsString::from("日本語"));
    assert!(DisplayCommand::from_runtime(&command, &args, Path::new("relative")).is_err());
}

#[test]
fn adr0005_append_only_goldens_include_future999_and_unknown_fields() {
    for (bytes, version, depth) in [
        (V1, 1, 1),
        (
            include_bytes!("goldens/metadata-v999.json").as_slice(),
            999,
            13,
        ),
    ] {
        let metadata = SessionMetadata::from_json(Path::new(FILE), bytes).unwrap();
        assert_eq!(metadata.format_version.get(), version);
        assert_eq!(metadata.depth.get(), depth);
        let written = metadata.to_json().unwrap();
        let object: serde_json::Value = serde_json::from_slice(&written).unwrap();
        let fields = object.as_object().unwrap();
        assert_eq!(fields.len(), 11);
        assert!(fields["daemon_start_time"].is_u64());
        assert_eq!(fields["args"].as_array().unwrap().len(), 2);
        assert_eq!(
            SessionMetadata::from_json(Path::new(FILE), &written).unwrap(),
            metadata
        );
    }
}
