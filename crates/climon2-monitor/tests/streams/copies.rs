//! A remote session's clipboard copy through the library (ADR 0023,
//! #1273): its notices cross a link as ordinary session-stream records and
//! raise toasts, the copy command pulls the copy as an ordinary request,
//! and the hub monitor applies its own limit to what a relay says and
//! sends. The relay here answers no Pull clipboard itself: each test
//! answers as its case needs.
use super::*;
use common::give_up::wait_for;

/// The notices the copy command ends with.
const NO_COPY: &str = "This session has no copy";
const WENT: &str = "The copy went with the session";
const UNREACHABLE: &str = "Cannot reach the session";
const LOST: &str = "The copy did not arrive";
const OVERRAN: &str = "Copy too large: more arrived than its size";
const FETCHING: &str = "Fetching the copy…";

/// A monitor that remembers one relay, with the clock its rounds and its
/// links run on. The clock stands still until a test moves it, so no
/// toast, notice or redial waits for, or ends with, time that really
/// passed.
pub(super) struct Stepped {
    /// The monitor's home, which must outlive it.
    _directory: climon2_test_home::TempHome,
    root: std::path::PathBuf,
    pub(super) monitor: Monitor,
    clock: Manual,
    relay: TestRelay,
    /// The monitor's key for the relay.
    own: climon2_link::PublicKey,
}

