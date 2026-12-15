//! The annotations editor (#861;
//! docs/for-humans/behaviour/monitor/annotations.md) through the packaged
//! product, against real daemons: prefix+r, prefix+c and prefix+n open the
//! status drawer grown downward on their field; a field is saved when the
//! focus leaves it and when the editor closes, and another monitor sees it
//! at once; a change from another monitor to the focused field keeps the
//! draft and says so; and a host too small refuses, or closes, the editor
//! with a `Host too small` toast. Nothing here needs a test hook, so every
//! test also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{AnsiColor, Color, Mouse, MouseButton, Terminal, give_up};
use std::{fs, process::Stdio};
use support::{Package, scripted_to};

const ROWS: u16 = 30;
/// Escape, then a focus-in report, so the monitor need not wait for a byte
/// after it to tell it from the start of a key.
const ESCAPE: &str = "\x1b\x1b[I";
const COLS: u16 = 120;

/// Saves Don't show again and gives a loaded host patient deadlines.
fn configure(package: &Package) {
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        "version = 1\nfirst_run_hint_shown = true\n",
    )
    .unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `title`, held at Running, that appends every
/// byte it receives to `$HOME/<title>.got` and its sizes to
/// `$HOME/<title>.sizes`. It ends once `$HOME/finish` exists.
fn session(package: &Package, title: &str) {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & p=; \
         until [ -e \"$HOME/finish\" ] || [ \"$SECONDS\" -ge 300 ]; do \
         s=$(stty size </dev/tty); if [ \"$s\" != \"$p\" ]; then \
         echo \"$s\" >> \"$HOME/{title}.sizes\"; p=$s; fi; sleep 0.05; done"
    );
    let args = ["exec", "--detached", "/bin/bash", "-c", &script];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// `c2 monitor` on its own host, `rows` by [`COLS`].
fn monitor(package: &Package, rows: u16) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, rows, COLS).unwrap()
}

/// What `title` has received.
fn got(package: &Package, title: &str) -> Vec<u8> {
    let path = package.isolation.home().join(format!("{title}.got"));
    fs::read(path).unwrap_or_default()
}

/// The sizes `title` has taken, oldest first.
fn sizes(package: &Package, title: &str) -> Vec<String> {
    let path = package.isolation.home().join(format!("{title}.sizes"));
    let sizes = fs::read_to_string(path).unwrap_or_default();
    sizes.lines().map(str::to_owned).collect()
}

/// Waits until the screen satisfies `shown`. Each screen seen on the way
/// is told, for a failure to show.
fn shows(terminal: &Terminal, what: &str, shown: impl Fn(&str) -> bool) {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{screen}");
            last.clone_from(&screen);
        }
        shown(&screen).then_some(())
    });
}

/// Row `row` of `screen`.
fn row(screen: &str, row: usize) -> &str {
    screen.lines().nth(row).unwrap_or_default()
}

/// Whether the status drawer's label is `label`.
fn labelled(screen: &str, label: &str) -> bool {
    screen.starts_with(&format!("╭─ {label} "))
}

/// Waits for a monitor showing `title`, selected.
fn started(terminal: &Terminal, title: &str) {
    shows(terminal, &format!("{title} selected"), |screen| {
        labelled(screen, title)
    });
}

/// A left click on the cell at 0-based `row` and `column`.
fn click(terminal: &mut Terminal, row: usize, column: usize) {
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), row, column).unwrap();
    terminal.mouse(Mouse::Release(left), row, column).unwrap();
}

/// Exits the monitor with prefix+x.
fn exited(mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(support::TIMEOUT).unwrap(), 0);
}

/// Ends the sessions and checks the package is left clean.
fn finished(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    give_up::wait_for("the sessions to end", || {
        let entries = fs::read_dir(&sessions).ok()?;
        let live = entries
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "pty"));
        (!live).then_some(())
    });
    package.assert_clean();
}

