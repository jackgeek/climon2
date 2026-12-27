//! #2071 (spec #1455): the label, key and settings cases of the packaged
//! monitor that no other suite has: what a label says of its session's
//! machine and what a narrow host drops before it (LNK-09), how a letter's
//! two cases bind (KEY-02), the prefix shown as its digit wherever it shows
//! (KEY-12), what unknown settings and no colour change (SET-02), and the
//! status bar items dropped from the end as the host narrows (CHR-15).
//! Nothing here needs a test hook, so every test also runs against a
//! release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Cell, Color, Options, Terminal, dialog::palette as open_palette, give_up,
};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use std::{fs, path::Path};
use support::{
    NO_TIPS, Package, assert_released, outer, outer_with,
    pair::{HUB_COLS, HUB_ROWS as ROWS, framed_monitor, leave},
    recorder::sizes_loop,
    remote::{enter, finish, kept_with, linked, received_by},
};

const COLS: u16 = 120;
/// A host whose toasts, at most 40% of it wide, show each of these whole.
const WIDE: u16 = 160;
/// The narrowest host that shows a [`sized`] session's size, framed or not:
/// a session is never less than two columns wide.
const NARROWEST: [u16; 2] = [5, 6];
const HINT: &str = "Ctrl+P: Commands";
/// Escape for a dialog, then a focus report that nothing takes: a lone
/// Escape waits for the byte after it.
const ESCAPE: &str = "\x1b\x1b[I";
/// What a monitor that has shown its first-run toast saved.
const SHOWN: &str = "version = 1\nfirst_run_hint_shown = true\n";

/// Saves the preferences `saved` and the settings `settings`, toasts held
/// for as long as they can be, with patient deadlines for a loaded host.
fn configure(package: &Package, saved: &str, settings: &str) {
    let home = package.isolation.climon2_home();
    fs::write(home.join("monitor-preferences.toml"), saved).unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!(
        "{NO_TIPS}{settings}\n[tui.animation_ms]\ntoast_hold = 5000\n\
         [monitor.limits.deadlines]\n{deadlines}\n"
    );
    fs::write(home.join("config.toml"), config).unwrap();
}

/// `c2 monitor` on its own host, `cols` wide.
fn monitor(package: &Package, cols: u16) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, ROWS, cols).unwrap()
}

/// A kept session titled `title`, held at Running, that shows `size` and
/// its terminal's rows and columns alone on its screen, and takes the title
/// written to `$HOME/title`, until `$HOME/finish` exists. Its ID.
fn sized(package: &Package, options: &[&str], title: &str) -> String {
    let retitled = "if [ -e \"$HOME/title\" ]; then \
                    printf '\\033]2;%s\\007' \"$(cat \"$HOME/title\")\"; rm \"$HOME/title\"; fi";
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; {}",
        sizes_loop("size", "", retitled)
    );
    kept_with(package, options, &script)
}

/// Has the [`sized`] session of `package` take the title `title`.
fn retitle(package: &Package, title: &str) {
    let home = package.isolation.home();
    fs::write(home.join("title.new"), title).unwrap();
    fs::rename(home.join("title.new"), home.join("title")).unwrap();
}

/// A kept session titled `title`, held at Running, that appends every byte
/// it receives to `$HOME/<title>.got` until `$HOME/finish` exists.
fn recording(package: &Package, options: &[&str], title: &str) {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & printf RAW; \
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done; kill $!"
    );
    kept_with(package, options, &script);
}

/// Waits until `shown` holds of `terminal`, a failure showing its screen.
fn until(terminal: &Terminal, what: &str, shown: impl Fn(&Terminal) -> bool) {
    give_up::until(|gave_up| {
        if shown(terminal) {
            return Some(());
        }
        assert!(!gave_up, "{what} never held:\n{}", terminal.screen());
        None
    });
}

fn shows(terminal: &Terminal, text: &str) {
    until(terminal, text, |terminal| terminal.screen().contains(text));
}

/// Closes the dialog that shows `text`.
fn closes(terminal: &mut Terminal, text: &str) {
    terminal.send(ESCAPE).unwrap();
    until(terminal, &format!("{text:?} gone"), |terminal| {
        !terminal.screen().contains(text)
    });
}

