//! What the collapsed sessions drawer's suites share (#1478, #2012): the
//! host and the drawer's sizes, the sessions they start and the waits on
//! what the packaged monitor shows of them.
use super::{NO_TIPS, Package, scripted_to, sizes};
use climon2_test_term::{
    Mouse, MouseButton, Options, Terminal, give_up,
    look::{self, Block},
};
use std::{fs, process::Stdio};

pub const ROWS: u16 = 30;
pub const COLS: u16 = 120;
/// The session's columns inside the session frame and its padding, with no
/// drawer beside it.
pub const FULL: u16 = COLS - 4;
/// The small drawer's default width, where 15% of the host is under the 30
/// cells it takes at least, and the collapsed one's.
pub const SMALL: u16 = 30;
pub const COLLAPSED: u16 = 5;
/// Where `≪` and `≫` are on the band.
pub const COLLAPSE: (usize, usize) = (0, SMALL as usize - 2);
pub const RESTORE: (usize, usize) = (0, 2);
/// Escape, then a focus report that nothing takes: a lone Escape waits for
/// the byte after it.
pub const ESCAPE: &str = "\x1b\x1b[I";

/// Preferences that open the small drawer collapsed.
pub const COLLAPSED_SMALL: &str = "sessions_drawer = \"small\"\nsessions_drawer_collapsed = true\n";

/// Saves Don't show again and `more` preferences, and gives a loaded host
/// patient deadlines.
pub fn configure(package: &Package, more: &str) {
    let home = package.isolation.climon2_home();
    let saved = format!("version = 1\nfirst_run_hint_shown = true\n{more}");
    fs::write(home.join("monitor-preferences.toml"), saved).unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{NO_TIPS}[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// Preferences that open the small drawer, and `more`, with its setting
/// `small`.
pub fn configure_small(package: &Package, more: &str, small: &str) {
    configure(package, &format!("sessions_drawer = \"small\"\n{more}"));
    let path = package.isolation.climon2_home().join("config.toml");
    let config = fs::read_to_string(&path).unwrap();
    let widths = format!("[tui.chrome_dimensions.session_drawer]\nsmall = {{ {small} }}\n");
    fs::write(&path, config + &widths).unwrap();
}

/// A kept session titled `title`, started with `options`, that reports
/// `state`; shows `size` and its terminal's rows and columns each time they
/// change, keeping no size it showed before ([`super::recorder`]), and
/// appends them to `$HOME/<title>.sizes`; appends every byte it receives to
/// `$HOME/<title>.got`; and ends with the code `$HOME/<title>.exit` holds,
/// or 0 once `$HOME/finish` exists.
pub fn session(package: &Package, title: &str, state: &str, options: &[&str]) {
    let record = format!("echo \"$s\" >> \"$HOME/{title}.sizes\"");
    let ends = format!(
        "if [ -s \"$HOME/{title}.exit\" ]; then exit \"$(cat \"$HOME/{title}.exit\")\"; fi"
    );
    let recorder = super::recorder::sizes_loop("size", &record, &ends);
    let script = format!(
        "printf '\\033]7501;state={state}\\033\\\\\\033]2;{title}\\007'; stty raw -echo; \
         cat </dev/tty >\"$HOME/{title}.got\" & {recorder}"
    );
    let command = ["--detached", "/bin/bash", "-c", &script];
    let args = [&["exec"], options, &command].concat();
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Has the session titled `title` exit with `code`.
pub fn end(package: &Package, title: &str, code: &str) {
    let path = package.isolation.home().join(format!("{title}.exit"));
    fs::write(path, code).unwrap();
}

/// `c2 monitor` on a host `rows` tall that takes 24-bit colour and answers
/// for `colours`, with `environment` added.
pub fn monitor(
    package: &Package,
    rows: u16,
    colours: &'static [(usize, [u8; 3])],
    environment: &[(&str, &str)],
) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    command.env("COLORTERM", "truecolor");
    for (name, value) in environment {
        command.env(name, value);
    }
    let options = Options {
        colours,
        ..Options::default()
    };
    Terminal::spawn_with(command, rows, COLS, options).unwrap()
}

/// Waits until `shown`; a failure shows each screen on the way.
pub fn until(terminal: &Terminal, what: &str, shown: impl Fn() -> bool) {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{screen}");
            last = screen;
        }
        shown().then_some(())
    });
}

pub fn blocks(terminal: &Terminal) -> Vec<Block> {
    look::blocks(&terminal.screen()).unwrap_or_default()
}

