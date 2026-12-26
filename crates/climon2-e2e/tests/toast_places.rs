//! Where a toast goes and when it waits (#2070;
//! docs/for-humans/behaviour/monitor/toasts.md, "Placement") through the
//! packaged product, against real daemons: what gives way on a small host,
//! what a toast never covers, and what a change of the layout does to one
//! that shows. Each toast announces a session that needs attention, so it
//! rings, and the host's title counts it. Every frame the host received is
//! looked at ([`support::frames`]), so none is missed however slow the
//! machine is. Nothing here needs a test hook, so every test also runs
//! against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{HostSignal, Terminal, give_up, look};
use std::{fs, process::Stdio};
use support::{
    Package,
    collapsed::{self, ESCAPE},
    frames, scripted_to,
};

/// The session the toasts announce, which nothing ever selects.
const BUILDER: &str = "Builder";
/// Another, for a toast queued behind the first.
const COURIER: &str = "Courier";
/// The cells a toast saying [`BUILDER`] or [`COURIER`] takes across.
const WIDTH: u16 = 11;
/// With no animation a toast shows its whole text in one frame, and then
/// it is gone: no test waits for one to end.
const ONE_FRAME: &str = "animations = false\nanimation_ms.toast_hold = 0\n";

/// Saves that the first-run toast has shown, and sets `tui`, the lines of
/// that section, for the next monitor.
fn configure(package: &Package, tui: &str) {
    collapsed::configure(package, "");
    let path = package.isolation.climon2_home().join("config.toml");
    let config = fs::read_to_string(&path).unwrap();
    let tui: String = tui.lines().map(|line| format!("tui.{line}\n")).collect();
    fs::write(&path, tui + &config).unwrap();
}

/// A kept session titled `title`, by its ID, that asks for attention each
/// time `$HOME/<title>.asks` appears and works on at each key it gets,
/// which it then adds to `$HOME/<title>.keys` ([`Host::raise`]), until `$HOME/finish` exists.
fn announcer(package: &Package, title: &'static str) -> Announcer {
    let works = "printf '\\033]7501;state=working\\033\\\\'";
    let script = format!(
        "{works}; printf '\\033]2;{title}\\007'; stty raw -echo; printf READY; \
         while IFS= read -rsn1 key; do {works}; \
         printf %s \"$key\" >> \"$HOME/{title}.keys\"; done </dev/tty & \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/{title}.asks\" ]; then rm \"$HOME/{title}.asks\"; \
         printf '\\033]7501;state=blocked\\033\\\\'; fi; sleep 0.05; done; kill $!"
    );
    let args = ["exec", "--detached", "/bin/bash", "-c", &script];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let id = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    Announcer { title, id }
}

/// An [`announcer`] session.
struct Announcer {
    title: &'static str,
    id: String,
}

/// How many times the [`announcer`] titled `title` got `key`.
fn got(package: &Package, title: &str, key: char) -> usize {
    let keys = package.isolation.home().join(format!("{title}.keys"));
    let keys = fs::read_to_string(keys).unwrap_or_default();
    keys.matches(key).count()
}

/// Types `key` to the [`announcer`] titled `title` at `client`, once, and
/// waits until it got it, and so every key typed before it: none is left on
/// its way to end a later need for attention (#2258).
fn typed(package: &Package, title: &str, client: &mut Terminal, key: char) {
    let before = got(package, title, key);
    client.send(key.to_string()).unwrap();
    give_up::wait_for(&format!("{title} to get {key}"), || {
        (got(package, title, key) > before).then_some(())
    });
}

/// Waits until `client`, attached to the [`announcer`] titled `title`,
/// passes keys on: it discards one typed before it is ready, so `r` is typed
/// until one arrives. The `k` after it takes every other `r` along.
fn passes_keys(package: &Package, title: &str, client: &mut Terminal) {
    let before = got(package, title, 'r');
    give_up::retrying(&format!("{title} to get keys"), |again| {
        if again {
            client.send("r").unwrap();
        }
        (got(package, title, 'r') > before).then_some(())
    });
    typed(package, title, client, 'k');
}