/// Exits a monitor whose prefix is the byte `prefix` with it and X.
fn exits(mut terminal: Terminal, prefix: &str) {
    terminal.send(format!("{prefix}x")).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0, "{}", terminal.screen());
}

/// Whether `terminal`'s top row is `expected`, and the [`sized`] session
/// under it, in a frame if `framed`, says that it is as large as its host
/// lets it be: so this row was drawn for the size the host has now.
fn header_is(terminal: &Terminal, (cols, framed): (u16, bool), expected: &str) -> bool {
    let screen = terminal.screen();
    let mut lines = screen.lines();
    let top = lines.next().unwrap_or_default().trim_end();
    let (over, beside) = [(1, 0), (5, 4)][usize::from(framed)];
    let shown: String = lines.collect();
    let shown: String = shown.chars().filter(char::is_ascii_alphanumeric).collect();
    let margin = [0, 1][usize::from(framed)];
    top == format!("{:margin$}{expected}", "").trim_end()
        && shown == format!("size{}{}", ROWS - over, cols - beside)
}

/// Makes the host `cols` wide, and waits until its header is `expected`.
fn narrowed(terminal: &mut Terminal, (cols, framed): (u16, bool), expected: &str) {
    terminal.resize(ROWS, cols).unwrap();
    let what = format!("{expected:?} on {cols} columns, framed: {framed}");
    until(terminal, &what, |terminal| {
        header_is(terminal, (cols, framed), expected)
    });
}

fn cells(text: &str) -> usize {
    text.chars().count()
}

/// `text` in `width` cells, its end cut with `…` where it is longer.
fn cut(text: &str, width: usize) -> String {
    if cells(text) <= width {
        return text.to_owned();
    }
    let kept: String = text.chars().take(width - 1).collect();
    format!("{kept}…")
}

/// `left`, then `right` against the end of a row `width` cells wide.
fn apart(left: &str, right: &str, width: usize) -> String {
    let room = width - cells(right);
    format!("{left:<room$}{right}")
}

/// The label, status and control of a header's slots (chrome.md, "The
/// header"), then the key mode, each prefix of them that a narrow host may
/// keep: from all four to the label alone.
fn slots(label: &str, status: &str, control: &str) -> [String; 4] {
    let status = format!("{label}   {:<18}", format!(" {status} "));
    let control = format!("{status}   {control:<15}");
    [
        format!("{control}   Direct  "),
        control,
        status,
        label.to_owned(),
    ]
}

/// LNK-09 (Monitor): with chrome on and off, the label in the header is the
/// session's name and title, or its title alone, for a session of this
/// machine and one of a relay alike, with nothing of the machine: the links
/// slot at the row's other end names that. The names and titles are each
/// session's own, so the whole row is compared.
#[test]
fn lnk_09_no_label_names_a_machine_and_the_links_slot_does() {
    let (hub, relay) = linked(&["yak"]);
    // Titles no other's search finds.
    let sessions = [
        (&hub, &["--name", "Quartz"][..], "fjord", "Quartz • fjord"),
        (&hub, &[], "Jukebox", "Jukebox"),
        (
            &relay.package,
            &["--name", "Zephyr"],
            "glyph",
            "Zephyr • glyph",
        ),
        (&relay.package, &[], "Wombat", "Wombat"),
    ];
    for (package, options, title, _) in sessions {
        sized(package, options, title);
    }
    let mut monitor = framed_monitor(&hub);
    monitor.send(ESCAPE).unwrap();
    for framed in [true, false] {
        for (package, _, title, label) in sessions {
            enter(&mut monitor, title);
            let remote = !std::ptr::eq(package, &raw const hub);
            let links = ["●○ local", "○● yak"][usize::from(remote)];
            let [slots, ..] = slots(label, "Running", "Controlling");
            let width = usize::from(HUB_COLS) - 2 * usize::from(framed);
            let row = apart(&slots, &format!("{links}   {HINT}"), width);
            until(&monitor, &row, |monitor| {
                header_is(monitor, (HUB_COLS, framed), &row)
            });
        }
        monitor.send("\x10toggle chrome\r").unwrap();
    }
    leave(monitor);
    finish(&hub);
    relay.stop();
    hub.assert_clean();
}

