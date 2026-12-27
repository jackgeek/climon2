//! The small sessions drawer (#857;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md) through the
//! packaged product: `Ctrl+S` opens it beside the session, focuses it and
//! closes it, the session resized once per change and glanced at while the
//! drawer has the focus; its width changes with `+`, `-` and a drag of its
//! border; a click or Enter switches sessions, as `Alt+Up` and `Alt+Down`
//! do; and its state and width survive a restart. Nothing here needs a
//! test hook, so every test also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Color, Mouse, MouseButton, Options, Terminal, give_up,
    look::{self, SmallRow},
};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use std::{
    fs,
    process::{Command, Stdio},
    sync::atomic::{AtomicU8, Ordering},
};
use support::{NO_TIPS, Package, scripted_to, sizes};

const ROWS: u16 = 30;
const COLS: u16 = 120;
/// The session's rows below the band, inside the session frame and its
/// padding.
const SESSION_ROWS: u16 = ROWS - 5;
/// The session's columns inside the session frame and its padding, with
/// no drawer beside it.
const FULL: u16 = COLS - 4;
/// The drawer's default width: 15% of the host is under the 30 cells it
/// takes at least.
const SMALL: u16 = 30;
/// The collapsed drawer's columns.
const COLLAPSED: u16 = 5;

/// Saves Don't show again and `more` preferences, and gives a loaded host
/// patient deadlines.
fn configure(package: &Package, more: &str) {
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        format!("version = 1\nfirst_run_hint_shown = true\n{more}"),
    )
    .unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{NO_TIPS}[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `title`, held at Running, that reports focus and
/// SGR clicks, shows `size` and its terminal's rows and columns each time
/// they change and appends them to `$HOME/<title>.sizes`, and appends
/// every byte it receives to `$HOME/<title>.got`. It reports `blocked` once
/// `$HOME/<title>.asks` exists, and ends once `$HOME/finish` does. Returns
/// once it has recorded its first size.
fn session(package: &Package, title: &str) {
    session_with(package, title, &[]);
}

/// Like [`session`], started with `options` of `c2 exec`.
fn session_with(package: &Package, title: &str, options: &[&str]) {
    let record = format!("echo \"$s\" >> \"$HOME/{title}.sizes\"");
    let asks = format!(
        "if [ -e \"$HOME/{title}.asks\" ]; then rm \"$HOME/{title}.asks\"; \
         printf '\\033]7501;state=blocked\\033\\\\'; fi"
    );
    let recorder = support::recorder::sizes_loop("size", &record, &asks);
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         printf '\\033[?1004h\\033[?1000h\\033[?1006h'; stty raw -echo; \
         cat </dev/tty >\"$HOME/{title}.got\" & {recorder}"
    );
    let command = ["--detached", "/bin/bash", "-c", &script];
    let args = [&["exec"], options, &command].concat();
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    // Its first size recorded: a test that counts its resizes leaves the
    // session's own size out, so no monitor started after this may size
    // the session before it.
    give_up::wait_for(&format!("{title}'s first size"), || {
        (!sizes(package, title).is_empty()).then_some(())
    });
}

/// `c2 monitor` on its own host, [`ROWS`] by [`COLS`].
fn monitor(package: &Package) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, ROWS, COLS).unwrap()
}

/// Waits until `title` was last sized [`SESSION_ROWS`] by `cols`, and the
/// monitor shows it.
fn sized(package: &Package, terminal: &Terminal, title: &str, cols: u16) {
    let size = format!("{SESSION_ROWS} {cols}");
    give_up::wait_for(&format!("{title} to be {size}"), || {
        let last = sizes(package, title).last() == Some(&size);
        (last && terminal.screen().contains(&format!("size {size}"))).then_some(())
    });
}

/// What `title` has received.
fn got(package: &Package, title: &str) -> Vec<u8> {
    let path = package.isolation.home().join(format!("{title}.got"));
    fs::read(path).unwrap_or_default()
}

/// Waits until what `title` received satisfies `done`. Each change of it
/// seen on the way is told, for a failure to show (#1261).
fn receives(package: &Package, title: &str, what: &str, done: impl Fn(&[u8]) -> bool) {
    let mut last = Vec::new();
    give_up::wait_for(what, || {
        let got = got(package, title);
        if got != last {
            eprintln!("{title} received {}", got.escape_ascii());
            last.clone_from(&got);
        }
        done(&got).then_some(())
    });
}

/// Waits until the screen satisfies `shown`, and gives that screen
/// (#1170). Each screen seen on the way is told, for a failure to show.
fn shows(terminal: &Terminal, what: &str, shown: impl Fn(&str) -> bool) -> String {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{screen}");
            last.clone_from(&screen);
        }
        shown(&screen).then_some(screen)
    })
}

