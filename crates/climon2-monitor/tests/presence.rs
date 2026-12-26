//! #847 (spec #845; the library's seam "Presence", decided on #618): a
//! consumer reports how it presents the selected session, Covered, Glanced
//! or Viewed. A glanced session is painted and takes input, but is not
//! viewed, its application has focus-out, its attention toasts as under a
//! menu, and its history stays offered. A relay made from the link code
//! plays the session's client, with application focus selected, and hears
//! every Focus and Set viewing the monitor sends.

mod common;

use climon2_core::native;
use climon2_link::{HubRecord, HubStream, RelayStream, client};
use climon2_monitor::{
    Action, Canvas, Consumer, Drive, Event, Look, Monitor, Paste, Presence, Recovery, SessionAt,
    System as Clock, Verdict, toast::Toast,
};
use common::*;
use std::cell::Cell;

/// A consumer with room for 80 by 24, whose window has focus, that places
/// every toast, presenting the selected session as the test sets it, its
/// canvas covered by any toast while the test says so.
struct Presenting(Cell<Presence>, Cell<bool>);

impl Consumer for Presenting {
    fn presence(&self) -> Presence {
        self.0.get()
    }

    fn focused(&self) -> bool {
        true
    }

    fn highlighted(&self, _: &[climon2_monitor::View]) -> Option<Option<SessionAt>> {
        None
    }

    fn size(&self) -> Option<climon2_core::protocol::TerminalSize> {
        Some(climon2_core::protocol::TerminalSize { cols: 80, rows: 24 })
    }

    fn fits(&self, _: &Toast) -> bool {
        true
    }

    fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
        self.1.get()
    }
}

/// One round of `consumer`: a step, then a painted frame.
fn round(monitor: &mut Monitor, consumer: &Presenting) -> Vec<Event> {
    let mut events = monitor.step(&Clock, consumer);
    monitor.frame(now(), consumer);
    events.extend(monitor.painted(consumer));
    events
}

/// Runs rounds until `done` holds of `monitor`.
fn until(monitor: &mut Monitor, consumer: &Presenting, done: impl Fn(&Monitor) -> bool) {
    let reached = give_up::poll_for(|| {
        if done(monitor) {
            return Some(());
        }
        round(monitor, consumer);
        None
    });
    assert!(reached.is_some(), "rows {:?}", monitor.rows());
}

/// Runs rounds until the relay has heard what `done` waits for.
fn until_heard(
    monitor: &mut Monitor,
    consumer: &Presenting,
    served: &Served,
    done: impl Fn(&[HubRecord]) -> bool,
) {
    let reached = give_up::poll_for(|| {
        if done(&served.heard()) {
            return Some(());
        }
        round(monitor, consumer);
        None
    });
    assert!(reached.is_some(), "heard {:?}", served.heard());
}

/// Runs rounds until everything they caused has been written, heard by
/// the relay and answered, and taken in ([`quiet`]).
fn settle(monitor: &mut Monitor, consumer: &Presenting) {
    quiet(monitor, |monitor| drop(round(monitor, consumer)));
}

/// The value of the last Set viewing and of the last Focus in `heard`.
fn flags(heard: &[HubRecord]) -> (Option<u8>, Option<u8>) {
    let (mut viewing, mut focus) = (None, None);
    for record in heard {
        if let HubStream::Request(request) = &record.record {
            match &request.arguments {
                client::Arguments::Viewing(flag) => viewing = Some(flag.value),
                client::Arguments::Focus(flag) => focus = Some(flag.value),
                _ => {}
            }
        }
    }
    (viewing, focus)
}

/// Whether `heard` holds application input of `bytes`.
fn typed(heard: &[HubRecord], bytes: &[u8]) -> bool {
    heard.iter().any(|record| {
        matches!(&record.record, HubStream::Request(request)
            if matches!(&request.arguments, client::Arguments::Input(input) if input.bytes == bytes))
    })
}

/// A whole paste of `bytes`.
fn paste(bytes: &[u8]) -> Action {
    Action::Drive(Drive::Paste(Paste {
        starts: true,
        bytes: bytes.to_vec(),
        ends: true,
    }))
}