/// LNK-09 and CHR-02 (Monitor): as the host narrows, with chrome on and
/// off, a relay's named session's header gives up the hint first, then the
/// links slot, its machine's name before its marks, then the key mode, the
/// control and the status; last its label is cut from its end, the title
/// first and the name last. Each is there on the least host it fits and
/// gone on one a column narrower.
#[test]
fn lnk_09_a_narrow_host_drops_the_machine_before_the_label() {
    let (hub, relay) = linked(&["yak"]);
    let label = "Zephyr • glyph";
    sized(&relay.package, &["--name", "Zephyr"], "glyph");
    let mut monitor = framed_monitor(&hub);
    monitor.send(ESCAPE).unwrap();
    enter(&mut monitor, "glyph");
    let [mode, control, status, _] = slots(label, "Running", "Controlling");
    let whole = format!("○● yak   {HINT}");
    // Each form of the row, from the widest: what is at its left, and at
    // its right end.
    let forms = [
        (&mode, whole.as_str()),
        (&mode, "○● yak"),
        (&mode, "○●"),
        (&mode, ""),
        (&control, ""),
        (&status, ""),
    ];
    for framed in [true, false] {
        let margins = 2 * usize::from(framed);
        let mut narrows = |width: usize, row: &str| {
            let cols = u16::try_from(width + margins).unwrap();
            narrowed(&mut monitor, (cols, framed), row);
        };
        for (at, (left, right)) in forms.into_iter().enumerate() {
            let gap = 3 * usize::from(!right.is_empty());
            let least = cells(left) + gap + cells(right);
            narrows(least, &apart(left, right, least));
            let (left, right) = forms
                .get(at + 1)
                .map_or((label, ""), |next| (next.0, next.1));
            narrows(least - 1, &apart(left, right, least - 1));
        }
        let narrowest = usize::from(NARROWEST[usize::from(framed)]);
        for width in (narrowest - margins..=cells(label)).rev() {
            narrows(width, &cut(label, width));
        }
        monitor.resize(ROWS, HUB_COLS).unwrap();
        monitor.send("\x10toggle chrome\r").unwrap();
    }
    leave(monitor);
    relay.stop();
    hub.assert_clean();
}

/// LNK-09 and CHR-02 (Monitor): with a lost session of this machine
/// selected, whose error the header shows, a narrowing host drops the hint
/// first, then clips the error away from its end, then drops the links
/// slot, before anything of the label goes.
#[test]
fn lnk_09_the_error_goes_after_the_hint_and_before_the_links_slot() {
    let (hub, relay) = linked(&["yak"]);
    sized(&hub, &["--name", "Quartz"], "fjord");
    let mut monitor = framed_monitor(&hub);
    monitor.send(ESCAPE).unwrap();
    enter(&mut monitor, "fjord");
    let links = "●○ local";
    let whole = format!("{links}   {HINT}");
    // Shown first: a session lost before its screen came has no history, and
    // so no control slot.
    let [shown, ..] = slots("Quartz • fjord", "Running", "Controlling");
    let shown = apart(&shown, &whole, usize::from(HUB_COLS) - 2);
    until(&monitor, &shown, |monitor| {
        header_is(monitor, (HUB_COLS, true), &shown)
    });
    let daemon = i32::try_from(hub.metadata().daemon_pid).unwrap();
    kill(Pid::from_raw(daemon), Signal::SIGKILL).unwrap();
    let [left, ..] = slots("Quartz • fjord", "Disconnected", "Read-only");
    // Once its first retry has found the session gone, which stays so.
    let error = "Session no longer exists";
    let mut row_is = |width: usize, right: &str, shown: &str| {
        let cols = u16::try_from(width + 2).unwrap();
        monitor.resize(ROWS, cols).unwrap();
        let row = apart(&format!("{left}   {shown}"), right, width);
        until(&monitor, &format!("{row:?}"), |monitor| {
            monitor.row(0).trim_end() == format!(" {row}").trim_end()
        });
    };
    // The error's gap before it is the row's own, the one after it the
    // links slot's.
    let least = |right: &str| cells(&left) + 3 + cells(error) + 3 + cells(right);
    row_is(least(&whole), &whole, error);
    row_is(least(&whole) - 1, links, error);
    row_is(least(links), links, error);
    for dropped in 1..=cells(error) {
        let shown: String = error.chars().take(cells(error) - dropped).collect();
        row_is(least(links) - dropped, links, &shown);
    }
    // The links slot takes the last of the error's gaps, then goes.
    let bare = cells(&left) + 3 + cells(links);
    row_is(bare, links, "");
    row_is(bare - 1, "●○", "");
    leave(monitor);
    relay.stop();
    // Listing removes the lost session's metadata.
    assert!(hub.list().is_empty());
    hub.assert_clean();
}