/// Whether the drawer shows: its heading on the band, and its rule under
/// it beside the session frame's top edge.
fn drawer(screen: &str) -> bool {
    look::small_drawer(screen) == Some(SMALL.into())
}

/// Whether the band's label, after any drawer's heading, is `title`.
fn labelled(screen: &str, title: &str) -> bool {
    look::header(screen).split_whitespace().next() == Some(title)
}

/// Whether the session `title`, beside the open small drawer, is selected
/// and takes input: the band says `Controlling`, and its application has
/// redrawn at the narrowed size.
fn ready(screen: &str, title: &str) -> bool {
    let narrowed = format!("size {SESSION_ROWS} {}", FULL - SMALL);
    let shows = |row: usize, text: &str| {
        let line = screen.lines().nth(row);
        line.is_some_and(|line| line.contains(text))
    };
    labelled(screen, title) && shows(0, "Controlling") && shows(3, &narrowed)
}

/// The small drawer's rows on `screen`.
fn small(screen: &str) -> Vec<SmallRow> {
    look::small_rows(screen, SMALL.into())
}

fn preferences(package: &Package) -> String {
    let home = package.isolation.climon2_home();
    fs::read_to_string(home.join("monitor-preferences.toml")).unwrap()
}

/// Exits the monitor with prefix+x.
fn exited(mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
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

/// DRW-01, DRW-03 and DRW-05 (Monitor, #857): `Ctrl+S` opens the drawer
/// beside the session, which is resized once to the host less 30, and
/// focuses it: the session's program gets a focus-out and nothing typed or
/// pasted. Escape gives the focus back with a focus-in, and typing reaches
/// the session again; `Ctrl+S` focuses the open drawer, then collapses it,
/// the session resized once and given the focus, and once more widens it. The open drawer is saved, and a restart
/// starts with it open, the session at its narrowed width from the start
/// and the focus in it.
#[test]
fn drw_01_ctrl_s_opens_focuses_and_collapses_the_drawer_and_a_restart_keeps_it() {
    let package = Package::new();
    configure(&package, "");
    session(&package, "Alpha");
    let mut terminal = monitor(&package);
    sized(&package, &terminal, "Alpha", FULL);
    receives(&package, "Alpha", "the focus-in", |got| {
        got.ends_with(b"\x1b[I")
    });
    terminal.send("\x13").unwrap();
    shows(&terminal, "the drawer", drawer);
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    receives(&package, "Alpha", "the focus-out", |got| {
        got.ends_with(b"\x1b[O")
    });
    terminal.send("ab\x1b[200~pasted\x1b[201~").unwrap();
    // A focus report from the host releases the lone Escape.
    terminal.send("\x1b\x1b[I").unwrap();
    receives(&package, "Alpha", "the focus back", |got| {
        got.ends_with(b"\x1b[O\x1b[I")
    });
    terminal.send("c").unwrap();
    receives(&package, "Alpha", "a typed key", |got| {
        got.ends_with(b"\x1b[O\x1b[Ic")
    });
    terminal.send("\x13\x13").unwrap();
    sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
    shows(&terminal, "the drawer collapsed", |screen| {
        look::blocks(screen).is_some_and(|blocks| blocks.len() == 1)
    });
    // The keys are the session's again, whether or not one read had both.
    terminal.send("e").unwrap();
    receives(
        &package,
        "Alpha",
        "a key beside the collapsed drawer",
        |got| got.ends_with(b"e"),
    );
    assert!(preferences(&package).contains("sessions_drawer = \"small\""));
    // The detached session had its own size before the monitor sized it.
    let resized = sizes(&package, "Alpha")[1..].to_vec();
    let expected =
        [FULL, FULL - SMALL, FULL - COLLAPSED].map(|cols| format!("{SESSION_ROWS} {cols}"));
    assert_eq!(resized, expected, "once per change");
    terminal.send("\x13").unwrap();
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    exited(terminal);
    assert!(preferences(&package).contains("sessions_drawer = \"small\""));

    let before = got(&package, "Alpha").len();
    let mut terminal = monitor(&package);
    shows(&terminal, "the drawer at start-up", drawer);
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    // The focus-in comes once the session is viewed: focus in the session.
    receives(&package, "Alpha", "the focus-in after the restart", |got| {
        got[before..].ends_with(b"\x1b[I")
    });
    terminal.send("d").unwrap();
    receives(&package, "Alpha", "a key typed after the restart", |got| {
        got.ends_with(b"d")
    });
    assert!(
        !got(&package, "Alpha")
            .windows(6)
            .any(|bytes| bytes == b"pasted")
    );
    assert!(!got(&package, "Alpha").contains(&b'a'));
    exited(terminal);
    finished(&package);
}

/// DRW-11 (Monitor, #860): with a two-second slide, keys pressed while
/// the drawer opens act on its end state at once: they go to the drawer,
/// which has the focus, and never reach the session. The session is
/// resized once when the drawer stops, and once, to the whole host, when
/// every drawer is hidden, which gives the session the keys. The frames in between are proven by the monitor's pure
/// tests.
#[test]
fn drw_11_keys_during_a_slide_act_on_its_end_state_resizing_once_per_change() {
    let package = Package::new();
    configure(&package, "");
    let path = package.isolation.climon2_home().join("config.toml");
    let config = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        format!("{config}[tui.animation_ms]\ndrawer_slide = 2000\n"),
    )
    .unwrap();
    session(&package, "Alpha");
    let mut terminal = monitor(&package);
    sized(&package, &terminal, "Alpha", FULL);
    receives(&package, "Alpha", "the focus-in", |got| {
        got.ends_with(b"\x1b[I")
    });
    terminal.send("\x13ab").unwrap();
    receives(&package, "Alpha", "the focus-out", |got| {
        got.ends_with(b"\x1b[O")
    });
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    shows(&terminal, "the drawer", drawer);
    terminal.send("\x0f").unwrap();
    let whole = format!("{ROWS} {COLS}");
    shows(&terminal, "every drawer hidden", |screen| {
        screen.starts_with(&format!("size {whole}"))
    });
    let resized = sizes(&package, "Alpha")[1..].to_vec();
    let [full, small] = [FULL, FULL - SMALL].map(|cols| format!("{SESSION_ROWS} {cols}"));
    let expected = [full, small, whole];
    assert_eq!(resized, expected, "once per change");
    assert!(!got(&package, "Alpha").contains(&b'a'));
    assert!(!got(&package, "Alpha").contains(&b'b'));
    // The hidden drawer has given up the keys (#2259).
    terminal.send("z").unwrap();
    receives(&package, "Alpha", "the key typed once hidden", |got| {
        got.ends_with(b"z")
    });
    exited(terminal);
    finished(&package);
}

