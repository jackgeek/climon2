//! The machine, from systemd's `/etc/machine-id`, which survives reboots unlike
//! the boot ID, and the PID namespace, as the inode of `/proc/self/ns/pid`. A
//! PID namespace that cannot be read is an error.
//!
//! Only a stable machine ID is recorded (ADR 0014). A machine without one (as
//! in many container images), or whose ID does not survive a reboot (the
//! transient one systemd mounts from `/run/machine-id` over
//! `/etc/machine-id`, or one on the tmpfs or overlay root of a live system),
//! is told apart by its PID namespace alone.
use climon2_core::metadata::{MachineId, SessionOrigin};
use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// Where Linux reads its origin from: the system's files, or a unit test's.
#[derive(Clone, Debug)]
struct Sources {
    /// systemd's machine ID, `/etc/machine-id`.
    machine_id: PathBuf,
    /// This process's mounts, `/proc/self/mountinfo`.
    mountinfo: PathBuf,
    /// This process's PID namespace, `/proc/self/ns/pid`.
    pid_namespace: PathBuf,
}

pub(super) fn here() -> io::Result<SessionOrigin> {
    current_at(&Sources {
        machine_id: "/etc/machine-id".into(),
        mountinfo: "/proc/self/mountinfo".into(),
        pid_namespace: PID_NAMESPACE.into(),
    })
}

/// This process's PID namespace.
const PID_NAMESPACE: &str = "/proc/self/ns/pid";

pub(super) fn pid_namespace() -> io::Result<Option<u64>> {
    Ok(Some(fs::metadata(PID_NAMESPACE)?.ino()))
}

/// The origin `sources` describe, read now.
fn current_at(sources: &Sources) -> io::Result<SessionOrigin> {
    let pid_namespace = fs::metadata(&sources.pid_namespace)?.ino();
    Ok(SessionOrigin {
        machine_id: machine_id(&sources.machine_id).filter(|_| !transient(&sources.mountinfo)),
        pid_namespace: Some(pid_namespace),
    })
}

/// systemd's machine ID: 32 hex digits. Anything else, such as the
/// `uninitialized` a first boot writes, is no stable machine ID.
fn machine_id(path: &Path) -> Option<MachineId> {
    let text = fs::read_to_string(path).ok()?;
    let id = text.trim();
    let hex = id.len() == 32 && id.chars().all(|digit| digit.is_ascii_hexdigit());
    hex.then(|| id.parse().ok())?
}

/// The mount points that can hold `/etc/machine-id`: the file itself, the
/// folder it is in, and the root.
const HOLDERS: [&str; 3] = ["/etc/machine-id", "/etc", "/"];
/// File systems whose contents do not survive a reboot as they are: systemd's
/// transient ID on the tmpfs at `/run`, and the tmpfs or overlay root of a
/// live system, which writes a fresh ID there at every boot.
const VOLATILE: [&str; 2] = ["tmpfs", "overlay"];

/// Whether `/etc/machine-id` is not stable: the last mount that holds it is a
/// tmpfs or an overlay. A container's bind mount of its host's real file is a
/// mount of the host's file system, and unreadable mounts are taken as none.
fn transient(mountinfo: &Path) -> bool {
    let mounts = fs::read_to_string(mountinfo).unwrap_or_default();
    mounts
        .lines()
        .filter_map(mount)
        .rfind(|(point, _)| HOLDERS.contains(point))
        .is_some_and(|(_, kind)| VOLATILE.contains(&kind))
}

/// One `mountinfo` line's mount point and file system type.
fn mount(line: &str) -> Option<(&str, &str)> {
    let (fields, tail) = line.split_once(" - ")?;
    let point = fields.split(' ').nth(4)?;
    Some((point, tail.split(' ').next()?))
}

#[cfg(test)]
mod tests {
    //! #133 / ADR 0014: only a stable Linux machine ID is part of an origin,
    //! through the injectable sources `current_at` reads.
    use super::*;

    /// This process's PID namespace, as the inode `/proc/self/ns/pid` names
    /// in its link text.
    fn own_namespace() -> u64 {
        let link = fs::read_link(PID_NAMESPACE).unwrap();
        let link = link.to_str().unwrap();
        let inode = link
            .strip_prefix("pid:[")
            .unwrap()
            .strip_suffix(']')
            .unwrap();
        inode.parse().unwrap()
    }

    /// The PID namespace read alone is the one the kernel names for this
    /// process, and the one the whole origin holds.
    #[test]
    fn the_pid_namespace_is_this_processs_own() {
        let inode = own_namespace();
        assert_eq!(pid_namespace().unwrap(), Some(inode));
        assert_eq!(here().unwrap().pid_namespace, Some(inode));
    }

