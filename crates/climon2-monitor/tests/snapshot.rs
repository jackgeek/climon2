//! #1318 (spec #1300, "A bounded plain-text snapshot"): through the
//! library's own interface, a consumer takes a plain-text snapshot of a
//! session's screen and history as its canvas paints them, while it is
//! shown and once it is retained; a session that shows nothing is refused,
//! and so is a snapshot when `memory.total_bytes` has no room left. A relay
//! made from the link code plays the session's client, whose restoration
//! shows `remote screen` on an 80x23 screen. The monitor is stepped on a
//! clock that stands still; waits end on what the monitor shows.

mod common;

use climon2_monitor::{Canvas, Clock, Line, Monitor, Refused, SessionAt, Verdict};
use common::{give_up::wait_for, *};
use std::sync::Arc;

/// The memory a snapshot's line takes beside its text.
const ROW: usize = std::mem::size_of::<Line>();

/// A monitor in a home of its own, configured with `config`, that remembers
/// one relay playing `command`'s session, and that session.
struct Playing {
    _directory: climon2_test_home::TempHome,
    monitor: Monitor,
    relay: TestRelay,
    /// The link while it is up.
    served: Option<Served>,
    remote: SessionAt,
    clock: Manual,
}

/// [`Playing`], the monitor stepped, its links run and its store looked
/// at on `clock`, which stands still.
fn playing(config: &str, command: &str, clock: Manual) -> Playing {
    let (directory, root) = home();
    let relay = TestRelay::answering(Streams::PLAY);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let clocks = (Arc::new(clock.clone()) as _, Arc::new(clock.clone()) as _);
    let monitor = started_looking(&root, config, clocks, "info");
    served.say(session(1, command));
    let remote = SessionAt::remote(relay.identity.public(), id(1));
    Playing {
        _directory: directory,
        monitor,
        relay,
        served: Some(served),
        remote,
        clock,
    }
}