/// Escape for a modal, then a focus report that nothing takes: a lone
/// Escape waits for the byte after it.
const ESCAPE: &str = "\x1b\x1b[I";
/// A host that answers the colour queries: a grey foreground on black.
const REPLIES: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [0, 0, 0])];

/// Makes every change of the drawers last seconds: a one-second slide and
/// half-second text fades.
fn slow(package: &Package) {
    let path = package.isolation.climon2_home().join("config.toml");
    let config = fs::read_to_string(&path).unwrap();
    let slow = "drawer_slide = 1000\ndrawer_text_fade_out = 500\ndrawer_text_fade_in = 500\n";
    fs::write(&path, format!("{config}[tui.animation_ms]\n{slow}")).unwrap();
}

/// [`monitor`] on a host that answers the colour queries with `colours`.
fn monitor_with(package: &Package, colours: &'static [(usize, [u8; 3])]) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    let options = Options {
        colours,
        ..Options::default()
    };
    Terminal::spawn_with(command, ROWS, COLS, options).unwrap()
}

/// Whether the large drawer shows, whole, with `search` typed.
fn searched(screen: &str, search: &str) -> bool {
    support::drawer::large(screen).is_some_and(|large| large.search.ends_with(search))
}

/// DRW-11 (Monitor, #911) on a host that answers the colour queries with
/// `colours`: with the drawers' changes lasting seconds, `/` moves the
/// focused small drawer to large and the keys typed as it fades in go to
/// its search; Escape moves it back to small, the focus still in it, and
/// keys typed then reach nothing. Neither move resizes the session, and
/// none of the keys reaches it. The frames in between are proven by the monitor's pure tests.
fn moves_between_small_and_large(colours: &'static [(usize, [u8; 3])]) {
    let package = Package::new();
    configure(&package, "");
    slow(&package);
    session(&package, "Alpha");
    let mut terminal = monitor_with(&package, colours);
    sized(&package, &terminal, "Alpha", FULL);
    terminal.send("\x13").unwrap();
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    shows(&terminal, "the small drawer", drawer);
    let before = sizes(&package, "Alpha").len();
    terminal.send("/zz").unwrap();
    shows(&terminal, "the large drawer searching", |screen| {
        searched(screen, "zz")
    });
    terminal.send(ESCAPE).unwrap();
    terminal.send("q").unwrap();
    shows(&terminal, "the small drawer again", |screen| {
        drawer(screen) && !support::drawer::any(screen)
    });
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    assert_eq!(sizes(&package, "Alpha").len(), before, "never resized");
    let got = got(&package, "Alpha");
    assert!(!got.contains(&b'z') && !got.contains(&b'q'), "{got:?}");
    exited(terminal);
    finished(&package);
}