/// A packaged monitor that controls the session `Alpha`, on a host whose
/// every frame can be asked about.
struct Host<'a> {
    package: &'a Package,
    terminal: Terminal,
    /// Each announcer's title and a client attached to it: a key typed
    /// there ends the session's need for attention, as nothing but its
    /// user's input or acknowledgement does.
    attached: Vec<(&'static str, Terminal)>,
    /// How many toasts were raised here: each rings once.
    raised: usize,
}

impl<'a> Host<'a> {
    /// `c2 monitor` on a host `rows` by `cols`, once it controls `Alpha`,
    /// beside a client attached to each of `announcers`, which passes keys on.
    fn start(package: &'a Package, announcers: &[&Announcer], (rows, cols): (u16, u16)) -> Self {
        let mut command = package.command("c2");
        command.arg("monitor");
        let mut terminal = Terminal::spawn(command, rows, cols).unwrap();
        // Any of the sessions may be selected first.
        support::found(&mut terminal, |screen| {
            let titles = ["Alpha", BUILDER, COURIER];
            let named = |title: &&str| look::names(screen, title);
            titles.iter().find(|title| named(title)).map(|_| ())
        })
        .unwrap();
        terminal.send("\x07Alpha\r").unwrap();
        collapsed::until(&terminal, "Alpha controlled", || {
            let screen = terminal.screen();
            look::names(&screen, "Alpha")
                && look::header(&screen).contains("Running")
                && screen.contains("size ")
                && !support::drawer::any(&screen)
        });
        let attached = announcers.iter().map(|announcer| {
            let mut client = package.command("c2");
            client.args(["attach", &announcer.id]);
            let mut client = Terminal::spawn(client, 24, 80).unwrap();
            client.wait_for_text("READY").unwrap();
            passes_keys(package, announcer.title, &mut client);
            (announcer.title, client)
        });
        Self {
            package,
            terminal,
            attached: attached.collect(),
            raised: 0,
        }
    }

    /// The bytes received so far, to look at the frames since.
    fn mark(&self) -> u64 {
        self.terminal.received_total()
    }

    /// The first frame since `mark` that `shows` what is asked of it.
    fn frame(&self, mark: u64, what: &str, shows: impl Fn(&str) -> bool) -> String {
        let found = give_up::poll_for(|| {
            let mut frames = frames::since(&self.terminal, mark).into_iter();
            frames.find(|frame| shows(frame))
        });
        found.unwrap_or_else(|| panic!("no frame shows {what}:\n{}", self.terminal.screen()))
    }

    /// Resizes the host, and waits for a frame of that size. A host that
    /// has the size already is left as it is: the system tells its monitor
    /// of no change, so no frame need follow (#2312).
    fn resize(&mut self, (rows, cols): (u16, u16)) {
        if sized(&self.terminal.screen()) == (rows, cols) {
            return;
        }
        let mark = self.mark();
        self.terminal.resize(rows, cols).unwrap();
        self.frame(mark, &format!("{rows} by {cols}"), |frame| {
            sized(frame) == (rows, cols)
        });
    }

    /// The times the host was titled with `count` sessions needing
    /// attention.
    fn titled(&self, count: &str) -> usize {
        let title = format!("\x1b]2;\u{1f517} climon2{count}\x07").into_bytes();
        let signals = self.terminal.host_signals();
        let titles = signals.iter().filter(|signal| match signal {
            HostSignal::Title(bytes) => *bytes == title,
            _ => false,
        });
        titles.count()
    }

    /// Raises one toast: the session titled `title` needs attention, until
    /// a key is typed to it, so that its next need is a new episode. The
    /// monitor titles the host for each of the two changes after the frame
    /// it learned of it with, so once this returns the toast shows, waits,
    /// or came and went.
    fn raise(&mut self, title: &str) {
        let before = ["", " (1)"].map(|count| self.titled(count));
        let asks = format!("{title}.asks");
        fs::write(self.package.isolation.home().join(asks), b"").unwrap();
        give_up::wait_for(&format!("{title} to need attention"), || {
            (self.titled(" (1)") > before[1]).then_some(())
        });
        let mut attached = self.attached.iter_mut();
        let (_, client) = attached.find(|(named, _)| *named == title).unwrap();
        typed(self.package, title, client, 'k');
        give_up::wait_for(&format!("{title} to work on"), || {
            (self.titled("") > before[0]).then_some(())
        });
        self.raised += 1;
    }

