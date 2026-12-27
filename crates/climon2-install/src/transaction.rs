use crate::Payload;
use crate::payload::{EXECUTABLE, mode};
use crate::platform::Lock;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The reserved staging directory is the only recovery/cleanup scope.
/// Field order matters: `Drop` removes staging before the lock is released.
pub(crate) struct Stage {
    root: PathBuf,
    _lock: Lock,
}

impl Stage {
    pub(crate) fn new(home: &Path) -> io::Result<Self> {
        let lock = super::platform::lock(home)?;
        let root = home.join(".climon2-install-stage");
        remove_stage(&root)?;
        fs::create_dir(&root)?;
        Ok(Self { root, _lock: lock })
    }

    pub(crate) fn copy_payload(&self, payload: &Payload) -> io::Result<()> {
        fs::create_dir(self.version())?;
        self.copy_companions(payload)?;
        fs::copy(&payload.launcher, self.launcher())?;
        fs::write(self.current(), format!("{}\n", payload.version()))?;
        Ok(())
    }

    fn copy_companions(&self, payload: &Payload) -> io::Result<()> {
        for (name, source) in &payload.companions {
            copy_as(source, &self.version().join(name), mode(name))?;
            #[cfg(feature = "test-hooks")]
            crate::hooks::checkpoint(&format!("copy-{name}"))?;
        }
        set_mode(&self.version(), EXECUTABLE)
    }

    pub(crate) fn version(&self) -> PathBuf {
        self.root.join("version")
    }

    pub(crate) fn launcher(&self) -> PathBuf {
        self.root.join(crate::LAUNCHER)
    }

    pub(crate) fn current(&self) -> PathBuf {
        self.root.join("current")
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn copy_as(source: &Path, staged: &Path, mode: u32) -> io::Result<()> {
    fs::copy(source, staged)?;
    set_mode(staged, mode)
}

/// Gives `path` the permissions `mode` whatever the user's umask and the
/// payload's own are: climon2 starts no plugin from a folder or a file that
/// a group may write.
fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

fn remove_stage(root: &Path) -> io::Result<()> {
    match fs::remove_dir_all(root) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