#[test]
fn drw_11_moving_between_small_and_large_never_resizes_with_colour_replies() {
    moves_between_small_and_large(REPLIES);
}

#[test]
fn drw_11_moving_between_small_and_large_never_resizes_without_colour_replies() {
    moves_between_small_and_large(&[]);
}

/// CHR-12 and DRW-11 (Monitor, #911; owner decision Q13 on #858): with
/// the drawers' changes lasting seconds, Ctrl+G opens the large drawer
/// over the hidden drawer's full-width session, keys typed while its text
/// fades in going to its search, and Escape closes it: the session is never
/// resized and gets none of the keys, and once the list has gone the
/// session's cells show again.
#[test]
fn chr_12_the_large_drawer_covers_the_session_and_uncovers_it() {
    let package = Package::new();
    configure(&package, "");
    slow(&package);
    session(&package, "Alpha");
    let mut terminal = monitor_with(&package, REPLIES);
    sized(&package, &terminal, "Alpha", FULL);
    let before = sizes(&package, "Alpha").len();
    terminal.send("\x07zz").unwrap();
    shows(&terminal, "the large drawer searching", |screen| {
        searched(screen, "zz")
    });
    terminal.send(ESCAPE).unwrap();
    let size = format!("size {SESSION_ROWS} {FULL}");
    shows(&terminal, "the session uncovered", |screen| {
        !support::drawer::any(screen) && screen.contains(&size)
    });
    assert_eq!(sizes(&package, "Alpha").len(), before, "never resized");
    assert!(!got(&package, "Alpha").contains(&b'z'));
    exited(terminal);
    finished(&package);
}

/// DRW-03, DRW-04 and DRW-09 (Monitor, #857): with the focus in the drawer
/// `+` and `-` change its width a cell at a time, the session resized once
/// for each; a drag of its right border moves it with the mouse and
/// resizes the session once, at the release; the width is saved and a
/// restart keeps it. A click on the session while the drawer has the
/// focus gives the session the focus and never reaches its program.
#[test]
fn drw_09_the_width_changes_with_plus_minus_and_a_drag_and_is_kept() {
    let package = Package::new();
    configure(&package, "");
    session(&package, "Alpha");
    let mut terminal = monitor(&package);
    sized(&package, &terminal, "Alpha", FULL);
    terminal.send("\x13+").unwrap();
    sized(&package, &terminal, "Alpha", FULL - SMALL - 1);
    terminal.send("-").unwrap();
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    terminal.send("-").unwrap();
    sized(&package, &terminal, "Alpha", FULL - SMALL + 1);
    let before = sizes(&package, "Alpha").len();
    // The border is the drawer's last column, 29 cells wide now.
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), 10, 28).unwrap();
    terminal.mouse(Mouse::Drag(left), 10, 35).unwrap();
    terminal.mouse(Mouse::Drag(left), 10, 40).unwrap();
    terminal.mouse(Mouse::Release(left), 10, 40).unwrap();
    sized(&package, &terminal, "Alpha", FULL - 41);
    assert_eq!(
        sizes(&package, "Alpha").len(),
        before + 1,
        "once, at the release"
    );
    assert!(preferences(&package).contains("small_width = 41"));
    // The focus is still in the drawer: a click on the session takes it
    // back, and only then does the session get a click.
    terminal.mouse(Mouse::Press(left), 10, 60).unwrap();
    terminal.mouse(Mouse::Release(left), 10, 60).unwrap();
    receives(&package, "Alpha", "the focus back", |got| {
        got.ends_with(b"\x1b[I")
    });
    terminal.mouse(Mouse::Press(left), 10, 60).unwrap();
    terminal.mouse(Mouse::Release(left), 10, 60).unwrap();
    // Inside the drawer's 41 columns and the session frame's two, host
    // column 61 is the session's 18th, and below the band and the frame's
    // two rows host row 11 is its 8th.
    let click = b"\x1b[I\x1b[<0;18;8M\x1b[<0;18;8m";
    receives(&package, "Alpha", "the second click alone", |got| {
        got.ends_with(click)
    });
    let clicks = got(&package, "Alpha");
    assert_eq!(
        clicks.windows(3).filter(|bytes| bytes == b"\x1b[<").count(),
        2
    );
    exited(terminal);

    let terminal = monitor(&package);
    sized(&package, &terminal, "Alpha", FULL - 41);
    exited(terminal);
    finished(&package);
}

