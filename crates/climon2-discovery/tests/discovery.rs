//! Shared discovery through its public boundary: real daemons for the DSC-06
//! Contract case, otherwise synthetic metadata and raw-socket hello peers.
use climon2_core::{
    SessionId,
    hello::{Lifecycle, SessionState},
    layout::HomeLayout,
    metadata::{LinuxProcessIdentity, SessionMetadata},
    protocol::{HELLO_TIMEOUT, HelloRequest, read_frame, write_frame},
    wire::{
        self, ControlRecord, Counter, Families, FrameLimit, Geometry, Kill, Leave, Mode, Open,
        Outcome as WireOutcome, Ready, Requested, Response, ServerMessage, Success,
    },
};
use climon2_discovery::{
    Batch, Cleanup, Clock, Continuation, Incomplete, InvalidReason, MetadataLimits, Options,
    Outcome, Pass, Progress, Scan, StaleMetadata, System, Uncertainty, discover, discover_on,
};
use climon2_platform::{
    daemon::{self, Readiness},
    process, runtime,
};
use climon2_test_term::{Isolation, TempHome, bin_path, daemon_clock, exited, give_up, hello_peer};
use std::{
    fs,
    io::{self, Read},
    num::NonZeroUsize,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixDatagram, UnixStream},
    },
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    thread,
    time::Duration,
};

const RETAIN: Options = Options {
    limits: MetadataLimits::UNBOUNDED,
    stale: StaleMetadata::Retain,
};
const REMOVE: Options = Options {
    stale: StaleMetadata::Remove,
    ..RETAIN
};
const OUTER: &str = "0d5c0000-0000-4000-8000-000000000001";
const NESTED: &str = "0d5c0000-0000-4000-8000-000000000002";
const CHILD: &str = "CLIMON2_DISCOVERY_SILENT_PASSES";

/// A canonical climon2 home of its own.
fn home() -> (TempHome, HomeLayout) {
    let directory = tempfile::tempdir().unwrap();
    let root = runtime::canonical_home(&directory.path().join("climon2")).unwrap();
    (TempHome::new(directory, &root), layout(&root))
}

/// The layout of a canonical climon2 home, which is what a pass reads.
fn layout(root: &Path) -> HomeLayout {
    HomeLayout::resolve(Some(root.as_os_str()), Path::new("/")).unwrap()
}

/// Valid metadata whose socket is missing and whose daemon identity is provably gone: this
/// process's PID, with a start time (macOS) and Linux start ticks it never had.
fn record(home: &HomeLayout, suffix: u8, created: &str) -> SessionMetadata {
    let id: SessionId = format!("12345678-1234-4234-8234-123456789a{suffix:02x}")
        .parse()
        .unwrap();
    let socket = runtime::RuntimeDirectory::prepare(home.root())
        .unwrap()
        .socket_path(&id)
        .unwrap();
    let mut metadata: SessionMetadata = serde_json::from_value(serde_json::json!({
        "format_version":1,"session_id":id.as_str(),"socket_path":socket,
        "daemon_pid":std::process::id(),"daemon_start_time":0,
        "command":"bash","args":[],"cwd":home.root(),"depth":1,"created_at":created,
        "climon2_version":"0.1.0"
    }))
    .unwrap();
    metadata.daemon_linux_identity = own_identity().map(|identity| LinuxProcessIdentity {
        start_ticks: 0,
        ..identity
    });
    metadata
}

/// This process's Linux identity, as a daemon records its own; macOS records none.
fn own_identity() -> Option<LinuxProcessIdentity> {
    process::linux_identity(std::process::id()).unwrap()
}

fn path(home: &HomeLayout, metadata: &SessionMetadata) -> PathBuf {
    home.root()
        .join("sessions")
        .join(format!("{}.pty", metadata.session_id))
}

fn save(home: &HomeLayout, metadata: &SessionMetadata) -> PathBuf {
    fs::create_dir_all(home.root().join("sessions")).unwrap();
    let path = path(home, metadata);
    fs::write(&path, metadata.to_json().unwrap()).unwrap();
    path
}

fn hello_body(id: &str) -> String {
    format!("{{\"session_id\":\"{id}\",\"climon2_version\":\"0.1.0\",\"protocol\":1}}")
}

fn ids(sessions: &[Outcome]) -> Vec<&str> {
    sessions
        .iter()
        .map(|outcome| outcome.metadata().session_id.as_str())
        .collect()
}

/// The CLI's own resolution of `CLIMON2_HOME`, created and canonicalized once.
fn resolved(isolation: &Isolation) -> HomeLayout {
    let climon2_home = isolation.climon2_home();
    let resolved = HomeLayout::resolve(Some(climon2_home.as_os_str()), isolation.home()).unwrap();
    layout(&runtime::canonical_home(resolved.root()).unwrap())
}

/// The daemon's release-constant revision-1 frame limit.
fn limit() -> FrameLimit {
    FrameLimit::new(1_048_576).unwrap()
}

fn counter(value: u64) -> Counter {
    Counter::new(value).unwrap()
}

fn none() -> Families {
    Families::new(Vec::new()).unwrap()
}

/// Sends a daemon wire revision 1 request.
fn send(stream: &mut UnixStream, request: &impl ControlRecord) {
    wire::write_frame(stream, &request.to_frame(), limit()).unwrap();
}

fn receive(stream: &mut UnixStream) -> ServerMessage {
    let frame = wire::read_frame(stream, limit()).unwrap().unwrap();
    ServerMessage::from_frame(&frame).unwrap()
}

/// Waits for the Response to request `request_id`.
fn response(stream: &mut UnixStream, request_id: u64) -> Response {
    loop {
        if let ServerMessage::Response(response) = receive(stream)
            && response.request_id == counter(request_id)
        {
            return response;
        }
    }
}

fn hello(socket: &Path) -> UnixStream {
    let mut stream = UnixStream::connect(socket).unwrap();
    give_up::limit_reads(&stream);
    let hello = HelloRequest { protocol: 1 }.to_frame().unwrap();
    write_frame(&mut stream, &hello).unwrap();
    read_frame(&mut stream).unwrap();
    stream
}

/// Opens an interactive attachment at 80x24 and confirms its restoration,
/// so this connection controls the session.
fn attach(socket: &Path) -> UnixStream {
    let mut stream = hello(socket);
    let dimension = |value| std::num::NonZeroU32::new(value).unwrap();
    let open = Open {
        request_id: counter(1),
        revision: 1,
        capabilities: Requested::new(none(), none()).unwrap(),
        mode: Mode::Interactive(Geometry {
            cols: dimension(80),
            rows: dimension(24),
        }),
    };
    send(&mut stream, &open);
    loop {
        if let ServerMessage::RestorationComplete(complete) = receive(&mut stream) {
            let ready = Ready {
                request_id: counter(2),
                authority: complete.authority,
            };
            send(&mut stream, &ready);
            return stream;
        }
    }
}

