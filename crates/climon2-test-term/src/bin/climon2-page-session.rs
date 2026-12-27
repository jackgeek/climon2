//! Test-only: the sessions of the Page layer's scenarios on Windows (#1441),
//! whose harness is not written in Rust. It is never shipped.
//!
//! - `climon2-page-session outside <program> [<argument>]...` runs the program
//!   to its end outside every job, prints what it printed and ends with its
//!   status. A session's daemon must leave the job that starts it, and the
//!   hosted runner's job lets no process out (`windows/outside.rs`).
//! - `climon2-page-session`, with `CLIMON2_TEST_SESSION_PROGRAM` set to a
//!   title, is the program that a session of that title runs. It sets that
//!   title, keeps all that is typed in the file `<title>.got` of the test's
//!   folder, and does each line that the test adds to `<title>.told`:
//!
//! | Line | What it does |
//! |---|---|
//! | `writes <number>` | Writes what the file `<title>.<number>` holds, byte for byte. |
//! | `size` | Writes the size of its terminal: `SIZE <rows> <columns>`. |
//! | `ends` | Ends, with status 0. |
//!
//! On Linux the program is a few lines of bash that take the same lines
//! (`crates/climon2-e2e/browser/program.ts`).

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows::main()
}

#[cfg(windows)]
mod windows {
    use climon2_test_term::{
        Console, Outside, give_up, relay_outside, session_home, session_program,
    };
    use std::{
        fs,
        path::Path,
        process::{self, ExitCode},
    };

    pub fn main() -> ExitCode {
        let arguments: Vec<_> = std::env::args_os().skip(1).collect();
        match arguments.as_slice() {
            [] => session_program(told),
            [mode, program, arguments @ ..] if mode == "outside" => {
                let finished = Outside::new(program)
                    .args(arguments)
                    .run()
                    .expect("run it outside every job");
                print!("{}", finished.stdout);
                eprint!("{}", finished.stderr);
                process::exit(finished.status.cast_signed());
            }
            // `Outside` starts this program once more, as its relay.
            _ => relay_outside(),
        }
        ExitCode::SUCCESS
    }

    /// The program of the session called `title`: does what it is told until
    /// it is told to end, or the test's folder is gone, as a failed test
    /// leaves it.
    fn told(console: &Console, title: &str) -> i32 {
        let home = session_home();
        console.write(format!("\x1b]2;{title}\x07").as_bytes());
        console.keeps_input(&home.join(format!("{title}.got")));
        let lines = home.join(format!("{title}.told"));
        let mut done = 0;
        give_up::sample_for_ever(|| {
            let Ok(all) = fs::read_to_string(&lines) else {
                process::exit(1);
            };
            // A line is whole once its end is there.
            let whole = all
                .split_inclusive('\n')
                .filter(|line| line.ends_with('\n'));
            for line in whole.skip(done) {
                does(console, &home, title, line.trim_end());
                done += 1;
            }
        })
    }

    fn does(console: &Console, home: &Path, title: &str, line: &str) {
        match line.split_once(' ') {
            Some(("writes", number)) => {
                let output = fs::read(home.join(format!("{title}.{number}")));
                console.write(&output.expect("what to write"));
            }
            None if line == "size" => {
                let (rows, columns) = console.size();
                console.write(format!("SIZE {rows} {columns}").as_bytes());
            }
            None if line == "ends" => process::exit(0),
            _ => panic!("nothing to do in {line:?}"),
        }
    }
}

#[cfg(not(windows))]
fn main() {}