pub fn letters(terminal: &Terminal) -> String {
    blocks(terminal).iter().map(|block| block.letter).collect()
}

/// Whether the band's label is `title`.
pub fn labelled(terminal: &Terminal, title: &str) -> bool {
    look::names(&terminal.screen(), title)
}

/// Waits until the selected session `title` has `cols` columns, shows them
/// and is controlled, so that it takes input. The session keeps no size it
/// showed before ([`session`]), so the size on the host is the one it has
/// just said, not a line of its history (#2012).
pub fn sized(package: &Package, terminal: &Terminal, title: &str, cols: u16) {
    until(terminal, &format!("{title} at {cols} columns"), || {
        let screen = terminal.screen();
        let last = sizes(package, title).pop().unwrap_or_default();
        let shown = screen.contains(&format!("size {last}"));
        let controlled = look::header(&screen).contains("Controlling");
        last.ends_with(&format!(" {cols}")) && shown && controlled && labelled(terminal, title)
    });
}

/// Whether the cue says the keys go to the drawer.
pub fn focused(terminal: &Terminal) -> bool {
    terminal.screen().contains("Keys go to the sessions drawer")
}

pub fn click(terminal: &mut Terminal, (row, column): (usize, usize)) {
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), row, column).unwrap();
    terminal.mouse(Mouse::Release(left), row, column).unwrap();
}

/// What `title` has received.
pub fn got(package: &Package, title: &str) -> Vec<u8> {
    let path = package.isolation.home().join(format!("{title}.got"));
    fs::read(path).unwrap_or_default()
}

/// Types `key` until the session `title` has it: a restoration may refuse
/// it first.
pub fn reaches(package: &Package, terminal: &mut Terminal, title: &str, key: u8) {
    give_up::wait_for(&format!("a key typed to {title}"), || {
        let arrived = got(package, title).contains(&key);
        arrived.then_some(()).or_else(|| {
            terminal.send([key]).unwrap();
            None
        })
    });
}

/// The preferences file's lines.
pub fn preferences(package: &Package) -> Vec<String> {
    let home = package.isolation.climon2_home();
    let saved = fs::read_to_string(home.join("monitor-preferences.toml")).unwrap();
    saved.lines().map(str::to_owned).collect()
}

pub fn collapse_saved(package: &Package, collapsed: bool) -> bool {
    let line = format!("sessions_drawer_collapsed = {collapsed}");
    preferences(package).contains(&line)
}

/// The columns `title` had after its first `start` sizes, in order.
pub fn widths(package: &Package, title: &str, start: usize) -> Vec<String> {
    let sizes = sizes(package, title);
    let width = |size: &String| size.rsplit(' ').next().unwrap().to_owned();
    sizes[start..].iter().map(width).collect()
}

/// Exits the monitor with prefix+x.
pub fn exited(mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Ends the sessions and checks the package is left clean.
pub fn finished(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    give_up::wait_for("the sessions to end", || {
        let mut entries = fs::read_dir(&sessions).ok()?.flatten();
        let live = entries.any(|entry| entry.path().extension().is_some_and(|ext| ext == "pty"));
        (!live).then_some(())
    });
    package.assert_clean();
}

/// The label in the band of a screen that holds only whole frames; none
/// while one is half read, when the drawer may still show the frame before.
fn named(terminal: &Terminal) -> Option<String> {
    let before = terminal.received_total();
    let tail = terminal.received_tail(1 << 17);
    let last = |bytes: &[u8]| tail.windows(bytes.len()).rposition(|part| part == bytes);
    // What hides the cursor begins a frame; what ends its cells ends it.
    let whole = last(b"\x1b[?25l") < last(b"\x1b[0m");
    let screen = terminal.screen();
    let label = look::header(&screen).split("  ").next();
    let name = label.unwrap_or_default().to_owned();
    (whole && terminal.received_total() == before).then_some(name)
}

/// Presses `key`, which selects the next or the previous session, until
/// `reached`, one press at a time: each only once a whole frame names
/// another session than before the last. The sessions have different names,
/// and one is selected already. The keys go round at the ends of the list
/// (#2212), so a press more than needed would pass the row wanted.
pub fn step_until(terminal: &mut Terminal, key: &str, reached: impl Fn(&Terminal) -> bool) {
    while !reached(terminal) {
        let before = give_up::wait_for("a whole frame", || named(terminal));
        terminal.send(key).unwrap();
        until(terminal, "another session selected", || {
            named(terminal).is_some_and(|name| name != before)
        });
    }
}