    /// systemd's machine ID, as `/etc/machine-id` shows it.
    const ETC: &str = "8f2c4d1e9a7b4c3d8e6f5a4b3c2d1e0f";
    /// systemd's transient ID: `/run/machine-id` mounted over `/etc/machine-id`.
    const TRANSIENT: &str =
        "35 25 0:30 /machine-id /etc/machine-id ro,relatime shared:12 - tmpfs tmpfs rw,mode=755";
    /// A container's bind mount of its host's real file.
    const BIND: &str =
        "612 600 8:1 /etc/machine-id /etc/machine-id ro,relatime - ext4 /dev/sda1 rw";
    const ROOT: &str = "25 1 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw";

    /// Sources in `directory`: `/etc/machine-id` holds `machine` (missing when
    /// `None`) and the mounts are `mounts`.
    fn fixture(directory: &Path, machine: Option<&str>, mounts: &[&str]) -> Sources {
        let sources = Sources {
            machine_id: directory.join("machine-id"),
            mountinfo: directory.join("mountinfo"),
            pid_namespace: directory.join("pid"),
        };
        let _ = fs::remove_file(&sources.machine_id);
        if let Some(machine) = machine {
            fs::write(&sources.machine_id, format!("{machine}\n")).unwrap();
        }
        fs::write(&sources.mountinfo, mounts.join("\n") + "\n").unwrap();
        fs::write(&sources.pid_namespace, "").unwrap();
        sources
    }

    /// Only 32 hex digits are a machine ID (`uninitialized` is not). The
    /// machine ID is not stable, and so absent, when the last mount that
    /// holds `/etc/machine-id` (the file, `/etc` or the root) is a tmpfs or an
    /// overlay: systemd's transient `/run/machine-id` mount, or the root of a live
    /// system. A bind mount of a real file over a volatile root, or a real `/etc`,
    /// keeps it, and a later mount at the same place decides. A missing or
    /// malformed `/etc/machine-id` is absent too, and the PID namespace is the
    /// inode of its file.
    #[test]
    fn issue133_only_a_stable_machine_id_is_part_of_the_origin() {
        let overlay_root = "1 0 0:30 / / rw,relatime - overlay overlay rw,lowerdir=/l";
        let tmpfs_root = "1 0 0:31 / / rw - tmpfs tmpfs rw";
        let tmpfs_etc = "40 25 0:32 / /etc rw - tmpfs tmpfs rw";
        let real_etc = "40 25 8:2 / /etc rw - ext4 /dev/sda2 rw";
        let other_root = "612 600 8:1 /machine-id /etc/machine-id ro - ext4 /dev/sda1 rw";
        let tmpfs_file = "612 600 0:5 /etc/machine-id /etc/machine-id ro - tmpfs tmpfs rw";
        let elsewhere = "50 25 0:33 / /etc/machine-id.d rw - tmpfs tmpfs rw";
        for (mounts, transient) in [
            (vec![ROOT, TRANSIENT], true),
            (vec![ROOT, BIND, TRANSIENT], true),
            (vec!["not a mount", TRANSIENT], true),
            (vec![overlay_root], true),
            (vec![tmpfs_root], true),
            (vec![ROOT, tmpfs_etc], true),
            (vec![ROOT, tmpfs_file], true),
            (vec![ROOT, TRANSIENT, overlay_root], true),
            (vec![ROOT], false),
            (vec![], false),
            (vec![ROOT, BIND], false),
            (vec![ROOT, TRANSIENT, BIND], false),
            (vec![overlay_root, BIND], false),
            (vec![tmpfs_root, real_etc], false),
            (vec![ROOT, other_root], false),
            (vec![ROOT, elsewhere], false),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let sources = fixture(directory.path(), Some(ETC), &mounts);
            let origin = current_at(&sources).unwrap();
            let expected = (!transient).then(|| ETC.to_owned());
            assert_eq!(origin.machine_id.map(String::from), expected, "{mounts:?}");
            let inode = fs::metadata(&sources.pid_namespace).unwrap().ino();
            assert_eq!(origin.pid_namespace, Some(inode));
        }
        let directory = tempfile::tempdir().unwrap();
        for machine in [
            None,
            Some(""),
            Some("not a machine id"),
            Some("uninitialized"),
            Some("8f2c4d1e9a7b4c3d8e6f5a4b3c2d1e0"),
            Some("8f2c4d1e9a7b4c3d8e6f5a4b3c2d1e0f0"),
            Some("8f2c4d1e9a7b4c3d8e6f5a4b3c2d1e0g"),
            Some("8f2c4d1e-9a7b-4c3d-8e6f-5a4b3c2d1e0f"),
        ] {
            let sources = fixture(directory.path(), machine, &[ROOT]);
            assert_eq!(
                current_at(&sources).unwrap().machine_id,
                None,
                "{machine:?}"
            );
        }
        let unreadable = Sources {
            mountinfo: directory.path().join("no-mountinfo"),
            ..fixture(directory.path(), Some(ETC), &[])
        };
        let machine = current_at(&unreadable).unwrap().machine_id;
        assert_eq!(machine.map(String::from).as_deref(), Some(ETC));
        let no_namespace = Sources {
            pid_namespace: directory.path().join("no-namespace"),
            ..unreadable
        };
        assert!(current_at(&no_namespace).is_err());
    }
}
