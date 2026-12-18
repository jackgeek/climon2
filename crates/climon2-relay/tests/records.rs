//! #515 (spec #488): what the relay executable records, at the Relay
//! layer: its events pane and its general log (LOG-02 to LOG-05, LOG-07),
//! driven through a real terminal, with stand-in hub monitors made from the
//! link code. Expectations come from the records resolution (#479, R1-R18)
//! and the relay interface resolution (#408). A test build's relay runs its
//! long timers on the clock of the file `CLIMON2_RELAY_CLOCK` names. The
//! tests of the minute and the day stop that clock and move it, so no real
//! time passes on it, however slow the machine is (#1237).

use climon2_link::{
    Hello, HubClose, HubEnd, Introduction, Link, Next, PairingRun, Pin, PublicKey, Revisions,
    StaticKey,
};
use climon2_test_term::{Isolation, Terminal, hook_clock::StillClock};
use std::{
    fs,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const RELAY: &str = env!("CARGO_BIN_EXE_climon2-relay");
/// Only ends a hung test: no test fails for being slow.
const TIMEOUT: Duration = Duration::from_secs(300);
/// The key bar of a relay nobody is linked to.
const KEYS: &str = " p Pair  f Forget  s Stop";

/// The relay in a terminal of `rows` by 200, in `home`'s climon2 home, its
/// process given the environment `env` adds.
fn start(home: &Isolation, rows: u16, env: &[(&str, &str)]) -> Terminal {
    let mut relay = home.command(RELAY);
    relay.args(["--listen", "127.0.0.1:0"]);
    for (name, value) in env {
        relay.env(name, value);
    }
    home.terminal(relay, rows, 200)
}

/// The address the detail row of a whole listening screen shows. A
/// pseudoconsole repaints from its own buffer, so the key bar can arrive
/// before the detail row: the screen is whole only once that row is too.
fn shown_address(screen: &str) -> Option<SocketAddr> {
    let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
    let whole = rows.first() == Some(&" Listening") && rows.last() == Some(&KEYS);
    // The address can arrive before the rest of its row (#1010): the row
    // is whole once it ends with the count of hub monitors remembered.
    let detail = rows
        .get(1)
        .filter(|row| whole && row.ends_with(" remembered"))?;
    detail.trim().split(" · ").next()?.parse().ok()
}

/// Waits for the listening screen and gives the address it listens on,
/// read from the very screen the wait matched: the pseudoconsole may
/// repaint before a second read.
fn listening(terminal: &mut Terminal) -> SocketAddr {
    let shown = std::cell::Cell::new(None);
    let drawn = |screen: &str| {
        shown.set(shown_address(screen));
        shown.get().is_some()
    };
    if terminal.wait_for_screen(TIMEOUT, drawn).is_err() {
        panic!("no whole listening screen:\n{}", terminal.screen());
    }
    shown.get().expect("the matched screen showed it")
}

/// Waits until the screen shows `text`, or fails with the screen.
fn shows(terminal: &mut Terminal, text: &str) {
    if terminal.wait_for_text(text, TIMEOUT).is_err() {
        panic!("{text:?} never shown:\n{}", terminal.screen());
    }
}

/// Waits until the screen no longer shows `text`.
// Only LOG-02, which is Unix-only, uses it.
#[cfg_attr(not(unix), allow(dead_code))]
fn hides(terminal: &mut Terminal, text: &str) {
    if terminal
        .wait_for_screen(TIMEOUT, |screen| !screen.contains(text))
        .is_err()
    {
        panic!("{text:?} still shown:\n{}", terminal.screen());
    }
}

/// Presses the pair key and gives the PIN once the box shows it whole.
fn mint(terminal: &mut Terminal) -> String {
    let pin = climon2_test_term::invitation::mint(terminal, TIMEOUT).unwrap();
    climon2_test_term::blanket::pin(&pin);
    pin
}

/// Stops the relay from its menu and waits for it to exit cleanly.
fn stop(terminal: &mut Terminal) {
    terminal.send("s").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
}

/// Every general log the relay's runs left in `home`, oldest first.
fn relay_logs(home: &Isolation) -> Vec<PathBuf> {
    let general = home.climon2_home().join("logs/general");
    let mut logs: Vec<_> = fs::read_dir(general)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    logs.sort();
    for log in &logs {
        let name = log.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("relay-"), "{name}");
    }
    logs
}

/// What every run's log in `home` holds.
fn logged(home: &Isolation) -> String {
    relay_logs(home)
        .iter()
        .map(|log| fs::read_to_string(log).unwrap())
        .collect()
}

