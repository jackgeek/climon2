//! Windows web monitor probes for issue #1431. Throwaway measuring code,
//! never shipped. Each subcommand is one probe step, or a helper process a
//! probe starts; `scripts/*.ps1` drive them. Every result is one JSON object
//! per line, appended to `--out <file>` when given (it must come first), else
//! written to stdout.
//!
//! The steps that call Windows build only there. `qr`, `qr-decode`, `bind`,
//! `bind-pair`, `connect` and `roots` also build elsewhere, so that their own
//! logic can be tried before a Windows machine is involved.

#[cfg(windows)]
mod close;
#[cfg(windows)]
mod identity;
mod net;
mod qr;
#[cfg(feature = "https")]
mod roots;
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
        "bind" => net::bind(&a),
        "bind-pair" => net::bind_pair(&a),
        "connect" => net::connect(&a),
        #[cfg(windows)]
        "take-pair" => net::take_pair(&a),
        "qr" => qr::draw(&a),
        "qr-decode" => qr::decode(&a),
        #[cfg(windows)]
        "views-serve" => close::serve(&a),
        #[cfg(windows)]
        "views-client" => close::client(&a),
        #[cfg(windows)]
        "id-self" => identity::this(&a),
        #[cfg(windows)]
        "id-of" => identity::of(&a),
        #[cfg(windows)]
        "id-reuse" => identity::reuse(&a),
        #[cfg(windows)]
        "id-exit" => {}
        #[cfg(feature = "https")]
        "roots" => roots::run(&a),
        _ => {
            eprintln!("unknown subcommand {cmd:?} in this build; see src/main.rs");
            std::process::exit(2);
        }
    }
}
