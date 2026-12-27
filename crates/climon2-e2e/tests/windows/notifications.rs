//! What the scenarios of notifications have of their own on Windows (#1439):
//! what a session runs, and a relay with a paired hub monitor. Everything
//! else is in `tests/support`, for every platform.
use super::{Package, found, remote};
use climon2_test_term::{
    Terminal, blanket, controlled_pwsh, end_process, give_up, invitation, process_command,
};
use serde_json::{Value, json};
use std::{fs, io::Write as _, net::SocketAddr, path::Path, process::Stdio};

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