/// DRW-03 and DRW-04 (Monitor, #857): `Alt+Down` and `Alt+Up` switch
/// sessions beside the drawer; with the focus in it Down moves the
/// highlight without switching and Enter switches to the highlighted row
/// and gives the session the focus, so a typed key reaches it; a click on
/// a row's title line switches to it.
#[test]
fn drw_04_enter_a_click_and_alt_arrows_switch_sessions() {
    let package = Package::new();
    configure(&package, "");
    session(&package, "Alpha");
    session(&package, "Beta");
    let mut terminal = monitor(&package);
    let titles =
        |screen: &str| -> Vec<String> { small(screen).into_iter().map(|row| row.label).collect() };
    let listed = |screen: &str| {
        let mut titles = titles(screen);
        titles.sort_unstable();
        titles == ["Alpha", "Beta"]
    };
    shows(&terminal, "a session selected", |screen| {
        labelled(screen, "Alpha") || labelled(screen, "Beta")
    });
    terminal.send("\x13").unwrap();
    let screen = shows(&terminal, "both rows in the drawer", |screen| {
        drawer(screen) && listed(screen)
    });
    let [upper, lower] = <[String; 2]>::try_from(titles(&screen)).unwrap();
    // From the upper row already, Alt+Up would go round to the lower one.
    let up = if labelled(&screen, &upper) {
        ""
    } else {
        "\x1b[1;3A"
    };
    terminal.send(format!("\x1b\x1b[I{up}")).unwrap();
    shows(&terminal, "the upper session", |screen| {
        labelled(screen, &upper)
    });
    terminal.send("\x1b[1;3B").unwrap();
    shows(&terminal, "Alt+Down", |screen| labelled(screen, &lower));
    terminal.send("\x1b[1;3A").unwrap();
    shows(&terminal, "Alt+Up again", |screen| labelled(screen, &upper));
    // The focus arrives on the selected session's row; Down moves it to
    // the lower row, and only Enter switches.
    terminal.send("\x13\x1b[B").unwrap();
    terminal.send("\r").unwrap();
    // Once its application has redrawn at the narrowed size, the session
    // takes input.
    shows(&terminal, "Enter switched and controlling", |screen| {
        ready(screen, &lower)
    });
    terminal.send("e").unwrap();
    // The focus-in can follow the key: it waits while the focus-out of the
    // switch away is unanswered (owner decision on #114), and keys do not
    // (#1261). No focus report holds an `e`.
    receives(&package, &lower, "a key after Enter", |got| {
        got.contains(&b'e')
    });
    terminal
        .mouse(Mouse::Press(MouseButton::Left), 3, 5)
        .unwrap();
    terminal
        .mouse(Mouse::Release(MouseButton::Left), 3, 5)
        .unwrap();
    shows(&terminal, "the click switched", |screen| {
        labelled(screen, &upper)
    });
    // DRW-10: Delete session with the focus in the drawer asks about the
    // highlighted row, not the selected one; Escape cancels it.
    terminal.send("\x13\x1b[B\x0b").unwrap();
    shows(&terminal, "the confirmation for the highlight", |screen| {
        let mut lines = screen
            .lines()
            .skip_while(|row| !row.contains("Delete session"));
        lines.nth(1).is_some_and(|row| row.contains(&lower))
    });
    // A lone Escape is told from a sequence by the focus report after it.
    terminal.send("\x1b\x1b[I").unwrap();
    shows(&terminal, "the confirmation cancelled", |screen| {
        !screen.contains("Delete session") && labelled(screen, &upper)
    });
    exited(terminal);
    finished(&package);
}

/// DRW-02 (Monitor, #1476): beside a session, the small drawer's rows are
/// three lines and a rule. A named session's name is bold in its colour
/// with the status at the right, and its title is on the third line; an
/// unnamed session's title is bold on the first. The selected row is framed
/// in its colour, or in bright black without one, with its title bold: with
/// chrome on up to the session frame, with chrome off up to the drawer's
/// edge.
#[test]
fn drw_02_the_selected_small_row_is_framed_with_chrome_on_and_off() {
    let package = Package::new();
    session_with(&package, "Alpha", &["--name", "api", "--color", "cyan"]);
    session(&package, "Beta");
    for (chrome, width) in [(true, 30), (false, 29)] {
        configure(
            &package,
            &format!("chrome = {chrome}\nsessions_drawer = \"small\"\n"),
        );
        let mut terminal = monitor(&package);
        // Each session selected in turn: its label, its frame's colour, and
        // both rows whichever is first. The key is chosen from a screen
        // that has one of them selected and both named: until the monitor
        // has selected one itself, a step selects the first or the last
        // row, whichever session that is, and a session not yet loaded is
        // listed by its command, where it may not stay (#2019).
        for (label, colour) in [("api", AnsiColor::Cyan), ("Beta", AnsiColor::BrightBlack)] {
            let screen = shows(&terminal, "both rows, one selected", |screen| {
                let rows = small(screen);
                let mut labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
                labels.sort_unstable();
                labels == ["Beta", "api"] && rows.iter().any(|row| row.selected)
            });
            let rows = small(&screen);
            if !rows.iter().any(|row| row.selected && row.label == label) {
                let up = rows[0].label == label;
                terminal
                    .send(["\x1b[1;3B", "\x1b[1;3A"][usize::from(up)])
                    .unwrap();
            }
            shows(&terminal, &format!("{label} framed"), |screen| {
                framed(&terminal, screen, (label, colour), width)
            });
        }
        exited(terminal);
    }
    finished(&package);
}

