//! Yield and Retake through client embedding's client-instance interface
//! (`climon2_embed::instance::Instance`, ADR 0019, #1309), against real
//! session daemons started through the packaged CLI. Each consumer runs in
//! a process of its own, this test program started again, where it loads
//! the installed client library as a monitor does; that process's library
//! has a clock standing still, so no deadline of its passes because the
//! machine is slow.

#[allow(dead_code)]
mod support;

use climon2_core::{
    SessionId,
    config::Limits,
    keys::ControlKey,
    layout::{ExecutableHome, HomeLayout},
    metadata::SessionMetadata,
    native::{self, Bytes, Record},
};
use climon2_embed::{
    instance::{Drain, Instance as _, Leave, Local, Stop},
    load,
    owner::{self, Environment, Owner, Role, Signal, Startup},
    request::Request,
};
use climon2_test_term::{give_up, output, process_command};
use std::{
    collections::VecDeque,
    env, fs,
    path::Path,
    slice,
    sync::mpsc::{self, Receiver},
};
use support::{
    Package,
    control::Session,
    library::{VERSION, archive, home},
    passive::root,
};

/// What tells a consumer's process of its session: the metadata file, the
/// climon2 home, the runtime directory and the executable home.
const METADATA: &str = "YIELDING_METADATA";
const HOME: &str = "YIELDING_HOME";
const RUNTIME: &str = "YIELDING_RUNTIME";
const EXECUTABLES: &str = "YIELDING_EXECUTABLES";

/// Runs the ignored test `consumer` of this program as the consumer of
/// `session`, in a process of its own, to its successful end.
fn consume(package: &Package, session: &Session, consumer: &str) {
    let climon2_home = package.isolation.climon2_home();
    let metadata = climon2_home
        .join("sessions")
        .join(format!("{}.pty", session.id));
    let mut command = process_command(env::current_exe().unwrap());
    command
        .args(["--exact", consumer, "--ignored", "--nocapture"])
        .env(METADATA, metadata)
        .env(HOME, climon2_home)
        .env(RUNTIME, Path::new(session.socket()).parent().unwrap())
        .env(EXECUTABLES, home(package).path());
    if !archive() {
        command.env("CLIMON2_CLIENT_CLOCK", package.client_clock().file());
    }
    let ended = output(&mut command);
    assert!(ended.status.success(), "{consumer}: {ended:#?}");
    let said = String::from_utf8_lossy(&ended.stdout);
    assert!(said.contains("1 passed"), "{consumer} did not run: {said}");
}

/// What a consumer reads of control; every other record it leaves.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Heard {
    /// Open's answer, with the families it selected.
    Opened(Vec<String>),
    /// A grant's reason and its control period.
    Granted(u32, u64),
    Revoked,
    Restored,
    /// Any other request's answer.
    Answer(u64, Answer),
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Answer {
    /// `CM1_ACQUIRED` and `CM1_RETAKEN`: the control period now held.
    Acquired(u64),
    Retaken(u64),
    /// `CM1_YIELDED`: whether the connection was an attachment.
    Yielded(bool),
    /// `CM1_RETAKE_DECLINED`.
    Declined,
    /// Not `CM1_OK`: the error's code.
    Refused(String),
    /// Any other result, by its tag.
    Other(u32),
}

