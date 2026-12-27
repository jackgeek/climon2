//! What the sessions of the Web layer's scenarios run on Windows (#1436).
//! On macOS and Linux each runs a few lines of bash, written beside the
//! scenario. Here each is a program of that name, which writes the same
//! bytes, heeds the same files in the test's home and keeps what it is typed
//! in the same place. The test binary runs again as the program
//! (`climon2_test_term::session_program!`).
use climon2_test_term::{Console, give_up, session_home};
use std::{
    fs,
    path::{Path, PathBuf},
    process,
};

/// The name of a program that needs to be told more: its own and `more`.
pub fn named(program: &str, more: &str) -> String {
    format!("{program} {more}")
}

/// Runs the program `asked`, which ends with the status that this gives.
///
/// # Panics
///
/// When there is no such program.
pub fn run(console: &Console, asked: &str) -> i32 {
    let home = session_home();
    let (program, more) = asked.split_once(' ').unwrap_or((asked, ""));
    let session = Session { console, home };
    match program {
        "watched" => session.watched(more),
        "copying" => session.copying(more),
        "until" => session.waiting(more),
        "hostile" => session.hostile(),
        "flood" => session.flood(),
        "printing" => session.printing(more),
        "large-history" => session.large_history(),
        "large-screen" => session.large_screen(),
        "kept-line" => session.kept_line(),
        "sized" => session.sized(),
        "flooding" => session.flooding(),
        "writing" => session.writing(more),
        "counting" => session.counting(more),
        "saying" => session.saying(more),
        "topaz" => session.topaz(),
        other => panic!("no program is called {other}"),
    }
}

struct Session<'a> {
    console: &'a Console,
    home: PathBuf,
}

/// The number that is all a file holds.
fn number(text: &str) -> i32 {
    text.trim().parse().unwrap_or_default()
}

