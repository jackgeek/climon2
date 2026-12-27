//! What the scenarios of notifications have of their own on Windows (#1439):
//! what a session runs, a relay with a paired hub monitor, and how a browser
//! is paired. Everything else is in `tests/support`, for every platform.
use super::{
    Package, found, remote,
    web::{next, paired},
};
use climon2_platform::private;
use climon2_test_term::{
    Terminal, blanket,
    browser_pairing::Browser,
    browser_signin::{HELLO, Socket},
    controlled_pwsh, end_process, give_up, invitation, process_command,
    web::{State, WebMonitor, state_file},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write as _,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

/// The time every session here reads, which nothing advances, as
/// `tests/support/remote.rs` has it.
pub const T0: u64 = 1_800_000_000_000;

/// What a session runs that [`super::push::steered`] starts. It reads what
/// it is to do while sharing the file with every other open, so that the
/// test can replace it meanwhile. It ends too once its script is gone with
/// the test's home, as a failed test leaves it.
const STEERED: &str = r#"param($Dir, $File, $Title)
$e = [char]27; $b = [char]7
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::Write("$e]7501;state=working$e\$e]2;$Title$b")
$w = ''
while ((Test-Path $PSCommandPath) -and -not (Test-Path "$Dir\finish")) {
    $r = ''
    try {
        $told = [IO.File]::Open("$Dir\$File.do", 'Open', 'Read', 'ReadWrite, Delete')
        try { $r = [IO.StreamReader]::new($told).ReadToEnd() } finally { $told.Dispose() }
    } catch [IO.IOException] {}
    if ($r -and $r -ne $w) {
        $w = $r
        if ($r -eq 'succeed') { exit 0 }
        if ($r -eq 'fail') { exit 3 }
        [Console]::Write("$e]7501;state=$r$e\")
    }
    Start-Sleep -Milliseconds 50
}
"#;

/// The program and its arguments of a session that shows `title` and does
/// what is written to `<home>\<file>.do`: PowerShell 7, on Windows.
pub fn program(package: &Package, file: &str, title: &str) -> Vec<String> {
    let home = package.isolation.home();
    // One for each session: an earlier one may be opening its own.
    let script = home.join(format!("{file}.ps1"));
    fs::write(&script, STEERED).unwrap();
    let pwsh = controlled_pwsh().expect("PowerShell 7");
    let text = |path: &Path| path.to_str().expect("a path in UTF-8").to_owned();
    let options = ["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass"];
    let mut program = vec![text(&pwsh)];
    program.extend(options.map(str::to_owned));
    let run = ["-File", &text(&script), &text(home), file, title];
    program.extend(run.map(str::to_owned));
    program
}

/// Waits until every session on `package`'s machine has gone.
pub fn sessions_gone(package: &Package) {
    give_up::wait_for("every session to end", || {
        remote::listed(package).is_empty().then_some(())
    });
}

/// A terminal in which every row of a relay that a test waits for is shown
/// whole.
const RELAY_SIZE: (u16, u16) = (24, 200);

/// A relay running in a terminal of its own, in a home of its own.
pub struct RelayHome {
    /// First, so that the relay goes before its home does.
    terminal: Terminal,
    pub package: Package,
    listen: SocketAddr,
}

/// `c2 relay --listen <listen>` in `package`'s home.
fn relay(package: &Package, listen: &str) -> Terminal {
    let command = super::web::c2(package, &["relay", "--listen", listen]);
    package
        .isolation
        .terminal(command, RELAY_SIZE.0, RELAY_SIZE.1)
}

/// The address a relay's screen says it listens on, once that row, which
/// ends with the count of hub monitors remembered, is there whole.
fn listening_at(screen: &str) -> Option<SocketAddr> {
    let rows = screen.lines().map(str::trim);
    let mut whole = rows.filter(|row| row.ends_with(" remembered"));
    whole.find_map(|row| row.split(" · ").next()?.parse().ok())
}

impl RelayHome {
    /// Starts `c2 relay` on any loopback port, and waits until it shows the
    /// address it listens on.
    fn start() -> Self {
        let package = Package::new();
        let mut terminal = relay(&package, "127.0.0.1:0");
        let Ok(listen) = found(&mut terminal, listening_at) else {
            panic!("no whole listening screen:\n{}", terminal.screen());
        };
        Self {
            terminal,
            package,
            listen,
        }
    }

    /// Kills the relay outright, as a crash or a power loss ends it.
    pub fn kill(&mut self) {
        let lock = self
            .package
            .isolation
            .climon2_home()
            .join(r"links\relay.lock");
        let pid = give_up::wait_for("the lock's note to name the relay", || {
            let note = fs::read_to_string(&lock).ok()?;
            let (pid, _) = note.strip_prefix("pid ")?.split_once(',')?;
            pid.parse().ok()
        });
        end_process(pid);
        self.terminal.wait_exit().expect("the relay's command ends");
    }

    /// Starts the relay again on the address it listened on, after it was
    /// killed. Its hub monitor dials it again by itself.
    pub fn start_again(&mut self) {
        self.terminal = relay(&self.package, &self.listen.to_string());
    }
}

/// Pairs `hub` with `relay`, as `c2 monitor pair` does with the PIN piped.
fn pairs_with(hub: &Package, relay: &mut RelayHome) {
    let pin = invitation::mint(&mut relay.terminal);
    let pin = pin.unwrap_or_else(|error| panic!("no PIN shown: {error}"));
    blanket::pin(&pin);
    let isolated = hub.command("c2");
    let mut pairing = process_command(hub.executable_home().join("c2.exe"))
        .args(["monitor", "pair", &relay.listen.to_string()])
        .env_clear()
        .envs(isolated.iter_full_env_as_str())
        .current_dir(hub.isolation.home())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = pairing.stdin.take().expect("a pipe");
    stdin.write_all(format!("{pin}\n").as_bytes()).unwrap();
    drop(stdin);
    if give_up::poll_for(|| pairing.try_wait().unwrap()).is_none() {
        pairing.kill().unwrap();
        panic!("c2 monitor pair was still running when its wait was given up");
    }
    let output = pairing.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// A relay home with a paired hub, which calls the relay by the one name in
/// `names`.
pub fn linked(names: &[&str]) -> (Package, RelayHome) {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pairs_with(&hub, &mut relay);
    let file = hub.isolation.climon2_home().join(r"links\relays.json");
    let text = fs::read_to_string(&file).expect("the relays it remembers");
    let mut relays: Value = serde_json::from_str(&text).expect("JSON");
    let [name] = names else {
        panic!("one relay, and not {names:?}");
    };
    relays["relays"][0]["name"] = json!(name);
    fs::write(&file, relays.to_string()).expect("name the relay");
    (hub, relay)
}

/// The browsers at `localhost` that [`pair_at`] wrote into a file of paired
/// browsers: each can pair the next one.
static KNOWN: Mutex<Vec<Browser>> = Mutex::new(Vec::new());

/// A browser stand-in with a new key that is paired with `web` under
/// `name`, at `localhost` on the web monitor's port: see [`pair_at`].
pub fn pair(package: &Package, web: &WebMonitor, name: &str) -> Browser {
    let browser = Browser::open(web.addresses()[0]);
    pair_at(package, &browser, name, &browser.origin());
    browser
}

/// Pairs `browser`, which has its page open at the address `used`, under
/// `name`. Pairing in a Windows console is not what these scenarios show
/// (#1435), so no console is used:
///
/// - The first browser of an address is written into the file of paired
///   browsers by the test, as a pairing leaves it.
/// - Each later one is paired for real, by a web view of that first one.
pub fn pair_at(package: &Package, browser: &Browser, name: &str, used: &str) {
    let entries = paired(package);
    let first = entries.iter().find(|entry| entry["address"] == used);
    let Some(first) = first else {
        return written(package, entries, browser, (name, used));
    };
    let known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let first = known.iter().find(|one| first["key"] == one.key_text());
    approved(
        first.expect("the first was written here"),
        browser,
        (name, used),
    );
}

/// Writes `browser` into the file of paired browsers, after `entries`, which
/// it holds: paired as the web monitor started, so the pairing has not
/// ended.
fn written(package: &Package, mut entries: Vec<Value>, browser: &Browser, at: (&str, &str)) {
    let home = package.isolation.climon2_home();
    let state = fs::read_to_string(state_file(&home)).expect("a web monitor runs");
    let State { port, since, .. } = State::parse(&state).expect("its state");
    entries.push(json!({
        "address": at.1, "key": browser.key_text(), "name": at.0,
        "paired": since, "shown": null, "used": since,
    }));
    let folder: PathBuf = home.join("web");
    let staged = folder.join("browsers.json.staged");
    let mut file = private::create_private_file(&staged).expect("a private file");
    let text = json!({ "browsers": entries, "version": 1 });
    writeln!(file, "{text}").expect("its text");
    drop(file);
    fs::rename(&staged, folder.join("browsers.json")).expect("in its place");
    if at.1.starts_with("http://") {
        let here = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let same = browser.carried_to_local(here);
        let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        known.push(same);
    }
}

/// The next message that `view` is told of which `holds` holds.
fn told(view: &mut Socket, holds: impl Fn(&Value) -> bool) -> Value {
    loop {
        let message = next(view);
        if holds(&message) {
            return message;
        }
    }
}

/// `browser` is paired under `name` at the address `used` by a web view of
/// `first` that cannot be seen: it starts the pairing, `browser` enters its
/// code, and it approves the one that has the check number `browser` shows.
fn approved(first: &Browser, browser: &Browser, (name, used): (&str, &str)) {
    /// A page of its own for each such web view.
    static PAGE: AtomicU64 = AtomicU64::new(1);
    let mut hello: Value = serde_json::from_str(HELLO).expect("JSON");
    let page = PAGE.fetch_add(1, Ordering::Relaxed);
    hello["page"] = json!(format!("{:032x}", (0x1439 << 32) | page));
    hello["report"]["visible"] = json!(false);
    hello["report"]["focused"] = json!(false);
    let mut view = first.view_saying(&hello.to_string());
    let start = json!({ "type": "pairing_start", "id": 1, "address": used });
    view.say(&start.to_string());
    let state = |message: &Value, state: &str| message["pairing"]["state"] == state;
    let shown = told(&mut view, |message| state(message, "code"));
    let code = shown["pairing"]["code"].as_str().expect("a code");
    blanket::web::pairing_code(code);
    assert_eq!(browser.enter(code, name)["result"], "waiting");
    let check = told(&mut view, |message| state(message, "check"));
    assert_eq!(check["pairing"]["check_number"], browser.check_number());
    let approve = json!({ "type": "pairing_approve", "id": 2, "name": name });
    view.say(&approve.to_string());
    let done = told(&mut view, |message| {
        message["type"] == "result" && message["id"] == 2
    });
    assert_eq!(done["error"], Value::Null, "{done}");
    assert_eq!(browser.status(), "paired");
}