/// An explicit detach (Leave) leaves the session running without a client.
fn detach(mut stream: UnixStream) {
    send(
        &mut stream,
        &Leave {
            request_id: counter(3),
        },
    );
    response(&mut stream, 3);
}

/// A real session daemon running `/bin/cat`, so it lives until killed.
struct Daemon {
    pid: u32,
    socket: PathBuf,
}

impl Daemon {
    fn start(isolation: &Isolation, home: &HomeLayout, id: &str, depth: u32) -> Self {
        let id: SessionId = id.parse().unwrap();
        let socket = runtime::RuntimeDirectory::prepare(home.root())
            .unwrap()
            .socket_path(&id)
            .unwrap();
        let mut command = Command::new(bin_path("climon2-daemon"));
        let (startup, limit) = give_up::daemon_startup();
        // Still, so the session waits for its first client while another
        // daemon starts.
        let clock = isolation.home().join(format!("daemon-clock-{id}"));
        daemon_clock::stand_still(&clock);
        command
            .env_clear()
            .env(startup, limit)
            .env("CLIMON2_DAEMON_CLOCK", clock)
            .env("HOME", isolation.home())
            .env("TERM", "xterm-256color")
            .env("PATH", "/usr/bin:/bin")
            .env("CLIMON2_TEST_ID", isolation.id())
            .env("CLIMON2_SESSION_DEPTH", depth.to_string())
            .env("CLIMON2_SESSION_ID", id.as_str())
            .args(["--session-id", id.as_str(), "--home"])
            .arg(home.root())
            .arg("--socket")
            .arg(&socket)
            .args(["--version", env!("CARGO_PKG_VERSION"), "--cli-pid"])
            .arg(std::process::id().to_string())
            .args(["--lifetime", "ordinary"])
            .args(["--rows", "24", "--cols", "80", "--cwd"])
            .arg(isolation.home());
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        let pending = daemon::spawn(command, |command, fd| {
            command
                .args([
                    "--scrollback-max-rows",
                    "10000",
                    "--assembly-records",
                    "32",
                    "--assembly-bytes",
                    "65536",
                    "--assembly-ms",
                    "5000",
                    "--clipboard-kib",
                    "1024",
                    "--readiness-fd",
                ])
                .arg(fd.to_string())
                .args(["--", "/bin/cat"]);
        })
        .unwrap();
        let pid = pending.id();
        assert_eq!(pending.wait_ready(&[]).unwrap(), Readiness::Ready);
        Self { pid, socket }
    }
}

/// Kills each session through its own protocol, so their hang-up graces overlap, then
/// reaps the daemons.
fn kill(daemons: [Daemon; 2]) {
    let killers = daemons.each_ref().map(|daemon| {
        let mut killer = hello(&daemon.socket);
        let kill = Kill {
            request_id: counter(1),
            revision: 1,
            required_capabilities: none(),
        };
        send(&mut killer, &kill);
        killer
    });
    for (mut daemon, mut killer) in daemons.into_iter().zip(killers) {
        assert!(matches!(
            response(&mut killer, 1).outcome,
            WireOutcome::Ok(Success::Termination { .. })
        ));
        // The daemon is reaped even when it fails the assertion, so `Drop` must not signal or
        // wait for it again.
        let pid = std::mem::take(&mut daemon.pid);
        assert!(exited(pid).is_some());
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if self.pid != 0 {
            unsafe { libc::kill(self.pid as i32, libc::SIGTERM) };
            exited(self.pid);
        }
    }
}

/// DSC-06 Contract case: a session controlled elsewhere and a nested session, each in its
/// own independently resolved home, are live in that home's pass only, with their hello
/// capabilities, state and depth. Probing never takes control. Stale metadata beside a
/// live session is reported and kept, and removed only when the caller opts in.
#[test]
fn independent_homes_each_discover_their_own_nested_and_controlled_sessions() {
    let outer_isolation = Isolation::new();
    let nested_isolation = Isolation::new();
    let outer_home = resolved(&outer_isolation);
    let nested_home = resolved(&nested_isolation);
    let outer = Daemon::start(&outer_isolation, &outer_home, OUTER, 1);
    let nested = Daemon::start(&nested_isolation, &nested_home, NESTED, 2);
    let controller = attach(&outer.socket);
    detach(attach(&nested.socket));
    let stale = record(&outer_home, 1, "2000-01-01T00:00:00.000Z");
    let stale_path = save(&outer_home, &stale);
    let controlled = SessionState::new(Lifecycle::Attached, 1, true);

    let pass = discover(&outer_home, RETAIN).unwrap();
    assert!(pass.invalid.is_empty(), "{pass:?}");
    let [
        Outcome::Live(live),
        Outcome::Stale(found, Cleanup::Retained),
    ] = pass.sessions.as_slice()
    else {
        panic!("{pass:?}");
    };
    assert_eq!(live.metadata.session_id.as_str(), OUTER);
    assert_eq!(live.metadata.depth.get(), 1);
    assert_eq!(live.state(), controlled);
    let capabilities = live.extensions.capabilities.valid().unwrap();
    assert!(capabilities.supports_attach() && capabilities.supports_kill());
    assert_eq!(found, &stale);
    assert!(stale_path.exists());

    let pass = discover(&nested_home, RETAIN).unwrap();
    assert!(pass.invalid.is_empty(), "{pass:?}");
    let [Outcome::Live(live)] = pass.sessions.as_slice() else {
        panic!("{pass:?}");
    };
    assert_eq!(live.metadata.session_id.as_str(), NESTED);
    assert_eq!(live.metadata.depth.get(), 2);
    assert_eq!(
        live.state(),
        SessionState::new(Lifecycle::Detached, 0, false)
    );

    let pass = discover(&outer_home, REMOVE).unwrap();
    let [Outcome::Live(live), Outcome::Stale(found, Cleanup::Removed)] = pass.sessions.as_slice()
    else {
        panic!("{pass:?}");
    };
    assert_eq!(live.state(), controlled);
    assert_eq!(found, &stale);
    assert!(!stale_path.exists());
    assert_eq!(
        ids(&discover(&outer_home, REMOVE).unwrap().sessions),
        [OUTER]
    );

    detach(controller);
    kill([outer, nested]);
    outer_isolation.assert_clean();
    nested_isolation.assert_clean();
}