impl Playing {
    /// Steps and paints the monitor until its selected session's canvas
    /// is `canvas`.
    fn until(&mut self, what: &str, canvas: impl Fn(&Canvas<'_>) -> bool) {
        let Self { monitor, clock, .. } = self;
        wait_for(what, || {
            monitor.step(clock, &Fake);
            monitor.frame(clock.now(), &Fake);
            monitor.painted(&Fake);
            let rows = monitor.rows();
            let session = monitor.session(&rows);
            session
                .is_some_and(|session| canvas(&session.canvas))
                .then_some(())
        });
    }

    /// Shuts the monitor down, and gives what its shutdown proved.
    fn leave(&mut self) -> Verdict {
        let Self { monitor, clock, .. } = self;
        monitor.shut_down();
        wait_for("the shutdown", || {
            monitor.waited();
            monitor.waiting(clock.now()).is_none().then_some(())
        });
        monitor.left()
    }
}

/// The lines of the played session's screen: `remote screen`, then 22
/// blank rows, none wrapping.
fn remote_screen() -> Vec<Line> {
    let blank = || Line {
        text: "".into(),
        wraps: false,
    };
    let shown = Line {
        text: "remote screen".into(),
        wraps: false,
    };
    std::iter::once(shown)
        .chain(std::iter::repeat_with(blank).take(22))
        .collect()
}

/// The bytes of [`remote_screen`].
const SCREEN: usize = 13 + 23 * ROW;

/// What a snapshot of `id` within `limit` holds: its lines, whether older
/// history was left out and its bytes.
fn taken(
    monitor: &Monitor,
    id: &SessionAt,
    limit: usize,
) -> Result<(Vec<Line>, bool, usize), Refused> {
    let snapshot = monitor.snapshot(id, limit)?;
    Ok((
        snapshot.lines().to_vec(),
        snapshot.left_out(),
        snapshot.bytes(),
    ))
}

/// The exact rows of a shown session, nothing left out, within a limit of
/// exactly its bytes; one byte less is refused as too large. The same rows
/// once the link is lost and the session's history is retained read-only.
/// A session with no row shows nothing, and is refused.
#[test]
fn a_shown_or_retained_session_is_snapshot_as_its_canvas_paints_it() {
    let mut playing = playing(CONFIG, "vim", Manual::new());
    playing.until("the session shown", |canvas| {
        matches!(canvas, Canvas::View(_))
    });
    let remote = playing.remote.clone();
    let monitor = &playing.monitor;
    assert_eq!(
        taken(monitor, &remote, SCREEN),
        Ok((remote_screen(), false, SCREEN))
    );
    assert_eq!(taken(monitor, &remote, SCREEN - 1), Err(Refused::TooLarge));
    let unknown = SessionAt::remote(playing.relay.identity.public(), id(2));
    assert_eq!(taken(monitor, &unknown, SCREEN), Err(Refused::NoContent));

    playing.served.take().unwrap().drop_link();
    playing.until("the history retained", |canvas| {
        matches!(canvas, Canvas::Retained(..))
    });
    let monitor = &playing.monitor;
    assert_eq!(
        taken(monitor, &remote, SCREEN),
        Ok((remote_screen(), false, SCREEN))
    );
    assert_eq!(playing.leave(), Verdict::Clean);
}

/// What the monitor holds outside admission (its parser), one link (a read
/// and its largest record) and one stream (its queues and one frame) with
/// `queues.event_bytes` of 16 MiB, and the listing of one session of a
/// 1,000-byte command, as `adv_06` in `tests/streams.rs` counts them: with
/// exactly this total the session runs.
const PARSER: u64 = 2_097_152;
const LINK: u64 = 16_384 + 1_048_576;
const STREAM: u64 = 262_144 + 16_777_216 + 1_048_576;
const LISTING: u64 = 1 + 16 + 4 + (4 + 1000) + 4 + (4 + 9) + 4 + 24 + (4 + 5);

/// The room `memory.total_bytes` always keeps for one pulled copy, at the
/// default `payload.clipboard_kib` (#1273).
const COPY: u64 = 2_449_416;

/// [`Playing`], its one session shown, with a memory total of `spare` bytes
/// over what admission needs to run it.
fn shown_with(spare: u64) -> Playing {
    let total = PARSER + LINK + STREAM + LISTING + spare;
    let config = format!(
        "[monitor.limits]
queues.event_bytes = 16_777_216
resources.release_bytes = 1_048_576

[monitor.limits.memory]
total_bytes = {total}
client_bytes = {total}
history_bytes_total = 16_777_216
history_bytes_per_session = 16_777_216
"
    );
    let mut playing = playing(&config, &"a".repeat(1000), Manual::new());
    playing.until("the session shown", |canvas| {
        matches!(canvas, Canvas::View(_))
    });
    playing
}

/// The refusal with no room: with nothing over what admission needs, the
/// shown session's model and the copy's room take `memory.total_bytes`
/// whole, and a snapshot is refused, though its limit would hold it.
#[test]
fn a_snapshot_is_refused_when_the_memory_total_has_no_room() {
    let mut playing = shown_with(0);
    let remote = playing.remote.clone();
    assert_eq!(
        taken(&playing.monitor, &remote, SCREEN),
        Err(Refused::NoRoom)
    );
    assert_eq!(playing.leave(), Verdict::Clean);
}

/// The snapshots a consumer holds count in `memory.total_bytes` beside the
/// session's model: they are taken until the room left is less than one
/// more, before they alone fill it, and dropping one makes room for one.
#[test]
fn held_snapshots_take_the_room_left_until_they_are_dropped() {
    const SPARE: usize = 1 << 20;
    let mut playing = shown_with(COPY + SPARE as u64);
    let (monitor, remote) = (&playing.monitor, &playing.remote);
    let take = || monitor.snapshot(remote, SCREEN);
    let mut held: Vec<_> = (0..=SPARE / SCREEN).map_while(|_| take().ok()).collect();
    assert!(!held.is_empty());
    assert!((held.len() + 1) * SCREEN < SPARE, "{}", held.len());
    assert_eq!(take().map(drop), Err(Refused::NoRoom));
    held.pop();
    held.push(take().unwrap());
    assert_eq!(take().map(drop), Err(Refused::NoRoom));
    drop(held);
    assert!(take().is_ok());
    assert_eq!(playing.leave(), Verdict::Clean);
}