/// A [`Stepped`] monitor configured with `config`, logging what `filter`
/// lets through, and its relay's link, which plays a client of session 1.
fn stepped(config: &str, filter: &str) -> (Stepped, Served) {
    let (directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let clock = Manual::new();
    let monitor = started_logging(&root, config, std::sync::Arc::new(clock.clone()), filter);
    served.say(session(1, "vim"));
    let stepped = Stepped {
        _directory: directory,
        root,
        monitor,
        clock,
        relay,
        own: own.public(),
    };
    (stepped, served)
}

/// [`stepped`], configured as the suite's monitors are.
pub(super) fn playing_stepped() -> (Stepped, Served) {
    stepped(CONFIG, "info")
}

impl Stepped {
    /// Now, on the clock the test moves.
    fn now(&self) -> Instant {
        climon2_monitor::Clock::now(&self.clock)
    }

    /// One round of a consumer: a step, then a painted frame.
    pub(super) fn round(&mut self) -> Vec<Event> {
        let mut events = self.monitor.step(&self.clock, &Fake);
        self.monitor.frame(self.now(), &Fake);
        events.extend(self.monitor.painted(&Fake));
        events
    }

    /// Runs rounds until `done` holds of the monitor, gathering their
    /// events.
    pub(super) fn until(&mut self, done: impl Fn(&Monitor) -> bool) -> Vec<Event> {
        let mut events = Vec::new();
        wait_for("the monitor's state", || {
            events.extend(self.round());
            done(&self.monitor).then_some(())
        });
        events
    }

    /// The copy command, now.
    fn copy(&mut self) -> Vec<Event> {
        let now = self.now();
        self.monitor.act(Action::Choose(Choice::Copy), now, &Fake)
    }

    /// The notice shown now.
    fn notice(&self) -> Option<&str> {
        self.monitor.notice(self.now())
    }

    /// Runs rounds until `served` has heard `count` Pull clipboard
    /// requests, then answers the last: it holds `named`, a copy's number
    /// and size, or no copy.
    fn answer(&mut self, served: &Served, count: usize, named: Option<(u64, u64)>) {
        let asked = wait_for("each run's Pull clipboard", || {
            self.round();
            Some(pulls(served)).filter(|asked| asked.len() >= count)
        });
        assert_eq!(asked.len(), count, "one request for each run");
        let (number, size) = named.unwrap_or_default();
        let result = client::CopyResult {
            held: u8::from(named.is_some()),
            number,
            size,
        };
        let data = accepted(&asked[count - 1], client::Answer::Clipboard(result));
        event(served, data);
    }

    /// Runs rounds until the copy command says how it ended, and returns
    /// the events until then.
    fn said(&mut self, notice: &str) -> Vec<Event> {
        let now = self.now();
        self.until(|monitor| monitor.notice(now) == Some(notice))
    }

    /// Runs rounds until the monitor hands over a copy, which it returns.
    fn written(&mut self) -> Box<[u8]> {
        wait_for("the copy", || {
            self.round().into_iter().find_map(|event| match event {
                Event::Clipboard(bytes) => Some(bytes),
                _ => None,
            })
        })
    }

    /// The shown toast's label and hint, once there is one. It names the
    /// session's machine apart from its label, by the name the hub
    /// remembers the relay by, for its consumer to draw as a chip (#1474).
    fn toasted(&mut self) -> (String, Option<String>) {
        let mut events = self.until(|monitor| monitor.toasts().shown().is_some());
        events.extend(self.round());
        assert_eq!(copies(&events), 0);
        let shown = self.monitor.toasts().shown().unwrap();
        assert_eq!(shown.machine.as_deref(), Some("buildbox"), "{shown:?}");
        (shown.label.clone(), shown.detail.clone())
    }

    /// Runs rounds until the monitor has heard every record sent to it so
    /// far, gathering their events. A link keeps its records in order, so
    /// once the title sent here shows, everything sent before it was
    /// heard.
    pub(super) fn heard_all(&mut self, served: &Served, title: &str) -> Vec<Event> {
        let state = native::VALUE;
        let value = title.as_bytes().to_vec();
        event(served, client::Data::Title(client::Title { state, value }));
        self.until(|monitor| monitor.rows()[0].label == title)
    }

    /// What every toast queued says, in turn, and the events of showing
    /// them. Each is dismissed as soon as it shows, so the next one
    /// begins: the clock stands still throughout.
    fn all_toasts(&mut self) -> (Vec<String>, Vec<Event>) {
        let now = self.now();
        let (mut said, mut events) = (Vec::new(), Vec::new());
        while let Some(toast) = self.monitor.toasts().shown() {
            said.push(format!("{} {:?}", toast.label, toast.detail));
            assert!(said.len() < 5, "more than a queue holds: {said:?}");
            let dismiss = Action::Look(Look::Toast(Toasting::Dismiss));
            events.extend(self.monitor.act(dismiss, now, &Fake));
            self.monitor.frame(now, &Fake);
        }
        (said, events)
    }

    /// Shuts the monitor down and gives its verdict.
    pub(super) fn leave(&mut self) -> Verdict {
        leave(&mut self.monitor)
    }
}

/// A Clipboard event of `kind` for the stream 1 of `served`, in
/// `generation`.
fn copying(served: &Served, generation: u64, kind: u32, named: (u64, u64), bytes: &[u8]) {
    let data = client::Data::Clipboard(client::Clipboard {
        kind,
        number: named.0,
        size: named.1,
        bytes: bytes.to_vec(),
    });
    served.send(1, RelayStream::Event(client::Event { generation, data }));
}

/// The notice that the session's command made copy `number` of `size`
/// bytes.
fn made(served: &Served, number: u64, size: u64) {
    copying(served, 1, native::COPIED, (number, size), b"");
}

/// Bytes of a pulled copy, each of `chunks` as one record, and their end.
fn bytes(served: &Served, chunks: &[&[u8]]) {
    for chunk in chunks {
        copying(served, 1, native::COPY_CHUNK, (0, 0), chunk);
    }
    copying(served, 1, native::COPY_END, (0, 0), b"");
}

/// The Pull clipboard requests `served` heard.
fn pulls(served: &Served) -> Vec<client::Request> {
    let pull = |request: &client::Request| request.arguments == client::Arguments::PullClipboard;
    let mut requests = requests(&served.heard());
    requests.retain(pull);
    requests
}

/// How many of `events` hand over a copy.
fn copies(events: &[Event]) -> usize {
    let copy = |event: &&Event| matches!(event, Event::Clipboard(_));
    events.iter().filter(copy).count()
}

/// STR-07 (C11, ADR 0023): a copy made in a remote session is announced
/// by an ordinary session-stream record and raises a toast that names the
/// session and the size, never the text, and its machine apart from them. Nothing is asked of
/// the relay and nothing is sent to the user's clipboard until the copy
/// command, which asks for the copy as an ordinary request and hands over
/// exactly the bytes that arrive, once they are all there. Every run asks
/// again: the monitor keeps no copy. While a pull is still arriving a
/// second after its run, and not a millisecond sooner, the notice says so.
#[test]
fn str_07_a_remote_copy_is_announced_and_pulled_by_the_copy_command() {
    let (mut hub, served) = playing_stepped();
    hub.until(taking);
    made(&served, 1, 5);
    let (shown, hint) = hub.toasted();
    assert_eq!(shown, "remote-title: copied 5 B");
    assert_eq!(hint, None, "the copy key is the consumer's to name");
    assert_eq!(pulls(&served), [], "nothing is pulled ahead of the command");

    assert_eq!(hub.copy(), [], "the copy is not here yet");
    assert_eq!(hub.notice(), None);
    hub.clock.advance(Duration::from_millis(999));
    assert_eq!(hub.notice(), None);
    hub.clock.advance(Duration::from_millis(1));
    assert_eq!(hub.notice(), Some(FETCHING));
    hub.answer(&served, 1, Some((1, 5)));
    bytes(&served, &[b"He", b"llo"]);
    assert_eq!(&*hub.written(), b"Hello");
    assert_eq!(hub.notice(), None);

    made(&served, 2, 3);
    hub.heard_all(&served, "sent after copy 2");
    assert_eq!(hub.copy(), []);
    hub.answer(&served, 2, Some((2, 3)));
    bytes(&served, &[&[0, 255, 7]]);
    assert_eq!(&*hub.written(), [0, 255, 7]);
    assert_eq!(hub.leave(), Verdict::Clean);
}

/// STR-07 (ADR 0023): the monitor knows from a session's notices whether
/// it holds a copy, so the copy command for a session that gave none says
/// so without asking its relay. A relay that then answers a pull with no
/// copy is believed.
#[test]
fn str_07_a_session_with_no_copy_is_answered_without_asking() {
    let (mut hub, served) = playing_stepped();
    hub.until(taking);
    let session = hub.monitor.rows()[0].id.clone();
    assert_eq!(hub.monitor.copy_held(&session), None);
    assert_eq!(hub.monitor.uncopied(), None, "no run ended yet");
    assert_eq!(hub.copy(), []);
    assert_eq!(hub.notice(), Some(NO_COPY));
    // A consumer that says the ending its own way is told why, once.
    let no_copy = Some((climon2_monitor::Uncopied::NoCopy, NO_COPY.to_owned()));
    assert_eq!(hub.monitor.uncopied(), no_copy);
    assert_eq!(hub.monitor.uncopied(), None);
    made(&served, 1, 5);
    hub.toasted();
    assert_eq!(pulls(&served), []);
    assert_eq!(hub.monitor.copy_held(&session), Some((1, 5)));

    assert_eq!(hub.copy(), []);
    hub.answer(&served, 1, None);
    // The relay's answer ends the second run, which is told as the first.
    let told = wait_for("why the second run handed nothing over", || {
        assert_eq!(copies(&hub.round()), 0);
        hub.monitor.uncopied()
    });
    assert_eq!(Some(told), no_copy);
    assert_eq!(hub.notice(), Some(NO_COPY));
    assert_eq!(hub.leave(), Verdict::Clean);
}

/// The hub monitor's limit, set to 1 KiB.
const ONE_KIB: &str = "monitor.limits.payload.clipboard_kib = 1";

/// STR-07 (ADR 0023): a session may hold a copy larger than this monitor
/// accepts. Its notice states the size, so the toast and the copy command
/// both say the copy is too large for this monitor, with the copy's size
/// and the monitor's limit, and the relay is never asked. A copy of
/// exactly the limit is pulled.
#[test]
fn str_07_a_copy_larger_than_the_hub_monitors_limit_is_refused_without_asking() {
    let (mut hub, served) = stepped(ONE_KIB, "info");
    hub.until(taking);
    made(&served, 1, 1025);
    let (shown, _) = hub.toasted();
    let toast = "remote-title: copy too large for this monitor (1.1 KiB, limit 1 KiB)";
    assert_eq!(shown, toast);
    assert_eq!(hub.copy(), []);
    let notice = "Copy too large for this monitor (1.1 KiB, limit 1 KiB)";
    assert_eq!(hub.notice(), Some(notice));
    hub.heard_all(&served, "sent after the run");
    assert_eq!(pulls(&served), []);

    made(&served, 2, 1024);
    hub.heard_all(&served, "sent after copy 2");
    assert_eq!(hub.copy(), []);
    hub.answer(&served, 1, Some((2, 1024)));
    let whole = [b'x'; 1024];
    bytes(&served, &[&whole[..1000], &whole[1000..]]);
    assert_eq!(&*hub.written(), whole);
    assert_eq!(hub.leave(), Verdict::Clean);
}

/// STR-07 and HOS-03 (ADR 0023): the hub monitor applies its own limit to
/// the size a pull's answer states and to the bytes that arrive, whatever
/// the notice said. An answer that states more than the limit, bytes past
/// the size stated, and an end before it each drop the content: nothing
/// is handed over, and the notice says why. The bytes a refused pull still
/// sends are discarded, and the next run starts afresh.
#[test]
fn str_07_the_hub_monitor_bounds_the_size_stated_and_the_bytes_received() {
    let (mut hub, served) = stepped(ONE_KIB, "info");
    hub.until(taking);
    made(&served, 1, 5);
    hub.toasted();
    let mut events = Vec::new();

    events.extend(hub.copy());
    hub.answer(&served, 1, Some((1, 2048)));
    let overstated = "Copy too large for this monitor (2 KiB, limit 1 KiB)";
    events.extend(hub.said(overstated));
    bytes(&served, &[&[b'x'; 2048]]);

    events.extend(hub.copy());
    hub.answer(&served, 2, Some((1, 5)));
    bytes(&served, &[b"Hello", b"!"]);
    events.extend(hub.said(OVERRAN));

    events.extend(hub.copy());
    hub.answer(&served, 3, Some((1, 5)));
    bytes(&served, &[b"Hell"]);
    events.extend(hub.said(LOST));
    assert_eq!(copies(&events), 0, "nothing partial is handed over");

    assert_eq!(hub.copy(), []);
    hub.answer(&served, 4, Some((1, 5)));
    bytes(&served, &[b"Hello"]);
    assert_eq!(&*hub.written(), b"Hello");
    assert_eq!(hub.leave(), Verdict::Clean);
}

/// STR-07 (ADR 0023, #2575): a session's outcome comes before its client
/// ends. A pull under way that ends with that client says that the copy
/// went with the session. A run between the two says so at once, and
/// asks the relay for nothing.
#[test]
fn str_07_a_copy_goes_with_its_session_once_the_outcome_is_known() {
    for asked_before in [true, false] {
        let (mut hub, served) = playing_stepped();
        hub.until(taking);
        made(&served, 1, 5);
        hub.toasted();
        if asked_before {
            assert_eq!(hub.copy(), []);
            hub.until(|_| !pulls(&served).is_empty());
        }
        let data = client::Data::Final(client::Final {
            command: common::exited(0),
            status: client::AvailableStatus {
                available: 0,
                status: client::Status {
                    state: 0,
                    episode_present: 0,
                    episode_id: 0,
                    changed_at: [0; 24],
                },
            },
        });
        event(&served, data);
        hub.until(|monitor| monitor.rows()[0].status == "Succeeded");
        assert_eq!(hub.notice(), None);
        if asked_before {
            served.drop_link();
            assert_eq!(copies(&hub.said(WENT)), 0);
        } else {
            assert_eq!(hub.copy(), []);
            assert_eq!(hub.notice(), Some(WENT));
            assert_eq!(pulls(&served), []);
        }
        let went = (climon2_monitor::Uncopied::Went, WENT.to_owned());
        assert_eq!(hub.monitor.uncopied(), Some(went));
        assert_eq!(hub.leave(), Verdict::Clean);
    }
}

/// How far the test moves the clock for the relay to be dialled again:
/// past any wait the monitor's retry settings give a first redial.
const REDIAL: Duration = Duration::from_secs(3_600);

/// STR-02 and STR-07 (ADR 0023): the copy already there on the first
/// connection to a session raises no toast, and the copy command pulls
/// it. A link that drops during a pull says the copy did not arrive, and
/// while the link is down the session cannot be reached. A copy made
/// while the link was down is announced when the new stream's client says
/// it holds one; the same copy named again is not. The relay is dialled
/// again when the test moves the clock.
#[test]
fn str_07_a_copy_made_while_the_link_was_down_is_announced_on_reconnecting() {
    let (mut hub, served) = playing_stepped();
    hub.until(running);
    copying(&served, 1, native::COPY_HELD, (1, 5), b"");
    hub.heard_all(&served, "sent after the notice");
    let unannounced = hub.monitor.toasts().shown().is_none();
    assert!(unannounced, "it was already there");

    assert_eq!(hub.copy(), []);
    hub.answer(&served, 1, Some((1, 5)));
    copying(&served, 1, native::COPY_CHUNK, (0, 0), b"Hel");
    hub.heard_all(&served, "sent after the bytes");
    served.drop_link();
    assert_eq!(copies(&hub.said(LOST)), 0);
    hub.until(|monitor| monitor.rows().iter().any(|row| row.status == "Link lost"));
    assert_eq!(hub.copy(), []);
    assert_eq!(hub.notice(), Some(UNREACHABLE));

    let again = hub.relay.serve(hub.own);
    hub.clock.advance(REDIAL);
    again.say(session(1, "vim"));
    hub.until(running);
    copying(&again, 2, native::COPY_HELD, (1, 5), b"");
    let title = client::Title {
        state: native::VALUE,
        value: b"linked again".to_vec(),
    };
    let relinked = |data| {
        RelayStream::Event(client::Event {
            generation: 2,
            data,
        })
    };
    again.send(1, relinked(client::Data::Title(title)));
    hub.until(|monitor| monitor.rows()[0].label == "linked again");
    let unannounced = hub.monitor.toasts().shown().is_none();
    assert!(unannounced, "the monitor knew copy 1");
    copying(&again, 2, native::COPY_HELD, (2, 7), b"");
    let (shown, _) = hub.toasted();
    assert_eq!(shown, "linked again: copied 7 B");
    assert_eq!(hub.leave(), Verdict::Clean);
}

/// HOS-03 (T9, C11): a relay's copy records, sent repeatedly, never reach
/// the user's clipboard without the copy command and never show their
/// text. Notices that smuggle text raise toasts that name sizes only, a
/// notice that names nothing and a record of an unknown kind are ignored,
/// and bytes and ends that answer no pull are discarded at every size. No
/// setting lets them through (pass-through was removed on 2026-11-30).
#[test]
fn hos_03_remote_copies_never_write_the_clipboard_unasked() {
    const SECRET: &[u8] = b"SECRET-TEXT-0123";
    let (mut hub, served) = playing_stepped();
    hub.until(taking);
    let mut events = Vec::new();
    let sizes = [1, 2, 100, 65_535, 65_536, 65_537, 200_000, 1, 65_536];
    for (turn, size) in sizes.into_iter().enumerate() {
        let mut unasked = vec![b'x'; size];
        unasked[..SECRET.len().min(size)].copy_from_slice(&SECRET[..SECRET.len().min(size)]);
        let number = turn as u64 + 1;
        copying(&served, 1, native::COPIED, (number, size as u64), SECRET);
        copying(&served, 1, native::COPIED, (0, 5), SECRET);
        copying(&served, 1, native::COPIED, (number + 1, 0), SECRET);
        copying(&served, 1, 9, (number + 1, 5), SECRET);
        copying(&served, 1, native::COPY_CHUNK, (0, 0), &unasked);
        copying(&served, 1, native::COPY_END, (0, 0), SECRET);
        copying(&served, 1, native::COPY_TOO_LARGE, (0, 2048), SECRET);
        events.extend(hub.heard_all(&served, &format!("turn {turn}")));
        // The queue holds three toasts and drops what comes after, so each
        // turn's are read before the next: the copy and the too-large one.
        let (said, shown) = hub.all_toasts();
        events.extend(shown);
        assert_eq!(said.len(), 2, "{said:?}");
        let told = said.iter().any(|text| text.contains("SECRET"));
        assert!(!told, "{said:?}");
        let over = "copy too large to offer (over 2 KiB)";
        assert!(said[1].contains(over), "{said:?}");
    }
    assert_eq!(copies(&events), 0, "nothing is written unasked");
    assert_eq!(pulls(&served), [], "nothing is pulled unasked");

    assert_eq!(hub.copy(), []);
    hub.answer(&served, 1, Some((9, 4)));
    bytes(&served, &[b"last"]);
    assert_eq!(&*hub.written(), b"last");
    assert_eq!(hub.leave(), Verdict::Clean);
}

/// LOG-07 (R18) through the library: text a remote session copies,
/// announced, pulled and then handed over for the host's clipboard,
/// appears in no log, with the monitor logging at trace level.
#[test]
fn log_07_a_remote_copy_reaches_no_log_at_any_level() {
    let (mut hub, served) = stepped(CONFIG, "trace");
    hub.until(taking);
    made(&served, 1, 18);
    hub.toasted();
    assert_eq!(hub.copy(), []);
    hub.answer(&served, 1, Some((1, 18)));
    bytes(&served, &[b"COPY-SECRET-logged"]);
    assert_eq!(&*hub.written(), b"COPY-SECRET-logged");
    assert_eq!(hub.leave(), Verdict::Clean);
    let logged = every_log(&hub.root);
    assert!(logged.contains("relay linked"), "{logged}");
    assert!(!logged.contains("COPY-SECRET"), "{logged}");
}
