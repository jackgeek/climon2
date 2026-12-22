//! The fixture trees of the timing check's own tests: each breaks one rule
//! in every way the check sees, beside code the rule leaves alone.

/// A tree whose tests reach real time through helpers in every way the
/// check can see.
pub const HELPED: [(&str, &str); 6] = [
    (
        "crates/a/tests/lifecycle.rs",
        r#"
        mod support;
        fn wait_contents(path: &Path) -> Vec<u8> {
            let deadline = Instant::now() + LIMIT;
            fs::read(path).unwrap()
        }
        fn settled(path: &Path) { wait_contents(path); }
        struct Harness;
        impl Harness {
            fn start() -> Self { thread::sleep(PAUSE); Harness }
            fn ready(&self) { self.pause(); }
            fn pause(&self) { thread::sleep(PAUSE); }
        }
        #[test]
        fn contents() {
            wait_contents(&report);
            self::wait_contents(&report);
            settled(&report);
            let harness = Harness::start();
            harness.ready();
            support::poll();
            give_up::wait_for("the report", || read(&report));
            climon2_test_term::settle();
        }
        "#,
    ),
    (
        "crates/a/tests/support/mod.rs",
        "pub fn poll() { std::thread::sleep(PAUSE); }",
    ),
    (
        "crates/a/tests/other.rs",
        r#"
        fn settled(path: &Path) {}
        #[test]
        fn others() { wait_contents(&report); settled(&report); support::poll(); }
        "#,
    ),
    (
        "crates/a/tests/give_up.rs",
        r#"
        const LIMIT: Duration = Duration::from_secs(300);
        pub fn wait_for<T>(what: &str, mut poll: impl FnMut() -> Option<T>) -> T {
            let started = Instant::now();
            loop {
                if let Some(found) = poll() { return found; }
                assert!(started.elapsed() < LIMIT, "gave up waiting for {what}");
            }
        }
        "#,
    ),
    (
        "crates/climon2-test-term/src/lib.rs",
        "pub fn settle() { thread::sleep(PAUSE); }",
    ),
    (
        "crates/b/tests/other.rs",
        "#[test]\nfn others() { settle(); wait_contents(&report); }",
    ),
];

/// Shipped code that reads real periods from the environment, and code
/// the rule leaves alone.
pub const HOOKED: [(&str, &str); 4] = [
    (
        "crates/a/src/connection.rs",
        r#"
        const NO_PROGRESS: Duration = Duration::from_secs(5);
        const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
        pub const ATTACH_MS: &str = "CLIMON2_A_ATTACH_MS";
        fn no_progress() -> Duration {
            #[cfg(feature = "test-hooks")]
            if let Some(millis) = std::env::var("CLIMON2_A_NO_PROGRESS_MS")
                .ok()
                .and_then(|text| text.parse().ok())
            {
                return Duration::from_millis(millis);
            }
            NO_PROGRESS
        }
        fn limit(variable: &str) -> Option<Duration> {
            hooked(env::var_os(variable))
        }
        fn first() -> u64 {
            std::env::var("CLIMON2_A_FIRST").ok().and_then(|text| text.parse().ok()).unwrap_or(1)
        }
        fn held() {
            let colour = std::env::var_os("NO_COLOR");
            let pause = Duration::from_millis(10);
        }
        #[cfg(test)]
        mod tests {
            fn hooked() -> Duration {
                env::var("CLIMON2_A_TEST_MS").map(|_| Duration::ZERO).unwrap()
            }
        }
        "#,
    ),
    (
        "crates/climon2-test-term/src/give_up.rs",
        r#"pub fn given() -> Duration { env::var("CLIMON2_A_ATTACH_MS"); LIMIT }"#,
    ),
    (
        "crates/climon2-measure/src/lib.rs",
        r#"fn runs() -> Duration { env::var("CLIMON2_MEASURE_RUNS_SECS"); LIMIT }"#,
    ),
    (
        "crates/a/tests/hooked.rs",
        r#"fn hooked() -> Duration { env::var("CLIMON2_A_ATTACH_MS"); LIMIT }"#,
    ),
];