/// Whether the drawer of `screen`, on `terminal`, shows `api`'s row and
/// `Beta`'s whole in `width` columns, with the row labelled `selected`
/// framed in `colour`.
fn framed(
    terminal: &Terminal,
    screen: &str,
    (selected, colour): (&str, AnsiColor),
    width: usize,
) -> bool {
    let rows = small(screen);
    let lines: Vec<String> = screen
        .lines()
        .map(|line| line.chars().take(width).collect())
        .collect();
    let line = |row: usize, text: String| lines[row] == text;
    let cell = |row: usize, column: usize| terminal.cells(row)[column].clone();
    let drawn = |row: &SmallRow| {
        let (side, inner) = [(" ", width - 2), ("█ ", width - 4)][usize::from(row.selected)];
        let close: String = side.chars().rev().collect();
        let named = row.label == "api";
        let third = ["", "Alpha"][usize::from(named)];
        let gap = inner - row.label.len() - row.status.len() - 1;
        let first = format!("{side}{}{:gap$}{} {close}", row.label, "", row.status);
        let middle = [format!("{:width$}", ""), format!("█▶{:1$}◀█", "", inner)];
        let (above, below) = [("─", "─"), ("▄", "▀")][usize::from(row.selected)];
        let at = side.chars().count();
        let name = [Color::Default, Color::Ansi(AnsiColor::Cyan)][usize::from(named)];
        let frame = !row.selected
            || [
                (row.at - 1, 0),
                (row.at, 0),
                (row.at + 1, 1),
                (row.at + 3, 0),
            ]
            .iter()
            .chain(&[(row.at - 1, width - 1), (row.at + 2, width - 1)])
            .all(|(row, column)| cell(*row, *column).foreground == Color::Ansi(colour));
        row.selected == (row.label == selected)
            && line(row.at, first)
            && line(row.at + 1, middle[usize::from(row.selected)].clone())
            && line(row.at + 2, format!("{side}{third:inner$}{close}"))
            // The other row's frame takes a rule it shares.
            && (!row.selected
                || line(row.at - 1, above.repeat(width)) && line(row.at + 3, below.repeat(width)))
            && cell(row.at, at).foreground == name
            && cell(row.at, at).rendition.bold
            && (!named || cell(row.at + 2, at).rendition.bold == row.selected)
            && frame
    };
    rows.len() == 2
        && rows.iter().all(drawn)
        && line(9, ["─", "▀"][usize::from(rows[1].selected)].repeat(width))
}

/// DRW-10 (Monitor, #1476): Ctrl+F with the focus in the small drawer
/// returns the focus to the session, then jumps to the one that needs
/// attention: its row is then the selected one, and a typed key reaches it.
#[test]
fn drw_10_a_jump_from_the_small_drawer_returns_the_focus() {
    let package = Package::new();
    configure(&package, "");
    session(&package, "Alpha");
    let mut terminal = monitor(&package);
    sized(&package, &terminal, "Alpha", FULL);
    session(&package, "Beta");
    terminal.send("\x13").unwrap();
    shows(&terminal, "both rows", |screen| {
        drawer(screen) && small(screen).len() == 2 && ready(screen, "Alpha")
    });
    receives(&package, "Alpha", "the focus-out", |got| {
        got.ends_with(b"\x1b[O")
    });
    fs::write(package.isolation.home().join("Beta.asks"), b"").unwrap();
    // Too long for the row beside its label, which gives way to it.
    shows(&terminal, "a row that needs attention", |screen| {
        small(screen)
            .iter()
            .any(|row| row.status == "Needs attention" && !row.selected)
    });
    terminal.send("\x06").unwrap();
    shows(&terminal, "the jump", |screen| {
        let selected = small(screen).into_iter().find(|row| row.selected);
        ready(screen, "Beta") && selected.is_some_and(|row| row.label.starts_with('B'))
    });
    terminal.send("e").unwrap();
    receives(&package, "Beta", "a key after the jump", |got| {
        got.contains(&b'e')
    });
    assert!(!got(&package, "Alpha").contains(&b'e'));
    exited(terminal);
    finished(&package);
}

