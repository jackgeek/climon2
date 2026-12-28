//! What one monitor process states of itself in every Hello (#707; spec
//! #705, R2 and G5): the longest record it accepts and its monitor
//! instance ID, which tells it from the other monitors of its climon2
//! home. The ID is drawn once, when the process starts, so every dial to
//! every relay states the same one, and a relay can tell a redial from
//! another monitor.
use climon2_link::{Hello, MonitorInstance};
use climon2_platform::randomness;

/// The link capabilities a monitor lists: `yield-v1`, which carries Yield
/// and Retake (#1312; ADR 0019).
const CAPABILITIES: [&str; 1] = [climon2_link::client::YIELD];

/// One monitor process's Hello, but for the name it suggests.
#[derive(Clone, Copy, Debug)]
pub struct Greeting {
    largest_record: u32,
    instance: MonitorInstance,
}

impl Greeting {
    /// The greeting of a process that starts now and accepts records up to
    /// `largest_record` bytes: its monitor instance ID is 16 bytes from
    /// the operating system's generator.
    pub fn starting(largest_record: u32) -> Self {
        let mut bytes = <[u8; 16]>::default();
        randomness::fill(&mut bytes).expect("the operating system's generator gives bytes");
        Self {
            largest_record,
            instance: MonitorInstance::from_bytes(bytes),
        }
    }

    /// The Hello this process sends, suggesting `name`.
    pub(crate) fn hello(&self, name: &str) -> Hello {
        Hello::new(env!("CARGO_PKG_VERSION"), name, self.largest_record)
            .and_then(|hello| hello.listing(CAPABILITIES))
            .expect("this release's Hello is valid")
            .from_monitor(self.instance)
    }

    /// The monitor instance ID in full, as the name of this monitor's
    /// status file (#712).
    pub(crate) fn instance(&self) -> String {
        self.instance.hex()
    }

    /// Records the monitor instance ID as a relay's log names it, by its
    /// first 8 hexadecimal digits: a monitor does this once, at its start.
    pub(crate) fn record(&self) {
        tracing::info!(monitor = self.instance.short(), "monitor instance");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1312: every Hello a monitor sends lists the `yield-v1` link
    /// capability, and nothing else, whatever name it suggests.
    #[test]
    fn a_monitors_hello_lists_the_yield_capability() {
        let greeting = Greeting::starting(16_384);
        for name in ["", "atlas"] {
            let hello = greeting.hello(name);
            let listed: Vec<&str> = hello.capabilities().iter().map(String::as_str).collect();
            assert_eq!(listed, ["yield-v1"]);
            assert_eq!((hello.name(), hello.largest_record()), (name, 16_384));
        }
    }
}