/// CHR-15 (Monitor): with `tui.status_bar.items` set, a host narrowed one
/// column at a time, with chrome on and off, drops the items from the end
/// of the list, one at a time and only once the rest do not fit; the first
/// alone is then cut with `…`. An item with no width takes its content's:
/// a longer or shorter title, or the other key mode's name, moves the items
/// after it and drops the last ones or brings them back.
#[test]
fn chr_15_items_go_from_the_end_of_the_list_as_the_host_narrows() {
    let package = Package::new();
    let items = "[[tui.status_bar.items]]\nitem = \"label\"\n\
                 [[tui.status_bar.items]]\nitem = \"status\"\nwidth = 12\n\
                 [[tui.status_bar.items]]\nitem = \"key_mode\"\n\
                 [[tui.status_bar.items]]\nitem = \"control\"\n";
    configure(&package, SHOWN, items);
    let title = "Alphabetical";
    sized(&package, &[], title);
    let mut terminal = monitor(&package, COLS);
    let whole = "Alphabetical    Running       Direct   Controlling";
    let forms = [
        whole,
        "Alphabetical    Running       Direct",
        // The status's set width is its cells, blanks included.
        "Alphabetical    Running    ",
        title,
    ];
    for framed in [true, false] {
        let margins = 2 * usize::from(framed);
        let narrowest = usize::from(NARROWEST[usize::from(framed)]);
        for width in (narrowest - margins..=cells(whole) + 1).rev() {
            let fits = forms.iter().find(|form| cells(form) <= width);
            let row = fits.map_or_else(|| cut(title, width), |form| (*form).to_owned());
            let cols = u16::try_from(width + margins).unwrap();
            narrowed(&mut terminal, (cols, framed), &row);
        }
        terminal.resize(ROWS, COLS).unwrap();
        until(&terminal, whole, |terminal| {
            header_is(terminal, (COLS, framed), whole)
        });
        terminal.send("\x10toggle chrome\r").unwrap();
    }

    // The whole row and no more, inside the band's two margins.
    let host = (u16::try_from(cells(whole) + 2).unwrap(), true);
    narrowed(&mut terminal, host, whole);
    for (title, row) in [
        ("Alphabetical!", "Alphabetical!    Running       Direct"),
        ("Al", "Al    Running       Direct   Controlling"),
    ] {
        retitle(&package, title);
        until(&terminal, row, |terminal| header_is(terminal, host, row));
    }
    retitle(&package, title);
    until(&terminal, whole, |terminal| {
        header_is(terminal, host, whole)
    });
    for (key, row) in [
        ("2", "Alphabetical    Running       Prefixed"),
        ("1", whole),
    ] {
        terminal.send(format!("\x1d{key}")).unwrap();
        until(&terminal, row, |terminal| header_is(terminal, host, row));
    }
    exits(terminal, "\x1d");
    finish(&package);
    package.assert_clean();
}