/// #929 (Monitor): with animations off, a key or paste in the same read
/// as a command that resizes the session reaches the session: the resize
/// goes after everything the read typed, so the restoration it brings
/// refuses none of it. The commands: the `Ctrl+S` that closes the focused
/// small drawer (with a key, then a paste), Hide all drawers and its
/// restore (Ctrl+O), and Toggle chrome off and on from the palette.
#[test]
fn a_key_or_paste_read_with_a_command_that_resizes_the_session_reaches_it() {
    let package = Package::new();
    configure(&package, "");
    let path = package.isolation.climon2_home().join("config.toml");
    let config = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("tui.animations = false\n{config}")).unwrap();
    session(&package, "Alpha");
    let mut terminal = monitor(&package);
    sized(&package, &terminal, "Alpha", FULL);
    receives(&package, "Alpha", "the focus-in", |got| {
        got.ends_with(b"\x1b[I")
    });
    let monitor = monitor_pid(&package);
    // What `Ctrl+S` leaves beside the drawer it collapses.
    let full = (SESSION_ROWS, FULL - COLLAPSED);
    for (read, wanted) in [
        (&b"\x13x"[..], &b"x"[..]),
        (b"\x13\x1b[200~pasted\x1b[201~", b"pasted"),
    ] {
        terminal.send("\x13").unwrap();
        shows(&terminal, "the drawer", drawer);
        sized(&package, &terminal, "Alpha", FULL - SMALL);
        // Keys during the narrowing's restoration reach no session
        // (CTL-05): the band says Controlling once it is ready.
        let narrowed = format!("size {SESSION_ROWS} {}", FULL - SMALL);
        shows(&terminal, "the narrowed session ready", |screen| {
            let mut rows = screen.lines();
            let controlling = rows.next().is_some_and(|row| row.contains("Controlling"));
            controlling && rows.nth(2).is_some_and(|row| row.contains(&narrowed))
        });
        read_reaches(&package, (&mut terminal, monitor), read, (wanted, full));
    }
    let reach = |terminal: &mut Terminal, read: &[u8], wanted: &[u8], size| {
        read_reaches(&package, (terminal, monitor), read, (wanted, size));
    };
    reach(&mut terminal, b"\x0fy", b"y", (ROWS, COLS));
    reach(&mut terminal, b"\x0fz", b"z", full);
    for (wanted, size) in [(b"w", (ROWS - 1, COLS - COLLAPSED)), (b"v", full)] {
        terminal.send("\x10").unwrap();
        shows(&terminal, "the command palette", |screen| {
            climon2_test_term::dialog::palette(screen).is_some()
        });
        terminal.send("Toggle chrome").unwrap();
        shows(&terminal, "Toggle chrome found", |screen| {
            screen.contains("Toggle chrome")
        });
        let read = [&b"\r"[..], wanted].concat();
        reach(&mut terminal, &read, wanted, size);
    }
    exited(terminal);
    finished(&package);
}

/// The next [`read_reaches`] mark.
static MARK: AtomicU8 = AtomicU8::new(b'0');

/// Has the monitor read `read` alone, then waits until the session is
/// `size` (rows, columns) and takes keys, and checks it got `wanted`
/// from that read. A mark typed, until one arrives, once the session is
/// resized ends what it got, so a loss fails at once; its arrival also
/// proves the resize's restoration ready. Each call types its own mark,
/// a digit: one left over from the call before, answered late, proves
/// nothing about this one.
fn read_reaches(
    package: &Package,
    (terminal, monitor): (&mut Terminal, Pid),
    read: &[u8],
    (wanted, (rows, cols)): (&[u8], (u16, u16)),
) {
    let mark = MARK.fetch_add(1, Ordering::Relaxed);
    let before = got(package, "Alpha").len();
    read_alone(terminal, monitor, read);
    let size = format!("{rows} {cols}");
    give_up::wait_for(&format!("Alpha to be {size}"), || {
        let last = sizes(package, "Alpha").last() == Some(&size);
        (last && terminal.screen().contains(&format!("size {size}"))).then_some(())
    });
    give_up::wait_for("the mark", || {
        let marked = got(package, "Alpha")[before..].contains(&mark);
        marked.then_some(()).or_else(|| {
            terminal.send([mark]).unwrap();
            None
        })
    });
    let got = got(package, "Alpha")[before..].to_vec();
    assert!(
        got.windows(wanted.len()).any(|bytes| bytes == wanted),
        "{:?} lost: {:?}",
        String::from_utf8_lossy(wanted),
        String::from_utf8_lossy(&got)
    );
}

