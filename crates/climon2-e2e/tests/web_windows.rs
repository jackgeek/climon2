//! #1433 and #1434 (spec #1300, ADR 0025): what the packaged web monitor
//! promises on Windows alone, at the Web layer: `c2 web` in a test home,
//! real programs, no browser. The scenarios are the Windows form of
//! WREQ-01, WREQ-01-W, the ways a console stops the web monitor
//! (WLIFE-02-W, the part with no web view; `web_stop.rs` has the rest), and
//! that another account of the machine gets nothing (WREV-07-W, WCMD-07-W;
//! THR-15). Ctrl+Break at `c2 web pair`, which only Windows has, is here too
//! (#1435). Every other scenario is written once for every platform, in the
//! package's other files that build on Windows.
//!
//! WREV-07-W and WCMD-07-W read each descriptor with the harness's own
//! reader (`climon2_test_term::web::Kept`), and reach for each file as a
//! second account. Their browser stand-in is written into the file of paired
//! browsers by the test: pairing in a Windows console is not what they show.
#![cfg(windows)]

#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use climon2_platform::{private, runtime::SocketStream};
use climon2_test_term::{
    Key, Modifiers, Terminal, as_account,
    browser::{Request, Visitor},
    browser_pairing::{Browser, dialog_reads_keys},
    browser_passkey::Device,
    browser_signin::{NOT_PAIRED, Socket as View},
    give_up,
    held::{self, Observed},
    second_account, sign_in,
    web::{self, Kept, Kind, Signal, WebMonitor},
};
use serde_json::{Value, json};
use socket2::{Domain, Socket, Type};
use std::{
    fs, io,
    io::{Read as _, Write as _},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    os::windows::io::AsRawSocket,
    path::{Path, PathBuf},
    process::Command,
};
use support::{
    Package,
    remote::watched,
    scripted,
    web::{
        c2, config, next, paired, pairings, quiet, refusal, refused, shown_code, started, terminal,
        unhurried,
    },
};
use windows_sys::Win32::Networking::WinSock::{
    SO_EXCLUSIVEADDRUSE, SO_REUSEADDR, SOCKET, SOL_SOCKET, setsockopt,
};

climon2_test_term::console_interrupter!();
climon2_test_term::outside_relay!();
climon2_test_term::session_program!(support::programs::run);

/// #2586: a session that a test leaves running ends with the test's home,
/// its daemon and its program, which is this test binary: none is left to
/// hold the file when Cargo links it again.
#[test]
fn a_session_left_running_ends_with_its_home() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let id = watched(&package, "Left");
    let record = package.isolation.climon2_home().join("sessions");
    let record = fs::read(record.join(format!("{id}.pty"))).expect("the session's record");
    let record: Value = serde_json::from_slice(&record).expect("JSON");
    let daemon = record["daemon_pid"].as_u64().expect("a process ID");
    let daemon = u32::try_from(daemon).expect("a process ID");
    let this = std::env::current_exe().expect("this test binary");
    let this = this.file_name().expect("its name").to_string_lossy();
    // While they are observed, no other process gets their numbers.
    let left = Observed::up_to(held::below(daemon, &this), daemon);
    assert_eq!(left.len(), 2, "{left:?}");
    drop(package);
    let running = |process: &&Observed| held::command_line(process.pid).is_some();
    let running: Vec<_> = left.iter().filter(running).collect();
    assert!(running.is_empty(), "still running: {running:?}");
}

/// What a socket may ask for before it binds.
const OPTIONS: [Option<i32>; 3] = [None, Some(SO_REUSEADDR), Some(SO_EXCLUSIVEADDRUSE)];

/// A new socket bound to `address`, with `option` set on it first.
fn bound(address: SocketAddr, option: Option<i32>) -> io::Result<Socket> {
    let socket = Socket::new(Domain::for_address(address), Type::STREAM, None)?;
    if let Some(option) = option {
        let on: i32 = 1;
        // The option value is a live i32 of the stated size.
        let status = unsafe {
            setsockopt(
                socket.as_raw_socket() as SOCKET,
                SOL_SOCKET,
                option,
                (&raw const on).cast(),
                size_of::<i32>() as i32,
            )
        };
        assert_eq!(status, 0, "{}", io::Error::last_os_error());
    }
    socket.bind(&address.into())?;
    Ok(socket)
}