    /// Waits until a frame since `mark` shows [`BUILDER`]'s toast, and holds
    /// that each that does shows it at `place`.
    fn placed(&self, mark: u64, place: (u16, u16), what: &str) {
        self.frame(mark, &format!("the toast, {what}"), |frame| {
            shown(frame, BUILDER, WIDTH).is_some()
        });
        for frame in frames::since(&self.terminal, mark) {
            if let Some(at) = shown(&frame, BUILDER, WIDTH) {
                assert_eq!(at, place, "row and column, {what}:\n{frame}");
            }
        }
    }

    /// Holds that no frame since `mark` shows any of a toast.
    fn none(&self, mark: u64, what: &str) {
        for frame in frames::since(&self.terminal, mark) {
            assert!(!frame.contains(BUILDER), "a toast, {what}:\n{frame}");
        }
    }

    /// Exits with prefix+x, then detaches the clients.
    fn leave(&mut self) {
        self.terminal.send("\x1dx").unwrap();
        assert_eq!(self.terminal.wait_exit().unwrap(), 0);
        for (_, client) in &mut self.attached {
            client.send(support::DETACH).unwrap();
            assert_eq!(client.wait_exit().unwrap(), 0, "{}", client.screen());
        }
    }

    /// Exits with prefix+x, and holds that every toast raised rang once.
    fn exited(mut self) {
        self.leave();
        let signals = self.terminal.host_signals();
        let bells = signals.iter().filter(|signal| **signal == HostSignal::Bell);
        assert_eq!(bells.count(), self.raised, "one bell a toast");
    }
}

/// A frame's rows and columns.
fn sized(frame: &str) -> (u16, u16) {
    let cols = frame.lines().map(|line| line.chars().count()).max();
    let sizes = [frame.lines().count(), cols.unwrap_or_default()];
    let [rows, cols] = sizes.map(|size| u16::try_from(size).unwrap());
    (rows, cols)
}

/// The row and column, from 0, of the top-left corner of the toast `width`
/// cells wide that says `text`, cut with `…` to fit, where `frame` shows it
/// whole.
fn shown(frame: &str, text: &str, width: u16) -> Option<(u16, u16)> {
    let room = usize::from(width) - 4;
    let text = match text.chars().count() > room {
        true => text.chars().take(room - 1).chain(['…']).collect(),
        false => text.to_owned(),
    };
    let edge = "─".repeat(room + 2);
    let toast = [
        format!("╭{edge}╮"),
        format!("│ {text} │"),
        format!("╰{edge}╯"),
    ];
    let lines: Vec<&str> = frame.lines().collect();
    lines.windows(3).enumerate().find_map(|(row, lines)| {
        let before = lines[1].split_once(&toast[1])?.0;
        let column = before.chars().count();
        let drawn = |(line, wanted): (&&str, &String)| {
            let line: String = line.chars().skip(column).collect();
            line.starts_with(wanted)
        };
        let whole = lines.iter().zip(&toast).all(drawn);
        whole.then(|| (row.try_into().unwrap(), column.try_into().unwrap()))
    })
}