/// ANN-01, ANN-02, ANN-03, ANN-04 and ANN-05 (Monitor, #861): prefix+r
/// opens the status drawer grown downward, titled ` annotations: <label> `
/// with the status row still at the top and no palette hint, the session
/// covered and never resized and nothing typed reaching it; the name typed
/// and Tab save only the name, which the label then shows as
/// `name • title`; Enter in the picker after moving right saves the colour,
/// which the border then takes; a note typed over two lines is saved by
/// Escape, which closes the editor and brings the hint back. A second
/// monitor started afterwards shows them all, as stored by the daemon.
#[test]
fn ann_01_each_field_is_saved_and_shown() {
    let package = Package::new();
    configure(&package);
    session(&package, "editee");
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "editee");
    shows(&terminal, "the hint", |screen| {
        row(screen, 0).contains("commands")
    });
    // The session records its size on its own clock: the count is taken
    // once it has recorded the monitor's.
    let size = format!("{} {COLS}", ROWS - 3);
    give_up::wait_for("the session sized by the monitor", || {
        (sizes(&package, "editee").last() == Some(&size)).then_some(())
    });
    let before = sizes(&package, "editee").len();
    terminal.send("\x1dr").unwrap();
    shows(&terminal, "the editor on the name", |screen| {
        labelled(screen, "annotations: editee")
            && !row(screen, 0).contains("commands")
            && row(screen, 1).contains("Running")
            && row(screen, 2).starts_with("│ Name")
            && row(screen, 3).starts_with("│ Colour [∅]")
            && row(screen, 3).contains("none")
            && row(screen, 4).starts_with("│ ───")
    });
    terminal.send("api").unwrap();
    shows(&terminal, "the name typed", |screen| {
        row(screen, 2).starts_with("│ Name   api")
    });
    terminal.send("\t").unwrap();
    shows(&terminal, "the name saved", |screen| {
        labelled(screen, "annotations: api • editee")
    });
    terminal.send("\x1b[C\x1b[C\x1b[D\x1b[C").unwrap();
    shows(&terminal, "green chosen", |screen| {
        row(screen, 3).contains("[▌]") && row(screen, 3).contains("green")
    });
    let border = terminal.cells(0)[0].foreground;
    assert_eq!(
        border,
        Color::Ansi(AnsiColor::Green),
        "the border previews green"
    );
    terminal.send("\r").unwrap();
    terminal.send("first\rsecond").unwrap();
    shows(&terminal, "two note lines", |screen| {
        row(screen, 5).starts_with("│ first") && row(screen, 6).starts_with("│ second")
    });
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "the editor closed", |screen| {
        labelled(screen, "api • editee")
            && row(screen, 0).contains("commands")
            && !screen.contains("Colour")
    });
    assert!(
        got(&package, "editee").is_empty(),
        "nothing typed reached the session"
    );
    let mut other = monitor(&package, ROWS);
    started(&other, "api • editee");
    assert_eq!(other.cells(0)[0].foreground, Color::Ansi(AnsiColor::Green));
    other.send("\x1dn").unwrap();
    shows(&other, "the note stored", |screen| {
        labelled(screen, "annotations: api • editee")
            && row(screen, 5).starts_with("│ first")
            && row(screen, 6).starts_with("│ second")
    });
    other.send(ESCAPE).unwrap();
    shows(&other, "the second editor closed", |screen| {
        labelled(screen, "api • editee")
    });
    // Long after the editor opened and closed, the session has had time
    // to record any resize: there was none.
    assert_eq!(sizes(&package, "editee").len(), before, "never resized");
    exited(other);
    exited(terminal);
    finished(&package);
}

