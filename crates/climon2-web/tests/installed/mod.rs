//! The web monitor these tests run, where it can start.
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

/// This package's own web monitor, as Cargo built it.
pub const BUILT: &str = env!("CARGO_BIN_EXE_climon2-web");

/// This package's own web monitor in a version folder, as an installed one
/// is: it starts nowhere else, because that is where it finds the client
/// libraries of its sessions.
pub static WEB: LazyLock<PathBuf> = LazyLock::new(|| {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("web-monitor")
        .join(env!("CARGO_PKG_VERSION"));
    fs::create_dir_all(&folder).unwrap();
    let web = folder.join("climon2-web");
    // Another process of these tests may do the same, or run the copy.
    let copy = folder.join(format!("copy-{}", std::process::id()));
    fs::copy(BUILT, &copy).unwrap();
    fs::rename(copy, &web).unwrap();
    web
});