/// Each bind of each of `addresses` with each of [`OPTIONS`] that did not
/// fail as one of an address that is taken.
fn binds(addresses: &[SocketAddr]) -> Vec<String> {
    let mut wrong = Vec::new();
    for address in addresses {
        for option in OPTIONS {
            let said = match bound(*address, option) {
                Ok(_) => "was bound".to_owned(),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                    ) =>
                {
                    continue;
                }
                Err(error) => error.to_string(),
            };
            wrong.push(format!("{address} with {option:?}: {said}"));
        }
    }
    wrong
}

/// Holds that a request to each address of `web` is answered by it: with
/// its own page's build, `build`.
fn assert_answers(web: &WebMonitor, build: &str) {
    for address in web.addresses() {
        assert_eq!(stated_build(address), build, "{address}");
    }
}

/// The build that the page at `address` states.
fn stated_build(address: SocketAddr) -> String {
    let asked = Request::new("GET", "/").host(&format!("localhost:{}", address.port()));
    let page = Visitor::at(address).ask(&asked);
    assert_eq!(page.status, "200 OK", "{address}");
    let build = climon2_test_term::browser_pairing::stated_build(page.text());
    build.expect("the page states its build").to_owned()
}

/// WREQ-01-W: while `c2 web` runs, no other program binds either of its two
/// addresses at its port, whatever it asks for, as the same account and as
/// a second one, and what connects to `localhost` still reaches the web
/// monitor. That stays so while another program has the port on every
/// other address of the machine, which Windows may allow it.
#[test]
fn wreq_01_w_no_other_program_takes_an_address_of_c2_web() {
    let package = Package::new();
    let web = started(&package, "");
    let addresses = web.addresses();
    assert_eq!(web.listeners(), addresses);
    let build = stated_build(addresses[0]);

    assert_eq!(binds(&addresses), [""; 0], "as the same account");
    assert_answers(&web, &build);

    let every = [
        IpAddr::from(Ipv4Addr::UNSPECIFIED),
        IpAddr::from(Ipv6Addr::UNSPECIFIED),
    ];
    for option in OPTIONS {
        let beside: Vec<Socket> = every
            .iter()
            .filter_map(|every| bound(SocketAddr::new(*every, web.port()), option).ok())
            .collect();
        for socket in &beside {
            socket.listen(8).expect("listen beside the web monitor");
        }
        assert_answers(&web, &build);
    }

    if let Some((account, password)) = second_account() {
        let wrong = as_account(&account, &password, || binds(&addresses));
        assert_eq!(wrong, [""; 0], "as a second account");
        assert_answers(&web, &build);
    }
    assert_eq!(web.listeners(), addresses);
    web.stopped();
    // With the web monitor gone, its addresses are free again.
    for address in addresses {
        bound(address, Some(SO_EXCLUSIVEADDRUSE)).expect("the address is free");
    }
    package.isolation.assert_clean();
}

/// Holds that a web monitor of `package` which served on `port` left
/// nothing: no state file, and nothing that listens.
fn assert_gone(package: &Package, port: u16) {
    let state = web::state_file(&package.isolation.climon2_home());
    assert!(!state.exists(), "{}", state.display());
    for address in web::loopback_addresses(port) {
        assert!(TcpStream::connect(address).is_err(), "{address}");
    }
}

/// WLIFE-02-W, with no web view, WCON-03: Ctrl+C and Ctrl+Break in the
/// console of `c2 web` each stop it with 130, which the launcher passes on,
/// its last line names its log, and the home then starts another.
#[test]
fn wlife_02_w_ctrl_c_and_ctrl_break_stop_c2_web_with_130() {
    let package = Package::new();
    for signal in [Signal::CtrlC, Signal::CtrlBreak] {
        let web = started(&package, "");
        let (port, last) = (web.port(), web.last_line());
        let stopped = web.stop(signal);
        assert_eq!(stopped.status.code(), Some(130), "{signal:?}: {stopped:?}");
        let printed = web::lines(&stopped.stdout);
        assert_eq!(printed.last(), Some(&last), "{signal:?}");
        assert_gone(&package, port);
    }
    package.isolation.assert_clean();
}

