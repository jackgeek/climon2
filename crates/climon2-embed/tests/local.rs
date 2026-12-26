//! A local instance on its owner thread, over a fake client library: the
//! native calls client embedding makes, in their order, and what it tells
//! its consumer of each (ADR 0011; #489). Expected values are written from
//! the native header.
use climon2_core::{keys::ControlKey, native, protocol::TerminalSize};
use climon2_embed::{
    instance::{Drain, Instance as _, KILL_ID, Leave, OPEN_ID, Retry, Stop, Terminal},
    owner::{self, Environment, Role, Signal, Startup},
    request::{Authority, Request},
};
use climon2_platform::native_path;
use fake::*;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[path = "local/fake.rs"]
mod fake;
#[path = "support/give_up.rs"]
mod give_up;
#[path = "local/yielding.rs"]
mod yielding;

const OPEN: &str = "submit tag 1 id 1 reserved 0: mode 1 geometry 0x0 \
    required [\"daemon-wire-v1\", \"monitor-v1\"] \
    optional [\"title-v1\", \"status-v1\", \"notification-v1\", \"progress-v1\", \"focus-v1\", \"clipboard-v1\", \"annotations-v1\", \"break-v1\", \"yield-v1\"]";

/// LIB-06 and COM-05 (over the fake library): the owner thread creates the
/// instance with its session's startup, submits monitor Open as request 1
/// and publishes the handles; requests go in under their IDs and the
/// created generation; each delivery is read, then released at once; run
/// returns after shutdown, leaving terminal evidence; the instance is
/// destroyed only once its consumer has released its handles.
#[test]
fn a_monitoring_instance_runs_from_create_to_destroy_in_order() {
    let running = start(1, Role::Monitor, Script::default());
    let (local, refused) = running.published();
    assert_eq!(refused, None);
    let fake = running.fake();
    assert_eq!(fake.calls(), ["create", OPEN]);
    assert_eq!(OPEN_ID, 1);

    let path = |path: PathBuf| (native_path::ENCODING, native_path::encode(&path));
    let home = running.home.path();
    let started = &fake.started;
    assert_eq!(started.generation, GENERATION);
    assert_eq!(started.release, b"0.1.0");
    let layout = layout(home);
    assert_eq!(started.metadata, path(layout.metadata(&running.id)));
    assert_eq!(started.home, path(layout.root().to_owned()));
    assert_eq!(started.runtime, path(home.join("run")));
    assert_eq!(started.settings, (1, 0x1d, 0, 0));
    assert_eq!(started.filter, b"debug");
    let limits = climon2_core::config::Limits::default().library();
    assert_eq!(started.client_bytes, limits.client_bytes);
    assert_eq!(started.thread.as_deref(), Some("client"));
    let (present, encoding, log) = started.log.clone();
    assert_eq!((present, encoding), (1, native_path::ENCODING));
    let logs = layout.root().join("logs").join(running.id.as_str());
    assert!(logs.is_dir(), "the session's log directory is created");
    let prefix = native_path::encode(&logs.join("library-"));
    assert!(log.starts_with(&prefix), "{log:?}");
    // In the platform's native encoding, which is UTF-16LE on Windows.
    let suffix = native_path::encode(Path::new(&format!("-{GENERATION}.log")));
    assert!(log.ends_with(&suffix), "{log:?}");

    assert_eq!(local.notification(), Ok(41));
    let held = Authority {
        generation: 4,
        period: 5,
        restoration: 6,
    };
    assert_eq!(
        local.submit(9, &Request::Input(held, b"hi".to_vec())),
        Ok(())
    );
    assert_eq!(local.submit(10, &Request::Acquire), Ok(()));
    let size = TerminalSize { cols: 80, rows: 24 };
    assert_eq!(local.submit(11, &Request::Resize(held, size)), Ok(()));
    assert_eq!(local.kill(12), Ok(()));
    assert_eq!(
        fake.calls()[2..],
        [
            "notification",
            "submit tag 2 id 9 reserved 0: authority 4/5/6 bytes [104, 105]",
            "submit tag 4 id 10 reserved 0: generation 7",
            "submit tag 3 id 11 reserved 0: restoration 6 geometry 80x24",
            "submit tag 9 id 12 reserved 0: required 0",
        ]
    );

    let delivery = vec![display(b"shown"), record(native::RESTORATION_COMPLETE)];
    fake.state().queue.push_back(Item::Delivery(delivery));
    let id = running.id.as_str().to_owned();
    let Drain::Events(events) = local.drain(&running.id) else {
        panic!("a delivery");
    };
    assert_eq!(
        events,
        [
            (id.clone(), native::DISPLAY, GENERATION, b"shown".to_vec()),
            (id, native::RESTORATION_COMPLETE, GENERATION, Vec::new()),
        ]
    );
    assert_eq!(
        fake.calls()[7..],
        ["drain", "read", "read", "release_delivery"]
    );
    assert!(matches!(local.drain(&running.id), Drain::Stop(Stop::Empty)));

    local.shutdown();
    assert_eq!(running.stopped(), (Ok(()), Ok(())));
    let Drain::Stop(Stop::Terminal(message, retry, terminal)) = local.drain(&running.id) else {
        panic!("terminal evidence");
    };
    assert_eq!(message, "connection reset");
    assert_eq!(retry, Retry::Passive);
    assert_eq!(
        terminal,
        Terminal {
            failed: Some("io_error: connection reset".into()),
            leave: Leave::Confirmed,
            detached: true,
            closed: true,
            generation: GENERATION,
            error: climon2_embed::instance::Error {
                origin: native::ORIGIN_DAEMON,
                code: "io_error".into(),
                message: "connection reset".into(),
            },
        }
    );
    // The owner waits for the release: nothing is destroyed before it, and
    // the calls below show destroy only after the handles' release.
    assert!(running.signals.try_recv().is_err());
    assert!(!fake.calls().contains(&"destroy".to_owned()));
    assert_eq!(local.release(&running.id), Ok(()));
    running.owner.release();
    assert_eq!(running.done(), Ok(()));
    running.owner.join();
    assert_eq!(
        fake.calls()[11..],
        [
            "drain",
            "shutdown",
            "run returned",
            "drain",
            "release_communication",
            "release_control",
            "destroy",
        ]
    );
}

