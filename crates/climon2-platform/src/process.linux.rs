//! How Linux identifies and lists processes: procfs. A process is its boot
//! ID and its start in clock ticks since boot (#204), which no change to the
//! system's date moves.
use super::unix::{ProcessList, pid};
pub(super) use super::unix::{
    descriptor_limit, exit, exit_immediately, is_same_process, out_of_descriptors,
};
use climon2_core::metadata::{BootId, LinuxProcessIdentity, SessionMetadata};
use std::{fs, io, num::NonZeroU32};

struct Identity {
    zombie: bool,
    group: u32,
    terminal: u32,
    ticks: u64,
}

fn identity(value: u32) -> io::Result<Option<Identity>> {
    let path = format!("/proc/{}/stat", pid(value)?);
    match fs::read(path) {
        Ok(stat) => parse(&String::from_utf8_lossy(&stat)).map(Some),
        Err(error) if matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ESRCH)) => {
            absent_process()
        }
        Err(error) => Err(error),
    }
}

fn absent_process() -> io::Result<Option<Identity>> {
    fs::metadata("/proc/self/stat")?;
    Ok(None)
}

pub(super) fn linux_identity(value: u32) -> io::Result<Option<LinuxProcessIdentity>> {
    let Some(info) = identity(value)? else {
        return Ok(None);
    };
    if info.zombie {
        return Ok(None);
    }
    Ok(Some(LinuxProcessIdentity {
        boot_id: boot_id()?,
        start_ticks: info.ticks,
    }))
}

/// When the process started, in a unit that tells it apart from a later one
/// with its PID: ticks since boot, as [`start_time`] moves with the clock.
/// `None` when it's gone.
pub(super) fn stable_start(value: u32) -> io::Result<Option<u64>> {
    Ok(linux_identity(value)?.map(|identity| identity.start_ticks))
}

/// The device number of the process's controlling terminal; `None` when it
/// has none or is gone.
pub(super) fn controlling_device(value: u32) -> io::Result<Option<u32>> {
    let terminal = identity(value)?.map(|info| info.terminal);
    Ok(terminal.filter(|device| *device != 0))
}

fn boot_id() -> io::Result<BootId> {
    parse_boot_id(&fs::read_to_string("/proc/sys/kernel/random/boot_id")?)
}

/// The boot ID in the kernel's text, which ends in a newline. Any other form
/// leaves the process identity unreadable: readers would refuse a record that
/// held it (#178).
fn parse_boot_id(text: &str) -> io::Result<BootId> {
    text.trim().parse().map_err(io::Error::other)
}

pub(super) fn is_same_daemon(metadata: &SessionMetadata) -> io::Result<bool> {
    let expected = metadata
        .daemon_linux_identity
        .as_ref()
        .ok_or_else(|| io::Error::other("Linux daemon identity unavailable"))?;
    Ok(linux_identity(metadata.daemon_pid)?.as_ref() == Some(expected))
}

fn parse(stat: &str) -> io::Result<Identity> {
    // comm is parenthesized, but can itself contain spaces, newlines and parentheses.
    let (_, fields) = stat
        .rsplit_once(") ")
        .ok_or_else(|| io::Error::other("invalid process identity"))?;
    parse_fields(&fields.split_whitespace().collect::<Vec<_>>())
}

fn parse_fields(fields: &[&str]) -> io::Result<Identity> {
    Ok(Identity {
        zombie: field(fields, 0)? == "Z",
        group: number(fields, 2)?,
        terminal: terminal(number(fields, 4)?),
        ticks: ticks(fields)?,
    })
}

fn ticks(fields: &[&str]) -> io::Result<u64> {
    field(fields, 19)?.parse().map_err(io::Error::other)
}

fn field<'a>(fields: &[&'a str], index: usize) -> io::Result<&'a str> {
    fields
        .get(index)
        .copied()
        .ok_or_else(|| io::Error::other("incomplete process identity"))
}

fn number(fields: &[&str], index: usize) -> io::Result<u32> {
    // tty_nr is a signed 32-bit representation of the kernel's device encoding.
    let value: i32 = field(fields, index)?.parse().map_err(io::Error::other)?;
    Ok(value as u32)
}

fn terminal(encoded: u32) -> u32 {
    let major = (encoded >> 8) & 0xfff;
    let minor = (encoded & 0xff) | ((encoded >> 12) & 0xfff00);
    libc::makedev(major, minor) as u32
}

pub(super) fn start_time(value: u32) -> io::Result<Option<u64>> {
    let Some(info) = identity(value)? else {
        return Ok(None);
    };
    if info.zombie {
        return Ok(None);
    }
    started_micros(info.ticks).map(Some)
}