/// DSC-01 Contract case (discovery order) and #77: sessions are ordered newest created
/// first, with ascending full session ID for ties, whatever their outcome. A home without a
/// sessions directory is an empty pass.
#[test]
fn sessions_are_newest_created_first_with_ascending_session_id_ties() {
    let (_directory, home) = home();
    let empty = discover(&home, RETAIN).unwrap();
    assert!(empty.sessions.is_empty() && empty.invalid.is_empty());
    let tied = "2026-10-28T07:21:02.930Z";
    for (suffix, created) in [
        (0xa3, tied),
        (0x01, "2026-10-28T07:21:02.929Z"),
        (0xa5, tied),
        (0xa1, tied),
        (0xff, "2026-10-28T07:21:02.931Z"),
        (0xa4, tied),
        (0xa2, tied),
    ] {
        save(&home, &record(&home, suffix, created));
    }
    let id = |suffix: u8| format!("12345678-1234-4234-8234-123456789a{suffix:02x}");
    let expected: Vec<_> = [0xff, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0x01].map(id).to_vec();
    assert_eq!(ids(&discover(&home, RETAIN).unwrap().sessions), expected);
}

/// DSC-04 Contract case (inaccessible discovery): a sessions directory that cannot be listed
/// fails the pass with the listing error, rather than reporting an empty home, whether or not
/// stale cleanup is requested, and nothing is deleted.
#[test]
fn a_sessions_directory_that_cannot_be_listed_fails_the_pass() {
    let (_directory, home) = home();
    let sessions = home.root().join("sessions");
    fs::write(&sessions, b"not a directory").unwrap();
    for options in [RETAIN, REMOVE] {
        let error = discover(&home, options).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::ENOTDIR), "{error}");
    }
    assert_eq!(fs::read(&sessions).unwrap(), b"not a directory");
}

/// The setup and assertions of `every_outcome_is_structured_and_no_pass_prints`, run in a
/// child process so that its standard output and error hold nothing else.
fn every_outcome_in_three_passes() {
    let (_directory, home) = home();
    let live = record(&home, 0x19, "2026-10-28T07:21:09.000Z");
    let mismatched = record(&home, 0x18, "2026-10-28T07:21:08.000Z");
    let unanswered = record(&home, 0x17, "2026-10-28T07:21:07.000Z");
    let unreachable = record(&home, 0x16, "2026-10-28T07:21:06.000Z");
    let mut alive = record(&home, 0x15, "2026-10-28T07:21:05.000Z");
    alive.daemon_start_time = process::start_time(std::process::id()).unwrap().unwrap();
    alive.daemon_linux_identity = own_identity();
    let mut unknown = record(&home, 0x14, "2026-10-28T07:21:04.000Z");
    unknown.daemon_pid = 0;
    let stale = record(&home, 0x13, "2026-10-28T07:21:03.000Z");
    let sessions = [
        &live,
        &mismatched,
        &unanswered,
        &unreachable,
        &alive,
        &unknown,
        &stale,
    ];
    let files: Vec<_> = sessions
        .iter()
        .map(|metadata| save(&home, metadata))
        .collect();
    let peers = [
        hello_peer(
            live.socket_path.as_str(),
            &hello_body(live.session_id.as_str()),
            3,
        ),
        hello_peer(mismatched.socket_path.as_str(), &hello_body(OUTER), 3),
        hello_peer(unanswered.socket_path.as_str(), "{", 3),
    ];
    // A stream connection to a datagram socket fails, with EPROTOTYPE, on both platforms.
    let _datagram = UnixDatagram::bind(unreachable.socket_path.as_str()).unwrap();
    let sessions_directory = home.root().join("sessions");
    let malformed = sessions_directory.join("not-a-session-id.pty");
    fs::write(&malformed, b"{}").unwrap();
    let corrupt = path(&home, &record(&home, 0x12, "2026-10-28T07:21:02.000Z"));
    fs::write(&corrupt, b"not-json").unwrap();
    let unreadable = path(&home, &record(&home, 0x11, "2026-10-28T07:21:01.000Z"));
    fs::create_dir(&unreadable).unwrap();
    fs::write(sessions_directory.join("notes.txt"), b"not metadata").unwrap();
    let permissions =
        |mode| fs::set_permissions(&sessions_directory, fs::Permissions::from_mode(mode)).unwrap();

    println!("<passes>");
    eprintln!("<passes>");
    let retained = discover(&home, RETAIN).unwrap();
    permissions(0o500);
    let failed = discover(&home, REMOVE).unwrap();
    permissions(0o700);
    let removed = discover(&home, REMOVE).unwrap();
    println!("</passes>");
    eprintln!("</passes>");

    for pass in [&retained, &failed, &removed] {
        assert_eq!(
            ids(&pass.sessions),
            sessions.map(|metadata| metadata.session_id.as_str())
        );
        assert_uncertain_and_invalid(pass, &malformed, &corrupt, &unreadable);
    }
    assert!(matches!(
        &retained.sessions[6],
        Outcome::Stale(found, Cleanup::Retained) if found == &stale
    ));
    let Outcome::Stale(_, Cleanup::Failed(error)) = &failed.sessions[6] else {
        panic!("stale cleanup in a read-only directory must fail");
    };
    assert_eq!(error.raw_os_error(), Some(libc::EACCES));
    assert!(matches!(
        &removed.sessions[6],
        Outcome::Stale(_, Cleanup::Removed)
    ));
    let Outcome::Live(found) = &removed.sessions[0] else {
        panic!("{removed:?}");
    };
    assert_eq!(found.metadata, live);
    assert_eq!(found.state(), None);
    for (index, file) in files.iter().enumerate() {
        assert_eq!(file.exists(), index != 6, "{}", file.display());
    }
    for file in [&malformed, &corrupt, &unreadable] {
        assert!(file.exists());
    }
    for peer in peers {
        peer.join().unwrap();
    }
    for metadata in [&live, &mismatched, &unanswered, &unreachable] {
        fs::remove_file(metadata.socket_path.as_str()).unwrap();
    }
}