/// DEL-01 (over the fake library, #117): a Kill-only instance submits its
/// Kill as request 2, requiring no family, and never monitor Open.
#[test]
fn a_kill_only_instance_submits_its_kill_and_never_opens() {
    let running = start(2, Role::KillOnly, Script::default());
    let (local, refused) = running.published();
    assert_eq!(refused, None);
    assert_eq!(KILL_ID, 2);
    assert_eq!(
        running.fake().calls(),
        ["create", "submit tag 9 id 2 reserved 0: required 0"]
    );
    local.shutdown();
    assert_eq!(running.stopped(), (Ok(()), Ok(())));
    assert_eq!(local.release(&running.id), Ok(()));
    running.owner.release();
    assert_eq!(running.done(), Ok(()));
}

/// STR-02 (over the fake library, #503): a relay's instance submits
/// nothing first; each request its hub monitor sends goes in as it stands,
/// under the generation it names, and a refusal comes back with the
/// library's result code and error.
#[test]
fn a_relayed_instance_submits_nothing_first_and_passes_requests_on() {
    let running = start(30, Role::Relayed, Script::default());
    let (local, refused) = running.published();
    assert_eq!(refused, None);
    assert_eq!(running.fake().calls(), ["create"]);
    let acquire = native::Request {
        tag: native::ACQUIRE,
        reserved: 0,
        request_id: 1,
        args: native::RequestArgs { generation: 99 },
    };
    // SAFETY: the request points at nothing.
    assert_eq!(unsafe { local.submit_native(&acquire) }, Ok(()));
    assert_eq!(
        running.fake().calls()[1],
        "submit tag 4 id 1 reserved 0: generation 99"
    );
    local.shutdown();
    assert_eq!(running.stopped(), (Ok(()), Ok(())));
    assert_eq!(local.release(&running.id), Ok(()));
    running.owner.release();
    assert_eq!(running.done(), Ok(()));

    let script = Script {
        submit_fails: true,
        ..Script::default()
    };
    let running = start(31, Role::Relayed, script);
    let (local, refused) = running.published();
    assert_eq!(refused, None);
    // SAFETY: as above.
    let refusal = unsafe { local.submit_native(&acquire) }.unwrap_err();
    assert_eq!(refusal.code, native::BUSY);
    assert_eq!(
        refusal.error,
        climon2_embed::instance::Error {
            origin: native::ORIGIN_LIBRARY,
            code: "busy".into(),
            message: "still in use".into(),
        }
    );
    local.shutdown();
}