/// Shipped code that reads the real clock in and out of its wrappers.
pub const CLOCKED: [(&str, &str); 5] = [
    (
        "crates/a/src/connection.rs",
        r#"
        fn accepted() -> Instant { Instant::now() }
        fn dated() -> SystemTime { std::time::SystemTime::now() }
        fn first() -> Instant { *FIRST.get_or_init(Instant::now) }
        fn paced() { thread::sleep(PAUSE); std::thread::sleep(PAUSE); }
        fn stalled(&self, now: Instant) -> bool { now >= self.last + LIMIT }
        fn logged() { tracing::info!("at {:?}", Instant::now()); }
        #[cfg(test)]
        mod tests {
            fn paced() { thread::sleep(PAUSE); }
        }
        "#,
    ),
    (
        "crates/climon2-platform/src/clock.rs",
        r#"
        pub fn monotonic() -> Duration { FIRST.get_or_init(Instant::now).elapsed() }
        pub fn wall() -> Duration { SystemTime::now().duration_since(UNIX_EPOCH).unwrap() }
        pub fn other() -> Instant { Instant::now() }
        "#,
    ),
    (
        "crates/climon2-monitor/src/monitor.rs",
        r#"
        impl Clock for System {
            fn now(&self) -> Instant { Instant::now() }
        }
        impl Clock for Other {
            fn now(&self) -> Instant { Instant::now() }
        }
        "#,
    ),
    (
        "crates/climon2-measure/src/lib.rs",
        "fn timed() -> Instant { Instant::now() }",
    ),
    (
        "crates/climon2-test-term/src/lib.rs",
        "fn timed() { thread::sleep(PAUSE); }",
    ),
];

/// A tree whose tests reach real time through a support folder's helpers,
/// free functions and methods of a value, beside calls of same-named
/// functions that read no clock or cannot be reached.
pub const RESOLVED: [(&str, &str); 6] = [
    (
        "crates/climon2-e2e/tests/pair.rs",
        r#"
        mod support;
        use climon2_test_term::Terminal;
        use support::pair::{RelayHome, pair};
        use support::remote::finish;
        fn stopped(relay: &mut RelayHome, terminal: &mut Terminal) {
            relay.press_stop();
            terminal.settle();
        }
        #[test]
        fn pairs() {
            let mut relay = RelayHome::start();
            pair(&hub, &mut relay);
            support::pair::pair_piped(&hub, "pin");
            relay.press_stop();
            stopped(&mut relay, &mut terminal);
            finish(&package);
            relay.listen();
            other.press_stop();
            let relay = elsewhere();
            relay.press_stop();
            let typed: RelayHome = elsewhere();
            typed.press_stop();
            let mut monitor = support::pair::hub_monitor(&hub).unwrap();
            monitor.wait_for("$");
            monitor.settle();
        }
        "#,
    ),
    (
        "crates/climon2-e2e/tests/support/mod.rs",
        "pub mod pair;\npub mod remote;",
    ),
    (
        "crates/climon2-e2e/tests/support/pair.rs",
        r#"
        pub fn pair(hub: &Package, relay: &mut RelayHome) {
            pair_piped(hub, &relay.mint());
        }
        pub fn pair_piped(hub: &Package, pin: &str) { finished(); }
        fn finished() { thread::sleep(PAUSE); }
        pub fn hub_monitor(hub: &Package) -> io::Result<Terminal> { Ok(Terminal) }
        pub struct RelayHome;
        impl RelayHome {
            pub fn start() -> Self { RelayHome }
            pub fn press_stop(&mut self) { thread::sleep(PAUSE); }
            pub fn listen(&self) {}
            pub fn mint(&mut self) -> String { String::new() }
        }
        "#,
    ),
    (
        "crates/climon2-e2e/tests/support/remote.rs",
        "pub fn finish(package: &Package) { package.stop(); }",
    ),
    (
        "crates/climon2-test-term/src/windows/outside.rs",
        "fn finish(process: &Handle) { thread::sleep(PAUSE); }",
    ),
    (
        "crates/climon2-test-term/src/lib.rs",
        r#"
        pub struct Terminal;
        impl Terminal {
            pub fn settle(&mut self) {}
            pub fn wait_for(&mut self, text: &str) { thread::sleep(PAUSE); }
        }
        "#,
    ),
];