/// Ctrl+Break ends `c2 web pair` with 130 as Ctrl+C does (WCMD-03), while
/// it waits for a browser and at its dialog, and leaves no code behind: the
/// code is refused afterwards and nobody is paired.
#[test]
fn ctrl_break_ends_c2_web_pair_with_130_and_its_code_with_it() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let browser = Browser::open(web.addresses()[0]);
    for (cancelled, entered) in [(1, false), (2, true)] {
        let mut command = terminal(&package, &["web", "pair"]);
        let code = shown_code(&mut command);
        if entered {
            assert_eq!(browser.enter(&code, "Phone")["result"], "waiting");
            dialog_reads_keys(&mut command);
        }
        command.press(Key::Break, Modifiers::CTRL).unwrap();
        assert_eq!(command.wait_exit().unwrap(), 130, "entered: {entered}");
        give_up::wait_for("the pairing to be cancelled", || {
            let log = web.log();
            let ended = log.matches("pairing ended result=\"cancelled\"").count();
            (ended == cancelled).then_some(())
        });
        let refused = json!({ "result": "refused" });
        assert_eq!(browser.enter(&code, "Phone"), refused);
    }
    assert_eq!(paired(&package), Vec::<Value>::new());
    web.stopped();
    package.isolation.assert_clean();
}

/// Every log of a web monitor in the package's home, one after the other.
fn logs(package: &Package) -> String {
    let folder = package.isolation.climon2_home().join(r"logs\general");
    let logs = fs::read_dir(folder).into_iter().flatten().flatten();
    let logs = logs.filter(|log| log.file_name().to_string_lossy().starts_with("web-"));
    logs.map(|log| fs::read_to_string(log.path()).unwrap_or_default())
        .collect()
}

/// `c2 web` serving in a console of its own, and its port. The port was free
/// a moment before, so any program can take it first: another is then tried.
fn in_a_console(package: &Package) -> (Terminal, u16) {
    let file = package.isolation.climon2_home().join("config.toml");
    for _ in 0..10 {
        let (port, held) = web::taken_port();
        drop(held);
        fs::write(&file, config(port, "")).unwrap();
        let command = c2(package, &["web"]);
        let mut terminal = package.isolation.terminal(command, 30, 120);
        let serves = support::found(&mut terminal, |screen| {
            let taken = screen.contains("cannot listen on");
            (taken || screen.contains("Press Ctrl+C to stop.")).then_some(!taken)
        });
        if serves.expect("c2 web serves or says why not") {
            return (terminal, port);
        }
    }
    panic!("another program took the port that was free, ten times over");
}

/// WLIFE-02-W, with no web view: closing the console that `c2 web` runs in
/// stops it with 129, its state file and its port are gone, and the home
/// starts another. The status is read from the log, since the terminal that
/// would show it is gone. A sign-out and a shutdown reach the web monitor
/// as this does and cannot be made in a test: `climon2-platform` holds that
/// they give the same signal.
#[test]
fn wlife_02_w_closing_the_console_stops_c2_web_with_129() {
    let package = Package::new();
    let (mut terminal, port) = in_a_console(&package);
    terminal.close();
    give_up::wait_for("the web monitor to stop with 129", || {
        logs(&package)
            .contains("web monitor stopped status=129 ")
            .then_some(())
    });
    package.isolation.assert_clean();
    assert_gone(&package, port);
    drop(terminal);
    started(&package, "").stopped();
    package.isolation.assert_clean();
}