/// COM-05 (over the fake library): a first request the library refuses is
/// published with its refusal, and the instance is asked to stop before
/// it runs, so run ends with terminal evidence.
#[test]
fn a_refused_first_request_is_published_with_why_and_stops_the_instance() {
    let script = Script {
        submit_fails: true,
        ..Script::default()
    };
    for (index, role) in [(3, Role::Monitor), (4, Role::KillOnly)] {
        let running = start(index, role, script);
        let (local, refused) = running.published();
        assert_eq!(refused.as_deref(), Some("busy: still in use"));
        assert_eq!(running.fake().calls()[2], "shutdown", "{role:?}");
        assert_eq!(running.stopped(), (Ok(()), Ok(())));
        assert_eq!(
            local.submit(3, &Request::Acquire),
            Err("busy: still in use".into())
        );
        assert_eq!(local.kill(3), Err("busy: still in use".into()));
    }
}

/// REC-01 and LIB-06 (over the fake library): a refused create stops with
/// why and its retry class, publishes no handles and destroys nothing.
#[test]
fn a_refused_create_stops_without_handles_and_destroys_nothing() {
    for (index, code, retry) in [
        (5, native::INVALID_ARGUMENT, Retry::Permanent),
        (6, native::RESOURCE_LIMIT, Retry::Passive),
    ] {
        let script = Script {
            create_fails: Some(code),
            ..Script::default()
        };
        let running = start(index, Role::Monitor, script);
        let refusal = ("refused: create refused".to_owned(), retry);
        assert_eq!(running.stopped(), (Err(refusal), Ok(())));
        assert_eq!(running.done(), Ok(()));
        assert!(!world().fakes.contains_key(&guid(&running.id)));
        running.owner.join();
    }
}

/// EXT-02 and LIB-06 (over the fake library, #118): a failed run is
/// retried passively, with what its report says of its workers.
#[test]
fn a_failed_run_stops_with_why_and_what_its_report_says_of_its_workers() {
    for (index, cleanup, workers) in [
        (7, native::CLEANUP_COMPLETE, Ok(())),
        (
            8,
            native::CLEANUP_INCOMPLETE,
            Err("worker cleanup incomplete".to_owned()),
        ),
    ] {
        let script = Script {
            run_fails: Some(cleanup),
            ..Script::default()
        };
        let running = start(index, Role::Monitor, script);
        let (local, _) = running.published();
        let failed = ("internal_error: run failed".to_owned(), Retry::Passive);
        assert_eq!(running.stopped(), (Err(failed), workers));
        assert_eq!(local.release(&running.id), Ok(()));
        running.owner.release();
        assert_eq!(running.done(), Ok(()));
    }
}

/// EXT-02 (over the fake library, #118): an owner dropped without the
/// release never destroys its instance, whose handles may still be in
/// use, and says so; a destroy the library refuses is reported as itself.
#[test]
fn an_instance_is_never_destroyed_unreleased_and_a_failed_destroy_is_reported() {
    let running = start(9, Role::Monitor, Script::default());
    let (local, _) = running.published();
    local.shutdown();
    assert_eq!(running.stopped(), (Ok(()), Ok(())));
    let Running {
        owner,
        signals,
        id,
        home: _home,
    } = running;
    drop(owner);
    let Signal::Done(destroyed) = give_up::received("the owner's end", &signals) else {
        panic!("the owner's end");
    };
    assert_eq!(destroyed, Err("its handles may still be in use".to_owned()));
    let calls = world().fakes[&guid(&id)].calls();
    assert!(!calls.contains(&"destroy".to_owned()), "{calls:?}");

    let script = Script {
        destroy_fails: true,
        ..Script::default()
    };
    let running = start(10, Role::Monitor, script);
    let (local, _) = running.published();
    local.shutdown();
    assert_eq!(running.stopped(), (Ok(()), Ok(())));
    running.owner.release();
    assert_eq!(running.done(), Err("busy: still in use".to_owned()));
    assert_eq!(running.fake().calls().last().unwrap(), "destroy");
}

/// Sets its flag once the owner thread has let go of what it was given.
struct Ended(Arc<AtomicBool>);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// EXT-02 (over the fake library, #118): joining an owner waits for its
/// thread to end, however long that takes after its last signal.
#[test]
fn joining_an_owner_waits_for_its_thread_to_end() {
    let id = session(14);
    let script = Script {
        create_fails: Some(native::RESOURCE_LIMIT),
        ..Script::default()
    };
    world().scripts.insert(guid(&id), script);
    let home = tempfile::tempdir().unwrap();
    let layout = layout(home.path());
    let runtime = home.path().join("run");
    let startup = Startup::new(&environment(&layout, &runtime), &metadata(&id), 1).unwrap();
    let ended = Arc::new(AtomicBool::new(false));
    let guard = Ended(Arc::clone(&ended));
    let (tell, signals) = mpsc::channel();
    // The thread lingers after its last signal until the test lets it end.
    let (finish, lingering) = mpsc::channel::<()>();
    let tell = move |signal: Signal<Read>| {
        let _held = &guard;
        let last = matches!(signal, Signal::Done(_));
        let _ = tell.send(signal);
        if last {
            let _ = lingering.recv();
        }
    };
    let owner = owner::spawn(&FAKE, 1 << 20, startup, id, Role::Monitor, read, tell).unwrap();
    assert!(matches!(
        give_up::received("run's return", &signals),
        Signal::Stopped(..)
    ));
    assert!(matches!(
        give_up::received("the owner's end", &signals),
        Signal::Done(_)
    ));
    assert!(!ended.load(Ordering::SeqCst), "the thread is still ending");
    finish.send(()).unwrap();
    owner.join();
    assert!(ended.load(Ordering::SeqCst));
}

