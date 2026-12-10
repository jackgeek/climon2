//! HOS-01's check that a hostile relay's text asked the host nothing (#814).
//! A failure names the sender: the host's bytes around each query in them,
//! the processes under the terminal, and the logs of every home alive, kept
//! in a folder a failed CI job uploads, since the homes go with the test.
use super::{Home, evidence, processes};
use climon2_test_term::Terminal;
use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
};

/// How many of the host's bytes a failure shows on each side of a query.
const AROUND: usize = 160;

/// What the host had been asked, and how many bytes it had received, when
/// the scenario's own requests were over.
pub struct Baseline {
    requests: usize,
    received: u64,
}

impl Baseline {
    /// `terminal`'s requests and received bytes so far.
    pub fn of(terminal: &Terminal) -> Self {
        Self {
            requests: terminal.host_requests().len(),
            received: terminal.received_total(),
        }
    }
}

/// What the host was asked or told that a hostile relay's text could have
/// put there: a title naming it, or any request since `baseline`. A request
/// fails naming its sender (see the module's documentation) from `home`'s
/// logs and the end of every live home's.
pub fn untouched(monitor: &Terminal, baseline: &Baseline, home: &Home) {
    let title = monitor.title().unwrap_or_default();
    assert!(!title.contains("PWNED"), "{title}");
    let requests = monitor.host_requests();
    if requests.len() != baseline.requests {
        panic!("{}", sender(monitor, baseline, home, &requests));
    }
    assert!(monitor.modes().alternate_screen);
}

/// The failure message for requests the host had not had at `baseline`,
/// once its evidence is kept.
fn sender(monitor: &Terminal, baseline: &Baseline, home: &Home, requests: &[String]) -> String {
    let bytes = monitor.received();
    let first = monitor.received_total().saturating_sub(bytes.len() as u64);
    let mut report = format!(
        "the host had {} requests at the baseline and has {}: {requests:?}\n\
         QUERIES in the host's last {} bytes (offset {first} on), the baseline at offset {}:\n",
        baseline.requests,
        requests.len(),
        bytes.len(),
        baseline.received,
    );
    for (at, length) in queries(&bytes) {
        let offset = first + at as u64;
        let side = if offset >= baseline.received {
            "after"
        } else {
            "before"
        };
        let before = &bytes[at.saturating_sub(AROUND)..at];
        let after = &bytes[at + length..(at + length + AROUND).min(bytes.len())];
        report.push_str(&format!(
            "at {offset}, {side} the baseline: {:?}\n  before: {:?}\n  after: {:?}\n",
            String::from_utf8_lossy(&bytes[at..at + length]),
            String::from_utf8_lossy(before),
            String::from_utf8_lossy(after),
        ));
    }
    report.push_str("PROCESSES under the terminal's (pid parent image):\n");
    for process in processes::tree(monitor.pid()) {
        report.push_str(&format!("  {process}\n"));
    }
    let kept = keep(&bytes, home);
    report.push_str(&format!(
        "EVIDENCE kept in {}: host.bytes, report.txt and the home's logs in {}\n",
        kept.display(),
        kept.join("logs").display()
    ));
    report.push_str(&format!("LOG ENDS:\n{}", evidence()));
    let _ = fs::write(kept.join("report.txt"), &report);
    report
}

/// Each query in `bytes` that a host answers: where it starts and how long
/// it is.
fn queries(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut at = 0;
    while at + 1 < bytes.len() {
        let length = match (bytes[at], bytes[at + 1]) {
            (0x1b, b'[') => csi_query(&bytes[at..]),
            (0x1b, b']') => osc_query(&bytes[at..]),
            _ => None,
        };
        match length {
            Some(length) => {
                found.push((at, length));
                at += length;
            }
            None => at += 1,
        }
    }
    found
}

/// The length of the control sequence `bytes` starts with when it asks
/// for a report: a status or the cursor (`n`), the device's attributes
/// (`c`), the window (`t`) or a mode (`$p`).
fn csi_query(bytes: &[u8]) -> Option<usize> {
    let end = 2 + bytes[2..]
        .iter()
        .position(|byte| !(0x20..=0x3f).contains(byte))?;
    let asks = match bytes[end] {
        b'n' | b'c' | b't' => true,
        b'p' => bytes[end - 1] == b'$',
        _ => false,
    };
    asks.then_some(end + 1)
}

/// The length of the operating system command `bytes` starts with when it
/// asks for something (a colour, the clipboard) with a `?`.
fn osc_query(bytes: &[u8]) -> Option<usize> {
    let end = 2 + bytes[2..]
        .iter()
        .position(|byte| matches!(byte, 0x07 | 0x1b))?;
    let length = if bytes[end] == 0x1b { end + 2 } else { end + 1 };
    bytes[2..end]
        .contains(&b'?')
        .then_some(length.min(bytes.len()))
}

/// Keeps `bytes` and `home`'s logs in a folder of this test's own under
/// `CLIMON2_TEST_EVIDENCE`, or the temporary folder without it; the folder.
fn keep(bytes: &[u8], home: &Home) -> PathBuf {
    let root = env::var_os("CLIMON2_TEST_EVIDENCE").map_or_else(
        || env::temp_dir().join("climon2-test-evidence"),
        PathBuf::from,
    );
    let name = thread::current()
        .name()
        .unwrap_or("unnamed")
        .replace("::", "-");
    let folder = root.join(format!("{name}-{}", std::process::id()));
    let _ = fs::create_dir_all(&folder);
    let _ = fs::write(folder.join("host.bytes"), bytes);
    copy(&home.home().join("logs"), &folder.join("logs"));
    folder
}

/// Copies the folder `from` and everything under it to `to`, as far as it
/// can.
fn copy(from: &Path, to: &Path) {
    let _ = fs::create_dir_all(to);
    for entry in fs::read_dir(from).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            copy(&path, &to.join(entry.file_name()));
        } else {
            let _ = fs::copy(&path, to.join(entry.file_name()));
        }
    }
}
