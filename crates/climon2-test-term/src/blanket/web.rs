//! The blanket check for secrets and session text of the web monitor
//! acceptance criteria (spec #1300, Testing Decisions; THR-04, THR-10):
//! after every Web and Page scenario, whatever it was about, no secret and
//! no piece of session text the run used is in a log, in a file of the
//! climon2 home that is not meant to hold it, or in the web monitor's
//! terminal output.
//!
//! The harness registers what a run uses as it learns it: a pairing code
//! when it reads one off `c2 web pair` ([`pairing_code`]), a browser
//! stand-in's private key when it makes one, and a session's text when it
//! starts the session or types into it ([`session_text`]). The secrets of
//! the monitor-link checks count too.
//!
//! [`Isolation`](crate::Isolation) checks its climon2 home when it is
//! dropped, if a web monitor ran there, and a
//! [`WebMonitor`](crate::web::WebMonitor) checks what it printed when it
//! ends. So a scenario cannot leave the check out. The Page layer's harness
//! makes the same check with the `climon2-blanket` program, on a home and
//! on what it read from the browser's storage.
//!
//! What may hold what:
//!
//! - Session text may be under `sessions/`, where the session daemons keep
//!   their own sessions. It may be nowhere else.
//! - A private key may be in a key file of `links/`.
//! - A pairing code is shown by `c2 web pair` in its own terminal, which is
//!   not searched, and may be in no file.

use super::{Form, Secret, assert_free, is_key_file, register, secrets};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Every piece of session text the test process registered.
static SESSION_TEXT: Mutex<Vec<Secret>> = Mutex::new(Vec::new());

/// The fewest bytes a registered piece of session text may have: a shorter
/// one would be found in words that have nothing to do with it.
pub const SHORTEST_TEXT: usize = 4;

/// The folder of a climon2 home that may hold session text.
const SESSIONS: &str = "sessions";

/// Registers the pairing code `code`, as shown (`ABCD EFGH`) or as typed:
/// its eight characters are looked for alone, with a space and with a
/// hyphen, in capitals and in small letters.
///
/// # Panics
///
/// When `code` does not have eight letters and digits.
pub fn pairing_code(code: &str) {
    register(Secret {
        what: "a pairing code",
        forms: code_forms(code),
    });
}

fn code_forms(code: &str) -> Vec<Form> {
    let characters: String = code
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|one| one.to_ascii_uppercase())
        .collect();
    assert_eq!(characters.len(), 8, "a pairing code has eight: {code:?}");
    let (high, low) = characters.split_at(4);
    ["", " ", "-"]
        .into_iter()
        .map(|between| format!("{high}{between}{low}"))
        .flat_map(|shown| [shown.to_lowercase(), shown])
        .map(|shown| Form::Bytes(shown.into_bytes()))
        .collect()
}

/// Registers `text` as session text: a session's name, title or note, what
/// it shows, or what is typed into it or copied from it.
///
/// # Panics
///
/// When `text` is shorter than [`SHORTEST_TEXT`].
pub fn session_text(text: &str) {
    assert!(
        text.len() >= SHORTEST_TEXT,
        "session text of fewer than {SHORTEST_TEXT} bytes proves nothing: {text:?}"
    );
    let text = Secret {
        what: "session text",
        forms: vec![Form::Bytes(text.as_bytes().to_vec())],
    };
    SESSION_TEXT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(text);
}

fn session_texts() -> Vec<Secret> {
    SESSION_TEXT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Whether a web monitor ran in the climon2 home `home`: it has a `web`
/// folder, or a log of a web monitor.
pub fn ran_in(home: &Path) -> bool {
    let logs = files(&home.join("logs"));
    home.join("web").exists()
        || logs.iter().any(|log| {
            let name = log.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| name.starts_with("web-"))
        })
}

/// The blanket check of the climon2 home `home`, once a scenario is over:
/// no secret is in any file but a key file of `links/`, and no session
/// text is in any file outside `sessions/`.
///
/// # Panics
///
/// When one is, naming the file.
pub fn check(home: &Path) {
    let secrets = secrets(home);
    let texts = session_texts();
    for file in files(home) {
        let inside = file.strip_prefix(home).expect("a file of the home");
        if inside.starts_with("links") && is_key_file(&file) {
            continue;
        }
        let bytes = fs::read(&file).unwrap_or_default();
        let place = file.display().to_string();
        assert_free(&secrets, &bytes, &place);
        if !inside.starts_with(SESSIONS) {
            assert_free(&texts, &bytes, &place);
        }
    }
}

/// The blanket check of `held`, which is all of `place`: what a web
/// monitor of the climon2 home `home` printed, or what a browser stored.
/// Neither a secret nor session text is in it.
///
/// # Panics
///
/// When one is, naming `place`.
pub fn check_held(home: &Path, held: &[u8], place: &str) {
    assert_free(&secrets(home), held, place);
    assert_free(&session_texts(), held, place);
}