/// Every pass reports the same uncertain sessions and invalid metadata, never cleaning them.
fn assert_uncertain_and_invalid(pass: &Pass, malformed: &Path, corrupt: &Path, unreadable: &Path) {
    assert!(matches!(pass.sessions[0], Outcome::Live(_)));
    assert!(matches!(
        pass.sessions[1],
        Outcome::Uncertain(_, Uncertainty::Mismatched)
    ));
    assert!(matches!(
        pass.sessions[2],
        Outcome::Uncertain(_, Uncertainty::Unanswered(_))
    ));
    let Outcome::Uncertain(_, Uncertainty::Unreachable(error)) = &pass.sessions[3] else {
        panic!("{pass:?}");
    };
    assert_eq!(error.raw_os_error(), Some(libc::EPROTOTYPE));
    assert!(matches!(
        pass.sessions[4],
        Outcome::Uncertain(_, Uncertainty::DaemonAlive)
    ));
    assert!(matches!(
        pass.sessions[5],
        Outcome::Uncertain(_, Uncertainty::IdentityUnknown(_))
    ));
    let mut invalid: Vec<_> = pass.invalid.iter().collect();
    invalid.sort_by(|first, second| first.path.cmp(&second.path));
    let [first, second, third] = invalid.as_slice() else {
        panic!("{pass:?}");
    };
    assert_eq!(
        [&first.path, &second.path, &third.path],
        [unreadable, corrupt, malformed]
    );
    assert!(matches!(third.reason, InvalidReason::Malformed(_)));
    assert!(matches!(second.reason, InvalidReason::Malformed(_)));
    let InvalidReason::Unreadable(error) = &first.reason else {
        panic!("{pass:?}");
    };
    assert_eq!(error.raw_os_error(), Some(libc::EISDIR));
}

/// DSC-06 Contract case (structured pass outcomes, no presentation) and DSC-04 Contract
/// cases (mismatched hello IDs, failed probes, uncertain disappearance, malformed metadata):
/// every outcome is returned as structured data with its diagnostic, ordered newest first.
/// Uncertainty and invalid metadata are never cleaned, a stale session's cleanup is opt-in
/// and reports its failure, and no pass prints anything.
#[test]
fn every_outcome_is_structured_and_no_pass_prints() {
    if std::env::var_os(CHILD).is_some() {
        return every_outcome_in_three_passes();
    }
    let directory = tempfile::tempdir().unwrap();
    let [stdout, stderr] = ["stdout", "stderr"].map(|name| directory.path().join(name));
    let child = Command::new(std::env::current_exe().unwrap())
        .args(climon2_test_term::fixture_args(
            "every_outcome_is_structured_and_no_pass_prints",
        ))
        .env(CHILD, "1")
        .stdout(fs::File::create(&stdout).unwrap())
        .stderr(fs::File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    let status = exited(child);
    let [stdout, stderr] = [stdout, stderr].map(|path| fs::read_to_string(path).unwrap());
    assert!(
        status.is_some_and(|status| status.success()),
        "{stdout}\n{stderr}"
    );
    assert!(stdout.contains("<passes>\n</passes>\n"), "{stdout}");
    assert!(stderr.contains("<passes>\n</passes>\n"), "{stderr}");
}

const CREATED: &str = "2026-10-28T07:21:02.930Z";

fn write(home: &HomeLayout, metadata: &SessionMetadata, contents: &[u8]) -> PathBuf {
    let path = path(home, metadata);
    fs::write(&path, contents).unwrap();
    path
}

/// Valid metadata padded with trailing whitespace to exactly `bytes` bytes.
fn sized(home: &HomeLayout, suffix: u8, bytes: usize) -> PathBuf {
    let metadata = record(home, suffix, CREATED);
    let mut json = metadata.to_json().unwrap();
    json.resize(bytes, b' ');
    write(home, &metadata, &json)
}

/// Valid metadata whose first, unknown member nests `nesting` objects and arrays in all,
/// followed by strings that hide brackets, quotes and backslashes.
fn nested(home: &HomeLayout, suffix: u8, nesting: usize) -> PathBuf {
    let metadata = record(home, suffix, CREATED);
    let json = String::from_utf8(metadata.to_json().unwrap()).unwrap();
    let strings = [
        "[[[[[[[[{{{{{{{{",
        "\"[[[[[[[[{{{{{{{{",
        "\\",
        "x\\",
        "]]]]}}}}",
    ];
    let text = format!(
        "{{\"future\":{}{},\"tricky\":{},{}",
        "[".repeat(nesting - 1),
        "]".repeat(nesting - 1),
        serde_json::to_string(&strings).unwrap(),
        &json[1..]
    );
    write(home, &metadata, text.as_bytes())
}

fn reasons(pass: &Pass) -> Vec<(&Path, &'static str)> {
    let mut reasons: Vec<_> = pass
        .invalid
        .iter()
        .map(|entry| {
            let reason = match entry.reason {
                InvalidReason::TooLarge => "too large",
                InvalidReason::TooDeep => "too deep",
                _ => "other",
            };
            (entry.path.as_path(), reason)
        })
        .collect();
    reasons.sort();
    reasons
}

/// #77 and DSC-04 Contract case (oversized metadata): a caller's limits accept a file of
/// exactly the size limit and JSON nested exactly to the depth limit, while one byte or
/// one level more is invalid metadata, never deleted. Brackets inside strings never count.
/// Without limits a pass reads whole files nested to any depth, as the CLI always has.
#[test]
fn metadata_limits_accept_their_bound_and_reject_one_past_it() {
    let (_directory, home) = home();
    fs::create_dir_all(home.root().join("sessions")).unwrap();
    let at_size = sized(&home, 0x41, 4096);
    let past_size = sized(&home, 0x42, 4097);
    let at_depth = nested(&home, 0x43, 8);
    let past_depth = nested(&home, 0x44, 9);
    let deepest = nested(&home, 0x45, 600);
    let limits = MetadataLimits {
        file_bytes: Some(4096),
        json_depth: Some(8),
    };

    let pass = discover(&home, Options { limits, ..RETAIN }).unwrap();
    let id = |suffix: u8| format!("12345678-1234-4234-8234-123456789a{suffix:02x}");
    assert_eq!(ids(&pass.sessions), [id(0x41), id(0x43)]);
    assert!(
        pass.sessions
            .iter()
            .all(|outcome| matches!(outcome, Outcome::Stale(_, Cleanup::Retained)))
    );
    assert_eq!(
        reasons(&pass),
        [
            (past_size.as_path(), "too large"),
            (past_depth.as_path(), "too deep"),
            (deepest.as_path(), "too deep"),
        ]
    );

    let pass = discover(&home, RETAIN).unwrap();
    assert!(pass.invalid.is_empty(), "{pass:?}");
    assert_eq!(ids(&pass.sessions), [0x41, 0x42, 0x43, 0x44, 0x45].map(id));
    for file in [at_size, past_size, at_depth, past_depth, deepest] {
        assert!(file.exists());
    }
}

/// DSC-04 Contract case (slow and dead probes): a daemon that accepts the probe and never
/// answers leaves its session uncertain once the frozen two-second hello deadline passes,
/// not before, and the probe then hangs up. Its metadata stays.
#[test]
fn a_silent_daemon_is_uncertain_after_the_two_second_hello_deadline() {
    let (_directory, home) = home();
    let silent = record(&home, 0x51, CREATED);
    let file = save(&home, &silent);
    let listener = runtime::bind(Path::new(silent.socket_path.as_str())).unwrap();
    let peer = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        read_frame(&mut socket).unwrap();
        // Only a probe that keeps its own deadline hangs up: a hung one meets the give-up.
        give_up::limit_socket_reads(&socket);
        socket.read_to_end(&mut Vec::new())
    });

    let clock = Stepped::default();
    let pass = thread::scope(|scope| {
        let prober = scope.spawn(|| discover_on(&home, REMOVE, &clock).unwrap());
        clock.probe_ends(&prober, Duration::ZERO);
        prober.join().unwrap()
    });
    let [Outcome::Uncertain(_, Uncertainty::Unanswered(error))] = pass.sessions.as_slice() else {
        panic!("{pass:?}");
    };
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    clock.kept_only_before(HELLO_TIMEOUT);
    assert_eq!(peer.join().unwrap().unwrap(), 0);
    assert!(file.exists());
    fs::remove_file(silent.socket_path.as_str()).unwrap();
}