/// The row of the open key bindings screen for the command `name`, its
/// blanks single.
fn bindings_row(terminal: &Terminal, name: &str) -> String {
    let screen = terminal.screen();
    // The search's field, in brackets, holds the name too.
    let mut rows = screen.lines().filter(|line| !line.contains("[ "));
    let row = rows.find(|line| line.contains(name));
    let words: Vec<_> = row.unwrap_or_default().split_whitespace().collect();
    words.join(" ")
}

/// KEY-02 (Monitor): with `r` saved for Toggle bell and `Shift+R` for
/// Monitor links, the prefix then `r` runs the one and then `R` the other,
/// and the key bindings screen shows them as `R` and `Shift+R`. The prefix
/// then `j` or `J`, bound to nothing, reaches the session as typed. With
/// `R` and `r` saved for the two, one key, the screen says that they share
/// it, both have their defaults, and the prefix then either letter reaches
/// the session.
#[test]
fn key_02_a_letters_two_spellings_are_one_key_and_shift_makes_another() {
    let package = Package::new();
    configure(&package, SHOWN, "");
    recording(&package, &[], "Keys");
    let home = package.isolation.climon2_home();
    let save = |bell: &str, links: &str| {
        let text = format!(
            "version = 1\n[bindings]\n\"bell.toggle\" = \"{bell}\"\n\"links.open\" = \"{links}\"\n"
        );
        fs::write(home.join("keybindings.toml"), text).unwrap();
    };
    let links = " links ";
    // The screen cuts the rest: `bell.toggle and links.open`.
    let problem = "Saved key bindings: bell.toggle and links.open both use R; \
                   using defaults for bell.toggle";
    let bell_off = || {
        let saved = fs::read_to_string(home.join("monitor-preferences.toml")).unwrap();
        saved.contains("bell = false")
    };
    let ready = |terminal: &Terminal| {
        shows(terminal, "RAW");
        shows(terminal, "Controlling");
    };

    save("r", "Shift+R");
    let mut terminal = monitor(&package, COLS);
    ready(&terminal);
    terminal.send("\x1dR").unwrap();
    shows(&terminal, links);
    assert!(!bell_off());
    closes(&mut terminal, links);
    terminal.send("\x1dr").unwrap();
    until(&terminal, "the bell off", |_| bell_off());
    assert!(!terminal.screen().contains(links), "{}", terminal.screen());
    terminal.send("\x1dj\x1dJ").unwrap();
    received_by(&package, "Keys", b"\x1dj\x1dJ");
    terminal.send("\x02").unwrap();
    for (name, keys) in [
        ("Toggle bell", "Ctrl+5 then R"),
        ("Monitor links", "Ctrl+5 then Shift+R"),
    ] {
        // The screen lists what its search finds.
        terminal.send(name).unwrap();
        until(&terminal, name, |terminal| {
            let row = bindings_row(terminal, name);
            row.contains(&format!("{name} {keys} {keys} saved"))
        });
        terminal.send("\x7f".repeat(name.len())).unwrap();
    }
    assert!(!terminal.screen().contains("both use"));
    closes(&mut terminal, " key bindings ");
    exits(terminal, "\x1d");

    save("R", "r");
    let mut terminal = monitor(&package, COLS);
    ready(&terminal);
    terminal.send("\x1dr\x1dR").unwrap();
    received_by(&package, "Keys", b"\x1dj\x1dJ\x1dr\x1dR");
    terminal.send("\x02").unwrap();
    shows(&terminal, problem);
    for row in [
        "Toggle bell default",
        "Monitor links Ctrl+L Ctrl+5 then Ctrl+L default",
    ] {
        let name = &row[..11];
        terminal.send(name).unwrap();
        until(&terminal, row, |terminal| {
            bindings_row(terminal, name).contains(row)
        });
        terminal.send("\x7f".repeat(name.len())).unwrap();
    }
    closes(&mut terminal, " key bindings ");
    terminal.send("\x0c").unwrap();
    shows(&terminal, links);
    closes(&mut terminal, links);
    exits(terminal, "\x1d");
    finish(&package);
    package.assert_clean();
}