/// Lets every account read what is at `path`: what a user might do by hand.
fn let_everyone_read(path: &Path) {
    let done = Command::new("icacls.exe")
        .arg(path)
        .args(["/grant", "*S-1-1-0:R"])
        .output()
        .expect("icacls runs");
    assert!(done.status.success(), "{done:?}");
}

/// What is at `path`, which is there.
fn at(path: &Path) -> Kept {
    Kept::at(path).unwrap_or_else(|| panic!("nothing is at {}", path.display()))
}

/// A file at `path` that is the user's alone, as climon2 makes one.
fn private_file(path: &Path, text: &str) {
    let mut file = private::create_private_file(path).expect("a private file");
    file.write_all(text.as_bytes()).expect("its text");
}

/// A browser stand-in that `web` knows as one paired under `name`, in a
/// home where none was: the test writes the file that a pairing leaves.
fn known(package: &Package, web: &WebMonitor, name: &str) -> Browser {
    let browser = Browser::open(web.addresses()[0]);
    // Paired as the web monitor started, so the pairing has not ended.
    let since = web.state().since;
    let entry = json!({
        "address": browser.origin(), "key": browser.key_text(), "name": name,
        "paired": since, "shown": null, "used": since,
    });
    let file = json!({ "browsers": [entry], "version": 1 });
    let path = package.isolation.climon2_home().join(r"web\browsers.json");
    private_file(&path, &format!("{file}\n"));
    browser
}

/// The `result` of `request`, which `view` sends.
fn answered(view: &mut View, request: &Value) -> Value {
    view.say(&request.to_string());
    loop {
        let message = next(view);
        if message["type"] == "result" {
            return message;
        }
    }
}

/// What a program gets that opens `kept` as what it is.
fn opened(kept: &Kept) -> io::Result<()> {
    match kept.kind {
        Kind::File => fs::File::open(&kept.path).map(drop),
        Kind::Folder => fs::read_dir(&kept.path).map(drop),
        Kind::Socket => SocketStream::connect(&kept.path).map(drop),
        Kind::Other => panic!("{}", kept.path.display()),
    }
}

/// The names of `kept`: the path inside the home, or `runtime` and the name
/// in the folder of the command socket, `runtime`. The log of the run is
/// named `web.log`.
fn names(kept: &[Kept], home: &Path, runtime: &Path) -> Vec<String> {
    let name = |path: &Path| {
        let name = match path.strip_prefix(runtime) {
            Ok(inside) => Path::new("runtime").join(inside),
            Err(_) => path.strip_prefix(home).expect("in the home").to_owned(),
        };
        let name = name.to_str().expect("Unicode").replace('\\', "/");
        if name.starts_with("logs/general/web-") {
            return "logs/general/web.log".to_owned();
        }
        name.trim_end_matches('/').to_owned()
    };
    let mut names: Vec<_> = kept.iter().map(|kept| name(&kept.path)).collect();
    names.sort();
    names
}

