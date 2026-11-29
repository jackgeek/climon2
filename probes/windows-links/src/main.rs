//! Windows link probes for issue #545. Throwaway measuring code, never shipped.
//! Each subcommand is one probe step, or a helper process a probe starts.
//! Every result is one JSON object per line, appended to `--out <file>` when
//! given (it must come first), else written to stdout.

mod close;
mod host;
mod lock;
mod net;
mod pty;
mod replace;
mod sharelock;
mod util;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--out") {
        std::env::set_var("PROBE_OUT", &args[1]);
        args.drain(0..2);
    }
    let cmd = args.first().cloned().unwrap_or_default();
    let a = util::Args::new(&args[1.min(args.len())..]);
    match cmd.as_str() {
        "host" => host::run(),
        "bind" => net::bind(&a),
        "connect" => net::connect(&a),
        "sock-handoff" => net::handoff(&a),
        "sock-child" => net::child(&a),
        "lock" => lock::hold(&a),
        "lock-try" => lock::try_lock(&a),
        "lock-handoff" => lock::handoff(&a),
        "lock-child" => lock::child(&a),
        "slock" => sharelock::hold(&a),
        "slock-try" => sharelock::try_lock(&a),
        "slock-handoff" => sharelock::handoff(&a),
        "hold-open" => replace::hold_open(&a),
        "replace" => replace::replace(&a),
        "defender" => replace::defender(&a),
        "close-watch" => close::watch(&a),
        "pty-host" => pty::host(&a),
        _ => {
            eprintln!("unknown subcommand {cmd:?}; see src/main.rs");
            std::process::exit(2);
        }
    }
}