/// The open palette's entry `name` with its keys, its blanks single.
fn palette_entry(terminal: &Terminal, name: &str) -> Option<String> {
    let entries = open_palette(&terminal.screen())?.entries.into_iter();
    let mut entries = entries.map(|(_, text)| text);
    let entry = entries.find(|text| text.starts_with(name))?;
    Some(entry.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// KEY-12 (Monitor): `client.escape_prefix` set to `Ctrl+]`, `Ctrl+^` or
/// `Ctrl+_`, or to `Ctrl+5`, `Ctrl+6` or `Ctrl+7`, is the same key, the one
/// that sends that byte, and shows as the digit in the first-run toast, the
/// palette's hint, the palette, the `No command on` notice, the key
/// bindings screen and the drawers-hidden notice, in Prefixed mode and
/// wherever Direct mode names it; the bracket spelling shows nowhere.
#[test]
fn key_12_the_prefix_shows_as_its_digit_however_it_is_set() {
    let package = Package::new();
    for (bracket, digit, byte) in [
        ("Ctrl+]", "Ctrl+5", "\x1d"),
        ("Ctrl+^", "Ctrl+6", "\x1e"),
        ("Ctrl+_", "Ctrl+7", "\x1f"),
    ] {
        for spelling in [bracket, digit] {
            let set = format!("client.escape_prefix = \"{spelling}\"");
            let says = |terminal: &Terminal, text: &str| {
                shows(terminal, text);
                let screen = terminal.screen();
                assert!(!screen.contains(bracket), "{spelling}:\n{screen}");
            };
            configure(&package, "version = 1\nkey_mode = \"prefixed\"\n", &set);
            let mut terminal = monitor(&package, WIDE);
            says(
                &terminal,
                &format!("│ Press {digit} then Ctrl+P for commands │"),
            );
            says(&terminal, &format!("{digit} then {HINT}"));
            terminal.send(format!("{byte}\x10")).unwrap();
            let entry = format!("Command palette {digit} then Ctrl+P");
            until(&terminal, &entry, |terminal| {
                palette_entry(terminal, "Command palette").as_ref() == Some(&entry)
            });
            let notice = format!("│ No command on {digit} then W │");
            // A notice identical to one shown or waiting is not said twice.
            give_up::retrying(&notice, |again| {
                if again {
                    terminal.send(format!("{byte}w")).unwrap();
                }
                terminal.screen().contains(&notice).then_some(())
            });
            says(&terminal, &notice);
            terminal.send(ESCAPE).unwrap();
            until(&terminal, "no palette", |terminal| {
                open_palette(&terminal.screen()).is_none()
            });
            terminal.send(format!("{byte}\x02")).unwrap();
            says(&terminal, &format!("Prefix {digit}"));
            says(&terminal, &format!("{digit} then Ctrl+P"));
            closes(&mut terminal, " key bindings ");

            terminal.send(format!("{byte}1")).unwrap();
            until(&terminal, "Direct mode's hint", |terminal| {
                let row = terminal.row(0);
                row.contains("Direct") && row.trim_end().ends_with(&format!("  {HINT}"))
            });
            terminal.send("\x10").unwrap();
            let entry = format!("Prefixed keys mode {digit} then 2");
            until(&terminal, &entry, |terminal| {
                palette_entry(terminal, "Prefixed keys mode").as_ref() == Some(&entry)
            });
            assert!(!terminal.screen().contains(bracket));
            exits(terminal, byte);

            let hidden = format!("{SHOWN}key_mode = \"prefixed\"\ndrawers_hidden = true\n");
            configure(&package, &hidden, &set);
            let terminal = monitor(&package, WIDE);
            let notice = format!("│ Drawers hidden: {digit} then Ctrl+O shows them │");
            says(&terminal, &notice);
            exits(terminal, byte);
        }
    }
    package.assert_clean();
}

/// The colours a host answers with: a grey foreground on black.
const REPLIES: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [0, 0, 0])];