/// DSC-04 Contract case (uncertain disappearance), Linux: a session whose socket is missing
/// is stale only when its recorded boot ID and start ticks prove the daemon gone, never by
/// its epoch start time. A live identity is a live daemon whatever start time it recorded,
/// and metadata without an identity is uncertain; neither is cleaned up, even on request.
#[cfg(target_os = "linux")]
#[test]
fn linux_daemon_identity_alone_proves_a_session_stale() {
    let (_directory, home) = home();
    let mut alive = record(&home, 0x61, CREATED);
    alive.daemon_linux_identity = own_identity();
    let mut unknown = record(&home, 0x62, CREATED);
    unknown.daemon_linux_identity = None;
    let mut dead = record(&home, 0x63, CREATED);
    dead.daemon_start_time = process::start_time(std::process::id()).unwrap().unwrap();
    let files = [&alive, &unknown, &dead].map(|metadata| save(&home, metadata));

    let pass = discover(&home, REMOVE).unwrap();
    let [
        Outcome::Uncertain(found_alive, Uncertainty::DaemonAlive),
        Outcome::Uncertain(found_unknown, Uncertainty::IdentityUnknown(_)),
        Outcome::Stale(found_dead, Cleanup::Removed),
    ] = pass.sessions.as_slice()
    else {
        panic!("{pass:?}");
    };
    assert_eq!(
        [found_alive, found_unknown, found_dead],
        [&alive, &unknown, &dead]
    );
    assert_eq!(files.map(|file| file.exists()), [true, true, false]);
}

/// #133 / ADR 0014, DSC-04 Contract case (uncertain disappearance): after a forced release, a
/// home can hold sessions its earlier owner created. With its socket missing and its PID gone
/// here, a session whose origin is another host's is uncertain, created elsewhere, and kept
/// even when cleanup is requested. One whose origin is this host's, and one from an older
/// writer that recorded no origin, are stale and removed.
#[test]
fn a_session_another_host_created_is_never_proven_gone() {
    use climon2_core::metadata::SessionOrigin;
    let (_directory, home) = home();
    let here = climon2_platform::origin::current().unwrap();
    let mut elsewhere = record(&home, 0x71, CREATED);
    elsewhere.daemon_origin = Some(SessionOrigin {
        machine_id: Some("another-machine".parse().unwrap()),
        pid_namespace: None,
    });
    let mut own = record(&home, 0x72, CREATED);
    own.daemon_origin = Some(here);
    let unrecorded = record(&home, 0x73, CREATED);
    let records = [&elsewhere, &own, &unrecorded];
    let files = records.map(|metadata| save(&home, metadata));

    let pass = discover(&home, REMOVE).unwrap();
    let [
        Outcome::Uncertain(found_elsewhere, Uncertainty::CreatedElsewhere),
        Outcome::Stale(found_own, Cleanup::Removed),
        Outcome::Stale(found_unrecorded, Cleanup::Removed),
    ] = pass.sessions.as_slice()
    else {
        panic!("{pass:?}");
    };
    assert_eq!([found_elsewhere, found_own, found_unrecorded], records);
    assert_eq!(files.map(|file| file.exists()), [true, false, false]);
}
/// DSC-04 Contract case (uncertain disappearance): a path that is not a socket is never
/// unlinked as one. Linux refuses a connection to a regular file just as it refuses one to a
/// dead daemon's socket, so with a dead identity the session is stale, but its cleanup fails
/// before deleting anything; macOS reports the path unreachable. The metadata stays.
#[test]
fn a_regular_file_at_the_socket_path_is_never_deleted() {
    let (_directory, home) = home();
    let stale = record(&home, 0x71, CREATED);
    let file = save(&home, &stale);
    let socket = Path::new(stale.socket_path.as_str());
    fs::write(socket, b"not a socket").unwrap();

    let pass = discover(&home, REMOVE).unwrap();
    let [outcome] = pass.sessions.as_slice() else {
        panic!("{pass:?}");
    };
    assert_eq!(outcome.metadata(), &stale);
    if cfg!(target_os = "linux") {
        assert!(
            matches!(outcome, Outcome::Stale(_, Cleanup::Failed(_))),
            "{pass:?}"
        );
    } else {
        assert!(
            matches!(outcome, Outcome::Uncertain(_, Uncertainty::Unreachable(error))
                if error.raw_os_error() == Some(libc::ENOTSOCK)),
            "{pass:?}"
        );
    }
    assert_eq!(fs::read(socket).unwrap(), b"not a socket");
    assert!(file.exists());
    fs::remove_file(socket).unwrap();
}

/// A monitor's scan: unbounded metadata, broad batches and an ample pass deadline, changed
/// field by field where a test bounds one.
const BROAD: Scan = Scan {
    limits: MetadataLimits::UNBOUNDED,
    probes: NonZeroUsize::new(8).unwrap(),
    batch_records: NonZeroUsize::new(128).unwrap(),
    batch_bytes: u64::MAX,
    pass_time: Duration::from_secs(600),
};

fn records(count: usize) -> NonZeroUsize {
    NonZeroUsize::new(count).unwrap()
}

