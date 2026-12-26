//! What the text selection and Snapshot mode suites share (#1505, #1508):
//! a session that prints what a test gives it, `c2 monitor` showing it on a
//! host that records the clipboard stores it is asked for, and the mouse.
use super::{NO_TIPS, Package, scripted_to};
use climon2_test_term::{Color, Mouse, MouseButton, MouseModifiers, Options, Terminal, give_up};
use std::{fs, process::Stdio};

pub const ROWS: u16 = 30;
pub const COLS: u16 = 120;
pub const SENT: &str = "Sent to your terminal's clipboard";
pub const TOO_LARGE: &str = "Selection too large to copy (over 64 KiB)";

/// A host that answers its default colours: gray on black.
pub const ANSWERS: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [0, 0, 0])];
/// On that host, black moved 22% toward the gray: the highlight's fill.
pub const FILL: Color = Color::Rgb(44, 44, 44);

/// Saves the preferences `more`, patient deadlines and the settings
/// `limits`.
pub fn configure_with(package: &Package, more: &str, limits: &str) {
    let home = package.isolation.climon2_home();
    let preferences = format!("version = 1\nfirst_run_hint_shown = true\n{more}");
    fs::write(home.join("monitor-preferences.toml"), preferences).unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{NO_TIPS}{limits}[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `Text` that prints whatever `$HOME/print` holds,
/// then removes it, until `$HOME/finish` exists. It reads nothing, so its
/// terminal echoes whatever is sent to it, an Escape as `^[`. Before each
/// print it appends its terminal's `stty size`, when that is new, to
/// `$HOME/Text.sizes`, which `support::sized` waits on: what it prints
/// once a size is there, it prints at that size (#2035).
pub fn session(package: &Package) {
    let script = "printf '\\033]7501;state=working\\033\\\\\\033]2;Text\\007'; \
         p=; until [ -e \"$HOME/finish\" ]; do s=$(stty size </dev/tty); \
         if [ \"$s\" != \"$p\" ]; then echo \"$s\" >> \"$HOME/Text.sizes\"; p=$s; fi; \
         if [ -e \"$HOME/print\" ]; then cat \"$HOME/print\"; rm \"$HOME/print\"; fi; \
         sleep 0.05; done";
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Has the session print `bytes`, once it has printed what it was given
/// before, and waits until the host shows `marker`.
pub fn print(package: &Package, terminal: &mut Terminal, bytes: &[u8], marker: &str) {
    let home = package.isolation.home();
    let pending = home.join("print");
    give_up::wait_for("the session to print", || (!pending.exists()).then_some(()));
    let staged = home.join("print.new");
    fs::write(&staged, bytes).unwrap();
    fs::rename(staged, pending).unwrap();
    shows(terminal, marker);
}

/// Waits until the host's screen is as `wanted` says; each screen it shows
/// meanwhile is printed, for a failure to be read from.
pub fn until(terminal: &Terminal, what: &str, wanted: impl Fn(&str) -> bool) {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("waiting for {what}:\n{screen}");
            last = screen;
        }
        wanted(&last).then_some(())
    });
}

/// Waits until the host shows `text`.
pub fn shows(terminal: &mut Terminal, text: &str) {
    until(terminal, text, |screen| screen.contains(text));
}

/// `c2 monitor` on a host that answers its colours or not, once it shows
/// the session, selected and controlled.
pub fn monitor(package: &Package, answers: bool) -> Terminal {
    monitor_hooked(package, answers, &[])
}

/// [`monitor`] with the test hooks `hooks`.
pub fn monitor_hooked(package: &Package, answers: bool, hooks: &[(&str, &str)]) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    for (name, value) in hooks {
        command.env(name, value);
    }
    command.env("COLORTERM", "truecolor");
    let options = Options {
        colours: [&[][..], ANSWERS][usize::from(answers)],
        ..Options::default()
    };
    let terminal = Terminal::spawn_with(command, ROWS, COLS, options).unwrap();
    session(package);
    until(
        &terminal,
        "the session, selected and controlled",
        |screen| {
            let top = screen.lines().next().unwrap_or_default();
            top.contains("Text") && top.contains("Controlling")
        },
    );
    terminal
}

/// The clipboard stores the host was asked for, in order.
pub fn stores(terminal: &Terminal) -> Vec<String> {
    let requests = terminal.host_requests();
    let stores = requests
        .into_iter()
        .filter(|request| request.starts_with("ClipboardStore"));
    stores.collect()
}

/// Waits until the host has been asked for exactly `expected` stores.
pub fn stores_are(terminal: &Terminal, expected: &[&str]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|text| format!("ClipboardStore(Clipboard, {text})"))
        .collect();
    give_up::wait_for("the expected clipboard stores", || {
        (stores(terminal) == expected).then_some(())
    });
}

/// Presses the left button at host cell `from`, row first, with
/// `modifiers` held, drags to `to` and releases.
pub fn drag(
    terminal: &mut Terminal,
    modifiers: MouseModifiers,
    (from, to): ((usize, usize), (usize, usize)),
) {
    let left = MouseButton::Left;
    for (action, (row, column)) in [
        (Mouse::Press(left), from),
        (Mouse::Drag(left), to),
        (Mouse::Release(left), to),
    ] {
        terminal.mouse_with(action, modifiers, row, column).unwrap();
    }
}

/// Clicks the right button at host cell (`row`, `column`).
pub fn right_click(terminal: &mut Terminal, row: usize, column: usize) {
    let right = MouseButton::Right;
    terminal.mouse(Mouse::Press(right), row, column).unwrap();
    terminal.mouse(Mouse::Release(right), row, column).unwrap();
}

/// Hides every drawer with `Ctrl+O` and waits until the session has the
/// whole host. The monitor lays the host out anew before the session has
/// its new size, and a drag begun between the two selects nothing that
/// lasts (#2184). So the session prints `mark` on its last row only once it
/// has that size: when the host shows it, no resize is still to come.
pub fn hide_drawers(package: &Package, terminal: &mut Terminal, mark: &str) {
    terminal.send("\x0f").unwrap();
    super::sized(package, "Text", ROWS, COLS);
    let bottom = format!("\x1b[{ROWS};1H{mark}");
    print(package, terminal, bottom.as_bytes(), mark);
    let last = usize::from(ROWS) - 1;
    give_up::wait_for("the session to fill the host", || {
        let band = terminal.row(0).contains("Controlling");
        (!band && terminal.row(last).starts_with(mark)).then_some(())
    });
}

/// Ends the session and waits until its metadata is gone.
pub fn finish(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    let left = || {
        fs::read_dir(&sessions).map_or(0, |entries| {
            entries
                .filter(|entry| {
                    let path = entry.as_ref().unwrap().path();
                    path.extension().is_some_and(|extension| extension == "pty")
                })
                .count()
        })
    };
    give_up::wait_for("the session to end", || (left() == 0).then_some(()));
}