/// ANN-07 (Monitor, #861): while one monitor edits the name, another
/// renames the session: the first keeps its draft and says `Changed on
/// another monitor`; Ctrl+R then restores the new name; a colour changed
/// elsewhere meanwhile shows in place without a message.
#[test]
fn ann_07_a_change_elsewhere_keeps_the_draft() {
    let package = Package::new();
    configure(&package);
    session(&package, "shared");
    let mut first = monitor(&package, ROWS);
    started(&first, "shared");
    let mut second = monitor(&package, ROWS);
    started(&second, "shared");
    first.send("\x1dr").unwrap();
    first.send("mine").unwrap();
    shows(&first, "the draft", |screen| {
        row(screen, 2).starts_with("│ Name   mine")
    });
    second.send("\x1dr").unwrap();
    second.send(format!("theirs{ESCAPE}")).unwrap();
    shows(&second, "renamed", |screen| {
        labelled(screen, "theirs • shared")
    });
    shows(&first, "the conflict", |screen| {
        row(screen, 2).starts_with("│ Name   mine") && screen.contains("Changed on another monitor")
    });
    second.send(format!("\x1dc\x1b[C{ESCAPE}")).unwrap();
    shows(&first, "red in place", |screen| {
        row(screen, 3).contains("red")
    });
    first.send("\x12").unwrap();
    shows(&first, "the new name restored", |screen| {
        row(screen, 2).starts_with("│ Name   theirs")
            && !screen.contains("Changed on another monitor")
    });
    first.send(ESCAPE).unwrap();
    shows(&first, "closed", |screen| {
        labelled(screen, "theirs • shared")
    });
    exited(second);
    exited(first);
    finished(&package);
}

/// ANN-01 and ANN-09 (Monitor, #861): on a 4-row host prefix+r does
/// nothing; on a 5-row host it opens below the status bar; shrinking the
/// host to 4 rows with a draft closes the editor as Escape does, saving
/// the draft, and a `Host too small` toast says why.
#[test]
fn ann_09_a_host_too_small_closes_the_editor() {
    let package = Package::new();
    configure(&package);
    session(&package, "tiny");
    let mut terminal = monitor(&package, 4);
    // Keys reach the session only once the monitor controls it.
    shows(&terminal, "the bar, controlling", |screen| {
        row(screen, 0).contains("tiny") && row(screen, 0).contains("Controlling")
    });
    // A resize is a signal, outside the stream of keys: a monitor that
    // finds both waiting takes the resize first, and one woken by the keys
    // reads them first. So each step waits for the monitor to have acted
    // on the one before (#1102). The monitor takes keys in order: the dot
    // reaching the session shows that both prefix+r went to a 4-row
    // monitor, which passed neither on.
    terminal.send("\x1dr\x1dr.").unwrap();
    give_up::wait_for("the keys taken at 4 rows", || {
        (!got(&package, "tiny").is_empty()).then_some(())
    });
    assert_eq!(got(&package, "tiny"), b".");
    terminal.resize(5, COLS).unwrap();
    // The monitor resizes the session once it has taken the resize.
    let size = format!("4 {COLS}");
    give_up::wait_for("the session sized for 5 rows", || {
        (sizes(&package, "tiny").last() == Some(&size)).then_some(())
    });
    shows(&terminal, "the bar on 5 rows", |screen| {
        row(screen, 0).contains("tiny") && !screen.contains("Name ")
    });
    terminal.send("\x1dr").unwrap();
    shows(&terminal, "the editor below the bar", |screen| {
        row(screen, 1).starts_with(" Name")
    });
    terminal.send("kept").unwrap();
    shows(&terminal, "the draft", |screen| {
        row(screen, 1).contains("kept")
    });
    terminal.resize(4, COLS).unwrap();
    shows(&terminal, "closed and saved, saying why", |screen| {
        row(screen, 0).contains("kept • tiny") && screen.contains("Host too small")
    });
    exited(terminal);
    finished(&package);
}