/// TST-02 (Monitor): as the host shrinks, a toast's margin of 3 rows and 10
/// columns gives way first, then its text, down to one cell; it then waits,
/// on a host that still shows its session as on one that says it is too
/// small, and shows once there is room.
#[test]
fn tst_02_the_margin_shrinks_first_and_then_the_toast_waits() {
    let package = Package::new();
    let margin = "toast.margin = { rows = 3, columns = 10 }\n";
    configure(&package, &format!("{ONE_FRAME}{margin}"));
    let builder = announcer(&package, BUILDER);
    collapsed::session(&package, "Alpha", "working", &[]);
    let mut host = Host::start(&package, &[&builder], (30, 61));
    // From the third row down with the session frame, and from under the
    // band without it, on fewer than 8 rows.
    for (size, width, place) in [
        ((30, 60), 11, (24, 39)),
        ((10, 60), 11, (4, 39)),
        ((8, 60), 11, (3, 39)),
        ((5, 60), 11, (1, 39)),
        ((4, 60), 11, (1, 39)),
        ((30, 25), 10, (24, 5)),
        ((30, 14), 5, (24, 0)),
    ] {
        host.resize(size);
        let mark = host.mark();
        host.raise(BUILDER);
        let what = format!("the toast on {size:?}");
        let frame = host.frame(mark, &what, |frame| shown(frame, BUILDER, width).is_some());
        assert_eq!(
            shown(&frame, BUILDER, width),
            Some(place),
            "{what}:\n{frame}"
        );
    }
    for (size, says) in [((30, 12), "Alpha"), ((3, 60), "Terminal too small")] {
        host.resize(size);
        let mark = host.mark();
        host.raise(BUILDER);
        let frames = frames::since(&host.terminal, mark);
        for frame in &frames {
            assert!(!frame.contains(['╭', '╮', '│', '╰', '╯']), "{frame}");
        }
        let screen = host.terminal.screen();
        assert!(screen.trim_start().starts_with(says), "{screen}");
        let mark = host.mark();
        host.resize((30, 60));
        host.placed(mark, (24, 39), "with room again");
    }
    host.exited();
    collapsed::finished(&package);
}

/// TST-02 (Monitor): the exit screen shows its count alone, with a toast on
/// the screen it replaces and more waiting behind it.
#[test]
fn tst_02_the_exit_screen_shows_no_toast() {
    let package = Package::new();
    configure(
        &package,
        "animations = false\nanimation_ms.toast_hold = 5000\n",
    );
    let builder = announcer(&package, BUILDER);
    let courier = announcer(&package, COURIER);
    collapsed::session(&package, "Alpha", "working", &[]);
    let mut host = Host::start(&package, &[&builder, &courier], (30, 60));
    let mark = host.mark();
    host.raise(BUILDER);
    host.raise(COURIER);
    host.raise(BUILDER);
    host.placed(mark, (26, 47), "before the exit");
    let mark = host.mark();
    host.leave();
    let frames = frames::since(&host.terminal, mark);
    let exits: Vec<_> = frames
        .iter()
        .skip_while(|frame| !frame.contains("Exiting: waiting for"))
        .collect();
    assert!(!exits.is_empty(), "no exit screen: {frames:#?}");
    for frame in exits {
        let said: Vec<_> = frame.lines().map(str::trim).collect();
        let said: Vec<_> = said.iter().filter(|line| !line.is_empty()).collect();
        assert!(
            matches!(said[..], [line] if line.starts_with("Exiting: waiting for")),
            "{frame}"
        );
    }
    collapsed::finished(&package);
}

/// The three columns of a spot, and what `tui.toast.position` calls the
/// spots, by row and column.
const ACROSS: [&str; 3] = ["left", "middle", "right"];
const DOWN: [&str; 3] = ["top", "center", "bottom"];

