//! `c2 monitor pair <host:port>` and `pair <relay>` (spec #488, CM10-15):
//! reads the PIN of the relay's link invitation in this process, then
//! pairs, or pairs again, through the monitor library. The PIN comes from
//! an echoing prompt on a terminal, or from one line of stdin, and from
//! nowhere else (P13). `c2 monitor forget <relay>` (CM16-18) forgets a
//! remembered relay, asking nothing and printing nothing.
//!
//! A relay reached through a transport plugin, by `--transport` or by its
//! record, has that plugin started for this one pairing (#2402). It may
//! prompt in this terminal, once the PIN has been read.
mod console;

use climon2_core::{exit::CLIMON2_ERROR, plugin::TransportChoice};
use climon2_monitor::{
    Error, Greeting, Paired, Startup, System,
    links::{self, Hosting, Pin, Planned, Unpaired},
};
use std::io::{self, BufRead, IsTerminal, Write};

const PROMPT: &[u8] = b"PIN: ";
const NOT_A_PIN: &str = "a PIN is 8 digits; hyphens and spaces are ignored";

/// Pairs with the relay `address` names, as the user typed it: an address,
/// or a remembered relay to pair again with, remembering it as `name` when
/// given, and reaching it through what `transport` chose, if anything.
/// Success prints one line to stdout naming the relay and its key
/// fingerprint, to compare with the relay's screen, and exits 0. Every
/// failure is the climon2 error code, with its reason; a command stopped by
/// Ctrl+C or a signal while its plugin runs says nothing. What it does is
/// recorded in the CLI's general log (R1, R14).
pub(crate) fn run(
    address: &str,
    name: Option<&str>,
    transport: Option<TransportChoice>,
) -> Result<u32, Error> {
    let startup = Startup::read_command()?;
    let pin = typed_pin()?;
    let paired = logged(&startup, || {
        let planned = links::plan(&startup.home, address, name, transport);
        planned.and_then(|planned| paired(&startup, &planned, &pin))
    })?;
    ended(paired, name.is_some())
}

/// How the command ends once the pairing `paired`; `named` says whether a
/// name was given.
fn ended(paired: Result<Paired, Unpaired>, named: bool) -> Result<u32, Error> {
    match paired {
        Ok(paired) => println!("{}", reported(&paired, named)),
        Err(Unpaired::Stopped(status)) => return Ok(status),
        Err(unpaired) => return Err(Error::new(CLIMON2_ERROR, unpaired)),
    }
    Ok(0)
}

/// Pairs as `planned`, through the plugin it names, if it names one. A word
/// that can name no plugin is a warning.
fn paired(startup: &Startup, planned: &Planned, pin: &Pin) -> Result<Paired, Unpaired> {
    let largest_record = startup.config.settings().limits.library().wire_frame_bytes;
    let greeting = Greeting::starting(largest_record);
    if planned.plugin().is_none() {
        if let Some(warning) = planned.misnamed() {
            warn(&warning);
        }
        return planned.pair(pin, greeting, &System);
    }
    let version_folder = startup.executable.path().join(startup.version.as_str());
    let hosting = Hosting::installed(&version_folder, &startup.home);
    let mut terminal = console::Terminal::open().map_err(Unpaired::Terminal)?;
    planned.pair_through(hosting, &mut terminal, pin, greeting, &System)
}

/// Writes a warning, which stops nothing.
fn warn(warning: &str) {
    eprintln!("climon2: warning: {warning}");
}

/// The line that reports a pairing, and, when no name was given, the
/// suggested name a new relay could not have (CM12).
fn reported(paired: &Paired, named: bool) -> String {
    let taken = !named && !paired.known && paired.name != paired.suggested;
    match taken {
        true => format!("{paired}: another relay is named {}", paired.suggested),
        false => paired.to_string(),
    }
}

/// Forgets the remembered relay `relay` names, and exits 0 once the store
/// is written. Every failure is the climon2 error code, with its reason.
/// What it does is recorded in the CLI's general log (R1, R14).
pub(crate) fn forget(relay: &str) -> Result<u32, Error> {
    let startup = Startup::read_command()?;
    logged(&startup, || links::forget(&startup.home, relay))?
        .map_err(|unnamed| Error::new(CLIMON2_ERROR, unnamed))?;
    Ok(0)
}

