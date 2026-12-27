//! What the Pair-layer suites that drive remote sessions share (#503,
//! #504): sessions on a relay's machine that a test watches and steers,
//! and the hub monitor and local clients that drive them.

use super::{
    Package,
    library::archive,
    pair::{RelayHome, links, links_file, lists, pair, rename},
};
use climon2_test_term::Terminal;
use serde_json::Value;
use std::{fs, path::Path};

/// The kept session every relay home starts with.
pub const RELAYED: &str = "/bin/bash -c until";
pub const VIEWED_ELSEWHERE: &str = "This session is being viewed elsewhere.";
/// The take-control key, T.
pub const TAKE_CONTROL: &str = "t";
/// The status clock's time every session here reads in a test build:
/// nothing advances it, so only what an application reports changes its
/// status. A release archive's daemon has no clock hook, so there no
/// session is given one and each reads the real clock.
pub const T0: u64 = 1_800_000_000_000;

/// A session on `package`'s machine titled `title` that reports `working`,
/// writes what it receives to `$HOME/<title>.got`, shows its size on its
/// second row as `SIZE <rows> <cols>`, reports the state written to
/// `$HOME/<title>.state`, and shows on its third row, once, each text
/// written to `$HOME/<title>.say`, until `$HOME/finish` exists: [`finish`]
/// and a relay home's stop write it. It has no time limit of its own, so a
/// slow machine never sees it end in the middle of a test.
pub fn watched(package: &Package, title: &str) -> String {
    kept(package, &watching(title))
}

/// As [`watched`], and named `title` too, which its daemon keeps in the
/// session's own files on every platform.
pub fn watched_named(package: &Package, title: &str) -> String {
    kept_with(package, &["--name", title], &watching(title))
}

/// As [`watched`], its daemon's clock standing `later` milliseconds after
/// that of the other sessions: what changes there is newer than what
/// changes in them.
pub fn watched_later(package: &Package, title: &str, later: u64) -> String {
    kept_hooked(package, &[], &watching(title), &[], later)
}

/// What a [`watched`] session titled `title` runs. The title is session
/// text, which the blanket check of a web monitor scenario looks for.
#[cfg(windows)]
fn watching(title: &str) -> String {
    climon2_test_term::blanket::web::session_text(title);
    super::programs::named("watched", title)
}

/// What a [`watched`] session titled `title` runs. The title is session
/// text, which the blanket check of a web monitor scenario looks for.
#[cfg(unix)]
fn watching(title: &str) -> String {
    climon2_test_term::blanket::web::session_text(title);
    format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & \
         p=; w=; until [ -e \"$HOME/finish\" ]; do \
         s=$(stty size); if [ \"$s\" != \"$p\" ]; then \
         printf '\\033[2;1HSIZE %s\\033[K' \"$s\"; p=$s; fi; \
         r=$(cat \"$HOME/{title}.state\" 2>/dev/null); \
         if [ -n \"$r\" ] && [ \"$r\" != \"$w\" ]; then \
         printf '\\033]7501;state=%s\\033\\\\' \"$r\"; w=$r; fi; \
         if [ -e \"$HOME/{title}.say\" ]; then \
         printf '\\033[3;1H%s\\033[K' \"$(cat \"$HOME/{title}.say\")\"; \
         rm \"$HOME/{title}.say\"; fi; \
         sleep 0.05; done; kill $!"
    )
}

/// A kept session titled `title`, reporting Running, that prints
/// whatever `$HOME/<title>.copy` holds, then removes it, until
/// `$HOME/finish` exists. The title is session text, which the blanket
/// check of a web monitor scenario looks for.
pub fn copying(package: &Package, title: &str) -> String {
    climon2_test_term::blanket::web::session_text(title);
    #[cfg(windows)]
    let script = super::programs::named("copying", title);
    #[cfg(unix)]
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/{title}.copy\" ]; then cat \"$HOME/{title}.copy\"; \
         rm \"$HOME/{title}.copy\"; fi; sleep 0.05; done"
    );
    kept(package, &script)
}

/// Waits until the [`copying`] session has printed what `pending` gave it.
pub fn printed(pending: &Path) {
    climon2_test_term::give_up::wait_for("the session to print", || {
        (!pending.exists()).then_some(())
    });
}