/// Something no toast covers, open on a host of 44 columns, which leaves
/// a toast columns 2, 16 and 31.
struct Kept {
    /// The keys that open it over the session.
    opens: &'static str,
    /// What its row, from 0, says once it is open, and what else is gone
    /// once it is closed again, if more.
    says: (u16, &'static str),
    closes: &'static str,
    rows: u16,
    /// Whether it reaches the columns of a toast at the right.
    across: bool,
    /// The row a toast at the top, the centre and the bottom goes to with
    /// nothing in its way, and while this is.
    free: [u16; 3],
    moved: [Option<u16>; 3],
}

/// Raises a toast from each of the nine positions, its margin `rows` deep,
/// over each of `kept`: the toast goes where [`Kept::moved`] says, or waits
/// until the thing in its way is closed.
fn kept_clear(margin: u16, kept: &[Kept]) {
    let package = Package::new();
    let builder = announcer(&package, BUILDER);
    collapsed::session(&package, "Alpha", "working", &[]);
    for (at, (down, across)) in DOWN
        .iter()
        .flat_map(|down| ACROSS.map(|across| (down, across)))
        .enumerate()
    {
        let position = format!("{down}-{across}");
        let toast = format!("toast = {{ position = \"{position}\", margin.rows = {margin} }}\n");
        configure(&package, &format!("{ONE_FRAME}{toast}"));
        let mut host = Host::start(&package, &[&builder], (30, 44));
        let (down, across) = (at / 3, at % 3);
        let column = [2, 16, 31][across];
        for kept in kept {
            let what = format!("{position} over {:?} on {} rows", kept.says.1, kept.rows);
            host.resize((kept.rows, 44));
            let mark = host.mark();
            host.terminal.send(kept.opens).unwrap();
            let (row, says) = kept.says;
            host.frame(mark, says, |frame| {
                let line = frame.lines().nth(row.into());
                line.is_some_and(|line| line.contains(says))
            });
            let mark = host.mark();
            host.raise(BUILDER);
            let free = kept.free[down];
            let moved = match kept.across || across < 2 {
                true => kept.moved[down],
                false => Some(free),
            };
            match moved {
                Some(row) => host.placed(mark, (row, column), &what),
                None => host.none(mark, &what),
            }
            let mark = host.mark();
            // Escape first ends a capture, then closes the screen it is on.
            for open in [says, kept.closes] {
                give_up::retrying(&format!("{open} to close"), |again| {
                    let closed = !host.terminal.screen().contains(open);
                    if again && !closed {
                        host.terminal.send(ESCAPE).unwrap();
                    }
                    closed.then_some(())
                });
            }
            if moved.is_none() {
                host.placed(mark, (free, column), &format!("after {what}"));
            }
        }
        host.exited();
    }
    collapsed::finished(&package);
}

/// TST-03 (Monitor): from none of the nine positions does a toast cover any
/// part of a confirmation. One at the top or the centre goes down to the
/// first clear row and one at the bottom goes up; with no clear row it
/// waits until the confirmation is answered.
#[test]
fn tst_03_a_toast_never_covers_a_confirmation() {
    let confirmation = |row, rows, free, moved| Kept {
        opens: "\x0b",
        says: (row, "Delete session"),
        closes: "Delete session",
        rows,
        across: true,
        free,
        moved,
    };
    kept_clear(
        5,
        &[
            // Its box is on rows 7 to 12, then 2 to 7.
            confirmation(7, 20, [8, 10, 12], [Some(13), Some(13), Some(4)]),
            confirmation(2, 10, [7, 5, 3], [None; 3]),
        ],
    );
}

/// TST-03 (Monitor): from none of the nine positions does a toast cover the
/// command palette's query line, the key bindings screen's capture prompt or
/// the annotations editor's focused field. It moves a row at a time away
/// from its edge, from the centre down and then up, stays where its spot is
/// clear of them, as at the right of the editor's shorter fields, and waits
/// where no row is.
#[test]
fn tst_03_a_toast_never_covers_a_line_that_takes_keys() {
    let palette = |rows, free, moved| Kept {
        opens: "\x10",
        says: (2, "Type a command"),
        closes: "Type a command",
        rows,
        across: true,
        free,
        moved,
    };
    let prompt = |row, rows, free, moved| Kept {
        opens: "\x02toggle b\r",
        says: (row, "Press a key for"),
        closes: " key bindings ",
        rows,
        across: true,
        free,
        moved,
    };
    let field = |(opens, says), (row, rows), free, moved| Kept {
        opens,
        says: (row, says),
        closes: "Colour",
        rows,
        across: false,
        free,
        moved,
    };
    let (name, colour) = (("\x05", "Name   ["), ("\x05\t", "Colour"));
    kept_clear(
        1,
        &[
            palette(7, [2, 2, 3], [Some(3), Some(3), Some(3)]),
            palette(5, [2, 1, 1], [None; 3]),
            prompt(6, 10, [4, 5, 6], [Some(7), Some(7), Some(3)]),
            prompt(5, 8, [4, 4, 4], [None; 3]),
            prompt(4, 7, [2, 2, 3], [None, Some(1), Some(1)]),
            field(name, (7, 11), [4, 5, 7], [Some(4), Some(8), Some(4)]),
            field(name, (3, 7), [2, 2, 3], [Some(4), Some(4), None]),
            // The colour's field is this row and the one below.
            field(colour, (4, 7), [2, 2, 3], [None, Some(1), Some(1)]),
            field(colour, (2, 5), [2, 1, 1], [None; 3]),
        ],
    );
}

/// TST-04's toasts sit in the middle, draw their border for a while, so
/// that one drawn afresh would show, and hold as long as a setting allows.
const MIDDLE: &str = "toast.position = \"center-middle\"\n\
    animation_ms = { toast_border = 400, toast_hold = 5000, toast_fade = 0, \
    drawer_slide = 0, drawer_text_fade_out = 0, drawer_text_fade_in = 0 }\n";
const ROWS: u16 = 30;
const COLS: u16 = 120;

/// Where [`MIDDLE`] puts a toast on that host.
const CENTRE: (u16, u16) = (15, 54);

/// What changes the layout under a toast.
#[derive(Clone, Copy)]
enum Act {
    Keys(&'static str),
    Resize(u16, u16),
}

/// A change of the layout.
struct Change {
    what: &'static str,
    makes: Act,
    undoes: Act,
    /// Whether a frame shows it made.
    made: fn(&str) -> bool,
}

/// Whether `frame` shows the Delete confirmation.
fn asks(frame: &str) -> bool {
    frame.contains("Delete session")
}

impl Host<'_> {
    fn act(&mut self, act: Act) {
        match act {
            Act::Keys(keys) => self.terminal.send(keys).unwrap(),
            Act::Resize(rows, cols) => self.terminal.resize(rows, cols).unwrap(),
        }
    }