/// ANN-01, ANN-03, ANN-04 and ANN-08 (Monitor, #861): a click on the
/// status drawer's label opens the editor on the name; a click on the
/// note saves the name typed and focuses the note; a click on the picker's
/// red swatch focuses the picker and chooses red, which the border
/// previews; a click outside the editor does nothing; prefix+x with the
/// colour unsaved saves it first, as a second monitor then shows.
#[test]
fn ann_04_clicks_focus_and_choose_and_exit_saves_first() {
    let package = Package::new();
    configure(&package);
    session(&package, "clicked");
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "clicked");
    click(&mut terminal, 0, 4);
    shows(&terminal, "the editor on the name", |screen| {
        labelled(screen, "annotations: clicked") && row(screen, 2).starts_with("│ Name")
    });
    terminal.send("web").unwrap();
    click(&mut terminal, 6, 10);
    shows(&terminal, "the name saved", |screen| {
        labelled(screen, "annotations: web • clicked")
    });
    // The picker's swatches start 7 cells into the fields, 3 cells each,
    // the colour a cell in: red is the second.
    click(&mut terminal, 3, 2 + 7 + 3 + 1);
    shows(&terminal, "red chosen", |screen| {
        row(screen, 3).contains("red")
    });
    assert_eq!(terminal.cells(0)[0].foreground, Color::Ansi(AnsiColor::Red));
    click(&mut terminal, 20, 10);
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(support::TIMEOUT).unwrap(), 0);
    let other = monitor(&package, ROWS);
    started(&other, "web • clicked");
    shows(&other, "the red border", |_| {
        (other.cells(0)[0].foreground == Color::Ansi(AnsiColor::Red))
            .then_some(())
            .is_some()
    });
    exited(other);
    finished(&package);
}

/// ANN-08 (Monitor, #861): the editor opens on a session that has ended,
/// read-only, saying `The session has ended`; typing changes nothing and
/// Escape closes it. The session ends only once the monitor has selected
/// it: initial selection never takes a final row, and a monitor that
/// connects after the session ended never learns its outcome (#1082).
#[test]
fn ann_08_an_ended_session_is_read_only() {
    let package = Package::new();
    configure(&package);
    let script = "printf '\\033]2;ended\\007'; \
                  until [ -e \"$HOME/finish\" ] || [ \"$SECONDS\" -ge 300 ]; do sleep 0.05; done";
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let output = scripted_to(&package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "ended");
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    shows(&terminal, "the session ended", |screen| {
        labelled(screen, "ended") && row(screen, 1).contains("Succeeded")
    });
    terminal.send("\x1dr").unwrap();
    shows(&terminal, "read-only", |screen| {
        labelled(screen, "annotations: ended") && screen.contains("The session has ended")
    });
    terminal.send("typed").unwrap();
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "closed unchanged", |screen| {
        labelled(screen, "ended") && !screen.contains("Name")
    });
    exited(terminal);
    package.assert_clean();
}

/// CHR-12 (Monitor, #911): with a one-second slide, on a host that answers
/// the colour queries, prefix+r slides the editor down over the session
/// and the name typed while it slides goes to its name field; Escape,
/// pressed while it may still slide, saves the name and slides the editor
/// back up. The session is never resized and gets none of the keys. The
/// frames in between, and the covered cells' fade, are proven by the
/// monitor's pure tests.
#[test]
fn chr_12_the_editor_slides_over_the_session_and_keys_act_on_its_end_state() {
    let package = Package::new();
    configure(&package);
    let path = package.isolation.climon2_home().join("config.toml");
    let config = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        format!("{config}[tui.animation_ms]\ndrawer_slide = 1000\n"),
    )
    .unwrap();
    session(&package, "editee");
    let mut command = package.command("c2");
    command.arg("monitor");
    let options = climon2_test_term::Options {
        colours: &[(256, [200, 200, 200]), (257, [0, 0, 0])],
        ..climon2_test_term::Options::default()
    };
    let mut terminal = Terminal::spawn_with(command, ROWS, COLS, options).unwrap();
    started(&terminal, "editee");
    let size = format!("{} {COLS}", ROWS - 3);
    give_up::wait_for("the session sized by the monitor", || {
        (sizes(&package, "editee").last() == Some(&size)).then_some(())
    });
    let before = sizes(&package, "editee").len();
    terminal.send("\x1drapi").unwrap();
    shows(&terminal, "the editor open on the name typed", |screen| {
        labelled(screen, "annotations: editee") && row(screen, 2).starts_with("│ Name   api")
    });
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "the editor closed", |screen| {
        labelled(screen, "api • editee") && !screen.contains("Colour")
    });
    assert_eq!(sizes(&package, "editee").len(), before, "never resized");
    assert!(got(&package, "editee").is_empty(), "nothing reached it");
    exited(terminal);
    finished(&package);
}