fn suffix_id(suffix: u8) -> String {
    format!("12345678-1234-4234-8234-123456789a{suffix:02x}")
}

/// One incremental pass: each batch's session IDs in the order reported, then its progress.
fn batches(
    continuation: &mut Continuation,
    home: &HomeLayout,
    scan: &Scan,
) -> (Vec<Vec<String>>, Progress) {
    batches_changing(continuation, home, scan, &System, |_| {})
}

/// As [`batches`], every deadline on `clock`.
fn batches_on(
    continuation: &mut Continuation,
    home: &HomeLayout,
    scan: &Scan,
    clock: &dyn Clock,
) -> (Vec<Vec<String>>, Progress) {
    batches_changing(continuation, home, scan, clock, |_| {})
}

/// As [`batches`], calling `change` with each batch's index once it has been reported.
fn batches_changing(
    continuation: &mut Continuation,
    home: &HomeLayout,
    scan: &Scan,
    clock: &dyn Clock,
    mut change: impl FnMut(usize),
) -> (Vec<Vec<String>>, Progress) {
    let mut seen = Vec::new();
    let progress = continuation.pass_on(home, scan, clock, |batch: Batch| {
        assert!(batch.invalid.is_empty(), "{batch:?}");
        seen.push(
            ids(&batch.sessions)
                .iter()
                .map(|id| id.to_string())
                .collect(),
        );
        change(seen.len() - 1);
    });
    (seen, progress)
}

/// A clock the test moves, which a pass and its probes read their deadlines on: it notes
/// each reading at which a probe found its hello deadline not yet passed.
#[derive(Default)]
struct Stepped {
    now: Mutex<Duration>,
    kept: Mutex<Vec<Duration>>,
}

impl Clock for Stepped {
    fn now(&self) -> Duration {
        *self.now.lock().unwrap()
    }

    fn kept(&self, now: Duration) {
        self.kept.lock().unwrap().push(now);
    }

    /// A probe reads the clock again soon, so it sees each move.
    fn look(&self, left: Duration) -> Duration {
        left.min(Duration::from_millis(10))
    }
}

impl Stepped {
    /// Shows that a probe begun at `begun` ends at its hello deadline and not before, and
    /// with it `work` or the wait that held `work`: once a probe has found its deadline not
    /// passed at `begun`, the clock is put a millisecond short of the deadline, where a probe
    /// finds it not passed and `work` goes on, then at it.
    fn probe_ends<T>(&self, work: &thread::ScopedJoinHandle<'_, T>, begun: Duration) {
        self.reach(begun);
        let deadline = begun + HELLO_TIMEOUT;
        self.reach(deadline - Duration::from_millis(1));
        assert!(!work.is_finished(), "ended before {deadline:?}");
        *self.now.lock().unwrap() = deadline;
    }

    /// Sets the clock to `at`, and waits until a probe has found its deadline not passed at
    /// that reading.
    fn reach(&self, at: Duration) {
        *self.now.lock().unwrap() = at;
        give_up::wait_for(&format!("a hello deadline kept at {at:?}"), || {
            self.kept.lock().unwrap().contains(&at).then_some(())
        });
    }

    /// No probe found its deadline not passed at `deadline` or later.
    fn kept_only_before(&self, deadline: Duration) {
        let kept = self.kept.lock().unwrap();
        assert!(kept.iter().all(|kept| *kept < deadline), "{kept:?}");
    }
}

fn ids_of(suffixes: &[u8]) -> Vec<String> {
    suffixes.iter().map(|&suffix| suffix_id(suffix)).collect()
}

/// DSC-03 and DSC-04 Contract cases (incremental passes): a pass reports every entry once,
/// in batches of at most `batch_records` entries, a batch ending before the entry whose
/// metadata would take it past `batch_bytes` (at the bound and one byte short of it). A
/// completed pass is distinguished from an incomplete one, and a completed empty pass reports
/// no batch at all. Nothing is ever deleted.
#[test]
fn incremental_passes_report_every_entry_once_in_bounded_batches() {
    let (_directory, home) = home();
    let mut continuation = Continuation::default();
    assert!(matches!(
        batches(&mut continuation, &home, &BROAD),
        (seen, Progress::Complete) if seen.is_empty()
    ));
    let suffixes = [0x81, 0x82, 0x83, 0x84, 0x85];
    let files: Vec<_> = suffixes
        .map(|suffix| save(&home, &record(&home, suffix, CREATED)))
        .to_vec();
    let size = fs::metadata(&files[0]).unwrap().len();
    let cases = [
        (2, u64::MAX, vec![&[0x81, 0x82][..], &[0x83, 0x84], &[0x85]]),
        (5, u64::MAX, vec![&suffixes[..]]),
        (4, u64::MAX, vec![&suffixes[..4], &[0x85]]),
        (
            128,
            2 * size,
            vec![&[0x81, 0x82][..], &[0x83, 0x84], &[0x85]],
        ),
        (
            128,
            2 * size - 1,
            vec![&[0x81][..], &[0x82], &[0x83], &[0x84], &[0x85]],
        ),
    ];
    for (batch_records, batch_bytes, expected) in cases {
        let scan = Scan {
            batch_records: records(batch_records),
            batch_bytes,
            ..BROAD
        };
        let (seen, progress) = batches(&mut continuation, &home, &scan);
        let expected: Vec<_> = expected.into_iter().map(ids_of).collect();
        assert_eq!(
            seen, expected,
            "{batch_records} records, {batch_bytes} bytes"
        );
        assert!(matches!(progress, Progress::Complete), "{progress:?}");
    }
    assert!(files.iter().all(|file| file.exists()));
}

/// A pass's clock: it reads `start` the first time it is read, when the pass
/// sets its deadline, and `then` every time after.
struct StartThen {
    start: Duration,
    then: Duration,
    read: std::sync::atomic::AtomicBool,
}