fn started_micros(ticks: u64) -> io::Result<u64> {
    let rate = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let rate = NonZeroU32::new(u32::try_from(rate).map_err(io::Error::other)?)
        .ok_or_else(|| io::Error::other("invalid clock tick rate"))?;
    let micros = u128::from(boot_seconds()?) * 1_000_000
        + u128::from(ticks) * 1_000_000 / u128::from(rate.get());
    u64::try_from(micros).map_err(io::Error::other)
}

fn boot_seconds() -> io::Result<u64> {
    fs::read_to_string("/proc/stat")?
        .lines()
        .find_map(|line| line.strip_prefix("btime "))
        .ok_or_else(|| io::Error::other("boot time unavailable"))?
        .parse()
        .map_err(io::Error::other)
}

/// Linux has nothing to wait for before a fork.
pub(super) fn before_fork() {}

/// The processes of `session` on one terminal or in one process group. Procfs has no
/// such list, so every entry is visited, but only this session's are read: `getsid` skips
/// the others, which costs one system call instead of reading and parsing a stat file
/// (#645).
pub(super) fn listed_pids(
    kind: ProcessList,
    which: u32,
    session: i32,
) -> io::Result<Vec<NonZeroU32>> {
    fs::read_dir("/proc")?
        .filter_map(|entry| matching_pid(entry, kind, which, session).transpose())
        .collect()
}

fn matching_pid(
    entry: io::Result<fs::DirEntry>,
    kind: ProcessList,
    which: u32,
    session: i32,
) -> io::Result<Option<NonZeroU32>> {
    let Some(value) = numbered(&entry?) else {
        return Ok(None);
    };
    if outside(value, session) {
        return Ok(None);
    }
    if identity(value)?.is_some_and(|info| matches(info, kind, which)) {
        return Ok(NonZeroU32::new(value));
    }
    Ok(None)
}

/// The process ID a procfs entry names; other entries name no process.
fn numbered(entry: &fs::DirEntry) -> Option<u32> {
    entry
        .file_name()
        .to_str()
        .and_then(|name| name.parse().ok())
}

/// Whether the kernel says the process is in another session. A process it cannot answer
/// for (gone, or refused) is not known to be outside: procfs then tells absence from a
/// failure, as it did before this check.
fn outside(value: u32, session: i32) -> bool {
    // SAFETY: getsid only reads the process table. Procfs names fit a pid_t, and a value
    // that did not would name no process, which getsid cannot answer for.
    let found = unsafe { libc::getsid(value as i32) };
    found != -1 && found != session
}

fn matches(info: Identity, kind: ProcessList, which: u32) -> bool {
    if info.zombie {
        return false;
    }
    match kind {
        ProcessList::Group => info.group == which,
        ProcessList::Terminal => info.terminal == which,
    }
}

#[cfg(test)]
mod tests {
    use super::{ProcessList, listed_pids, outside, parse_boot_id};

    fn own() -> (u32, i32, u32) {
        let pid = std::process::id();
        let session = unsafe { libc::getsid(0) };
        let group = unsafe { libc::getpgid(0) };
        (pid, session, group.unsigned_abs())
    }

    /// #178: a boot ID that is not a canonical GUID is an unreadable process
    /// identity, so a daemon refuses to start its session and no stale check
    /// takes a process for gone by it.
    #[test]
    fn issue178_a_kernel_boot_id_that_is_not_a_canonical_guid_is_an_error() {
        let canonical = "d56f4c51-46d4-48b3-aeb5-68aa95558389";
        assert_eq!(
            parse_boot_id(&format!("{canonical}\n")).unwrap().as_str(),
            canonical
        );
        for text in [
            "",
            "\n",
            "not-a-boot-id\n",
            "D56F4C51-46D4-48B3-AEB5-68AA95558389\n",
            "d56f4c5146d448b3aeb568aa95558389\n",
            "{d56f4c51-46d4-48b3-aeb5-68aa95558389}\n",
        ] {
            assert!(parse_boot_id(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_process_of_another_session_is_outside_it() {
        let (pid, session, _) = own();
        assert!(!outside(pid, session));
        assert!(outside(pid, session + 1));
    }

    /// Only the kernel's answer that a process is in another session skips its procfs
    /// entry; a process `getsid` cannot answer for is left to procfs, which knows absence
    /// from a failure.
    #[test]
    fn a_process_getsid_cannot_answer_for_is_not_known_to_be_outside() {
        let (_, session, _) = own();
        assert!(!outside(i32::MAX.unsigned_abs(), session));
    }

    #[test]
    fn only_processes_of_the_given_session_are_listed() {
        let (pid, session, group) = own();
        let listed = |session| {
            listed_pids(ProcessList::Group, group, session)
                .unwrap()
                .iter()
                .any(|listed| listed.get() == pid)
        };
        assert!(listed(session));
        assert!(!listed(session + 1));
    }
}