/// `c2 monitor`, with `environment` before it, on a host that answers its
/// colours and takes 24-bit colour, once it controls the [`recording`]
/// session `label` names.
fn coloured(package: &Package, environment: &str, label: &str) -> Terminal {
    let options = Options {
        colours: REPLIES,
        ..Options::default()
    };
    let command = format!("COLORTERM=truecolor {environment} c2 monitor");
    let bash = Path::new("/bin/bash");
    let terminal = outer_with(package, bash, &command, (ROWS, COLS), options);
    until(&terminal, "the session controlled", |terminal| {
        let screen = terminal.screen();
        screen.starts_with(label) && screen.contains("Controlling") && screen.contains("RAW")
    });
    terminal
}

/// SET-02 (Monitor): a status no release has, a field a style does not have
/// and a `tui.keys.bindings` table, whatever they hold, change nothing: the
/// monitor starts, `Running` takes the bold set for it and keeps its
/// default green, the key mode its default cyan, and each key the table
/// names does what it did.
#[test]
fn set_02_unknown_names_are_ignored_and_fields_left_out_are_defaults() {
    let package = Package::new();
    let settings = "tui.future = 1\n\
                    [tui.theme.status]\nsleeping = { color = \"nope\" }\n\
                    running = { bold = true, future = 1 }\n\
                    [tui.keys]\nfuture = 1\n\
                    [tui.keys.bindings]\npalette = \"Ctrl+T\"\nexit = \"Ctrl+C\"\n\
                    \"session.delete\" = 5";
    configure(&package, &format!("{SHOWN}chrome = false\n"), settings);
    recording(&package, &[], "Keys");
    let mut terminal = coloured(&package, "", "Keys");
    let drawn = |terminal: &Terminal, text: &str, colour, bold| {
        let row = terminal.cells(0);
        let line: String = row.iter().map(|cell| cell.text.as_str()).collect();
        line.find(text).is_some_and(|at| {
            row[at..at + text.len()]
                .iter()
                .all(|cell| (cell.foreground, cell.rendition.bold) == (Color::Ansi(colour), bold))
        })
    };
    until(&terminal, "the header's styles", |terminal| {
        drawn(terminal, "Running", AnsiColor::Green, true)
            && drawn(terminal, "Direct", AnsiColor::Cyan, false)
    });
    // Ctrl+T, the table's key for the palette, and Ctrl+C, for exit, are
    // the session's.
    terminal.send("\x14\x03").unwrap();
    received_by(&package, "Keys", b"\x14\x03");
    terminal.send("\x10").unwrap();
    until(&terminal, "the palette and its key", |terminal| {
        palette_entry(terminal, "Command palette").as_deref() == Some("Command palette Ctrl+P")
    });
    terminal.send("\x1dx").unwrap();
    assert_released(&package, &mut terminal, 0);
    finish(&package);
    package.assert_clean();
}

/// SET-02 and CHR-10 (Monitor): with `NO_COLOR` set, or `tui.color`
/// `"never"`, the monitor asks its host for no colour and draws none,
/// though the host would answer: neither a status's, the header's or the
/// drawer tint's `color`, nor the session's own. The bold set beside a
/// colour stays, the status bar is reversed and the small drawer has its
/// edge. With `NO_COLOR` empty it asks for each colour once and draws them.
#[test]
fn set_02_without_colour_none_is_asked_for_and_styles_stay() {
    let package = Package::new();
    let options = ["--name", "api", "--color", "green"];
    recording(&package, &options, "Keys");
    let settings = "[tui.theme.status]\nrunning = { color = \"red\", bold = true }\n\
                    [tui.theme.bar]\nmode = { color = \"magenta\", bold = true }\n\
                    [tui.theme.drawer]\nbackground = \"blue\"\n";
    for (environment, color, asked) in [
        ("NO_COLOR=1", "auto", 0),
        ("", "never", 0),
        ("NO_COLOR=", "auto", 1),
    ] {
        let settings = format!("tui.color = \"{color}\"\n{settings}");
        configure(&package, &format!("{SHOWN}chrome = false\n"), &settings);
        let mut terminal = coloured(&package, environment, "api • Keys");
        terminal.send("\x13").unwrap();
        let what = format!("the drawer and its styles, {environment} {color}");
        until(&terminal, &what, |terminal| {
            styled(terminal, asked > 0) == Some(true)
        });

        // Each of the 16 palette colours, the foreground and the background.
        let written = terminal.received();
        let count = |query: &[u8]| {
            let mut windows = written.windows(query.len());
            windows.by_ref().filter(|window| *window == query).count()
        };
        assert_eq!(count(b"\x1b]4;"), 16 * asked, "{what}");
        for query in ["\x1b]10;?", "\x1b]11;?"] {
            assert_eq!(count(query.as_bytes()), asked, "{what}: {query:?}");
        }
        assert_eq!(count(b"\x1b[?1036$p"), 1, "{what}: its other queries");
        terminal.send("\x1dx").unwrap();
        assert_released(&package, &mut terminal, 0);
    }
    finish(&package);
    package.assert_clean();
}