impl Session<'_> {
    fn write(&self, text: &str) {
        self.console.write(text.as_bytes());
    }

    fn title(&self, title: &str) {
        self.write(&format!("\x1b]2;{title}\x07"));
    }

    fn works(&self) {
        self.write("\x1b]7501;state=working\x1b\\");
    }

    fn keeps_input(&self, title: &str) {
        self.console
            .keeps_input(&self.home.join(format!("{title}.got")));
    }

    /// What the file `name` of the home holds, if it is there. One that the
    /// test puts in place meanwhile is read at the next look.
    fn held(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.home.join(name)).ok()
    }

    /// As [`Self::held`], and the file is gone.
    fn taken(&self, name: &str) -> Option<String> {
        let held = self.held(name)?;
        fs::remove_file(self.home.join(name)).ok()?;
        Some(held)
    }

    /// Does `turn` again and again until the file `name` is there, and then
    /// gives the status that it holds. It ends too once the test's home is
    /// gone, as a failed test leaves it.
    fn until(&self, name: &str, mut turn: impl FnMut()) -> i32 {
        let there = |path: &Path| path.exists();
        give_up::sample_for_ever(|| {
            if there(&self.home.join(name)) {
                process::exit(number(&self.held(name).unwrap_or_default()));
            }
            if !there(&self.home.join("climon2")) {
                process::exit(1);
            }
            turn();
        })
    }

    /// Calls `say` with the size, as `stty size` says it, whenever it is a
    /// new one.
    fn resized(&self, last: &mut String, say: impl FnOnce(&str)) {
        let (rows, columns) = self.console.size();
        let size = format!("{rows} {columns}");
        if size != *last {
            say(&size);
            *last = size;
        }
    }

    /// The session a relay home starts with, until the file `done` is there.
    ///
    /// With no title a search finds it by its command, the long path of the
    /// test binary, whose letters match many a search: a name is added to
    /// the command there and does not replace it (#2585). A title alone is
    /// work to a daemon on a real clock, which a release archive's is: after
    /// ten quiet seconds the session would ask for attention. Once a program
    /// has cleared its reports, a title is no work, so the session is idle
    /// from start to end.
    fn waiting(&self, done: &str) -> i32 {
        self.write("\x1b]7501;state=clear\x1b\\\x1b]2;Waiting\x07");
        self.until(done, || ())
    }

    /// `remote::watched`.
    fn watched(&self, title: &str) -> i32 {
        // Before the test hears that it runs.
        self.console
            .keeps_breaks(&self.home.join(format!("{title}.breaks")));
        self.works();
        self.title(title);
        self.keeps_input(title);
        let (mut size, mut state) = (String::new(), String::new());
        self.until("finish", || {
            self.resized(&mut size, |size| {
                self.write(&format!("\x1b[2;1HSIZE {size}\x1b[K"));
            });
            let reported = self.held(&format!("{title}.state")).unwrap_or_default();
            if !reported.is_empty() && reported != state {
                self.write(&format!("\x1b]7501;state={reported}\x1b\\"));
                state = reported;
            }
            if let Some(said) = self.taken(&format!("{title}.say")) {
                self.write(&format!("\x1b[3;1H{said}\x1b[K"));
            }
        })
    }

    /// `remote::copying`.
    fn copying(&self, title: &str) -> i32 {
        self.works();
        self.title(title);
        self.until("finish", || self.passes_on(&format!("{title}.copy")))
    }

    /// Writes what the file `name` holds, if it is there. The file is gone
    /// once all of it is written.
    fn passes_on(&self, name: &str) {
        if let Some(held) = self.held(name) {
            self.write(&held);
            fs::remove_file(self.home.join(name)).unwrap();
        }
    }

    /// `web_large.rs`: what `<title>.write` holds, whenever it is there.
    fn writing(&self, title: &str) -> i32 {
        self.works();
        self.title(title);
        self.keeps_input(title);
        self.until("finish", || {
            if let Some(written) = self.taken(&format!("{title}.write")) {
                self.write(&written);
            }
        })
    }

    /// `web_memory.rs`: as many numbered rows as `more` says after the
    /// title, until `<title>.end` is there.
    fn counting(&self, more: &str) -> i32 {
        let (title, rows) = more.split_once(' ').expect("a title and a number");
        self.works();
        self.title(title);
        let rows = 1..=number(rows);
        let rows: String = rows.map(|row| format!("{title}-{row}\r\n")).collect();
        self.write(&rows);
        self.until(&format!("{title}.end"), || ())
    }

    /// `web_snapshot.rs`: what `<title>.rows` holds, and then a row for each
    /// `<title>.say`, until `<title>.end` is there.
    fn saying(&self, title: &str) -> i32 {
        self.works();
        self.title(title);
        self.write(&self.held(&format!("{title}.rows")).unwrap());
        self.until(&format!("{title}.end"), || {
            if let Some(said) = self.taken(&format!("{title}.say")) {
                self.write(&format!("{said}\r\n"));
            }
        })
    }

    /// `web_records.rs`: a title and a line, until `end` is there.
    fn topaz(&self) -> i32 {
        self.title("Topaz");
        self.write("KEPT-LINE-7731");
        self.until("end", || ())
    }

    /// `web_show.rs`: what the files `hostile-1` and, once `again` is there,
    /// `hostile-2` hold.
    fn hostile(&self) -> i32 {
        let writes = |name| self.console.write(&fs::read(self.home.join(name)).unwrap());
        writes("hostile-1");
        self.until("finish", || {
            if self.taken("again").is_some() {
                writes("hostile-2");
            }
        })
    }

    /// `web_slow.rs`: for each number in `burst`, 4 MiB and more, and then
    /// which burst it was, on a cleared screen and as the title.
    fn flood(&self) -> i32 {
        self.title("Flood");
        self.keeps_input("Flood");
        self.write("READY");
        let line = "FILLING-THE-WINDOW-AND-THE-QUEUE-BEHIND-IT-AND-MORE-THAN-THAT\n";
        self.until("finish", || {
            if let Some(burst) = self.taken("burst") {
                self.write(&line.repeat(70_000));
                self.write(&format!(
                    "\x1b[2J\x1b[HBURST {burst} END\x1b]2;Burst {burst}\x07"
                ));
            }
        })
    }

    /// `web_history.rs`: a hundred rows, and then one for each size.
    fn printing(&self, title: &str) -> i32 {
        self.works();
        self.title(title);
        self.write("\x1b[?1002h\x1b[?1006h");
        let rows: String = (1..=100).map(|row| format!("{title}-{row}\r\n")).collect();
        self.write(&rows);
        self.keeps_input(title);
        let sizes = self.home.join(format!("{title}.sizes"));
        let (mut given, mut size) = (String::new(), String::new());
        self.until("finish", || {
            self.resized(&mut size, |size| {
                given.push_str(&format!("{size}\n"));
                fs::write(&sizes, &given).unwrap();
                self.write(&format!("SIZE {size}\r\n"));
            });
        })
    }

    /// `web_history.rs`: more than a `show` may be, twice.
    fn large_history(&self) -> i32 {
        let filling = format!("FILLING-THE-WINDOW-{}\r\n", "é".repeat(56)).repeat(14_000);
        self.title("Alpha");
        self.write(&filling);
        self.write("FLOOD-FIRST");
        self.until("finish", || {
            if self.taken("again").is_some() {
                self.write(&filling);
                self.write("FLOOD-LAST\x1b]2;Written\x07");
            }
        })
    }

    /// `web_history.rs`: 700 cells of 1,601 bytes each, on one screen.
    fn large_screen(&self) -> i32 {
        let cell = format!("x{}", "\u{e0100}".repeat(400));
        for row in 2..12 {
            self.write(&format!("\x1b[{row};1H{}", cell.repeat(70)));
        }
        self.title("Alpha");
        self.until("finish", || ())
    }

    /// `web_delete.rs`: a line that is kept, until `end` is there.
    fn kept_line(&self) -> i32 {
        self.title("Alpha");
        self.write("KEPT-LINE");
        self.until("end", || ())
    }

    /// `web_stop.rs`: a row for each size, until `alpha-ends` is there.
    fn sized(&self) -> i32 {
        self.title("Alpha");
        let mut size = String::new();
        self.until("alpha-ends", || {
            self.resized(&mut size, |size| self.write(&format!("SIZE {size}\r\n")));
        })
    }

    /// `support/falling.rs`: 4 MB at once for each of `go0`, `go1` and on.
    fn flooding(&self) -> i32 {
        self.works();
        self.title("Flood");
        let mut next = 0;
        self.until("finish", || {
            if self.home.join(format!("go{next}")).exists() {
                self.write(&"x".repeat(4_000_000));
                self.write(&format!("\r\nFLOODED {next}\r\n"));
                next += 1;
            }
        })
    }
}