/// Every regular file under `directory`, at any depth, in order; none if it
/// is missing. A link is not followed, and a socket or a pipe is no file.
fn files(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.expect("a directory entry");
        let kind = entry.file_type().expect("an entry's kind");
        if kind.is_dir() {
            found.extend(files(&entry.path()));
        } else if kind.is_file() {
            found.push(entry.path());
        }
    }
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blanket::holds;

    fn fails(check: impl FnOnce() + std::panic::UnwindSafe) -> String {
        let failure = std::panic::catch_unwind(check).expect_err("the check fails");
        failure
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default()
    }

    /// A home with a web monitor's folder, and each of `files` under it.
    fn home(files: &[(&str, &str)]) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("web")).unwrap();
        for (name, text) in files {
            let file = home.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        home
    }

    #[test]
    fn a_pairing_code_is_found_shown_typed_or_hyphened_in_either_case() {
        let forms = code_forms("K7QM 2XHD");
        let found = |text: &str| forms.iter().any(|form| holds(text.as_bytes(), form));
        for held in ["code=K7QM 2XHD", "K7QM2XHD", "k7qm-2xhd", "k7qm 2xhd\n"] {
            assert!(found(held), "{held}");
        }
        for free in ["K7QM", "K7QM_2XHD", "K7QM 2XHE", "K7qm 2xhd"] {
            assert!(!found(free), "{free}");
        }
        assert_eq!(forms.len(), 6);
        assert!(fails(|| pairing_code("K7QM 2XH")).contains("has eight"));
    }

    #[test]
    fn a_web_home_is_one_with_a_web_folder_or_a_web_log() {
        let none = tempfile::tempdir().unwrap();
        assert!(!ran_in(none.path()));
        assert!(ran_in(home(&[]).path()));
        for (log, web) in [
            ("logs/general/web-20261223-1.log", true),
            ("logs/general/monitor-20261223-1.log", false),
        ] {
            let logged = tempfile::tempdir().unwrap();
            let file = logged.path().join(log);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
            assert_eq!(ran_in(logged.path()), web, "{log}");
        }
    }

    /// Whether `failure` ends with the path of `place`, whichever way this
    /// system writes one.
    fn names(failure: &str, place: &str) -> bool {
        let (_, path) = failure.rsplit_once(" is in ").unwrap();
        Path::new(path).ends_with(place)
    }

    #[test]
    fn session_text_may_be_under_sessions_and_nowhere_else() {
        session_text("zebra-crossing-71");
        let kept = home(&[
            ("sessions/1.json", "{\"title\":\"zebra-crossing-71\"}"),
            ("logs/general/web-1.log", "INFO session 1 attached\n"),
            ("web/browsers.json", "{}"),
        ]);
        check(kept.path());
        for place in [
            "logs/general/web-1.log",
            "logs/sessions/1.log",
            "web/browsers.json",
            "sessions.json",
            "config.toml",
        ] {
            let leaked = home(&[(place, "title zebra-crossing-71\n")]);
            let failure = fails(|| check(leaked.path()));
            assert!(
                failure.contains("session text the run used is in"),
                "{failure}"
            );
            assert!(names(&failure, place), "{failure}");
        }
        assert!(fails(|| session_text("abc")).contains("fewer than 4 bytes"));
        session_text("abcd");
    }

    #[test]
    fn a_secret_may_be_in_a_key_file_of_links_and_nowhere_else() {
        pairing_code("W3RT 9PLK");
        let private = "{\"version\":1,\"private_key\":\"d00dfeed\"}";
        let key_file = format!("links/{}", climon2_core::pairing::RELAY_IDENTITY_FILE);
        let kept = home(&[(&key_file, private), ("web/browsers.json", "{}")]);
        check(kept.path());
        for (place, held, what) in [
            ("sessions/1.json", "W3RT 9PLK", "a pairing code"),
            ("logs/general/web-1.log", "code w3rt9plk", "a pairing code"),
            ("web/state.json", "W3RT-9PLK", "a pairing code"),
            ("links/hub-monitors.json", "D00DFEED", "a private key"),
            ("web/relay-identity.json", "d00dfeed", "a private key"),
        ] {
            let leaked = home(&[(&key_file, private), (place, held)]);
            let failure = fails(|| check(leaked.path()));
            assert!(failure.starts_with(what), "{failure}");
            assert!(names(&failure, place), "{failure}");
        }
    }

    #[test]
    fn what_was_printed_or_stored_holds_no_secret_and_no_session_text() {
        pairing_code("H8NB 4VCX");
        session_text("quokka-parade-12");
        let home = home(&[]);
        check_held(home.path(), b"c2 web: listening", "the output");
        let failure = fails(|| check_held(home.path(), b"code H8NB 4VCX", "the output"));
        assert_eq!(failure, "a pairing code the run used is in the output");
        let failure = fails(|| check_held(home.path(), b"[quokka-parade-12]", "the storage"));
        assert_eq!(failure, "session text the run used is in the storage");
    }

    /// Only regular files are read: a link to a file elsewhere is not
    /// followed, and a pipe, which would never end, is not opened.
    #[cfg(unix)]
    #[test]
    fn only_regular_files_are_searched() {
        session_text("walrus-ledger-33");
        let elsewhere = tempfile::tempdir().unwrap();
        let outside = elsewhere.path().join("held");
        fs::write(&outside, "walrus-ledger-33").unwrap();
        let home = home(&[("web/b/c.json", "{}"), ("web/a.json", "{}")]);
        std::os::unix::fs::symlink(&outside, home.path().join("web/link")).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), home.path().join("web/folder")).unwrap();
        nix::unistd::mkfifo(&home.path().join("web/pipe"), nix::sys::stat::Mode::S_IRWXU).unwrap();
        let found = files(home.path());
        let names: Vec<_> = found
            .iter()
            .map(|file| file.strip_prefix(home.path()).unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["web/a.json", "web/b/c.json"]);
        check(home.path());
        assert_eq!(files(&home.path().join("none")), Vec::<PathBuf>::new());
    }
}