/// Has the [`copying`] session `title` print `bytes`, once it has printed
/// what it was given before.
pub fn print(package: &Package, title: &str, bytes: &[u8]) {
    let home = package.isolation.home();
    let pending = home.join(format!("{title}.copy"));
    printed(&pending);
    let staged = home.join(format!("{title}.copy.new"));
    fs::write(&staged, bytes).unwrap();
    fs::rename(staged, pending).unwrap();
}

/// An OSC 52 write of `text` to the clipboard, ended by ST.
pub fn osc52(text: &[u8]) -> Vec<u8> {
    let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, text);
    format!("\x1b]52;c;{encoded}\x1b\\").into_bytes()
}

/// As [`watched`], but an ordinary session, started attached in a
/// terminal of its own, which then detaches: it runs with no client, and
/// would end if a client that was its last participant went without
/// leaving. Its ID.
pub fn ordinary(package: &Package, title: &str) -> String {
    ordinary_running(package, title, &watching(title), "SIZE 24 80")
}

/// [`ordinary`], running the program `script`, which shows `started` once it
/// runs, and what `$HOME/<title>.say` holds, as [`watched`] does.
pub fn ordinary_running(package: &Package, title: &str, script: &str, started: &str) -> String {
    let before: Vec<_> = package.list().iter().map(id_of).collect();
    let clock = package.isolation.home().join("clock");
    fs::write(&clock, T0.to_string()).unwrap();
    let mut command = package.command("c2");
    let (program, named) = super::program(script);
    command.arg("exec");
    command.args(program);
    if let Some((name, value)) = named {
        command.env(name, value);
    }
    if !archive() {
        command.env("CLIMON2_DAEMON_CLOCK", &clock);
    }
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    terminal.wait_for_text(started).unwrap();
    let id = package
        .list()
        .iter()
        .map(id_of)
        .find(|id| !before.contains(id))
        .expect("the new session is listed");
    past_restoration(package, &mut terminal, title, "LIVE-ordinary");
    super::detach(&mut terminal, &id);
    id
}

fn id_of(session: &Value) -> String {
    session["session_id"].as_str().unwrap().to_owned()
}

/// The IDs of the sessions `c2 list` shows on `package`'s machine.
pub fn listed(package: &Package) -> Vec<String> {
    package.list().iter().map(id_of).collect()
}

/// A kept session running the program `script` ([`super::program`]) on
/// `package`'s machine, its daemon reading a turn clock nothing advances
/// ([`T0`]): its status never times out, and it never loses a reader for
/// taking no progress.
pub fn kept(package: &Package, script: &str) -> String {
    kept_with(package, &[], script)
}

/// [`kept`], started with `options` of `c2 exec`.
pub fn kept_with(package: &Package, options: &[&str], script: &str) -> String {
    kept_hooked(package, options, script, &[], 0)
}

/// As [`watched`], by a session daemon that does not offer the capability
/// family `family` (its test hook; a test build only): a daemon from
/// before that family.
pub fn watched_without(package: &Package, title: &str, family: &Path) -> String {
    let withheld = [("CLIMON2_DAEMON_WITHHOLD", family)];
    kept_hooked(package, &[], &watching(title), &withheld, 0)
}