/// LIM-02, CTL-05 and FOC-01 (Monitor, Fault; #1266): while the session's
/// daemon is stopped, typing fills the four operations the client library
/// allows, so more typing is shown as not sent, and the Resize, Focus and
/// Set viewing that opening the drawer brings find no room. Once the daemon
/// answers again, the session is narrowed and its program gets the
/// focus-out, after the typing accepted before it, with nothing pressed
/// since. The typing refused never arrives, and the session takes input
/// again. Returning the focus to it sends a Focus, a Set viewing and an
/// Acknowledge, and the program can read the focus-in before the monitor has
/// their answers: the fourth operation is for the key typed then (#2237).
#[test]
fn lim_02_what_opening_the_drawer_brings_reaches_a_session_whose_operations_were_full() {
    const TYPED: &[u8] = b"abcdefghijklmnop";
    let package = Package::new();
    configure(&package, "");
    // The daemon stays stopped for less than any limit ends a wait here.
    let limits = "tui.show_tips = false\n[monitor.limits]\ntransfer.chunk_bytes = 2\nqueues.operations = 4\n\
                  deadlines.load_ms = 600000\ndeadlines.start_ms = 600000\n\
                  deadlines.operation_ms = 600000\n";
    let home = package.isolation.climon2_home();
    fs::write(home.join("config.toml"), limits).unwrap();
    session(&package, "Alpha");
    let daemon = Pid::from_raw(i32::try_from(package.metadata().daemon_pid).unwrap());
    let mut terminal = monitor(&package);
    sized(&package, &terminal, "Alpha", FULL);
    receives(&package, "Alpha", "the focus-in", |got| {
        got.ends_with(b"\x1b[I")
    });
    let before = got(&package, "Alpha").len();

    stopped(daemon);
    terminal.send(TYPED).unwrap();
    shows(&terminal, "the typing refused", |screen| {
        screen.contains("Input not sent")
    });
    terminal.send("\x13").unwrap();
    shows(&terminal, "the drawer at its width", drawer);
    kill(daemon, Signal::SIGCONT).unwrap();

    sized(&package, &terminal, "Alpha", FULL - SMALL);
    receives(&package, "Alpha", "the focus-out", |got| {
        got.ends_with(b"\x1b[O")
    });
    let arrived = got(&package, "Alpha")[before..].to_vec();
    let typed = arrived.strip_suffix(b"\x1b[O").unwrap();
    assert!(typed.len() < TYPED.len(), "{typed:?}");
    assert!(TYPED.starts_with(typed), "{typed:?}");
    terminal.send("\x1b\x1b[I").unwrap();
    receives(&package, "Alpha", "the focus back", |got| {
        got.ends_with(b"\x1b[O\x1b[I")
    });
    terminal.send("z").unwrap();
    receives(&package, "Alpha", "a typed key", |got| {
        got.ends_with(b"\x1b[O\x1b[Iz")
    });
    exited(terminal);
    finished(&package);
}

/// Stops `pid`, and returns once it no longer runs.
fn stopped(pid: Pid) {
    kill(pid, Signal::SIGSTOP).unwrap();
    give_up::wait_for("the process to stop", || {
        ps(pid.as_raw(), "stat=").starts_with('T').then_some(())
    });
}

/// The monitor's own process, the one `climon2-monitor` the package runs.
fn monitor_pid(package: &Package) -> Pid {
    let monitors: Vec<i32> = package
        .isolation
        .owned_pids()
        .into_iter()
        .filter(|pid| ps(*pid, "comm=").ends_with("climon2-monitor"))
        .collect();
    assert_eq!(monitors.len(), 1, "{monitors:?}");
    Pid::from_raw(monitors[0])
}

/// What `ps` says of `pid` in `column`.
fn ps(pid: i32, column: &str) -> String {
    let output = Command::new("/bin/ps")
        .args(["-o", column, "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Has `monitor` read `bytes` in one read of their own: they all reach its
/// terminal while it is stopped, then it resumes and reads every one before
/// this returns.
fn read_alone(terminal: &mut Terminal, monitor: Pid, bytes: &[u8]) {
    // Keys typed before, such as a mark sent twice, are read first.
    give_up::wait_for("earlier input read", || {
        (terminal.unread_input().unwrap() == 0).then_some(())
    });
    support::assert_held_unread(bytes);
    stopped(monitor);
    terminal.send(bytes).unwrap();
    // The host's own answers to the monitor's queries may join them.
    let unread = || terminal.unread_input().unwrap();
    give_up::wait_for("the bytes queued", || {
        (unread() >= bytes.len()).then_some(())
    });
    kill(monitor, Signal::SIGCONT).unwrap();
    give_up::wait_for("the bytes read", || (unread() == 0).then_some(()));
}
