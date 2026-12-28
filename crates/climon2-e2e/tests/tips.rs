//! The tip a start of the monitor shares (TST-09, TST-10, #2082;
//! docs/for-humans/behaviour/monitor/toasts.md, "Tips") through the packaged
//! monitor: which one shows and when, what it says, and how often each may
//! show. Which tip a start takes is random, so a test that needs a certain
//! one saves that every other has shown twice. The tests of a tip's time
//! put the monitor's interface clock (`CLIMON2_MONITOR_INTERFACE_CLOCK`)
//! where they want it; a release archive has no such clock, so there those
//! return early.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Color, HostSignal, Terminal, give_up, hook_clock::StillClock, look,
};
use std::{fs, path::PathBuf, process::Stdio};
use support::{Package, collapsed, frames, scripted_to};

const ROWS: u16 = 30;
const FIRST_RUN: &str = "Press Ctrl+P for commands";
/// Without animations a toast shows its whole text in its first frame.
const STILL: &str = "tui.animations = false\n";
const VSCODE: (&str, &str) = ("TERM_PROGRAM", "vscode");
/// At the default timings the border draws for 400 ms.
const DRAWING: u64 = 200;
const HOLDING: u64 = 1000;

/// One tip: the field that counts it, and the lines of its toast on a host
/// 120 and 80 columns wide, whose toasts have 44 and 28 cells for text.
struct Tip {
    field: &'static str,
    at_120: &'static [&'static str],
    at_80: &'static [&'static str],
}

const JUMP: Tip = Tip {
    field: "tip_attention_jump_shown",
    at_120: &["Press Ctrl+F to jump to a session that needs", "attention"],
    at_80: &["Press Ctrl+F to jump to a", "session that needs attention"],
};
const NAME: Tip = Tip {
    field: "tip_name_and_colour_shown",
    at_120: &["Press Ctrl+E to name and colour a session"],
    at_80: &["Press Ctrl+E to name and", "colour a session"],
};
const SNAPSHOT: Tip = Tip {
    field: "tip_snapshot_mode_shown",
    at_120: &[
        "Toggle snapshot mode, in the command",
        "palette, freezes the screen to copy text",
        "from it",
    ],
    at_80: &[
        "Toggle snapshot mode, in the",
        "command palette, freezes the",
        "screen to copy text from it",
    ],
};
const LINKS: Tip = Tip {
    field: "tip_machine_links_shown",
    at_120: &[
        "Press Ctrl+L to link another machine and see",
        "its sessions here",
    ],
    at_80: &[
        "Press Ctrl+L to link another",
        "machine and see its sessions",
        "here",
    ],
};
const TITLE: Tip = Tip {
    field: "tip_vscode_title_shown",
    at_120: &[
        "VS Code can show how many sessions need",
        "attention on the tab: see the user guide",
    ],
    at_80: &[
        "VS Code can show how many",
        "sessions need attention on",
        "the tab: see the user guide",
    ],
};
const TIPS: [&Tip; 5] = [&JUMP, &NAME, &SNAPSHOT, &LINKS, &TITLE];

