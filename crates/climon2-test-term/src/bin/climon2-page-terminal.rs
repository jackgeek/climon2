//! Test-only: a terminal for the Page layer's harness, which is not written
//! in Rust (spec #1300, Testing Decisions). It runs one command in the
//! terminal that the Rust tests use, and does with it what its standard
//! input says: so a page test drives `c2 web pair` as the Web layer's tests
//! do, with the same waits. It is never shipped.
//!
//! `climon2-page-terminal <program> [<argument>]...` runs the program in a
//! terminal of 30 rows and 120 columns, with this program's environment and
//! in its folder. Each line of standard input is one JSON object, and is
//! answered by one line on standard output:
//!
//! | Line | What it does | Answer |
//! |---|---|---|
//! | `{"do":"wait","text":…}` | Waits until the screen shows the text. | `{"screen":…}` |
//! | `{"do":"screen"}` | Nothing. | `{"screen":…}` |
//! | `{"do":"send","text":…}` | Types the text. | `{}` |
//! | `{"do":"dialog"}` | Waits until the approval dialog of `c2 web pair` reads its keys. | `{}` |
//! | `{"do":"press","row":…,"column":…}` | Presses the left button at the cell, counted from 0. | `{}` |
//! | `{"do":"release","row":…,"column":…}` | Releases it there. | `{}` |
//! | `{"do":"exit"}` | Waits until the program ends. | `{"status":…}` |
//!
//! What cannot be done is answered with `{"error":…,"screen":…}`. The
//! program is ended when standard input ends.

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    unix::main()
}

#[cfg(unix)]
mod unix {
    use climon2_test_term::{Mouse, MouseButton, Terminal, browser_pairing::dialog_reads_keys};
    use portable_pty::CommandBuilder;
    use serde_json::{Value, json};
    use std::{
        io::{self, BufRead as _, Write as _},
        panic::{self, AssertUnwindSafe},
        process::ExitCode,
    };

    const ROWS: u16 = 30;
    const COLUMNS: u16 = 120;

    pub fn main() -> ExitCode {
        let mut arguments = std::env::args_os().skip(1);
        let Some(program) = arguments.next() else {
            eprintln!("climon2-page-terminal: a program and its arguments, as its source says");
            return ExitCode::from(2);
        };
        let mut command = CommandBuilder::new(program);
        command.args(arguments);
        if let Ok(folder) = std::env::current_dir() {
            command.cwd(folder);
        }
        let mut terminal = match Terminal::spawn(command, ROWS, COLUMNS) {
            Ok(terminal) => terminal,
            Err(error) => {
                eprintln!("climon2-page-terminal: {error}");
                return ExitCode::FAILURE;
            }
        };
        let mut output = io::stdout().lock();
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let answer = answered(&mut terminal, &line);
            if writeln!(output, "{answer}")
                .and_then(|()| output.flush())
                .is_err()
            {
                break;
            }
        }
        ExitCode::SUCCESS
    }

    /// The answer to `line`: what was asked for, or why it cannot be done
    /// and what the terminal shows.
    fn answered(terminal: &mut Terminal, line: &str) -> Value {
        // A wait that the helpers give up on panics, as it fails a Rust
        // test: here it is an answer.
        let done = panic::catch_unwind(AssertUnwindSafe(|| done(terminal, line)));
        let failed = match done {
            Ok(Ok(answer)) => return answer,
            Ok(Err(error)) => error.to_string(),
            Err(_) => "the terminal did not do it".to_owned(),
        };
        json!({ "error": failed, "screen": terminal.screen() })
    }

    fn done(terminal: &mut Terminal, line: &str) -> io::Result<Value> {
        let asked: Value = serde_json::from_str(line)?;
        let text = |name: &str| {
            let text = asked[name].as_str().map(str::to_owned);
            text.ok_or_else(|| io::Error::other(format!("no text {name:?} in {line}")))
        };
        let cell = |name: &str| {
            let cell = asked[name]
                .as_u64()
                .and_then(|cell| usize::try_from(cell).ok());
            cell.ok_or_else(|| io::Error::other(format!("no number {name:?} in {line}")))
        };
        match asked["do"].as_str() {
            Some("wait") => {
                terminal.wait_for_text(&text("text")?)?;
                Ok(json!({ "screen": terminal.screen() }))
            }
            Some("screen") => Ok(json!({ "screen": terminal.screen() })),
            Some("send") => terminal.send(text("text")?).map(|()| json!({})),
            Some("dialog") => {
                dialog_reads_keys(terminal);
                Ok(json!({}))
            }
            Some(action @ ("press" | "release")) => {
                let action = if action == "press" {
                    Mouse::Press(MouseButton::Left)
                } else {
                    Mouse::Release(MouseButton::Left)
                };
                terminal.mouse(action, cell("row")?, cell("column")?)?;
                Ok(json!({}))
            }
            Some("exit") => Ok(json!({ "status": terminal.wait_exit()? })),
            _ => Err(io::Error::other(format!("nothing to do in {line}"))),
        }
    }
}

#[cfg(not(unix))]
fn main() {}