/// [`kept_with`], its daemon given `more` test hooks too, and a clock that
/// stands `later` milliseconds after [`T0`].
pub fn kept_hooked(
    package: &Package,
    options: &[&str],
    script: &str,
    more: &[(&str, &Path)],
    later: u64,
) -> String {
    let clock = package.isolation.home().join(format!("clock-{later}"));
    fs::write(&clock, (T0 + later).to_string()).unwrap();
    let mut hooks = more.to_vec();
    if !archive() {
        hooks.push(("CLIMON2_DAEMON_CLOCK", clock.as_path()));
    }
    let (program, named) = super::program(script);
    hooks.extend(named);
    let program: Vec<_> = program.iter().map(String::as_str).collect();
    let output = super::scripted_with(
        package,
        "c2",
        &[&["exec"], options, &["--detached"], &program].concat(),
        std::process::Stdio::piped(),
        &hooks,
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Has the [`watched`] session `title` report `state`.
pub fn report_state(package: &Package, title: &str, state: &str) {
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.state.new"));
    fs::write(&staged, state).unwrap();
    fs::rename(staged, home.join(format!("{title}.state"))).unwrap();
}

/// Proves that `terminal`'s client, just granted control of the
/// [`watched`] session `title` and showing its restoration, is past it
/// without typing: keys typed while a client restores are dropped,
/// and it writes the session's live output only after its restoration. The
/// session shows `text`, which must be new to it, as live output.
pub fn past_restoration(package: &Package, terminal: &mut Terminal, title: &str, text: &str) {
    let home = package.isolation.home();
    let staged = home.join(format!("{title}.say.new"));
    fs::write(&staged, text).unwrap();
    fs::rename(staged, home.join(format!("{title}.say"))).unwrap();
    shows(terminal, text);
}

/// Waits until the [`watched`] session `title` has received exactly
/// `expected`.
pub fn received_by(package: &Package, title: &str, expected: &[u8]) {
    let path = package.isolation.home().join(format!("{title}.got"));
    climon2_test_term::give_up::until(|gave_up| {
        let got = fs::read(&path).unwrap_or_default();
        if got == expected {
            return Some(());
        }
        assert!(!gave_up, "{title} {}", differs(&got, expected));
        None
    })
}

/// How what a session `got` differs from what it was `expected` to: how much
/// came, and from which byte on it is something else or missing.
fn differs(got: &[u8], expected: &[u8]) -> String {
    let same = got.iter().zip(expected).take_while(|(got, all)| got == all);
    let at = same.count();
    let from = |bytes: &[u8]| {
        let rest = &bytes[at..];
        String::from_utf8_lossy(&rest[..rest.len().min(32)]).into_owned()
    };
    format!(
        "received {} of {} bytes, the first {at} as typed; then came {:?}, not {:?}",
        got.len(),
        expected.len(),
        from(got),
        from(expected),
    )
}

/// Waits until the daemon of the [`watched`] session `title` has served
/// everything `monitor`, which shows the session at its own `size`, asked
/// of it, before another client takes control: types `key`, and waits
/// until the session has received exactly `all`, which ends with it.
///
/// Enter on a session takes control of it. Where the monitor controls the
/// session already, as after its initial selection chose it, the daemon
/// answers with no grant and no restoration, so nothing on the screen says
/// whether that request has arrived; one that arrives after another client
/// took control takes it back (#2379). A client's requests are served in
/// the order they were made, so the key arrives only after it.
pub fn settled(
    package: &Package,
    monitor: &mut Terminal,
    (title, size): (&str, &str),
    (key, all): (&str, &[u8]),
) {
    // Keys typed before the restoration is ready are discarded.
    let ready = monitor.wait_for_screen(|screen| {
        let top = screen.lines().next().unwrap_or_default();
        super::names(top, title) && top.contains("   Controlling") && screen.contains(size)
    });
    assert!(ready.is_ok(), "{title} not ready:\n{}", monitor.screen());
    monitor.send(key).unwrap();
    received_by(package, title, all);
}

/// Ends every [`watched`] session on `package`'s machine. Stopping a
/// [`RelayHome`] writes the same file.
pub fn finish(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
}

/// The session metadata files in `package`'s home.
pub fn sessions(package: &Package) -> Vec<String> {
    let sessions = package.isolation.climon2_home().join("sessions");
    let entries = fs::read_dir(sessions).map(|entries| {
        entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".pty"))
            .collect()
    });
    let mut sessions: Vec<_> = entries.unwrap_or_default();
    sessions.sort();
    sessions
}

/// Waits until `done` holds of `package`'s session metadata.
pub fn sessions_until(package: &Package, done: impl Fn(&[String]) -> bool) {
    let reached = climon2_test_term::give_up::poll_for(|| (done(&sessions(package))).then_some(()));
    assert!(reached.is_some(), "{:?}", sessions(package));
}

