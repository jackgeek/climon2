//! A restoration on demand, then the live presentation from that point
//! (#1317), through the library's own interface: a consumer asks for a
//! remote session's restoration and keeps a copy of its model from it and
//! the bytes the events bring after it. The relay plays the session's
//! client; each test sends the client records its case needs.
use super::copies::{Stepped, playing_stepped};
use super::*;
use climon2_monitor::{Restoration, Unrestored, view::Cell};
use climon2_vt::{
    Geometry, Limits, Model, Parser,
    view::{Rows, Screen, View},
};

/// Everything a monitor paints from: which screen, its cells, the history
/// beneath a normal screen, the cursor and the modes.
fn painted(view: &View<'_>) -> String {
    let screen = match view.screen() {
        Screen::Normal { rows, history } => {
            format!(
                "normal {:?}\nhistory {:?}",
                cells(rows),
                cells(history.rows)
            )
        }
        Screen::Alternate { rows } => format!("alternate {:?}", cells(rows)),
    };
    format!("{screen}\n{:?}\n{:?}", view.cursor(), view.modes())
}

/// Each row's cells, top row first.
fn cells(rows: Rows<'_>) -> Vec<Vec<Cell<'_>>> {
    rows.iter().map(|row| row.cells().collect()).collect()
}

/// A consumer's copy of a model: a fresh model of the restoration's size,
/// fed it.
fn copied(restoration: &Restoration) -> Model {
    let size = Geometry::for_host(restoration.cols, restoration.rows).unwrap();
    let limits = Limits {
        bytes: 1 << 30,
        history_rows: 10_000,
        history_bytes: usize::MAX,
    };
    let mut copy = Model::new(size, limits).unwrap();
    copy.feed(&mut Parser::new(), &restoration.bytes).unwrap();
    copy
}

/// What the selected session's canvas paints, if it shows terminal
/// content.
fn canvas(monitor: &Monitor) -> Option<String> {
    let rows = monitor.rows();
    let session = monitor.session(&rows)?;
    match session.canvas {
        Canvas::View(view) | Canvas::Retained(view, _) => Some(painted(&view)),
        _ => None,
    }
}

/// The played client's record of `data`, under its one connection.
fn record(served: &Served, data: client::Data) {
    served.send(
        1,
        RelayStream::Event(client::Event {
            generation: 1,
            data,
        }),
    );
}

/// The played client's Display of `bytes` under restoration `restoration`
/// of control period 1.
fn display(served: &Served, restoration: u64, bytes: &[u8]) {
    let authority = client::Barrier {
        period: 1,
        restoration_id: restoration,
    };
    let bytes = bytes.to_vec();
    record(
        served,
        client::Data::Display(client::Display { authority, bytes }),
    );
}

/// The presentation `events` bring `id`'s copy, in order.
fn presented(events: &[Event], id: &SessionAt) -> Vec<Vec<u8>> {
    let bytes = |event: &Event| match event {
        Event::Presentation(of, bytes) if of == id => Some(bytes.clone()),
        _ => None,
    };
    events.iter().filter_map(bytes).collect()
}

/// How many times `events` supersede `id`'s copy.
fn superseded(events: &[Event], id: &SessionAt) -> usize {
    let of = |event: &&Event| matches!(event, Event::Superseded(of) if of == id);
    events.iter().filter(of).count()
}

/// The remote session, once the monitor controls it with its restoration
/// applied and ready.
fn controlled(stepped: &mut Stepped) -> SessionAt {
    stepped.until(|monitor| monitor.taking(&Fake).is_some());
    stepped.monitor.selected().unwrap().clone()
}

/// A copy made from a restoration and fed the presentation events after
/// it paints what the library's model paints after every batch of
/// output; nothing the model took before the restoration comes as an
/// event. A restoration the daemon sends replaces the model whole: its
/// bytes never come as presentation, and it supersedes the copy once.
#[test]
fn a_copy_fed_the_restoration_and_then_the_presentation_paints_what_the_model_paints() {
    let (mut stepped, served) = playing_stepped();
    let id = controlled(&mut stepped);
    display(&served, 1, b"\r\nbefore any copy");
    let events = stepped.heard_all(&served, "before");
    assert_eq!(presented(&events, &id), Vec::<Vec<u8>>::new());

    // The client library may cut a Display anywhere: the restoration is
    // asked for inside a sequence, whose end comes after it.
    display(&served, 1, b"\r\n\x1b[4;3");
    stepped.heard_all(&served, "cut");
    let restoration = stepped.monitor.restoration(&id, usize::MAX).unwrap();
    assert_eq!((restoration.cols, restoration.rows), (80, 23));
    let mut copy = copied(&restoration);
    assert_eq!(Some(painted(&copy.view())), canvas(&stepped.monitor));
    let batches: [&[&[u8]]; 4] = [
        &[b"2munderlined green"],
        &[b"\r\n\x1b[31mred", b"\x1b[0m and \x1b[1;44mbold on blue"],
        &[b"\x1b[?25l\x1b[5;10Hplaced", b"\x1b[3 q"],
        &[&b"\r\nscrolled".repeat(30), b"\x1b[?1049h\x1b[2Jalternate"],
    ];
    for (turn, batch) in batches.iter().enumerate() {
        for bytes in *batch {
            display(&served, 1, bytes);
        }
        let events = stepped.heard_all(&served, &format!("turn {turn}"));
        assert_eq!(presented(&events, &id), *batch, "in order, each once");
        for bytes in presented(&events, &id) {
            copy.feed(&mut Parser::new(), &bytes).unwrap();
        }
        let shown = canvas(&stepped.monitor);
        assert_eq!(Some(painted(&copy.view())), shown, "after turn {turn}");
    }

    let next = client::Restoration {
        period: 1,
        restoration_id: 2,
        geometry: client::Geometry {
            columns: 80,
            rows: 23,
        },
    };
    record(&served, client::Data::RestorationStart(next));
    display(&served, 2, b"restored again");
    let barrier = client::Barrier {
        period: 1,
        restoration_id: 2,
    };
    record(&served, client::Data::RestorationComplete(barrier));
    display(&served, 2, b" and after");
    let events = stepped.heard_all(&served, "superseded");
    assert_eq!(superseded(&events, &id), 1, "{events:?}");
    assert_eq!(presented(&events, &id), Vec::<Vec<u8>>::new());
    let again = stepped.monitor.restoration(&id, usize::MAX).unwrap();
    assert_eq!(
        Some(painted(&copied(&again).view())),
        canvas(&stepped.monitor)
    );
    assert_eq!(stepped.leave(), Verdict::Clean);
}

/// Only what a canvas shows is restored: nothing for a session the
/// monitor does not know, nor for one another client took control of,
/// whose canvas shows the take control screen; the kept history of one whose link
/// dropped is.
#[test]
fn only_terminal_content_a_canvas_shows_is_restored() {
    let (mut stepped, served) = playing_stepped();
    let id = controlled(&mut stepped);
    let unknown = SessionAt::remote(id.machine.relay().unwrap(), common::id(9));
    let restored = |stepped: &mut Stepped, id| stepped.monitor.restoration(id, usize::MAX);
    assert_eq!(restored(&mut stepped, &unknown), Err(Unrestored::Nothing));
    assert!(restored(&mut stepped, &id).is_ok());
    let revoked = client::Revoked {
        period: 1,
        restoration_id: 1,
        reason: native::TAKEOVER,
    };
    record(&served, client::Data::Revoked(revoked));
    stepped.until(|monitor| canvas(monitor).is_none());
    assert_eq!(restored(&mut stepped, &id), Err(Unrestored::Nothing));

    served.drop_link();
    stepped.until(|monitor| canvas(monitor).is_some());
    let kept = restored(&mut stepped, &id).unwrap();
    assert_eq!(
        Some(painted(&copied(&kept).view())),
        canvas(&stepped.monitor)
    );
    assert_eq!(stepped.leave(), Verdict::Clean);
}