/// LIB-06 (over the fake library): a failed notification lookup and a
/// failed drain say why; a delivery whose release fails is still read;
/// both handles are released even when one release fails, and the failure
/// is reported.
#[test]
fn failed_calls_are_reported_as_their_code_and_message() {
    let script = Script {
        notification_fails: true,
        release_delivery_fails: true,
        release_communication_fails: true,
        ..Script::default()
    };
    let running = start(11, Role::Monitor, script);
    let (local, _) = running.published();
    let fake = running.fake();
    assert_eq!(
        local.notification(),
        Err("internal_error: no descriptor".into())
    );
    let delivery = vec![record(native::RESTORATION_COMPLETE)];
    fake.state().queue.push_back(Item::Delivery(delivery));
    let Drain::Events(events) = local.drain(&running.id) else {
        panic!("a delivery");
    };
    assert_eq!(events.len(), 1);
    local.shutdown();
    assert_eq!(running.stopped(), (Ok(()), Ok(())));
    assert_eq!(local.release(&running.id), Err("busy: still in use".into()));
    let calls = fake.calls();
    assert_eq!(
        calls[calls.len() - 2..],
        ["release_communication", "release_control"]
    );

    let script = Script {
        drain_fails: true,
        release_control_fails: true,
        ..Script::default()
    };
    let running = start(12, Role::Monitor, script);
    let (local, _) = running.published();
    let Drain::Stop(Stop::Failed(why)) = local.drain(&running.id) else {
        panic!("a failed drain");
    };
    assert_eq!(why, "internal_error: drain failed");
    local.shutdown();
    assert_eq!(running.stopped(), (Ok(()), Ok(())));
    assert_eq!(local.release(&running.id), Err("busy: still in use".into()));
}

/// What create was given for session `index`'s startup in connection 1,
/// with `take_control` and the library log's `filter` in a fresh home.
fn started(index: u8, take_control: Option<ControlKey>, filter: &str) -> Started {
    let id = session(index);
    world().scripts.insert(guid(&id), Script::default());
    let home = tempfile::tempdir().unwrap();
    let layout = layout(home.path());
    let runtime = home.path().join("run");
    let environment = Environment {
        take_control: take_control.map(Into::into),
        filter,
        ..environment(&layout, &runtime)
    };
    let startup = Startup::new(&environment, &metadata(&id), 1).unwrap();
    let (tell, signals) = mpsc::channel();
    let tell = move |signal| {
        let _ = tell.send(signal);
    };
    let owner = owner::spawn(
        &FAKE,
        1 << 20,
        startup,
        id.clone(),
        Role::Monitor,
        read,
        tell,
    );
    let Signal::Published(local, None) = give_up::received("the handles", &signals) else {
        panic!("create accepted the startup and the handles were published");
    };
    local.shutdown();
    drop(owner);
    world().fakes[&guid(&id)].started.clone()
}

/// A configured take-control key is enabled with its byte; the library
/// log's directory that cannot be created is the startup's error.
#[test]
fn a_startup_carries_the_take_control_key_and_fails_without_its_log_directory() {
    let started = started(13, ControlKey::from_byte(0x14), "debug");
    assert_eq!(started.settings, (1, 0x1d, 1, 0x14));
    assert_eq!(started.generation, 1);

    let home = tempfile::tempdir().unwrap();
    let blocked = home.path().join("blocked");
    std::fs::write(&blocked, b"a file where a home is wanted").unwrap();
    let nowhere = layout(&blocked);
    let runtime = home.path().join("run");
    let environment = environment(&nowhere, &runtime);
    assert!(Startup::new(&environment, &metadata(&session(13)), 1).is_err());
}

/// An empty library log filter reaches create as the header's empty
/// buffer, a null pointer and zero length, which create accepts.
#[test]
fn an_empty_log_filter_reaches_create_as_an_empty_buffer() {
    assert_eq!(started(15, None, "").filter, b"");
}
