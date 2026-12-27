//! The hyperlink a cell carries (OSC 8, #2334), as a program drew it through
//! this platform's host: a PTY, or a pseudoconsole of the pinned ConPTY.

use climon2_test_term::{Cell, Hyperlink, Options, Terminal};

/// Two links to one address with nothing between them, text in no link, and
/// one link in two pieces, which its program joins by giving both one `id`.
const DRAWN: &str = concat!(
    "\x1b]8;;https://one.example/a;b\x1b\\first\x1b]8;;\x1b\\",
    "\x1b]8;;https://one.example/a;b\x1b\\second\x1b]8;;\x1b\\",
    " plain ",
    "\x1b]8;id=x;https://two.example/\x1b\\left\x1b]8;;\x1b\\",
    " ",
    "\x1b]8;id=x;https://two.example/\x1b\\right\x1b]8;;\x1b\\",
    " END",
);

/// A shell that writes [`DRAWN`] as its argument gives it.
#[cfg(unix)]
fn draw() -> Option<Terminal> {
    let mut command = portable_pty::CommandBuilder::new("/bin/sh");
    command.env_clear();
    command.args(["-c", "printf %s \"$1\"; read line", "sh", DRAWN]);
    Some(Terminal::spawn_with(command, 24, 80, Options::default()).unwrap())
}

/// `pwsh` that writes [`DRAWN`] from a file, so that the command it echoes
/// holds none of it, or `None` where `pwsh` is missing locally.
#[cfg(windows)]
fn draw() -> Option<Terminal> {
    use climon2_test_term::{HostSettings, Key, Modifiers, PWSH_PROMPT, controlled_pwsh, pwsh};
    let shell = pwsh(&controlled_pwsh()?);
    let settings = HostSettings::default();
    let mut terminal =
        Terminal::spawn_hosted(shell, 30, 120, Options::default(), settings).unwrap();
    terminal.wait_for_text(PWSH_PROMPT).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let drawn = scratch.path().join("drawn");
    std::fs::write(&drawn, DRAWN).unwrap();
    let write = format!(
        "[Console]::Write((Get-Content -Raw -LiteralPath '{}'))",
        drawn.display()
    );
    terminal.type_text(&write).unwrap();
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    terminal.wait_for_text(" END").unwrap();
    Some(terminal)
}

/// The one hyperlink, or none, that every cell of `label` in `row` carries.
fn carried<'a>(row: &'a [Cell], label: &str) -> Option<&'a Hyperlink> {
    let text: String = row.iter().map(|cell| cell.text.as_str()).collect();
    let start = text.find(label).unwrap();
    let cells = &row[start..start + label.len()];
    let hyperlink = cells[0].hyperlink.as_ref();
    for cell in cells {
        assert_eq!(cell.hyperlink.as_ref(), hyperlink, "{label:?}: {cell:?}");
    }
    hyperlink
}

#[test]
fn a_cell_reports_the_hyperlink_it_was_drawn_in() {
    let Some(mut terminal) = draw() else {
        return;
    };
    terminal.wait_for_text(" END").unwrap();
    let screen = terminal.screen();
    let row = screen
        .lines()
        .position(|line| line.starts_with("firstsecond"))
        .unwrap_or_else(|| panic!("{screen}"));
    let row = terminal.cells(row);

    let first = carried(&row, "first").unwrap();
    let second = carried(&row, "second").unwrap();
    assert_eq!(first.address, "https://one.example/a;b");
    assert_eq!(second.address, first.address);
    assert_ne!(first, second, "each was begun on its own");

    for outside in [" plain ", " END"] {
        assert_eq!(carried(&row, outside), None);
    }

    let left = carried(&row, "left").unwrap();
    assert_eq!(left.address, "https://two.example/");
    assert_eq!(carried(&row, "right"), Some(left), "one link in two pieces");
}
