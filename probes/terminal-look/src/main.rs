//! Terminal look probes for issue #1471. Throwaway measuring code, never
//! shipped. Each step runs inside the terminal being measured, writes what
//! the TUI's new look (#1455) would write, and records what came back.
//!
//! `probe --out <file.jsonl> [--sync <dir>] [--hold <ms>] [--wait <ms>] <step>...`
//! runs the steps in order (`all` is every step). Every record is one JSON
//! object per line in `--out`; nothing is written to stdout but the bytes
//! under test, because stdout is the terminal. With `--sync`, a step that
//! needs something outside the terminal (a screenshot, a click, a clipboard
//! read) writes `{"ready": <step>}` and waits up to `--wait` ms for
//! `<dir>/<step>.done`; without it, it holds the screen for `--hold` ms.
//!
//! `probe scan ...` and `probe find ...` read a screenshot; they run outside
//! the terminal and print their record to stdout.

mod b64;
mod replies;
mod scan;
mod steps;
mod term;
mod util;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = util::Args::new(&args);
    match args.first().map(String::as_str) {
        Some("scan") => scan::run(&a),
        Some("find") => scan::find_cmd(&a),
        Some("payload") => steps::print_payload(&a),
        _ => steps::run(&a),
    }
}