/// The cells of the header's `text` on `terminal`, and the column they
/// start at.
fn part(terminal: &Terminal, text: &str) -> Option<(usize, Vec<Cell>)> {
    let top = terminal.cells(0);
    let line: String = top.iter().map(|cell| cell.text.as_str()).collect();
    let at = cells(&line[..line.find(text)?]);
    Some((at, top[at..at + cells(text)].to_vec()))
}

/// Whether `terminal` shows the small drawer beside the session, and the
/// status bar over both as the scenario's settings say, the status and the
/// key mode bold: with `colour`, each part in its own colour and the bar on
/// the tint; without, no colour in any cell, the bar reversed, and the
/// drawer's edge down to the host's last row in place of the tint. `None`
/// while the bar is not whole.
fn styled(terminal: &Terminal, colour: bool) -> Option<bool> {
    let (left, label) = part(terminal, "api • Keys")?;
    let (_, status) = part(terminal, "Running")?;
    let (_, mode) = part(terminal, "Direct")?;
    let (_, hint) = part(terminal, HINT)?;
    let edge = left.checked_sub(1)?;
    let bold = |cell: &Cell| cell.rendition.bold;
    if !(status.iter().all(bold) && mode.iter().all(bold)) {
        return Some(false);
    }
    if colour {
        let tint = Color::Ansi(AnsiColor::Blue);
        let within = |part: &[Cell], colour| {
            let mut colours = part.iter().map(|cell| cell.foreground);
            colours.all(|found| found == Color::Ansi(colour))
        };
        return Some(
            within(&label, AnsiColor::Green)
                && within(&status, AnsiColor::Red)
                && within(&mode, AnsiColor::Magenta)
                && hint.iter().all(|cell| cell.background == tint),
        );
    }
    let plain = [Color::Default; 2];
    let mut rows = (0..usize::from(ROWS)).map(|row| terminal.cells(row));
    let colourless = rows.all(|row| {
        let mut row = row.iter();
        row.all(|cell| [cell.foreground, cell.background] == plain)
    });
    let reversed = |cell: &Cell| cell.rendition.inverse;
    let mut below = (2..usize::from(ROWS)).map(|row| terminal.cells(row).swap_remove(edge));
    Some(
        colourless
            && label.iter().all(reversed)
            && hint.iter().all(reversed)
            && below.all(|cell| cell.text == "│"),
    )
}

/// SET-02 (Monitor): `NO_COLOR` does not excuse a `tui.color` that is
/// neither `"auto"` nor `"never"`: the monitor says so and exits with the
/// climon2 error code before it writes anything else to its host.
#[test]
fn set_02_an_invalid_color_is_refused_with_no_color_set() {
    let package = Package::new();
    configure(&package, SHOWN, "tui.color = \"Never\"");
    let bash = Path::new("/bin/bash");
    let mut terminal = outer(&package, bash, "NO_COLOR=1 c2 monitor", ROWS, COLS);
    let said = "climon2: error: config.toml is invalid: \
                tui.color must be \"auto\" or \"never\"";
    until(&terminal, said, |terminal| {
        let screen = terminal.screen();
        screen.replace('\n', "").contains(said) && screen.contains("OUTER-DONE=125")
    });
    let written = terminal.received();
    assert!(!written.contains(&0x1b), "{}", written.escape_ascii());
    assert_released(&package, &mut terminal, 125);
    package.assert_clean();
}