/// Whether the suite runs against a release archive.
fn archive() -> bool {
    std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

fn file(package: &Package) -> PathBuf {
    let home = package.isolation.climon2_home();
    home.join("monitor-preferences.toml")
}

fn preferences(package: &Package) -> String {
    fs::read_to_string(file(package)).unwrap_or_default()
}

/// Sets `settings`, dotted keys, with patient deadlines for a loaded host.
fn set(package: &Package, settings: &str) {
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{settings}[monitor.limits.deadlines]\n{deadlines}\n");
    let home = package.isolation.climon2_home();
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A preferences file after the first-run toast, in which `tip` alone has
/// not shown yet, with the lines `more`.
fn only(tip: &Tip, more: &str) -> String {
    let others = TIPS.iter().filter(|other| other.field != tip.field);
    let others: String = others
        .map(|other| format!("{} = 2\n", other.field))
        .collect();
    format!("version = 1\nfirst_run_hint_shown = true\n{more}{others}")
}

/// A package whose settings are `settings` and whose preferences are
/// `saved`.
fn package(settings: &str, saved: &str) -> Package {
    let package = Package::new();
    set(&package, settings);
    fs::write(file(&package), saved).unwrap();
    package
}

/// `c2 monitor` on a host `cols` wide, with `environment` added.
fn monitor(package: &Package, cols: u16, environment: &[(&str, &str)]) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    for (name, value) in environment {
        command.env(name, value);
    }
    Terminal::spawn(command, ROWS, cols).unwrap()
}

/// [`monitor`], 120 columns wide, on a clock that stands still from its
/// start, once it has drawn its first frame, with which a tip begins.
fn stopped(package: &Package) -> (Terminal, StillClock) {
    let clock = StillClock::stopped(package.isolation.home().join("interface-clock"));
    let name = clock.file().to_str().unwrap().to_owned();
    let terminal = monitor(package, 120, &[("CLIMON2_MONITOR_INTERFACE_CLOCK", &name)]);
    until(&terminal, "the first frame", |screen| {
        !screen.trim().is_empty()
    });
    (terminal, clock)
}

/// Waits until the host's screen `shows` what is asked of it.
fn until(terminal: &Terminal, what: &str, mut shows: impl FnMut(&str) -> bool) {
    let shown = give_up::poll_for(|| shows(&terminal.screen()).then_some(()));
    assert!(shown.is_some(), "never {what}:\n{}", terminal.screen());
}

/// The lines each toast on `screen` says, whole: the rows between a top and
/// a bottom border.
fn toasts(screen: &str) -> Vec<Vec<String>> {
    let rows: Vec<Vec<char>> = screen.lines().map(|row| row.chars().collect()).collect();
    let mut found = Vec::new();
    for (top, row) in rows.iter().enumerate() {
        let corner = |corner| row.iter().position(|cell| *cell == corner);
        let (Some(left), Some(right)) = (corner('╭'), corner('╮')) else {
            continue;
        };
        let said = |row: &Vec<char>| -> Option<String> {
            let line: String = row.get(left..=right)?.iter().collect();
            let line = line.strip_prefix("│ ")?.strip_suffix(" │")?;
            Some(line.trim_end().to_owned())
        };
        let lines: Vec<_> = rows[top + 1..].iter().map_while(said).collect();
        let bottom = rows.get(top + 1 + lines.len());
        if bottom.is_some_and(|row| row.get(left) == Some(&'╰')) {
            found.push(lines);
        }
    }
    found
}

/// Whether the host shows a toast that says `lines`.
fn says(screen: &str, lines: &[&str]) -> bool {
    toasts(screen).iter().any(|toast| toast == lines)
}

/// What the toasts of every frame `terminal` received said, each once, in
/// the order they came.
fn said(terminal: &Terminal) -> Vec<Vec<String>> {
    let mut said: Vec<_> = frames::since(terminal, 0)
        .iter()
        .flat_map(|frame| toasts(frame))
        .collect();
    said.dedup();
    said
}

/// How often the saved file says that `tip` has shown: 0 where it does not
/// say, or says it badly.
fn count(package: &Package, tip: &Tip) -> u16 {
    let saved = preferences(package);
    let line = |line: &str| {
        Some(
            line.strip_prefix(tip.field)?
                .strip_prefix(" = ")?
                .to_owned(),
        )
    };
    let count = saved.lines().find_map(line);
    count.and_then(|count| count.parse().ok()).unwrap_or(0)
}

/// Waits until the saved file says that `tip` has shown `times` times.
fn counted(package: &Package, tip: &Tip, times: u16) {
    give_up::wait_for(&format!("{} = {times}", tip.field), || {
        (count(package, tip) == times).then_some(())
    });
}

/// Toggles the bell, whose notice shows after any tip but in place of one
/// that shows: every toast a start raises by itself has been on the host by
/// then, unless the host has no room for it.
fn toggled(terminal: &mut Terminal) {
    until(terminal, "the first frame", |screen| {
        !screen.trim().is_empty()
    });
    let mark = terminal.received_total();
    terminal.send("\x10toggle bell\r").unwrap();
    // The host's screen can show the notice before the end of its frame has
    // come, and [`said`] reads only whole frames (#2579).
    until(terminal, "the bell's notice in a whole frame", |_| {
        frames::since(terminal, mark)
            .iter()
            .flat_map(|frame| toasts(frame))
            .any(|toast| toast[0].starts_with("Bell o"))
    });
}

/// Holds that a start of the monitor shows no toast of its own and leaves
/// each count as it was.
fn none(package: &Package, what: &str, environment: &[(&str, &str)]) {
    let before = TIPS.map(|tip| count(package, tip));
    let mut terminal = monitor(package, 120, environment);
    toggled(&mut terminal);
    let said = said(&terminal);
    assert!(
        said.iter().all(|toast| toast[0].starts_with("Bell o")),
        "{what}: {said:?}"
    );
    collapsed::exited(terminal);
    assert_eq!(TIPS.map(|tip| count(package, tip)), before, "{what}");
}

/// TST-09 (Monitor): the start that shows the first-run toast shares no
/// tip. Each after it shares one, among the four that apply outside VS
/// Code, until each has shown twice, and then none, whatever order they
/// came in.
#[test]
fn tst_09_each_start_shares_one_tip_and_none_a_third_time() {
    let package = Package::new();
    set(&package, STILL);
    let mut terminal = monitor(&package, 120, &[]);
    until(&terminal, "the first-run toast", |screen| {
        says(screen, &[FIRST_RUN])
    });
    toggled(&mut terminal);
    let first = said(&terminal);
    assert!(
        first.len() == 2 && first[0] == [FIRST_RUN] && first[1][0].starts_with("Bell"),
        "{first:?}"
    );
    collapsed::exited(terminal);
    assert_eq!(TIPS.map(|tip| count(&package, tip)), [0; 5]);

    let mut shown = [0; 4];
    for start in 1..=8 {
        let mut terminal = monitor(&package, 120, &[]);
        toggled(&mut terminal);
        let said = said(&terminal);
        assert_eq!(said.len(), 2, "one tip, then the bell's notice: {said:?}");
        let tip = TIPS.iter().position(|tip| said[0] == tip.at_120);
        shown[tip.unwrap_or_else(|| panic!("no tip outside VS Code: {said:?}"))] += 1;
        collapsed::exited(terminal);
        let saved = TIPS.map(|tip| count(&package, tip));
        assert_eq!((&saved[..4], saved[4]), (&shown[..], 0), "start {start}");
    }
    assert_eq!(shown, [2; 4]);
    none(&package, "each has shown twice", &[]);
    package.assert_clean();
}

/// TST-09 and TST-01 (Monitor): each tip's exact words on a host of 120 and
/// of 80 columns, in at most three lines broken at spaces, at the toasts'
/// spot in the hint colour, with no bell.
#[test]
fn tst_09_each_tip_shows_whole_at_120_and_80_columns() {
    for (tip, environment) in [
        (&JUMP, &[][..]),
        (&NAME, &[]),
        (&SNAPSHOT, &[]),
        (&LINKS, &[]),
        (&TITLE, &[VSCODE]),
    ] {
        for (cols, lines) in [(120, tip.at_120), (80, tip.at_80)] {
            let package = package(STILL, &only(tip, ""));
            let terminal = monitor(&package, cols, environment);
            until(&terminal, "the tip", |screen| says(screen, lines));
            println!("{cols} columns:\n{}", terminal.screen());
            let widest = lines.iter().map(|line| line.len()).max().unwrap();
            let left = usize::from(cols) - 2 - (widest + 4);
            let bottom = usize::from(ROWS) - 2;
            for row in [bottom - 1 - lines.len(), bottom] {
                let corner = &terminal.cells(row)[left];
                assert!(["╭", "╰"].contains(&corner.text.as_str()), "row {row}");
                assert_eq!(corner.foreground, Color::Ansi(AnsiColor::Magenta));
            }
            counted(&package, tip, 1);
            let rang = terminal.host_signals().contains(&HostSignal::Bell);
            assert!(!rang, "a tip never rings");
            collapsed::exited(terminal);
            package.assert_clean();
        }
    }
}

/// TST-09 (Monitor): a tip names the key its command has: with its prefix
/// in Prefixed mode, the one the user bound, and with none bound the tip is
/// left out. With key hints off no tip about a key shows and another does.
/// With `tui.show_tips` off none does.
#[test]
fn tst_09_a_tip_names_the_key_as_bound_and_follows_the_settings() {
    let prefixed: [(&Tip, &[&str], &[&str]); 3] = [
        (
            &JUMP,
            &[
                "Press Ctrl+5 then Ctrl+F to jump to a",
                "session that needs attention",
            ],
            &[
                "Press Ctrl+5 then Ctrl+F to",
                "jump to a session that needs",
                "attention",
            ],
        ),
        (
            &NAME,
            &["Press Ctrl+5 then Ctrl+E to name and colour", "a session"],
            &["Press Ctrl+5 then Ctrl+E to", "name and colour a session"],
        ),
        (
            &LINKS,
            &[
                "Press Ctrl+5 then Ctrl+L to link another",
                "machine and see its sessions here",
            ],
            &[
                "Press Ctrl+5 then Ctrl+L to",
                "link another machine and see",
                "its sessions here",
            ],
        ),
    ];
    for (tip, at_120, at_80) in prefixed {
        for (cols, lines) in [(120, at_120), (80, at_80)] {
            let package = package(STILL, &only(tip, "key_mode = \"prefixed\"\n"));
            let terminal = monitor(&package, cols, &[]);
            until(&terminal, "the tip", |screen| says(screen, lines));
            println!("Prefixed, {cols} columns:\n{}", terminal.screen());
            collapsed::exited(terminal);
            package.assert_clean();
        }
    }

    let package = package(STILL, &only(&JUMP, ""));
    let bindings = package.isolation.climon2_home().join("keybindings.toml");
    let bound = |keys| format!("version = 1\n[bindings]\n\"attention.jump\" = {keys}\n");
    fs::write(&bindings, bound("[\"Ctrl+T\", \"Ctrl+F\"]")).unwrap();
    let terminal = monitor(&package, 120, &[]);
    until(&terminal, "the key bound", |screen| {
        let first = "Press Ctrl+T to jump to a session that needs";
        says(screen, &[first, "attention"])
    });
    collapsed::exited(terminal);
    assert_eq!(count(&package, &JUMP), 1);
    fs::write(&bindings, bound("[]")).unwrap();
    none(&package, "the command has no key", &[]);
    fs::remove_file(&bindings).unwrap();

    set(&package, &format!("{STILL}tui.show_key_hints = false\n"));
    none(&package, "key hints are off", &[]);
    fs::write(file(&package), "version = 1\n").unwrap();
    let terminal = monitor(&package, 120, &[]);
    until(&terminal, "a tip about no key", |screen| {
        says(screen, SNAPSHOT.at_120)
    });
    collapsed::exited(terminal);

    set(&package, &format!("{STILL}tui.show_tips = false\n"));
    fs::write(file(&package), only(&SNAPSHOT, "")).unwrap();
    none(&package, "tips are off", &[]);
    package.assert_clean();
}

/// TST-09 (Monitor): the tip about VS Code's terminal tab shows only in its
/// terminal: not elsewhere, and not in tmux there. On a host too narrow to
/// show it whole it waits, not counted, and shows once there is room.
#[test]
fn tst_09_the_vs_code_tip_shows_only_there_and_only_whole() {
    let package = package(STILL, &only(&TITLE, ""));
    none(&package, "another terminal", &[]);
    none(
        &package,
        "tmux",
        &[VSCODE, ("TMUX", "/tmp/tmux/default,1,0")],
    );

    let mut terminal = monitor(&package, 70, &[VSCODE]);
    until(&terminal, "the empty monitor", |screen| {
        screen.contains("No sessions to show.")
    });
    // The palette's frames come after those the tip would be in.
    terminal.send("\x10").unwrap();
    until(&terminal, "the palette", |screen| {
        screen.contains("Type a command")
    });
    assert_eq!(said(&terminal), [[""; 0]; 0], "too narrow");
    assert_eq!(count(&package, &TITLE), 0);
    terminal.send(collapsed::ESCAPE).unwrap();
    terminal.resize(ROWS, 120).unwrap();
    until(&terminal, "the tip", |screen| says(screen, TITLE.at_120));
    counted(&package, &TITLE, 1);
    collapsed::exited(terminal);
    package.assert_clean();
}

/// TST-09 (Fault): a tip stays for eight seconds, even with
/// `tui.animation_ms.toast_hold` at 0, or until a click. Either way no
/// other tip comes in that run.
#[test]
fn tst_09_a_tip_holds_eight_seconds_or_until_a_click() {
    if archive() {
        return;
    }
    let settings = format!("{STILL}tui.animation_ms.toast_hold = 0\n");
    let package = package(&settings, "version = 1\nfirst_run_hint_shown = true\n");
    let shown = || TIPS.map(|tip| count(&package, tip)).iter().sum::<u16>();
    for (clicked, times) in [(false, 1), (true, 2)] {
        let (mut terminal, clock) = stopped(&package);
        until(&terminal, "a tip", |screen| toasts(screen).len() == 1);
        // The host can show a tip before the monitor knows that it has
        // written it, from when the tip holds: then it counts the tip (#2541).
        give_up::wait_for("the tip counted", || (shown() == times).then_some(()));
        let tip = toasts(&terminal.screen());
        if clicked {
            let corner = (usize::from(ROWS) - 3, 100);
            collapsed::click(&mut terminal, corner);
        } else {
            clock.set(7_999);
            // The palette opens over the tip, which still shows.
            terminal.send("\x10").unwrap();
            until(&terminal, "the palette", |screen| {
                screen.contains("Type a command")
            });
            assert_eq!(toasts(&terminal.screen()), tip);
            terminal.send(collapsed::ESCAPE).unwrap();
            clock.set(8_000);
        }
        until(&terminal, "the tip gone", |screen| {
            toasts(screen).is_empty()
        });
        clock.set(60_000);
        toggled(&mut terminal);
        let said = said(&terminal);
        assert_eq!(said.len(), 2, "the tip and the bell's notice: {said:?}");
        collapsed::exited(terminal);
    }
    assert_eq!(shown(), 2);
    package.assert_clean();
}

/// TST-10 (Fault): a tip is counted once, as soon as its full text is on
/// the host, and not before: not while its border draws, nor when it is
/// dismissed or the monitor exits by then. The count is kept across
/// restarts, the counts of the other tips and of one this release does not
/// know with it.
#[test]
fn tst_10_a_tip_is_counted_once_its_full_text_is_on_the_host() {
    if archive() {
        return;
    }
    let saved = only(&NAME, "tip_of_a_later_release_shown = 7 # kept\n");
    let package = package("", &saved);
    for dismissed in [false, true] {
        let (mut terminal, clock) = stopped(&package);
        clock.set(DRAWING);
        until(&terminal, "the border half drawn", |screen| {
            screen.contains('╭') || screen.contains('╮') || screen.contains('╯')
        });
        if dismissed {
            collapsed::click(&mut terminal, (usize::from(ROWS) - 3, 100));
            // The palette opening shows that the click before it was taken.
            terminal.send("\x10").unwrap();
            until(&terminal, "the palette", |screen| {
                screen.contains("Type a command")
            });
            terminal.send(collapsed::ESCAPE).unwrap();
            clock.set(20_000);
            until(&terminal, "the toast gone", |screen| {
                !screen.contains(['╭', '╮', '╰', '╯', '│'])
            });
        }
        let received = String::from_utf8_lossy(&terminal.received()).into_owned();
        assert!(!received.contains("Press Ctrl+E"), "its text showed");
        collapsed::exited(terminal);
        assert_eq!(preferences(&package), saved, "dismissed: {dismissed}");
    }

    let (terminal, clock) = stopped(&package);
    clock.set(HOLDING);
    until(&terminal, "the tip", |screen| says(screen, NAME.at_120));
    counted(&package, &NAME, 1);
    collapsed::exited(terminal);
    let once = format!("{saved}{} = 1\n", NAME.field);
    assert_eq!(preferences(&package), once);

    let (terminal, clock) = stopped(&package);
    clock.set(HOLDING);
    until(&terminal, "the tip again", |screen| {
        says(screen, NAME.at_120)
    });
    counted(&package, &NAME, 2);
    collapsed::exited(terminal);
    let twice = format!("{saved}{} = 2\n", NAME.field);
    assert_eq!(preferences(&package), twice);
    none(&package, "it has shown twice", &[]);
    package.assert_clean();
}

/// TST-10 (Monitor) with SET-06 and SET-07: a missing file counts as no tip
/// shown, and so does a broken one, which the count then replaces, keeping
/// a backup; a count that is no number of times is the default, 0. A file
/// that cannot be read may count any of them, so no tip shows and it is
/// left alone.
#[test]
fn tst_10_a_missing_or_broken_file_counts_none_and_an_unreadable_one_shares_no_tip() {
    // Key hints off leave one tip, and no first-run toast. A notice holds
    // for one frame, and the tip comes after it.
    let package = Package::new();
    let settings = "tui.show_key_hints = false\ntui.animation_ms.toast_hold = 0\n";
    set(&package, &format!("{STILL}{settings}"));
    let backup = file(&package).with_extension("toml.1.bak");
    let broken = "not = [toml";
    let bad = format!("version = 1\n{} = \"often\"\n", SNAPSHOT.field);
    for (saved, kept) in [(None, false), (Some(broken), true), (Some(&bad), true)] {
        let _ = fs::remove_file(file(&package));
        if let Some(saved) = saved {
            fs::write(file(&package), saved).unwrap();
        }
        let terminal = monitor(&package, 120, &[]);
        let notice = |toast: &Vec<String>| toast[0].starts_with("Monitor preferences: ");
        until(&terminal, "the tip", |screen| says(screen, SNAPSHOT.at_120));
        counted(&package, &SNAPSHOT, 1);
        assert_eq!(said(&terminal).iter().any(notice), kept, "{saved:?}");
        collapsed::exited(terminal);
        assert_eq!(backup.exists(), saved == Some(broken), "{saved:?}");
        if backup.exists() {
            assert_eq!(fs::read_to_string(&backup).unwrap(), broken);
            fs::remove_file(&backup).unwrap();
        }
    }

    fs::remove_file(file(&package)).unwrap();
    fs::create_dir(file(&package)).unwrap();
    let mut terminal = monitor(&package, 120, &[]);
    give_up::wait_for("the notice", || (!said(&terminal).is_empty()).then_some(()));
    // The palette's frames come after those the tip would be in.
    terminal.send("\x10").unwrap();
    until(&terminal, "the palette", |screen| {
        screen.contains("Type a command")
    });
    let said = said(&terminal);
    let [notice] = &said[..] else {
        panic!("{said:?}");
    };
    assert!(
        notice[0].starts_with("Monitor preferences: cannot read"),
        "{said:?}"
    );
    terminal.send(collapsed::ESCAPE).unwrap();
    until(&terminal, "the palette closed", |screen| {
        !screen.contains("Type a command")
    });
    collapsed::exited(terminal);
    assert!(file(&package).is_dir());
    package.assert_clean();
}

/// TST-09 (Fault): a session's toast takes the place of a tip at once, with
/// its bell, and the tip does not come back in that run.
#[test]
fn tst_09_a_sessions_toast_takes_a_tips_place() {
    if archive() {
        return;
    }
    let package = package(STILL, &only(&LINKS, ""));
    collapsed::session(&package, "Alpha", "working", &[]);
    let (mut terminal, clock) = stopped(&package);
    // What sessions do is drawn as the clock moves on, a frame's time after
    // the last. A millisecond a look leaves the tip's hold far from over.
    let mut now = 0;
    let mut tick = || {
        now += 1;
        clock.set(now);
    };
    // Alpha is the only session yet, so the one selected: going to a
    // session would dismiss a tip over it, as it does any toast.
    until(&terminal, "Alpha controlled, beside the tip", |screen| {
        tick();
        look::names(screen, "Alpha")
            && look::header(screen).contains("Controlling")
            && says(screen, LINKS.at_120)
    });
    let script = "printf '\\033]7501;state=working\\033\\\\\\033]2;Builder\\007'; \
                  until [ -e \"$HOME/finish\" ]; do if [ -e \"$HOME/asks\" ]; then \
                  rm \"$HOME/asks\"; printf '\\033]7501;state=blocked\\033\\\\'; fi; sleep 0.05; done";
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let output = scripted_to(&package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    fs::write(package.isolation.home().join("asks"), b"").unwrap();
    until(&terminal, "the session's toast", |screen| {
        tick();
        toasts(screen) == [["Builder"]]
    });
    let bells = || {
        let signals = terminal.host_signals();
        let bells = signals.iter().filter(|signal| **signal == HostSignal::Bell);
        bells.count()
    };
    give_up::wait_for("its bell", || (bells() == 1).then_some(()));
    clock.set(20_000);
    until(&terminal, "it gone", |screen| toasts(screen).is_empty());
    clock.set(60_000);
    toggled(&mut terminal);
    let said = said(&terminal);
    let [tip, builder, bell] = &said[..] else {
        panic!("{said:?}");
    };
    assert!(tip == LINKS.at_120 && *builder == ["Builder"], "{said:?}");
    assert!(bell[0].starts_with("Bell o"), "{said:?}");
    assert_eq!(count(&package, &LINKS), 1);
    collapsed::exited(terminal);
    collapsed::finished(&package);
}