fn text(bytes: Bytes) -> String {
    // SAFETY: a record's texts count readable bytes until its delivery's
    // release, after the reader returned.
    let bytes = unsafe { slice::from_raw_parts(bytes.data, bytes.length as usize) };
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// What `response` says.
fn answer(response: &native::Response) -> Heard {
    let id = response.request_id;
    let result = &response.result;
    // SAFETY (each arm): the result tag names the active member.
    let answer = match (response.outcome, response.result_tag) {
        (native::OK, native::OPENED) => {
            let selected = unsafe { result.opened }.selected;
            // SAFETY: a record's tokens are readable as its texts are.
            let tokens = unsafe { slice::from_raw_parts(selected.data, selected.count as usize) };
            return Heard::Opened(tokens.iter().copied().map(text).collect());
        }
        (native::OK, native::ACQUIRED) => Answer::Acquired(unsafe { result.authority }.period),
        (native::OK, native::RETAKEN) => Answer::Retaken(unsafe { result.authority }.period),
        (native::OK, native::YIELDED) => Answer::Yielded(unsafe { result.changed } != 0),
        (native::OK, native::RETAKE_DECLINED) => Answer::Declined,
        (native::OK, other) => Answer::Other(other),
        _ => Answer::Refused(text(response.error.code)),
    };
    Heard::Answer(id, answer)
}

fn read(_: &SessionId, record: &Record) -> Vec<Heard> {
    // SAFETY (each arm): the tag names the active member.
    let heard = match record.tag {
        native::RESPONSE => answer(unsafe { &record.data.response }),
        native::GRANTED => {
            let granted = unsafe { record.data.granted };
            Heard::Granted(granted.reason, granted.period)
        }
        native::REVOKED => Heard::Revoked,
        native::RESTORATION_COMPLETE => Heard::Restored,
        _ => return Vec::new(),
    };
    vec![heard]
}

/// A consumer of client embedding: one opened monitor instance.
struct Consumer {
    id: SessionId,
    local: Local<Heard>,
    owner: Owner,
    signals: Receiver<Signal<Heard>>,
    heard: VecDeque<Heard>,
    /// The families its Open selected.
    selected: Vec<String>,
}

impl Consumer {
    /// The consumer of the session this process was started for; none in a
    /// process nobody started for one.
    fn start() -> Option<Self> {
        let metadata = env::var_os(METADATA)?;
        let path = |name| env::var_os(name).unwrap();
        let metadata = Path::new(&metadata);
        let metadata = SessionMetadata::from_json(metadata, &fs::read(metadata).unwrap()).unwrap();
        let home = HomeLayout::resolve(Some(&path(HOME)), Path::new("/")).unwrap();
        let executables = ExecutableHome::new(Path::new(&path(EXECUTABLES))).unwrap();
        let loaded = load::loader(executables)(&VERSION.parse().unwrap()).unwrap();
        let runtime = path(RUNTIME);
        let environment = Environment {
            home: &home,
            runtime: Path::new(&runtime),
            escape: ControlKey::from_byte(0x1d).unwrap(),
            take_control: None,
            limits: Limits::default().library(),
            filter: "info",
        };
        let startup = Startup::new(&environment, &metadata, 1).unwrap();
        let (tell, signals) = mpsc::channel();
        let id = metadata.session_id;
        let owner = owner::spawn(
            loaded.functions,
            loaded.requirements.owner_stack_bytes,
            startup,
            id.clone(),
            Role::Monitor,
            read,
            move |signal| {
                let _ = tell.send(signal);
            },
        )
        .unwrap();
        let Signal::Published(local, None) = give_up::received("the handles", &signals) else {
            panic!("the handles are published first, and Open accepted");
        };
        let mut consumer = Self {
            id,
            local,
            owner,
            signals,
            heard: VecDeque::new(),
            selected: Vec::new(),
        };
        let Heard::Opened(selected) = consumer.next() else {
            panic!("Open's answer comes first");
        };
        consumer.selected = selected;
        Some(consumer)
    }

    /// The next thing it hears of control.
    fn next(&mut self) -> Heard {
        while self.heard.is_empty() {
            let more = give_up::wait_for("a delivery", || match self.local.drain(&self.id) {
                Drain::Events(heard) => Some(heard),
                Drain::Stop(Stop::Empty) => None,
                Drain::Stop(_) => panic!("the instance ended"),
            });
            self.heard.extend(more);
        }
        self.heard.pop_front().unwrap()
    }

    /// Submits `request` as `id`: all it hears up to `last`, included.
    fn asks(&mut self, id: u64, request: &Request, last: fn(&Heard) -> bool) -> Vec<Heard> {
        assert_eq!(self.local.submit(id, request), Ok(()));
        let mut heard = vec![self.next()];
        while !last(heard.last().unwrap()) {
            heard.push(self.next());
        }
        heard
    }

    /// Takes control as request `id`: the control period it then holds.
    fn takes_control(&mut self, id: u64) -> u64 {
        let heard = self.asks(id, &Request::Acquire, restored);
        let Some(Heard::Granted(native::TAKE_CONTROL, period)) = heard.first().cloned() else {
            panic!("a grant comes first: {heard:?}");
        };
        let acquired = Heard::Answer(id, Answer::Acquired(period));
        assert_eq!(heard[1..], [acquired, Heard::Restored]);
        period
    }

    /// Submits `request` as `id`, which answers `expected` and does
    /// nothing else to its control.
    fn is_answered(&mut self, id: u64, request: &Request, expected: Answer) {
        let heard = self.asks(id, request, answered);
        assert_eq!(heard, [Heard::Answer(id, expected)], "{request:?}");
    }

    /// Shuts down: its Leave is confirmed, and ended an attachment only if
    /// `attached`.
    fn ends(self, attached: bool) {
        self.local.shutdown();
        let Signal::Stopped(ran, _) = give_up::received("run's return", &self.signals) else {
            panic!("run's return is signalled next");
        };
        assert_eq!(ran, Ok(()));
        let terminal = loop {
            match self.local.drain(&self.id) {
                Drain::Events(heard) => assert_eq!(heard, []),
                Drain::Stop(Stop::Terminal(_, _, terminal)) => break terminal,
                Drain::Stop(_) => panic!("terminal evidence comes last"),
            }
        };
        assert_eq!(terminal.failed, None);
        assert_eq!(
            (terminal.leave, terminal.detached),
            (Leave::Confirmed, attached)
        );
        assert_eq!(self.local.release(&self.id), Ok(()));
        self.owner.release();
        let Signal::Done(destroyed) = give_up::received("the owner's end", &self.signals) else {
            panic!("the owner's end is signalled last");
        };
        assert_eq!(destroyed, Ok(()));
        self.owner.join();
    }
}

fn restored(heard: &Heard) -> bool {
    *heard == Heard::Restored
}

fn answered(heard: &Heard) -> bool {
    matches!(heard, Heard::Answer(..))
}

/// CTL-06 and CTL-07 (Contract, the client-instance interface against a
/// real session daemon): a monitor instance's Open selects `yield-v1`. Its
/// Yield answers that it was an attachment, with no revocation, and a
/// second Yield that it no longer was. Its Retake of the period it held is
/// granted in a new period, and a Retake while it controls is declined.
#[test]
fn an_embedding_consumer_yields_and_retakes_by_the_period_it_held() {
    let package = Package::new();
    let root = root(&package);
    let session = Session::detached(&package, &root);
    consume(&package, &session, "consumer_yields_and_retakes");
    session.end();
    package.assert_clean();
}

#[test]
#[ignore = "the consumer's process, which the test above starts"]
fn consumer_yields_and_retakes() {
    let Some(mut consumer) = Consumer::start() else {
        return;
    };
    assert!(consumer.selected.contains(&owner::YIELD.to_owned()));
    let held = consumer.takes_control(2);
    consumer.is_answered(3, &Request::Yield, Answer::Yielded(true));
    consumer.is_answered(4, &Request::Yield, Answer::Yielded(false));

    let heard = consumer.asks(5, &Request::Retake(held), restored);
    let Some(Heard::Granted(native::RETAKE_CONTROL, period)) = heard.first().cloned() else {
        panic!("a grant for the Retake comes first: {heard:?}");
    };
    assert!(period > held, "a new control period");
    let retaken = Heard::Answer(5, Answer::Retaken(period));
    assert_eq!(heard[1..], [retaken, Heard::Restored]);
    consumer.is_answered(6, &Request::Retake(period), Answer::Declined);
    consumer.ends(true);
}

/// CTL-07 (Contract, the client-instance interface against a real session
/// daemon): a consumer that took control from the session's terminal client
/// yields, which hands control back to that client, so its Retake of the
/// period it held is declined, and it learns so.
#[test]
fn an_embedding_consumer_learns_that_its_retake_was_declined() {
    let package = Package::new();
    let root = root(&package);
    let mut session = Session::idle(&package, &root);
    consume(&package, &session, "consumer_is_declined");
    session.end();
    assert_eq!(session.terminal.wait_exit().unwrap(), 0);
    package.assert_clean();
}

#[test]
#[ignore = "the consumer's process, which the test above starts"]
fn consumer_is_declined() {
    let Some(mut consumer) = Consumer::start() else {
        return;
    };
    let held = consumer.takes_control(2);
    consumer.is_answered(3, &Request::Yield, Answer::Yielded(true));
    consumer.is_answered(4, &Request::Retake(held), Answer::Declined);
    consumer.ends(false);
}

/// CTL-06 and CTL-07 (Contract, the client-instance interface against a
/// session daemon that withholds `yield-v1`, by its test hook): Open does
/// not select the family, Yield and Retake are refused as unsupported, and
/// the consumer keeps the control it holds, as before the amendment. A
/// release archive's daemon has no hooks, so archive mode skips it.
#[test]
fn an_embedding_consumer_keeps_its_control_without_the_family() {
    if archive() {
        return;
    }
    let package = Package::new();
    let root = root(&package);
    let mut session = Session::withholding(&package, &root, owner::YIELD);
    consume(&package, &session, "consumer_without_the_family");
    session.end();
    assert_eq!(session.terminal.wait_exit().unwrap(), 0);
    package.assert_clean();
}

#[test]
#[ignore = "the consumer's process, which the test above starts"]
fn consumer_without_the_family() {
    let Some(mut consumer) = Consumer::start() else {
        return;
    };
    assert!(!consumer.selected.contains(&owner::YIELD.to_owned()));
    let held = consumer.takes_control(2);
    let unsupported = || Answer::Refused("unsupported_capability".into());
    consumer.is_answered(3, &Request::Yield, unsupported());
    consumer.is_answered(4, &Request::Retake(held), unsupported());
    consumer.ends(true);
}