/// WREV-07-W (THR-15): a web monitor that knows a browser and has added a
/// passkey, given the notification key, saved a preference and written its
/// log keeps each of those, its state file, its locks and the folders that
/// hold them with exactly the private descriptor, and its command socket
/// with the access list of its folder. The list is found by listing, and
/// holds nothing else. The user opens each. A second account opens none,
/// though it opens a file beside them that everyone may read.
#[test]
fn wrev_07_w_a_second_account_opens_nothing_the_web_monitor_keeps() {
    let package = Package::new();
    let home = package.isolation.climon2_home();
    let web = unhurried(&package, "");
    let runtime = web.state().socket.parent().expect("a folder").to_owned();
    let phone = known(&package, &web, "Phone");
    let mut view = phone.view();
    while next(&mut view)["type"] != "pairing" {}

    let begun = answered(&mut view, &json!({ "type": "passkey_begin", "id": 1 }));
    let challenge = begun["challenge"].as_str().expect("a challenge");
    let challenge = URL_SAFE_NO_PAD.decode(challenge).expect("base64url");
    let device = Device {
        verifies_user: true,
    };
    let made = device.create(&challenge, &phone.origin());
    let done = |id: u64| json!({ "type": "result", "id": id, "error": null });
    assert_eq!(answered(&mut view, &made.request(2, "A key")), done(2));
    let key = answered(&mut view, &json!({ "type": "notifications_key", "id": 3 }));
    assert!(key["key"].is_string(), "{key}");
    let set = json!({ "type": "preference_set", "id": 4, "name": "bell", "value": true });
    assert_eq!(answered(&mut view, &set), done(4));

    let mut kept = web.kept();
    let expected = [
        "logs",
        "logs/general",
        "logs/general/web.log",
        "runtime",
        "runtime/web.sock",
        "web",
        "web/browsers.json",
        "web/browsers.lock",
        "web/notification.key",
        "web/passkeys.json",
        "web/passkeys.lock",
        "web/state.json",
        "web/web.lock",
    ];
    assert_eq!(names(&kept, &home, &runtime), expected);
    // Beside the folder, where the user may also write it by hand: the web
    // monitor wrote this one.
    kept.push(at(&home.join("web-preferences.toml")));
    for kept in &kept {
        assert_eq!(kept.exposed(), None);
        opened(kept).unwrap_or_else(|error| panic!("{}: {error}", kept.path.display()));
    }

    if let Some((account, password)) = second_account() {
        let shared = home.join("shared.txt");
        fs::write(&shared, "everyone may read this").unwrap();
        let_everyone_read(&shared);
        let (read, denied) = as_account(&account, &password, || {
            let denied: Vec<_> = kept.iter().map(opened).collect();
            (fs::read(&shared), denied)
        });
        read.expect("the account reads what everyone may");
        for (kept, denied) in kept.iter().zip(denied) {
            let place = kept.path.display();
            let error = denied.err().unwrap_or_else(|| panic!("it opened {place}"));
            assert_eq!(
                error.kind(),
                io::ErrorKind::PermissionDenied,
                "{place}: {error}"
            );
        }
    }
    drop(view);
    web.stopped();
    package.isolation.assert_clean();
}

/// A package whose web monitor ran and was stopped, which leaves its `web`
/// folder, with the text that each of `files` holds there.
fn used(files: &[(&str, &str)]) -> (Package, PathBuf) {
    let package = Package::new();
    started(&package, "").stopped();
    let folder = package.isolation.climon2_home().join("web");
    for (name, text) in files {
        private_file(&folder.join(name), text);
    }
    (package, folder)
}