impl StartThen {
    fn new(start: Duration, then: Duration) -> Self {
        Self {
            start,
            then,
            read: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl Clock for StartThen {
    fn now(&self) -> Duration {
        let read = self.read.swap(true, std::sync::atomic::Ordering::SeqCst);
        [self.start, self.then][usize::from(read)]
    }
}

/// Two entries, each a batch of its own, that no probe reads: malformed
/// names cost no probe and no clock reading but the pass's own.
fn two_unprobed_batches(home: &HomeLayout) -> Scan {
    let sessions = home.root().join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    for name in ["0.pty", "1.pty"] {
        fs::write(sessions.join(name), b"{}").unwrap();
    }
    Scan {
        batch_records: records(1),
        pass_time: Duration::ZERO,
        ..BROAD
    }
}

/// DSC-04 Contract case (bounded passes; the pass deadline at its bound): a pass whose
/// clock stands exactly at its deadline goes on, since only a deadline that has passed
/// stops it, and reports both batches.
#[test]
fn a_pass_at_its_deadline_exactly_goes_on() {
    let (_directory, home) = home();
    let scan = two_unprobed_batches(&home);
    let at = Duration::from_secs(5);
    let mut reported = Vec::new();
    let progress =
        Continuation::default().pass_on(&home, &scan, &StartThen::new(at, at), |batch| {
            reported.push(batch)
        });
    assert!(matches!(progress, Progress::Complete), "{progress:?}");
    assert_eq!(reported.len(), 2, "{reported:?}");
}

/// DSC-04 Contract case (bounded passes; the pass deadline just passed): a pass whose
/// clock reads a nanosecond past its deadline once it started still reports its first
/// batch, since a pass always makes progress, and then stops at the deadline.
#[test]
fn a_pass_past_its_deadline_stops_after_its_first_batch() {
    let (_directory, home) = home();
    let scan = two_unprobed_batches(&home);
    let at = Duration::from_secs(5);
    let past = at + Duration::from_nanos(1);
    let mut reported = Vec::new();
    let progress =
        Continuation::default().pass_on(&home, &scan, &StartThen::new(at, past), |batch| {
            reported.push(batch)
        });
    assert!(
        matches!(progress, Progress::Incomplete(Incomplete::Deadline)),
        "{progress:?}"
    );
    assert_eq!(reported.len(), 1, "{reported:?}");
}

/// DSC-04 Contract case (bounded passes; batch byte budget at its bound): an entry
/// rejected before any of it is read, for a malformed name or because it cannot be read,
/// costs the byte budget nothing. With the budget exactly two valid entries' size, both
/// valid entries share the batch that also reports both invalid entries; a single byte
/// charged to either invalid entry would push the second valid entry into its own batch.
#[test]
fn entries_rejected_unread_cost_the_batch_byte_budget_nothing() {
    let (_directory, home) = home();
    let valid = [0x81, 0x82].map(|suffix| save(&home, &record(&home, suffix, CREATED)));
    let size = fs::metadata(&valid[0]).unwrap().len();
    assert_eq!(fs::metadata(&valid[1]).unwrap().len(), size);
    let sessions = home.root().join("sessions");
    let malformed = sessions.join("0.pty");
    fs::write(&malformed, b"{}").unwrap();
    let unreadable = path(&home, &record(&home, 0x80, CREATED));
    fs::create_dir(&unreadable).unwrap();
    let scan = Scan {
        batch_bytes: 2 * size,
        ..BROAD
    };
    let mut reported = Vec::new();
    let progress = Continuation::default().pass(&home, &scan, |batch| reported.push(batch));
    assert!(matches!(progress, Progress::Complete), "{progress:?}");
    let [batch] = reported.as_slice() else {
        panic!("{reported:?}");
    };
    assert_eq!(ids(&batch.sessions), ids_of(&[0x81, 0x82]));
    let invalid: Vec<_> = batch.invalid.iter().map(|invalid| &invalid.path).collect();
    assert_eq!(invalid, [&malformed, &unreadable]);
    assert!(
        valid
            .iter()
            .chain([&malformed, &unreadable])
            .all(|path| path.exists())
    );
}

/// DSC-03 Contract case (fair continuation while the directory changes): entries added
/// after the pass's position are reported in the same pass, and one removed before it is
/// reached is not; an entry added behind the position waits for the next pass, which
/// reports every entry again.
#[test]
fn a_pass_continues_through_directory_changes_and_the_next_pass_reaches_what_it_missed() {
    let (_directory, home) = home();
    for suffix in [0x91, 0x93, 0x95, 0x97] {
        save(&home, &record(&home, suffix, CREATED));
    }
    let mut continuation = Continuation::default();
    let scan = Scan {
        batch_records: records(1),
        ..BROAD
    };
    let (seen, progress) = batches_changing(&mut continuation, &home, &scan, &System, |index| {
        if index == 0 {
            save(&home, &record(&home, 0x90, CREATED));
            save(&home, &record(&home, 0x96, CREATED));
            fs::remove_file(path(&home, &record(&home, 0x95, CREATED))).unwrap();
        }
    });
    assert!(matches!(progress, Progress::Complete), "{progress:?}");
    let singles = |suffixes: &[u8]| -> Vec<Vec<String>> {
        suffixes.iter().map(|&suffix| ids_of(&[suffix])).collect()
    };
    assert_eq!(seen, singles(&[0x91, 0x93, 0x96, 0x97]));
    let (seen, progress) = batches(&mut continuation, &home, &scan);
    assert!(matches!(progress, Progress::Complete), "{progress:?}");
    assert_eq!(seen, singles(&[0x90, 0x91, 0x93, 0x96, 0x97]));
}

/// A peer at `metadata`'s socket that accepts `probes` hellos and never answers, each until
/// the probe hangs up.
fn silent_peer(metadata: &SessionMetadata, probes: usize) -> thread::JoinHandle<()> {
    let listener = runtime::bind(Path::new(metadata.socket_path.as_str())).unwrap();
    thread::spawn(move || {
        for _ in 0..probes {
            let (mut socket, _) = listener.accept().unwrap();
            read_frame(&mut socket).unwrap();
            give_up::limit_socket_reads(&socket);
            assert_eq!(socket.read_to_end(&mut Vec::new()).unwrap(), 0);
        }
    })
}

/// DSC-04 Contract and Fault cases (slow and dead probes, incomplete discovery) with DSC-03
/// fair continuation: a pass whose deadline passes reports incomplete progress with what it
/// did probe, the silent daemon uncertain after the frozen two-second hello deadline. The
/// next pass continues after it, reaching the entries the first missed before probing the
/// silent daemon again, and completes.
#[test]
fn a_pass_deadline_reports_incomplete_progress_and_the_next_pass_continues_after_it() {
    let (_directory, home) = home();
    let silent = record(&home, 0xa1, CREATED);
    let files = [0xa1, 0xa2, 0xa3].map(|suffix| save(&home, &record(&home, suffix, CREATED)));
    let peer = silent_peer(&silent, 2);
    let mut continuation = Continuation::default();
    let hurried = Scan {
        probes: records(1),
        pass_time: Duration::from_millis(100),
        ..BROAD
    };
    let clock = Stepped::default();
    let mut first = Vec::new();
    let progress = thread::scope(|scope| {
        let pass = scope
            .spawn(|| continuation.pass_on(&home, &hurried, &clock, |batch| first.push(batch)));
        clock.probe_ends(&pass, Duration::ZERO);
        pass.join().unwrap()
    });
    clock.kept_only_before(HELLO_TIMEOUT);
    assert!(
        matches!(progress, Progress::Incomplete(Incomplete::Deadline)),
        "{progress:?}"
    );
    let [batch] = first.as_slice() else {
        panic!("{first:?}");
    };
    let [Outcome::Uncertain(found, Uncertainty::Unanswered(error))] = batch.sessions.as_slice()
    else {
        panic!("{batch:?}");
    };
    assert_eq!(found, &silent);
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);

    let (seen, progress) = thread::scope(|scope| {
        let pass = scope.spawn(|| batches_on(&mut continuation, &home, &BROAD, &clock));
        clock.probe_ends(&pass, HELLO_TIMEOUT);
        pass.join().unwrap()
    });
    assert!(matches!(progress, Progress::Complete), "{progress:?}");
    assert_eq!(seen, [ids_of(&[0xa2, 0xa3]), ids_of(&[0xa1])]);
    peer.join().unwrap();
    assert!(files.iter().all(|file| file.exists()));
    fs::remove_file(silent.socket_path.as_str()).unwrap();
}

/// DSC-04 Contract case (bounded probes): with one probe at a time, two silent daemons are
/// probed one after the other: the second begins once the first's deadline has passed, and
/// the pass ends at the second's, two hello deadlines from its start.
#[test]
fn probes_are_bounded_by_the_scans_concurrency() {
    let (_directory, home) = home();
    let silent = [0xb1, 0xb2].map(|suffix| record(&home, suffix, CREATED));
    let peers = silent.each_ref().map(|metadata| {
        save(&home, metadata);
        silent_peer(metadata, 1)
    });
    let scan = Scan {
        probes: records(1),
        ..BROAD
    };
    let clock = Stepped::default();
    let (seen, progress) = thread::scope(|scope| {
        let pass = scope.spawn(|| batches_on(&mut Continuation::default(), &home, &scan, &clock));
        clock.probe_ends(&pass, Duration::ZERO);
        // Only a probe begun once the first had ended finds its deadline not passed at the
        // first's.
        clock.probe_ends(&pass, HELLO_TIMEOUT);
        pass.join().unwrap()
    });
    clock.kept_only_before(HELLO_TIMEOUT * 2);
    assert!(matches!(progress, Progress::Complete), "{progress:?}");
    assert_eq!(seen, [ids_of(&[0xb1, 0xb2])]);
    for peer in peers {
        peer.join().unwrap();
    }
    for metadata in &silent {
        fs::remove_file(metadata.socket_path.as_str()).unwrap();
    }
}

/// DSC-04 Contract case (bounded probes): probes do run concurrently up to the bound: two
/// daemons each hold their answer until both have been reached by the same pass.
#[test]
fn probes_run_concurrently_up_to_the_bound() {
    let (_directory, home) = home();
    let live = [0xc1, 0xc2].map(|suffix| record(&home, suffix, CREATED));
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let peers = live.each_ref().map(|metadata| {
        save(&home, metadata);
        let listener = runtime::bind(Path::new(metadata.socket_path.as_str())).unwrap();
        let reply = climon2_core::protocol::Frame::new(
            1,
            hello_body(metadata.session_id.as_str()).into_bytes(),
        )
        .unwrap();
        let barrier = barrier.clone();
        thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            read_frame(&mut socket).unwrap();
            barrier.wait();
            write_frame(&mut socket, &reply).unwrap();
        })
    });
    let scan = Scan {
        probes: records(2),
        ..BROAD
    };
    let mut reported = Vec::new();
    let progress = Continuation::default().pass(&home, &scan, |batch| reported.push(batch));
    assert!(matches!(progress, Progress::Complete), "{progress:?}");
    let [batch] = reported.as_slice() else {
        panic!("{reported:?}");
    };
    assert!(
        batch
            .sessions
            .iter()
            .all(|outcome| matches!(outcome, Outcome::Live(_))),
        "{batch:?}"
    );
    for peer in peers {
        peer.join().unwrap();
    }
    for metadata in &live {
        fs::remove_file(metadata.socket_path.as_str()).unwrap();
    }
}