/// Opens the large sessions drawer, searches for `text` and selects its
/// one row once it is Running: Enter acquires only a row whose client is
/// connected, and a row shows its status only then. A title can come before.
pub fn enter(monitor: &mut Terminal, text: &str) {
    monitor.send("\x07").unwrap();
    let open = |screen: &str| super::drawer::large(screen).is_some();
    monitor.wait_for_screen(open).unwrap();
    highlights(monitor, "Running", text);
    monitor.send("\r").unwrap();
    // The centred drawer leaves the session's text in sight, so only its
    // going says the Enter was taken.
    super::drawer::wait_closed(monitor);
}

/// Searches the open large sessions drawer for `text`, and waits until its
/// one row has the status `status` and is highlighted: a key that acts on
/// the highlighted row then acts on that session, whatever rows come.
///
/// A row with no title yet is labelled by its command, which can match the
/// search by its letters: the highlight can then stay on a row whose title
/// stops it matching, and is cleared until the user moves it or changes the
/// search (#663, #1018). So while the row is not highlighted, the search's
/// last letter is typed again: that highlights the first match, and leaves
/// the highlight on a row that has it. Down would not: with a row that came
/// to match since the screen was read, it moves on to that one (#2495).
pub fn highlights(monitor: &mut Terminal, status: &str, text: &str) {
    monitor.send(text).unwrap();
    lists(monitor, &[&[status, text]]);
    let last = text.chars().next_back().expect("a search");
    let mut read = None;
    climon2_test_term::give_up::until(|gave_up| {
        // Counted before the screen is read, so what comes since is news.
        let received = monitor.received_total();
        if highlighted(monitor, text) {
            return Some(());
        }
        assert!(!gave_up, "{text} not highlighted:\n{}", monitor.screen());
        if read.replace(received) != Some(received) {
            monitor.send(format!("\x7f{last}")).unwrap();
        }
        None
    });
}

/// Whether the open large drawer's row naming `text` is highlighted: it
/// is reversed in the list's last column, which no status label reaches.
fn highlighted(monitor: &Terminal, text: &str) -> bool {
    let Some(large) = climon2_test_term::drawer::open(monitor) else {
        return false;
    };
    let texts = climon2_test_term::drawer::highlighted_texts(monitor, &large);
    texts.iter().any(|row| row.contains(text))
}

/// Waits until `terminal` shows `text`.
pub fn shows(terminal: &mut Terminal, text: &str) {
    if terminal.wait_for_text(text).is_err() {
        panic!("{text:?} never shown:\n{}", terminal.screen());
    }
}

/// The contents of every general log `package` wrote whose name starts
/// with `role`.
pub fn logged(package: &Package, role: &str) -> String {
    let logs = package.logs().into_iter().filter(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        name.starts_with(role)
    });
    logs.map(|path| fs::read_to_string(path).unwrap()).collect()
}

/// The library logs a client of session `id` created in `package`'s home,
/// by name: one per client instance, each ending in its generation.
pub fn library_logs(package: &Package, id: &str) -> Vec<String> {
    let directory = package.isolation.climon2_home().join("logs").join(id);
    let mut logs: Vec<_> = fs::read_dir(directory).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|name| name.starts_with("library-"))
                .collect()
        },
    );
    logs.sort();
    logs
}

/// A relay home with a paired hub.
pub fn linked(names: &[&str]) -> (Package, RelayHome) {
    let hub = Package::new();
    let mut relay = RelayHome::start();
    pair(&hub, &mut relay);
    rename(&hub, names);
    (hub, relay)
}

/// Writes `relays.json` of `hub` with its first relay at `address`.
pub fn readdress(hub: &Package, address: &str) {
    let mut file = links_file(hub, "relays.json").unwrap();
    file["relays"][0]["address"] = Value::from(address);
    fs::write(links(hub).join("relays.json"), file.to_string()).unwrap();
}

/// The packaged monitor of `package` in a terminal of its own, without
/// its key introduction.
pub fn local_monitor(package: &Package) -> Terminal {
    let home = package.isolation.climon2_home();
    let suppressed = "version = 1\nfirst_run_hint_shown = true\nchrome = false\n";
    fs::write(home.join("monitor-preferences.toml"), suppressed).unwrap();
    fs::write(
        home.join("config.toml"),
        "tui = { show_key_hints = false, show_tips = false }\n",
    )
    .unwrap();
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, 28, 110).unwrap()
}