/// Holds that `said`, on stderr, names what is at `changed`'s path, and that
/// it has the descriptor of `changed` still. The commands name a path of the
/// home in its canonical form; a test's own may hold a short name.
fn assert_refused(said: &str, changed: &Kept) {
    let path = fs::canonicalize(&changed.path).expect("it is there");
    let path = path.to_str().expect("Unicode").trim_start_matches(r"\\?\");
    assert!(said.contains(path), "{path} is not named: {said}");
    assert_eq!(&at(&changed.path), changed);
}

/// Lets everyone read what is at `path`: what is there then.
fn changed(path: &Path) -> Kept {
    let_everyone_read(path);
    let changed = at(path);
    assert!(changed.exposed().is_some(), "{changed:?}");
    changed
}

/// WREV-07-W: a file of the `web` folder, or the folder, whose access list
/// was changed is refused by its name by whatever uses it, and left as it
/// was: by `c2 web`, which does not start, and by the commands, whether a
/// web monitor runs or not.
#[test]
fn wrev_07_w_a_changed_file_or_folder_is_refused_and_left_as_it_was() {
    let nobody = "{\"browsers\":[],\"version\":1}\n";
    let command =
        |package: &Package, verb: &str| refusal_of(&scripted(package, "c2", &["web", verb]));

    for (name, text) in [("browsers.json", nobody), ("passkeys.json", "{}")] {
        let (package, folder) = used(&[(name, text)]);
        let changed = changed(&folder.join(name));
        assert_refused(&command(&package, "list"), &changed);
    }

    for name in ["", "web.lock"] {
        let (package, folder) = used(&[("browsers.json", nobody)]);
        let path = if name.is_empty() {
            folder
        } else {
            folder.join(name)
        };
        let changed = changed(&path);
        let (port, held) = web::taken_port();
        drop(held);
        let said = refusal(&refused(&package, &["web"], &config(port, "")));
        assert_refused(&said, &changed);
        if name.is_empty() {
            assert_refused(&command(&package, "list"), &changed);
        }
        package.isolation.assert_clean();
    }

    // While it runs. The file is the web monitor's again before it stops,
    // which the harness holds of everything it keeps.
    let package = Package::new();
    let web = started(&package, "");
    let state = web::state_file(&package.isolation.climon2_home());
    let text = fs::read_to_string(&state).unwrap();
    let changed = changed(&state);
    for verb in ["status", "list"] {
        assert_refused(&command(&package, verb), &changed);
    }
    fs::remove_file(&state).unwrap();
    private_file(&state, &text);
    let status = scripted(&package, "c2", &["web", "status"]);
    assert_eq!(status.status.code(), Some(0), "{status:?}");
    web.stopped();
    package.isolation.assert_clean();
}

/// What a command that failed with the climon2 error code said on stderr.
fn refusal_of(failed: &std::process::Output) -> String {
    assert_eq!(failed.status.code(), Some(125), "{failed:?}");
    String::from_utf8(failed.stderr.clone()).expect("UTF-8 on stderr")
}

/// WREV-07-W: a `logs` folder whose access list was changed refuses
/// `c2 web` by its name and is left as it was. It is the CLI that says so,
/// which keeps a log there too and starts the web monitor.
#[test]
fn wrev_07_w_a_changed_logs_folder_refuses_the_start() {
    let package = Package::new();
    let logs = package.isolation.climon2_home().join("logs");
    private::private_directory(&logs).unwrap();
    let changed = changed(&logs);
    let (port, held) = web::taken_port();
    drop(held);
    let said = refusal(&refused(&package, &["web"], &config(port, "")));
    assert_refused(&said, &changed);
    assert_eq!(fs::read_dir(&logs).unwrap().count(), 0, "nothing is made");
    package.isolation.assert_clean();
}

/// WREV-07-W: the browser stand-in that is given the whole file of paired
/// browsers, and no browser's key, signs in as none of them. The browser
/// itself signs in before and after.
#[test]
fn wrev_07_w_what_the_file_of_paired_browsers_holds_signs_no_browser_in() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = known(&package, &web, "Phone");
    assert!(phone.sign_in().is_open_and_quiet());
    let before = pairings(&package);
    let file = fs::read(package.isolation.climon2_home().join(r"web\browsers.json")).unwrap();

    let reader = Browser::open(web.addresses()[0]);
    let mut socket = reader.socket();
    let nonce = socket.challenge();
    let all = sign_in::posed_from_file(&file, &nonce, socket.address());
    assert!(all.len() > 2, "{}", all.len());
    for posed in all {
        let mut socket = reader.socket();
        let nonce = socket.challenge();
        let again = sign_in::posed_from_file(&file, &nonce, socket.address());
        let same = again.into_iter().find(|one| one.how == posed.how);
        socket.say(&same.expect("the same answer for this challenge").answer);
        let closed = socket.closed();
        assert_eq!(closed.close_code(), Some(NOT_PAIRED), "{}", posed.how);
    }
    assert_eq!(pairings(&package), before);
    assert!(phone.sign_in().is_open_and_quiet());
    web.stopped();
    package.isolation.assert_clean();
}

/// A connection to the command socket at `path`, whose reads end at the
/// give-up limit.
fn command_socket(path: &Path) -> SocketStream {
    let stream = SocketStream::connect(path).expect("the user connects");
    give_up::limit_socket_reads(&stream);
    stream
}

/// Everything the web monitor sends on `stream` until it closes it.
fn until_closed(mut stream: SocketStream) -> Vec<u8> {
    let mut sent = Vec::new();
    match stream.read_to_end(&mut sent) {
        Ok(_) => sent,
        Err(error) if error.kind() == io::ErrorKind::ConnectionReset => sent,
        Err(error) => panic!("the web monitor did not close the connection: {error}"),
    }
}

