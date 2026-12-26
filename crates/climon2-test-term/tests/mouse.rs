#![cfg(any(target_os = "macos", target_os = "linux"))]
//! Mouse input through a real PTY (#1470): reports with Alt and Shift held,
//! and double and triple clicks, reach the program with exact bytes.

use climon2_test_term::{Click, Mouse, MouseButton, MouseModifiers, Terminal, give_up::wait_for};
use portable_pty::CommandBuilder;

/// A program that turns on click tracking and SGR encoding, reads `count`
/// input bytes in raw mode and prints them as hex between markers.
fn reader(count: usize) -> Terminal {
    let mut command = CommandBuilder::new("/bin/sh");
    command.env_clear();
    command.env("PATH", "/usr/bin:/bin");
    command.args([
        "-c",
        &format!(
            "stty raw -echo; printf '\\033[?1000;1006hREADY'; \
             bytes=$(dd bs=1 count={count} 2>/dev/null | od -An -v -tx1 | tr -d ' \\n'); \
             printf 'GOT:%sEND' \"$bytes\"; read line"
        ),
    ]);
    Terminal::spawn(command, 24, 80).unwrap()
}

/// The bytes `reader` read, once it printed them.
fn read(terminal: &Terminal) -> Vec<u8> {
    let hex = wait_for("the reader's bytes", || {
        let text = String::from_utf8_lossy(&terminal.received()).into_owned();
        let start = text.find("GOT:")? + 4;
        let end = text[start..].find("END")? + start;
        Some(text[start..end].to_owned())
    });
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

fn ready(count: usize) -> Terminal {
    let terminal = reader(count);
    wait_for("the reader to turn on mouse tracking", || {
        terminal.modes().mouse.then_some(())
    });
    terminal
}

/// #1470: a report with Alt and Shift held reaches the program with their
/// bits in `Cb`.
#[test]
fn a_mouse_report_carries_alt_and_shift() {
    let expected = b"\x1b[<12;4;2M";
    let mut terminal = ready(expected.len());
    let both = MouseModifiers {
        alt: true,
        shift: true,
    };
    terminal
        .mouse_with(Mouse::Press(MouseButton::Left), both, 1, 3)
        .unwrap();
    assert_eq!(read(&terminal), expected);
}

/// #1470: a double and a triple click reach the program as every press and
/// release, in order, with any held key.
#[test]
fn double_and_triple_clicks_reach_the_program_whole() {
    let double = b"\x1b[<0;1;1M\x1b[<0;1;1m".repeat(2);
    let triple = b"\x1b[<4;80;24M\x1b[<4;80;24m".repeat(3);
    let expected = [double, triple].concat();
    let mut terminal = ready(expected.len());
    terminal
        .click(MouseButton::Left, Click::Double, MouseModifiers::NONE, 0, 0)
        .unwrap();
    terminal
        .click(
            MouseButton::Left,
            Click::Triple,
            MouseModifiers::SHIFT,
            23,
            79,
        )
        .unwrap();
    assert_eq!(read(&terminal), expected);
}