/// Runs `work` logging to the command's general log, at the level
/// `CLIMON2_LOG` sets.
fn logged<T>(startup: &Startup, work: impl FnOnce() -> T) -> Result<T, Error> {
    let filter = std::env::var("CLIMON2_LOG").ok();
    let dispatch = startup.log.dispatch(filter.as_deref())?;
    Ok(crate::logging::everywhere(&dispatch, work))
}

/// The PIN the user types: at an echoing prompt on a terminal, or as one
/// line of a pipe.
fn typed_pin() -> Result<Pin, Error> {
    // A Ctrl+C at the prompt ends the pairing with 130, as it does on Unix
    // and as `c2 kill`'s confirmation prompt does on Windows (#549).
    climon2_platform::terminal::end_on_interrupt(climon2_core::exit::INTERRUPTED)?;
    let stdin = io::stdin();
    let typed = read_pin(stdin.is_terminal(), &mut stdin.lock(), &mut io::stderr())?;
    Pin::parse(&typed).ok_or_else(|| Error::new(CLIMON2_ERROR, NOT_A_PIN))
}

/// The PIN as typed: one line of `input`, without its line ending. On a
/// terminal it is asked for first with `PIN: ` on `prompt`; the terminal
/// echoes what is typed.
fn read_pin(
    terminal: bool,
    input: &mut impl BufRead,
    prompt: &mut impl Write,
) -> io::Result<String> {
    if terminal {
        prompt.write_all(PROMPT)?;
        prompt.flush()?;
    }
    let mut line = String::new();
    input.read_line(&mut line)?;
    let typed = line.strip_suffix('\n').unwrap_or(&line);
    Ok(typed.strip_suffix('\r').unwrap_or(typed).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paired(name: &str, known: bool) -> Paired {
        let relay = climon2_monitor::PublicKey::from_bytes([1; 32]);
        Paired {
            name: name.to_owned(),
            fingerprint: relay.fingerprint(),
            relay,
            suggested: "buildbox".to_owned(),
            known,
        }
    }

    /// CM12, CM15: a new relay whose suggested name was taken is reported
    /// under its suffix and the name it could not have; a known relay, or
    /// one named by `--name`, only by its name.
    #[test]
    fn a_pairing_says_when_the_suggested_name_was_taken() {
        let print = paired("x", false).fingerprint;
        let line = |name: &str| format!("paired with {name} (key fingerprint {print})");
        assert_eq!(
            reported(&paired("buildbox-2", false), false),
            format!("{}: another relay is named buildbox", line("buildbox-2"))
        );
        assert_eq!(
            reported(&paired("buildbox", false), false),
            line("buildbox")
        );
        assert_eq!(reported(&paired("yak", true), false), line("yak"));
        assert_eq!(reported(&paired("yak", false), true), line("yak"));
    }

    /// PRM-04: a pairing that worked exits 0, and one that was stopped as
    /// what stopped it says.
    #[test]
    fn prm_04_a_pairing_ends_the_command_with_its_status() {
        assert_eq!(ended(Ok(paired("buildbox", false)), false).unwrap(), 0);
        assert_eq!(ended(Err(Unpaired::Stopped(130)), false).unwrap(), 130);
    }

    fn read(terminal: bool, input: &str) -> (String, String) {
        let mut prompt = Vec::new();
        let typed = read_pin(terminal, &mut input.as_bytes(), &mut prompt).unwrap();
        (typed, String::from_utf8(prompt).unwrap())
    }

    /// CM10 (PAIR-10): a terminal is prompted on stderr; a pipe is not.
    ///
    /// PAIR-10 (Contract): a terminal is prompted, a pipe gives one line.
    #[test]
    fn a_terminal_is_prompted_and_a_pipe_gives_one_line() {
        assert_eq!(
            read(true, "1234-5678\n"),
            ("1234-5678".into(), "PIN: ".into())
        );
        assert_eq!(
            read(false, "1234 5678\nmore\n"),
            ("1234 5678".into(), String::new())
        );
    }

    /// PAIR-10 (Contract): one line of stdin, whatever its ending.
    #[test]
    fn the_line_ending_is_dropped_whatever_it_is() {
        assert_eq!(read(false, "12345678\r\n").0, "12345678");
        assert_eq!(read(false, "12345678").0, "12345678");
        assert_eq!(read(false, "").0, "");
        assert_eq!(read(false, "1234\r5678\n").0, "1234\r5678");
    }
}