/// A monitor that remembers one relay playing `id(1)`'s client with
/// application focus, and the consumer stepping it, viewing it.
fn playing() -> (climon2_test_home::TempHome, Monitor, Presenting, Served) {
    let (directory, root) = home();
    let relay = TestRelay::answering(Streams::Focusing);
    let (stored, own) = record(&relay, "buildbox");
    remember(&root, &[stored]);
    let served = relay.serve(own.public());
    let monitor = started_with(&root, CONFIG);
    served.say(session(1, "vim"));
    let consumer = Presenting(Cell::new(Presence::Viewed), Cell::new(false));
    (directory, monitor, consumer, served)
}

/// Glanced (the viewing, focus and input rules): a viewed session, its
/// application focused, is told it is no longer viewed and loses focus
/// once glanced, yet still takes input, a paste included; covered, it
/// takes none; viewed again, it is viewed and focused again.
#[test]
fn a_glanced_session_takes_input_but_is_neither_viewed_nor_focused() {
    let (_directory, mut monitor, consumer, served) = playing();
    until(&mut monitor, &consumer, |monitor| {
        monitor.taking(&consumer).is_some()
    });
    let set = |viewing: u8, focus: u8| {
        move |heard: &[HubRecord]| flags(heard) == (Some(viewing), Some(focus))
    };
    until_heard(&mut monitor, &consumer, &served, set(1, 1));

    consumer.0.set(Presence::Glanced);
    until_heard(&mut monitor, &consumer, &served, set(0, 0));
    settle(&mut monitor, &consumer);
    assert_eq!(flags(&served.heard()), (Some(0), Some(0)));
    assert!(monitor.taking(&consumer).is_some(), "input stays ready");
    monitor.act(paste(b"glanced"), now(), &consumer);
    until_heard(&mut monitor, &consumer, &served, |heard| {
        typed(heard, b"glanced")
    });

    consumer.0.set(Presence::Covered);
    round(&mut monitor, &consumer);
    assert!(monitor.taking(&consumer).is_none(), "a modal takes input");
    monitor.act(paste(b"covered"), now(), &consumer);
    settle(&mut monitor, &consumer);
    assert!(
        !typed(&served.heard(), b"covered"),
        "the modal owns a paste"
    );

    consumer.0.set(Presence::Viewed);
    until_heard(&mut monitor, &consumer, &served, set(1, 1));
    assert!(monitor.taking(&consumer).is_some());
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// Whether `heard` holds an Acknowledge.
fn acknowledged(heard: &[HubRecord]) -> bool {
    heard.iter().any(|record| {
        matches!(&record.record, HubStream::Request(request)
            if matches!(request.arguments, client::Arguments::Acknowledge(_)))
    })
}

/// Has the played session raise attention episode `episode`, and waits
/// until its row says so.
fn needs_attention(monitor: &mut Monitor, consumer: &Presenting, served: &Served, episode: u64) {
    let attention = client::Status {
        state: native::NEEDS_ATTENTION,
        episode_present: 1,
        episode_id: episode,
        changed_at: *b"2026-11-28T10:05:00.000Z",
    };
    served.send(
        1,
        RelayStream::Event(client::Event {
            generation: 1,
            data: client::Data::Status(attention),
        }),
    );
    until(monitor, consumer, |monitor| {
        monitor.rows()[0].status == "Needs attention"
    });
}

/// Glanced and Undrawn (acknowledgement): an acknowledgement asked while
/// the session is covered is cancelled; one asked while it is not drawn yet
/// or is glanced waits, and is submitted once the session is viewed.
#[test]
fn an_acknowledgement_waits_while_glanced_and_is_cancelled_while_covered() {
    let (_directory, mut monitor, consumer, served) = playing();
    until(&mut monitor, &consumer, |monitor| {
        monitor.taking(&consumer).is_some()
    });
    needs_attention(&mut monitor, &consumer, &served, 7);
    let acknowledge = Action::Look(Look::Acknowledge);

    consumer.0.set(Presence::Covered);
    monitor.act(acknowledge.clone(), now(), &consumer);
    round(&mut monitor, &consumer);
    consumer.0.set(Presence::Viewed);
    settle(&mut monitor, &consumer);
    assert!(!acknowledged(&served.heard()), "covered: cancelled");

    consumer.0.set(Presence::Undrawn);
    monitor.act(acknowledge, now(), &consumer);
    settle(&mut monitor, &consumer);
    assert_eq!(flags(&served.heard()), (Some(0), Some(0)));
    assert!(monitor.taking(&consumer).is_none(), "it takes no input");
    consumer.0.set(Presence::Glanced);
    settle(&mut monitor, &consumer);
    assert!(!acknowledged(&served.heard()), "glanced: not viewed yet");
    consumer.0.set(Presence::Viewed);
    until_heard(&mut monitor, &consumer, &served, acknowledged);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// Glanced (toast eligibility): attention the selected session raises
/// while viewed does not toast; once it is glanced, the episode toasts, as
/// it would under a menu.
#[test]
fn attention_raised_while_viewed_toasts_once_the_session_is_glanced() {
    let (_directory, mut monitor, consumer, served) = playing();
    until(&mut monitor, &consumer, |monitor| {
        monitor.taking(&consumer).is_some()
    });
    until_heard(&mut monitor, &consumer, &served, |heard| {
        flags(heard).0 == Some(1)
    });
    needs_attention(&mut monitor, &consumer, &served, 7);
    settle(&mut monitor, &consumer);
    assert!(monitor.toasts().shown().is_none(), "viewed: no toast");

    consumer.0.set(Presence::Glanced);
    until(&mut monitor, &consumer, |monitor| {
        monitor.toasts().shown().is_some()
    });
    assert_eq!(monitor.toasts().shown().unwrap().label, TITLE);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// TST-09 (Library, #2082): a session a tip covers is not viewed, so
/// attention arriving under the tip is announced, as under any other toast,
/// and its toast takes the tip off the screen.
#[test]
fn tst_09_attention_arriving_under_a_tip_is_announced() {
    let (_directory, mut monitor, consumer, served) = playing();
    until(&mut monitor, &consumer, |monitor| {
        monitor.taking(&consumer).is_some()
    });
    until_heard(&mut monitor, &consumer, &served, |heard| {
        flags(heard).0 == Some(1)
    });
    consumer.1.set(true);
    monitor.tip("a tip".to_owned(), std::time::Duration::from_secs(8));
    until_heard(&mut monitor, &consumer, &served, |heard| {
        flags(heard).0 == Some(0)
    });
    let shown = |monitor: &Monitor| monitor.toasts().shown().map(|toast| toast.label.clone());
    assert_eq!(shown(&monitor).as_deref(), Some("a tip"));
    needs_attention(&mut monitor, &consumer, &served, 7);
    settle(&mut monitor, &consumer);
    assert_eq!(shown(&monitor).as_deref(), Some(TITLE));
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}

/// Glanced (history): a session whose link dropped keeps its history,
/// which stays offered while it is glanced, as while viewed, and is
/// withheld while it is covered.
#[test]
fn a_glanced_session_offers_its_history() {
    let (_directory, mut monitor, consumer, served) = playing();
    until(&mut monitor, &consumer, |monitor| {
        monitor.taking(&consumer).is_some()
    });
    served.drop_link();
    until(&mut monitor, &consumer, |monitor| {
        let rows = monitor.rows();
        monitor.session(&rows).is_some_and(|session| {
            matches!(
                session.canvas,
                Canvas::Retained(_, Some(Recovery::Retrying(_)))
            )
        })
    });
    let offered = |presence| {
        consumer.0.set(presence);
        monitor.history(&consumer).is_some()
    };
    assert!(offered(Presence::Viewed));
    assert!(offered(Presence::Glanced));
    assert!(!offered(Presence::Covered));
    consumer.0.set(Presence::Viewed);
    assert_eq!(leave(&mut monitor), Verdict::Clean);
}