/// DSC-04 Contract case (inaccessible discovery): an incremental pass over a sessions
/// directory that cannot be listed reports incomplete progress with the listing error, never
/// a completed empty pass, and deletes nothing.
#[test]
fn an_unlistable_sessions_directory_makes_the_pass_incomplete() {
    let (_directory, home) = home();
    let sessions = home.root().join("sessions");
    fs::write(&sessions, b"not a directory").unwrap();
    let (seen, progress) = batches(&mut Continuation::default(), &home, &BROAD);
    assert!(seen.is_empty());
    let Progress::Incomplete(Incomplete::Inaccessible(error)) = progress else {
        panic!("{progress:?}");
    };
    assert_eq!(error.raw_os_error(), Some(libc::ENOTDIR), "{error}");
    assert_eq!(fs::read(&sessions).unwrap(), b"not a directory");
}

/// DSC-04 Contract case (bounded passes) with DSC-03 fair continuation: the pass deadline
/// runs from the pass's start even when nothing is probed. A pass over invalid metadata alone
/// stops at its deadline after its first batch, which it always reaches, reporting incomplete
/// progress; the next pass continues after it. Nothing is deleted.
#[test]
fn a_pass_deadline_bounds_a_pass_that_finds_only_invalid_metadata() {
    let (_directory, home) = home();
    let sessions = home.root().join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let files = ["a.pty", "b.pty", "c.pty"].map(|name| {
        let file = sessions.join(name);
        fs::write(&file, b"{}").unwrap();
        file
    });
    let expired = Scan {
        batch_records: records(1),
        pass_time: Duration::ZERO,
        ..BROAD
    };
    let mut continuation = Continuation::default();
    for expected in [&files[0], &files[1]] {
        let mut reported = Vec::new();
        let progress = continuation.pass(&home, &expired, |batch| reported.push(batch));
        assert!(
            matches!(progress, Progress::Incomplete(Incomplete::Deadline)),
            "{progress:?}"
        );
        let [batch] = reported.as_slice() else {
            panic!("{reported:?}");
        };
        let invalid: Vec<_> = batch.invalid.iter().map(|invalid| &invalid.path).collect();
        assert_eq!((batch.sessions.len(), invalid), (0, vec![expected]));
    }
    assert!(files.iter().all(|file| file.exists()));
}