/// WCMD-07-W: the command socket has the access list of its folder, which
/// has exactly the private descriptor, so a second account cannot connect.
/// Nothing that a browser asks for is the socket. A message that is not of
/// the web-control protocol, sent by a program of the user, closes that
/// connection with no answer, and it alone: another that has said nothing
/// is still held, a web view is told nothing, and the next command is
/// served.
#[test]
fn wcmd_07_w_only_the_user_reaches_the_command_socket() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = known(&package, &web, "Phone");
    let mut view = phone.view();
    while next(&mut view)["type"] != "pairing" {}
    let path = web.state().socket.clone();
    let folder = at(path.parent().expect("a folder"));
    let socket = at(&path);
    assert_eq!((folder.kind, folder.exposed()), (Kind::Folder, None));
    assert_eq!((socket.kind, socket.exposed()), (Kind::Socket, None));
    assert_eq!(web.listeners(), web.addresses());

    if let Some((account, password)) = second_account() {
        let denied = as_account(&account, &password, || opened(&socket));
        let error = denied.expect_err("a second account does not connect");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
    }

    let host = format!("localhost:{}", web.port());
    let encoded = path.to_str().expect("Unicode").replace('\\', "%5C");
    for target in [&format!("/{encoded}"), "/web.sock", "/control"] {
        let visitor = Visitor::at(web.addresses()[0]);
        let answer = visitor.ask(&Request::new("GET", target).host(&host));
        assert_eq!(answer.status, "404 Not Found", "{target}");
        assert_eq!(answer.text(), "Not found\n", "{target}");
    }

    let mut silent = command_socket(&path);
    for line in ["{\"type\":\"launch\"}", "[\"hello\"]", "GET / HTTP/1.1", ""] {
        let mut stream = command_socket(&path);
        writeln!(stream, "{line}").expect("send");
        let sent = until_closed(stream).escape_ascii().to_string();
        assert_eq!(sent, "", "{line}");
        silent.set_nonblocking(true).unwrap();
        let held = silent.read(&mut [u8::default(); 16]).unwrap_err();
        assert_eq!(held.kind(), io::ErrorKind::WouldBlock, "{line}");
    }
    assert!(quiet(&mut view));
    assert_eq!(paired(&package).len(), 1);
    let status = scripted(&package, "c2", &["web", "status"]);
    assert_eq!(status.status.code(), Some(0), "{status:?}");
    drop((silent, view));
    web.stopped();
    package.isolation.assert_clean();
}

/// WCMD-07-W: a runtime directory whose access list was changed is refused
/// by its name and left as it was: `c2 web` does not start there, and a
/// command does not connect to a web monitor whose socket is in one.
#[test]
fn wcmd_07_w_a_changed_runtime_directory_is_refused_and_left_as_it_was() {
    let package = Package::new();
    let first = started(&package, "");
    let runtime = first.state().socket.parent().expect("a folder").to_owned();
    first.stopped();
    let before = changed(&runtime);
    let (port, held) = web::taken_port();
    drop(held);
    let said = refusal(&refused(&package, &["web"], &config(port, "")));
    assert_refused(&said, &before);
    package.isolation.assert_clean();

    // A state file as a web monitor leaves it that runs there: this test
    // listens on its socket, and nobody connects.
    let socket = runtime.join("web.sock");
    let listener = climon2_platform::runtime::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let state = json!({
        "addresses": [], "pid": std::process::id(), "port": port, "since": 1, "started": 1,
        "socket": socket, "version": "1",
    });
    let home = package.isolation.climon2_home();
    private_file(&web::state_file(&home), &format!("{state}\n"));
    for verb in ["status", "list"] {
        let said = refusal_of(&scripted(&package, "c2", &["web", verb]));
        assert_refused(&said, &before);
    }
    let nobody = listener.accept().map(drop).unwrap_err();
    assert_eq!(nobody.kind(), io::ErrorKind::WouldBlock);
}
