//! The largest clipboard copy (`payload.clipboard_kib`, ADR 0023), and the
//! memory a monitor keeps to pull one.
use super::{CLIPBOARD_KIB, Groups, Limits, MONITOR, Named, Rule, at_most};

/// What a monitor holds for each 1,024 bytes of the one copy it pulls: the
/// bytes themselves and, in its write to the host, their base64, which is
/// four characters for every three bytes, rounded up.
const PULL_BYTES_PER_KIB: u64 = 1024 + 4 * 1024_u64.div_ceil(3);
/// The rest of the write to the host: `ESC ] 52 ; c ;` and its BEL.
const PULL_WRITE_BYTES: u64 = 8;

/// The largest clipboard copy: `payload.clipboard_kib` units of 1,024
/// bytes. `exec` passes the value it validated to the daemon it starts,
/// which holds no larger copy for the session's life; a monitor reads it at
/// start as the largest copy it pulls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClipboardLimit(pub(super) u32);

impl ClipboardLimit {
    /// A limit within its setting's range, 1 through 65,536.
    pub fn new(kib: u32) -> Option<Self> {
        CLIPBOARD_KIB.contains(kib.into()).then_some(Self(kib))
    }

    pub fn kib(self) -> u32 {
        self.0
    }

    /// The most bytes one copy has.
    pub fn bytes(self) -> u64 {
        u64::from(self.0) * 1024
    }

    /// The one pull allowance: what a monitor holds, once, for the copy it
    /// pulls and its encoding for the host.
    pub fn pull_bytes(self) -> u64 {
        u64::from(self.0) * PULL_BYTES_PER_KIB + PULL_WRITE_BYTES
    }
}

/// The documented default.
impl Default for ClipboardLimit {
    fn default() -> Self {
        Limits::default().clipboard()
    }
}

/// The largest copy, in units of 1,024 bytes, whose pull allowance `total`
/// bytes hold.
fn held_kib(total: u64) -> u64 {
    total.saturating_sub(PULL_WRITE_BYTES) / PULL_BYTES_PER_KIB
}

impl Limits {
    /// The largest clipboard copy these settings give.
    pub fn clipboard(&self) -> ClipboardLimit {
        ClipboardLimit(self.0.payload.clipboard_kib)
    }
}

impl Groups {
    /// `memory.total_bytes` holds the one pull allowance. The rule is
    /// stated in the copy's own unit, so that `payload.clipboard_kib`
    /// stands alone on its side and gives way to a total the file sets.
    pub(super) fn pull_allowance(&self) -> Rule {
        let Self {
            memory, payload, ..
        } = self;
        let total = named!(MONITOR, memory.total_bytes);
        let held = Named::sum(
            format!(
                "the largest copy, in units of 1024 bytes, that {} holds with its encoding \
                 for the host ({PULL_BYTES_PER_KIB} bytes each and {PULL_WRITE_BYTES} more)",
                total.name
            ),
            held_kib(total.value),
            vec![total.name],
        );
        at_most(&named!(MONITOR, payload.clipboard_kib), &held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR 0023 (pure, exec-provided limit): the documented default is
    /// 1,024 units of 1,024 bytes; the limit is accepted at its bounds, 1
    /// and 65,536, and refused one past them.
    #[test]
    fn the_clipboard_limit_holds_its_settings_range() {
        let default = ClipboardLimit::default();
        assert_eq!((default.kib(), default.bytes()), (1024, 1_048_576));
        let least = ClipboardLimit::new(1).unwrap();
        assert_eq!((least.kib(), least.bytes()), (1, 1024));
        let most = ClipboardLimit::new(65_536).unwrap();
        assert_eq!((most.kib(), most.bytes()), (65_536, 67_108_864));
        assert_eq!(ClipboardLimit::new(0), None);
        assert_eq!(ClipboardLimit::new(65_537), None);
    }

    /// ADR 0023 (pure): the one pull allowance holds the copy and its one
    /// OSC 52 write, whose base64 is four characters for three bytes; and
    /// a total holds exactly the copies whose allowance it holds.
    #[test]
    fn the_pull_allowance_holds_the_copy_and_its_write_to_the_host() {
        for kib in [1, 2, 3, 1024, 65_536] {
            let limit = ClipboardLimit::new(kib).unwrap();
            let write = 7 + limit.bytes().div_ceil(3) * 4 + 1;
            let allowance = limit.pull_bytes();
            assert!(allowance >= limit.bytes() + write, "{kib}");
            assert!(allowance - (limit.bytes() + write) <= 4 * u64::from(kib));
            assert_eq!(held_kib(allowance), u64::from(kib));
            assert_eq!(held_kib(allowance - 1), u64::from(kib) - 1);
        }
        assert_eq!(ClipboardLimit::new(1).unwrap().pull_bytes(), 2400);
        assert_eq!(ClipboardLimit::default().pull_bytes(), 2_449_416);
        assert_eq!(held_kib(0), 0);
    }
}
