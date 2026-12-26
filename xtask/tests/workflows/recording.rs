//! #2415: a provider script is recorded from a real provider program by a
//! contributor, on purpose. No workflow, gate or agent tool runs the command.

use std::{fs, path::Path};

const COMMAND: &str = "climon2-provider-record";

/// The files under `folder` that name the recording command.
fn naming(folder: &Path, found: &mut Vec<String>) {
    for entry in fs::read_dir(folder).expect("read folder") {
        let path = entry.expect("folder entry").path();
        if path.is_dir() {
            naming(&path, found);
        } else if String::from_utf8_lossy(&fs::read(&path).expect("read file")).contains(COMMAND) {
            found.push(path.display().to_string());
        }
    }
}

#[test]
fn no_gate_records_from_a_real_provider() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let manual = root.join("docs/for-humans/development.md");
    assert!(fs::read_to_string(manual).unwrap().contains(COMMAND));
    let mut found = Vec::new();
    for folder in [".github", "tools", "xtask/src"] {
        naming(&root.join(folder), &mut found);
    }
    assert!(found.is_empty(), "{found:#?}");
}