    /// Makes `change`, or undoes it, and gives the first frame that shows it.
    fn changed(&mut self, change: &Change, made: bool) -> String {
        let mark = self.mark();
        self.act([change.undoes, change.makes][usize::from(made)]);
        self.frame(mark, change.what, |frame| (change.made)(frame) == made)
    }

    /// Raises [`BUILDER`]'s toast once no other shows, and waits until it
    /// shows whole at `place`.
    fn alone(&mut self, place: (u16, u16)) {
        collapsed::until(&self.terminal, "no toast", || {
            !self.terminal.screen().contains(['╭', '╮', '╰', '╯'])
        });
        let mark = self.mark();
        self.raise(BUILDER);
        self.placed(mark, place, "before the change");
    }
}

/// TST-04 (Monitor): the first frame that shows the small sessions drawer
/// open, a confirmation or the host resized also shows the toast whole at
/// its new place, and the first that shows the change undone has it back: it
/// never starts drawing afresh, and it rings only once. A toast lasts at
/// most five seconds, so one that a slow machine let end before the change
/// is raised again.
#[test]
fn tst_04_a_shown_toast_is_placed_again_at_once() {
    /// The centre beside the collapsed drawer.
    const BESIDE: (u16, u16) = (15, 57);
    let package = Package::new();
    configure(&package, MIDDLE);
    // `Ctrl+S` widens a collapsed drawer and collapses it again.
    let home = package.isolation.climon2_home();
    let path = home.join("monitor-preferences.toml");
    let saved = fs::read_to_string(&path).unwrap();
    fs::write(&path, saved + collapsed::COLLAPSED_SMALL).unwrap();
    let builder = announcer(&package, BUILDER);
    collapsed::session(&package, "Alpha", "working", &[]);
    let mut host = Host::start(&package, &[&builder], (ROWS, COLS));
    let drawer = Change {
        what: "the small sessions drawer",
        makes: Act::Keys("\x13"),
        undoes: Act::Keys("\x13"),
        made: |frame| look::small_drawer(frame).is_some(),
    };
    let confirmation = Change {
        what: "the confirmation",
        makes: Act::Keys("\x0b"),
        undoes: Act::Keys(ESCAPE),
        made: asks,
    };
    let resize = Change {
        what: "a host of 24 by 80",
        makes: Act::Resize(24, 80),
        undoes: Act::Resize(ROWS, COLS),
        made: |frame| sized(frame) == (24, 80),
    };
    for (change, to) in [
        (drawer, (15, 69)),
        (confirmation, (18, 57)),
        (resize, (12, 37)),
    ] {
        give_up::wait_for(
            &format!("the toast to stay through {}", change.what),
            || {
                host.alone(BESIDE);
                [(true, to), (false, BESIDE)]
                    .into_iter()
                    .all(|(made, place)| {
                        let frame = host.changed(&change, made);
                        let at = shown(&frame, BUILDER, WIDTH);
                        let what = format!("{}, made: {made}:\n{frame}", change.what);
                        assert!(at.is_none_or(|at| at == place), "at {at:?} for {what}");
                        at.is_some() || {
                            // It ended first: the layout goes back for another.
                            if made {
                                host.changed(&change, false);
                            }
                            false
                        }
                    })
                    .then_some(())
            },
        );
    }
    // The monitor logs a toast each time its text has shown.
    let shown = |log: std::path::PathBuf| {
        let log = fs::read_to_string(log).unwrap();
        log.matches("toast shown kind=Attention").count()
    };
    let raised = host.raised;
    host.exited();
    let shown: usize = package.logs().into_iter().map(shown).sum();
    assert_eq!(shown, raised, "each toast shown once, never afresh");
    collapsed::finished(&package);
}

/// TST-04 (Monitor): a toast that a narrow host has no room for, or a
/// confirmation on a short one no clear row, is gone from the first frame
/// that shows the change. It goes back to the front of the queue: once the
/// change is undone it shows whole again, ahead of a toast raised after it,
/// and does not ring again. One that ended before the change does not come
/// back, and is raised again.
#[test]
fn tst_04_a_toast_with_no_room_is_shown_again_without_a_second_bell() {
    let package = Package::new();
    configure(&package, MIDDLE);
    let builder = announcer(&package, BUILDER);
    let courier = announcer(&package, COURIER);
    collapsed::session(&package, "Alpha", "working", &[]);
    let mut host = Host::start(&package, &[&builder, &courier], (ROWS, COLS));
    let narrow = Change {
        what: "a host of 12 columns",
        makes: Act::Resize(ROWS, 12),
        undoes: Act::Resize(ROWS, COLS),
        made: |frame| sized(frame) == (ROWS, 12),
    };
    let confirmation = Change {
        what: "a confirmation on 10 rows",
        makes: Act::Keys("\x0b"),
        undoes: Act::Keys(ESCAPE),
        made: asks,
    };
    for (rows, place, change) in [(ROWS, CENTRE, narrow), (10, (5, 54), confirmation)] {
        if rows != ROWS {
            host.resize((rows, COLS));
        }
        give_up::wait_for(&format!("the toast back after {}", change.what), || {
            host.alone(place);
            let mark = host.mark();
            host.changed(&change, true);
            host.raise(COURIER);
            let frames = frames::since(&host.terminal, mark).into_iter();
            for frame in frames.filter(|frame| (change.made)(frame)) {
                let toasts = [BUILDER, COURIER].map(|title| format!("│ {title}"));
                let none = toasts.iter().all(|toast| !frame.contains(toast));
                assert!(none, "a toast under {}:\n{frame}", change.what);
            }
            let mark = host.mark();
            host.changed(&change, false);
            let next = host.frame(mark, "the next toast", |frame| {
                [BUILDER, COURIER]
                    .iter()
                    .any(|title| shown(frame, title, WIDTH).is_some())
            });
            let back = shown(&next, BUILDER, WIDTH);
            if back.is_some() {
                assert_eq!(back, Some(place), "{next}");
                collapsed::click(&mut host.terminal, (place.0.into(), place.1.into()));
            }
            host.frame(mark, "the toast behind it", |frame| {
                shown(frame, COURIER, WIDTH) == Some(place)
            });
            collapsed::click(&mut host.terminal, (place.0.into(), place.1.into()));
            back.map(|_| ())
        });
    }
    host.exited();
    collapsed::finished(&package);
}
