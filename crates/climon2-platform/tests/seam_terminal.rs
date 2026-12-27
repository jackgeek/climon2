//! The terminal seam's contract (`src/terminal.rs`) as every platform's
//! caller sees it. What a platform alone does is `terminal_unix.rs` and
//! `terminal_windows.rs`.
use climon2_platform::terminal;
use std::io::{self, Read, Seek, Write};

/// A failure that is no hang-up, in opening either of the prompt's
/// terminals, is returned as it was, never answered as a terminal gone.
#[test]
fn a_failure_that_is_no_hang_up_is_returned_by_ask() {
    let failed = || Err(io::Error::other("no terminal here"));
    let error = terminal::ask(failed(), failed(), "text").unwrap_err();
    assert_eq!(error.to_string(), "no terminal here");
    assert!(!terminal::hung_up(&error));
}

/// Every platform stops a client on a hang-up (1) and an interrupt (2),
/// and a program a stopping signal ends exits with a status a shell can
/// report, 128 more than the signal.
#[test]
fn a_client_stops_on_a_hang_up_and_an_interrupt_with_a_shells_status() {
    for signal in [1, 2] {
        assert!(terminal::STOPPING_SIGNALS.contains(&signal), "{signal}");
    }
    for signal in terminal::STOPPING_SIGNALS {
        assert!(128 + signal <= 255, "{signal}");
    }
}

/// A screen output writes all it is given, in order, and flushes.
#[test]
fn a_screen_output_writes_all_it_is_given() {
    let mut file = tempfile::tempfile().unwrap();
    let mut output = terminal::ScreenOutput::new(file.try_clone().unwrap());
    let frame: Vec<u8> = (0..100_000).map(|at| b'a' + (at % 26) as u8).collect();
    output.write_all(&frame).unwrap();
    output.flush().unwrap();
    file.rewind().unwrap();
    let mut written = Vec::new();
    file.read_to_end(&mut written).unwrap();
    assert!(
        written == frame,
        "{} of {} bytes",
        written.len(),
        frame.len()
    );
}

/// Input that is no terminal has nothing typed to discard, so no line is
/// waited for on it (#1435).
#[test]
fn a_line_is_typed_only_on_a_terminal() {
    let file = || tempfile::tempfile().unwrap();
    assert!(terminal::discard_input(&file()).is_err());
    assert!(terminal::LineInput::new(file()).is_err());
}

/// An output that always has room is never answered as stopped.
#[test]
fn an_output_with_room_takes_output() {
    let mut output = tempfile::tempfile().unwrap();
    assert!(terminal::takes_output(&output));
    output.write_all(b"a line\n").unwrap();
    assert!(terminal::takes_output(&output));
}

/// A bridge flushes what it has written, which on every platform is
/// nothing to do: output goes to stdout as it is written.
#[test]
fn a_bridge_flushes() {
    let input = tempfile::tempfile().unwrap();
    let mut bridged = terminal::Bridged::new(input).unwrap();
    bridged.flush().unwrap();
}