/// Waits until the relay's logs in `home` hold `text` at least `count`
/// times, and gives them.
fn until_logged(home: &Isolation, text: &str, count: usize) -> String {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let log = logged(home);
        if log.matches(text).count() >= count {
            return log;
        }
        assert!(Instant::now() < deadline, "{text:?} x{count}:\n{log}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// The lines inside the events pane on `screen`.
// Only LOG-02, which is Unix-only, uses it.
#[cfg_attr(not(unix), allow(dead_code))]
fn events(screen: &str) -> Vec<String> {
    let below = screen
        .lines()
        .skip_while(|line| !line.contains("┌ Events "));
    below
        .skip(1)
        .take_while(|line| !line.contains('└'))
        .map(|line| line.trim_matches('│').trim_end().to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

/// Whether the events pane on `screen` holds `count` cancellations, each
/// drawn whole: a pane read mid-redraw has a line cut short.
// Only LOG-02, which is Unix-only, uses it.
#[cfg_attr(not(unix), allow(dead_code))]
fn cancelled(screen: &str, count: usize) -> bool {
    let shown = events(screen);
    shown.len() == count
        && shown
            .iter()
            .all(|line| line.ends_with(" invitation cancelled"))
}

/// Waits until the events pane holds `count` cancellations, each drawn
/// whole, and gives them.
// Only LOG-02, which is Unix-only, uses it.
#[cfg_attr(not(unix), allow(dead_code))]
fn until_events(terminal: &mut Terminal, count: usize) -> Vec<String> {
    // The events come from the very screen the wait matched.
    let matched = std::cell::RefCell::new(Vec::new());
    let held = |screen: &str| {
        let whole = cancelled(screen, count);
        if whole {
            *matched.borrow_mut() = events(screen);
        }
        whole
    };
    if terminal.wait_for_screen(TIMEOUT, held).is_err() {
        panic!("not {count} events: {:#?}", events(&terminal.screen()));
    }
    matched.into_inner()
}

/// Mints an invitation and cancels it with Escape, which leaves an event
/// line, `cancels` times. The pair box of an invitation that has just paired
/// goes first: taken for the new one, it would have Escape sent so soon that
/// the relay reads both keys at once, and acts on the first alone.
// Only LOG-02, which is Unix-only, uses it.
#[cfg_attr(not(unix), allow(dead_code))]
fn mint_and_cancel(terminal: &mut Terminal, cancels: usize) {
    hides(terminal, "│ PIN ");
    for _ in 0..cancels {
        terminal.send("p").unwrap();
        shows(terminal, "│ PIN ");
        terminal.send("\x1b").unwrap();
        hides(terminal, "│ PIN ");
    }
}

// Only LOG-02, which is Unix-only, uses it.
#[cfg_attr(not(unix), allow(dead_code))]
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// How far ahead of UTC a time zone is whose midnight is at least six hours
/// after `wall`, in seconds, and that zone as `TZ` spells it: POSIX counts
/// its offset west of UTC. It is never UTC itself.
// Only LOG-02, which is Unix-only, uses it.
#[cfg_attr(not(unix), allow(dead_code))]
fn far_from_midnight(wall: u64) -> (i64, &'static str) {
    const SIX_HOURS: i64 = 6 * 3600;
    if wall % 86_400 < 12 * 3600 {
        (SIX_HOURS, "LOG-06")
    } else {
        (-SIX_HOURS, "LOG+06")
    }
}

/// The time of day `seconds` after the Unix epoch, as `HH:MM:SS`.
// Only LOG-02, which is Unix-only, uses it.
#[cfg_attr(not(unix), allow(dead_code))]
fn time_of_day(seconds: u64) -> String {
    let day = seconds % 86_400;
    format!("{:02}:{:02}:{:02}", day / 3600, day / 60 % 60, day % 60)
}

/// LOG-02 (R4-5): every events-pane line is also an INFO record. The pane
/// stamps each line of today with the relay machine's local time alone; it
/// keeps the last 200 lines and starts empty on every start. The log stays
/// UTC. The relay's zone is given through the POSIX `TZ` variable, which
/// Windows ignores; the stamping itself is shared code. Its unit tests
/// prove the date a line shows once its day has passed, where the time is a
/// parameter: no midnight comes here, however slow the machine is (#1240).
#[cfg(unix)]
#[test]
fn log_02_the_events_pane_keeps_200_local_lines_and_the_log_stays_utc() {
    let home = Isolation::new();
    let before = now();
    let (ahead, zone) = far_from_midnight(before);
    // Tall enough for the events pane, the lower half, to show 237 lines.
    let mut terminal = start(&home, 480, &[("TZ", zone)]);
    let address = listening(&mut terminal);
    // The oldest line is unlike the rest, so that it can be seen to go.
    let pin = mint(&mut terminal);
    let run = pair_with(address, &pin, &key(), "oldest");
    assert!(matches!(run, PairingRun::Paired(_)), "{run:?}");
    mint_and_cancel(&mut terminal, 199);
    let full = |screen: &str| {
        let shown = events(screen);
        shown.len() == 200 && shown[0].contains(" paired with oldest ")
    };
    if terminal.wait_for_screen(TIMEOUT, full).is_err() {
        panic!("not 200 events: {:#?}", events(&terminal.screen()));
    }
    mint_and_cancel(&mut terminal, 1);
    let shown = until_events(&mut terminal, 200);
    let log = until_logged(&home, "event=\"invitation cancelled\"", 200);
    let after = now();

    let local = |wall: u64| time_of_day(wall.checked_add_signed(ahead).unwrap());
    let today = local(before)..=local(after);
    for line in &shown {
        let (time, event) = line.split_at(8);
        assert_eq!(event, " invitation cancelled", "only the time: {line}");
        assert!(today.contains(&time.to_owned()), "{line}: {today:?}");
    }
    let records: Vec<_> = log.lines().filter(|line| line.contains("event=")).collect();
    assert_eq!(records.len(), 201, "{log}");
    // The log's time is UTC whatever the zone.
    let date = climon2_core::calendar::date;
    let utc = |wall: u64| format!("{}T{}", date(wall), time_of_day(wall));
    let written = utc(before)..=utc(after);
    for record in records {
        assert!(record.contains(" INFO "), "{record}");
        assert!(written.contains(&record[..19].to_owned()), "{record}");
        assert!(record[19..30].contains('Z'), "{record}");
    }

    stop(&mut terminal);
    let mut terminal = start(&home, 40, &[("TZ", zone)]);
    listening(&mut terminal);
    assert_eq!(events(&terminal.screen()), Vec::<String>::new());
    stop(&mut terminal);
    home.assert_clean();
}

/// [`start`] with 24 rows and no more environment, the relay's clock
/// standing still from its first reading.
fn start_stopped(home: &Isolation) -> (Terminal, StillClock) {
    let clock = StillClock::stopped(home.home().join("relay-clock"));
    let file = clock.file().to_str().unwrap();
    let terminal = start(home, 24, &[("CLIMON2_RELAY_CLOCK", file)]);
    (terminal, clock)
}

/// Moves the relay's `clock` to `millis` after its start, waits until the
/// relay has written every record due then, and gives its logs.
fn logged_at(home: &Isolation, clock: &StillClock, millis: u64) -> String {
    clock.set(millis);
    let kept = format!("test hook: long timers kept at {millis} ms ");
    until_logged(home, &kept, 1)
}

/// LOG-04 (R8): connections that fail before authentication are counted:
/// each one is a DEBUG line only, and their summary comes at most once a
/// minute.
#[test]
fn log_04_unauthenticated_connections_are_counted_not_recorded() {
    let home = Isolation::new();
    let (mut terminal, clock) = start_stopped(&home);
    let address = listening(&mut terminal);
    let failed = "relay connection failed before authentication";
    let summed = "relay connections failed before authentication connections=";
    // The first failure is summed up at once; the 19 after it wait for the
    // minute, which starts with that summary.
    drop(TcpStream::connect_timeout(&address, TIMEOUT).unwrap());
    until_logged(&home, summed, 1);
    for _ in 1..20 {
        drop(TcpStream::connect_timeout(&address, TIMEOUT).unwrap());
    }
    let log = until_logged(&home, failed, 20);
    let individual: Vec<_> = log.lines().filter(|line| line.contains(failed)).collect();
    assert!(
        individual.iter().all(|line| line.contains(" DEBUG ")),
        "{log}"
    );
    assert_eq!(individual.len(), 20, "{log}");
    let summaries = |log: &str| -> Vec<u64> {
        log.lines()
            .filter_map(|line| line.split(summed).nth(1))
            .map(|count| count.trim().parse().unwrap())
            .collect()
    };
    let log = logged_at(&home, &clock, 59_999);
    assert_eq!(summaries(&log), [1], "at most one a minute: {log}");
    let log = logged_at(&home, &clock, 60_000);
    assert_eq!(summaries(&log), [1, 19], "{log}");
    assert!(!terminal.screen().contains("authentication"), "screen");
    stop(&mut terminal);
    home.assert_clean();
}

/// LOG-05 (R10, R12) and the start and stop of LOG-03 (R6): the start
/// record gives the release, the address bound, the link revisions and
/// the release constants, once; every 24 hours a "still running" record
/// gives the uptime, the link state and the unauthenticated connections;
/// the stop record gives its cause. The screen shows none of it.
#[test]
fn log_05_the_start_the_daily_record_and_the_stop_are_logged() {
    let home = Isolation::new();
    let (mut terminal, clock) = start_stopped(&home);
    let address = listening(&mut terminal);
    let log = until_logged(&home, "relay started", 1);
    let started = log
        .lines()
        .find(|line| line.contains("relay started"))
        .unwrap();
    for field in [
        format!("version=\"{}\"", env!("CARGO_PKG_VERSION")),
        format!("listen={address}"),
        "revisions=1".to_owned(),
        "advertised_sessions_most=128".to_owned(),
        "pairings_most=64".to_owned(),
        "control_queue_bytes=1048576".to_owned(),
        "control_queue_records=1024".to_owned(),
        "unauthenticated_most=8".to_owned(),
        "limits=".to_owned(),
    ] {
        assert!(started.contains(&field), "{field}: {started}");
    }
    assert!(started.contains(" INFO "), "{started}");
    drop(TcpStream::connect_timeout(&address, TIMEOUT).unwrap());
    until_logged(
        &home,
        "connections failed before authentication connections=1",
        1,
    );

    let log = logged_at(&home, &clock, 24 * 3600 * 1000 - 1);
    assert!(!log.contains("still running"), "not yet: {log}");
    let log = logged_at(&home, &clock, 24 * 3600 * 1000);
    assert_eq!(log.matches("relay still running").count(), 1, "{log}");
    let daily = log
        .lines()
        .find(|line| line.contains("still running"))
        .unwrap();
    assert!(daily.contains(" INFO "), "{daily}");
    assert!(daily.contains("uptime_seconds=86400 "), "{daily}");
    assert!(daily.contains("links=\"listening\""), "{daily}");
    assert!(daily.contains("unauthenticated_connections=1"), "{daily}");
    // The address is shown, and its port can hold any of these digits (#1208).
    let screen = terminal.screen().replace(&address.to_string(), "");
    for hidden in ["128", "1048576", "still running", "uptime"] {
        assert!(!screen.contains(hidden), "{hidden}:\n{screen}");
    }
    stop(&mut terminal);
    let log = logged(&home);
    assert_eq!(log.matches("relay started").count(), 1, "{log}");
    assert!(
        log.contains("relay stopped status=0 cause=\"stopped from its menu\""),
        "{log}"
    );
    home.assert_clean();
}

/// One TCP connection on a clock that starts with it, as a stand-in hub
/// monitor drives the link code over it.
struct Dialled(TcpStream, Instant);

impl climon2_link::Carrier for Dialled {
    fn now(&mut self) -> climon2_link::Time {
        climon2_link::Time::since_start(self.1.elapsed())
    }

    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        std::io::Write::write_all(&mut self.0, bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> std::io::Result<usize> {
        let wait = wait.unwrap_or(TIMEOUT).max(Duration::from_millis(1));
        self.0.set_read_timeout(Some(wait))?;
        std::io::Read::read(&mut self.0, buffer).map_err(|error| match error.kind() {
            std::io::ErrorKind::WouldBlock => std::io::ErrorKind::TimedOut.into(),
            _ => error,
        })
    }
}

/// The operating system's generator, for a stand-in hub monitor.
struct System;

impl climon2_link::Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        climon2_platform::randomness::fill(bytes).unwrap();
    }
}

fn dial(address: SocketAddr) -> Dialled {
    Dialled(
        TcpStream::connect_timeout(&address, TIMEOUT).unwrap(),
        Instant::now(),
    )
}

/// A stand-in hub monitor with the key `own`, suggesting `name`, pairs
/// with the relay at `address` using `pin`; how its run ended.
fn pair_with(address: SocketAddr, pin: &str, own: &StaticKey, name: &str) -> PairingRun {
    let introduction = Introduction::new(*own.public().as_bytes(), name).unwrap();
    let pin = Pin::parse(pin).unwrap();
    let mut hub = HubEnd::pair(Revisions::published(), pin, introduction);
    climon2_link::drive(&mut hub, &mut dial(address), &mut System, |_| {
        Ok(Next::Wait)
    })
    .unwrap();
    hub.pairing().clone()
}

/// The stand-in hub monitor `own`, suggesting `name` in its Hello, links
/// with the relay whose key is `relay` and disconnects at once.
fn link_once(address: SocketAddr, own: &StaticKey, relay: PublicKey, name: &str) {
    let hello = Hello::new("9.9.9", name, 1 << 20).unwrap();
    let mut hub = HubEnd::dialling(Revisions::published(), own.clone(), relay, hello);
    let closing = |end: &mut HubEnd| {
        if matches!(end.link(), Link::Established(_)) {
            let _ = end.close(HubClose::Disconnected);
            return Ok(Next::Step);
        }
        Ok(Next::Wait)
    };
    let _ = climon2_link::drive(&mut hub, &mut dial(address), &mut System, closing);
    assert!(matches!(hub.link(), Link::Ended(_)), "{:?}", hub.link());
}

/// A key for a stand-in hub monitor.
fn key() -> StaticKey {
    let mut private = [0; 32];
    climon2_platform::randomness::fill(&mut private).unwrap();
    climon2_test_term::blanket::key(&private);
    StaticKey::from_private(private)
}

/// LOG-07 (R16, R18) and the invitation outcomes of LOG-03 (R6): a name a
/// hub monitor suggests, in pairing and in its Hello, is logged and shown
/// with its control characters removed. Each failed
/// attempt, the invitation used up, a cancel, a mint and a pairing are
/// INFO records; the PIN is in none.
#[test]
fn log_07_a_hostile_hub_monitors_name_is_logged_and_shown_inert() {
    let home = Isolation::new();
    let mut terminal = start(&home, 30, &[]);
    let address = listening(&mut terminal);
    // As long as a suggested name may be: one longer is refused by the
    // decoders before any record, and display_name's cut is the Link
    // layer's to prove.
    let hostile = format!("\x1b]2;PWNED\x07evil\r\nname{}", "x".repeat(44));
    assert_eq!(hostile.len(), 64);
    let inert = format!("]2;PWNEDevilname{}", "x".repeat(44));

    let pin = mint(&mut terminal);
    for _ in 0..3 {
        let wrong = wrong(&pin);
        let run = pair_with(address, &wrong, &key(), &hostile);
        assert!(matches!(run, PairingRun::Failed { .. }), "{run:?}");
    }
    shows(&mut terminal, " invitation used up");
    mint(&mut terminal);
    terminal.send("\x1b").unwrap();
    shows(&mut terminal, " invitation cancelled");
    let pin = mint(&mut terminal);
    let own = key();
    let PairingRun::Paired(relay) = pair_with(address, &pin, &own, &hostile) else {
        panic!("the stand-in pairs");
    };
    let print = own.public().fingerprint();
    shows(&mut terminal, &format!(" paired with {inert} {print}"));
    link_once(address, &own, PublicKey::from_bytes(*relay.key()), &hostile);
    until_logged(&home, "relay link counters", 1);
    let screen = terminal.screen();
    stop(&mut terminal);

    let log = logged(&home);
    for text in [
        format!("paired with {inert} {print}"),
        format!("linked to {inert} {print} from 127.0.0.1:"),
        format!("relay link up hub=\"{inert}\""),
        format!("relay link counters hub=\"{inert}\""),
    ] {
        assert!(log.contains(&text), "{text}:\n{log}");
    }
    for outcome in [
        "pairing attempt failed from 127.0.0.1:",
        "event=\"invitation used up\"",
        "event=\"invitation cancelled\"",
        "relay invitation minted",
    ] {
        let line = log.lines().find(|line| line.contains(outcome));
        assert!(
            line.is_some_and(|line| line.contains(" INFO ")),
            "{outcome}:\n{log}"
        );
    }
    assert_eq!(log.matches("relay invitation minted").count(), 3, "{log}");
    for leaked in ["\x1b", "\x07", "PWNED\x07", "evil\r"] {
        assert!(!log.contains(leaked), "{leaked:?} in {log}");
    }
    assert!(screen.contains("│]2;PWNEDevilname"), "{screen}");
    home.assert_clean();
}

/// A PIN that is not `pin`.
fn wrong(pin: &str) -> String {
    let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
    let last = (digits.as_bytes()[7] - b'0' + 1) % 10;
    format!("{}{last}", &digits[..7])
}
