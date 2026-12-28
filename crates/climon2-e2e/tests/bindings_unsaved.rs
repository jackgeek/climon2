//! Key changes that cannot be saved (SET-08, #2068;
//! docs/for-humans/behaviour/monitor/saved-files.md, "The saved key
//! bindings file") through the packaged monitor: the key bindings screen
//! says why, the change holds for that run, and the file, which may be the
//! user's own work, is left as it was. `climon2-monitor/tests/bindings.rs`
//! holds the same of the library.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;
#[path = "../../climon2-platform/tests/support/unreadable.rs"]
mod unreadable;

use climon2_test_term::{Terminal, give_up};
use std::{fs, path::PathBuf};
use support::{
    Package,
    collapsed::{self, ESCAPE, ROWS, configure, exited, until},
};
use unreadable::make_unreadable;

/// A binding of the user's own in a later release's file.
const THEIRS: &str = "version = 9 # mine\n[bindings]\nexit = \"Q\"\n";

/// A package whose saved key bindings file holds `saved`, and that file.
fn with(saved: &str) -> (Package, PathBuf) {
    let package = Package::new();
    configure(&package, "");
    let file = package.isolation.climon2_home().join("keybindings.toml");
    fs::write(&file, saved).unwrap();
    (package, file)
}

/// The backups of the saved key bindings file, sorted.
fn backups(package: &Package) -> Vec<String> {
    let entries = fs::read_dir(package.isolation.climon2_home()).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with("keybindings.toml."))
        .collect();
    names.sort();
    names
}

/// `c2 monitor` on its own host, once it shows that there are no sessions.
fn empty_monitor(package: &Package) -> Terminal {
    let monitor = collapsed::monitor(package, ROWS, &[], &[]);
    says(&monitor, "No sessions");
    monitor
}

/// `monitor` with its key bindings screen open.
fn screen(mut monitor: Terminal) -> Terminal {
    monitor.send("\x02").unwrap();
    says(&monitor, " key bindings ");
    monitor
}

fn says(monitor: &Terminal, text: &str) {
    until(monitor, text, || monitor.screen().contains(text));
}

/// The titles of the two commands the tests change.
const EXIT: &str = "Exit the monitor";
const BELL: &str = "Toggle bell";

/// Finds the command titled `title` on the open key bindings screen and
/// gives it `key` too.
fn bind(monitor: &mut Terminal, title: &str, key: &str) {
    let cleared = "\x7f".repeat(EXIT.len());
    monitor.send(format!("{cleared}{title}\r")).unwrap();
    says(monitor, &format!("Press a key for {title}; Escape cancels"));
    monitor.send(key).unwrap();
}

/// Closes the key bindings screen and exits with Ctrl+A, which [`bind`]
/// gave to exit: a key that could not be saved holds for the run.
fn exits_with_the_new_key(mut monitor: Terminal) {
    monitor.send(ESCAPE.repeat(2)).unwrap();
    let closed = || !monitor.screen().contains(" key bindings ");
    until(&monitor, "the key bindings screen closed", closed);
    monitor.send("\x01").unwrap();
    assert_eq!(monitor.wait_exit().unwrap(), 0);
}

/// SET-08 (Monitor): a saved key bindings file that cannot be read when the
/// monitor starts is said so on the key bindings screen, and so is why a
/// key changed there was not saved. The key holds for the run, and that run
/// never replaces the file, even once it can be read again. The next start
/// has the user's own entry.
#[test]
fn set_08_the_screen_says_why_no_key_is_saved_after_an_unreadable_start() {
    let (package, file) = with(THEIRS);
    let Some(unreadable) = make_unreadable(&file) else {
        return;
    };
    let mut monitor = screen(empty_monitor(&package));
    says(
        &monitor,
        "Saved key bindings: cannot read keybindings.toml: ",
    );
    let why = "Could not save key bindings: keybindings.toml could not be read when the \
               monitor started";
    bind(&mut monitor, EXIT, "\x01");
    says(&monitor, why);
    drop(unreadable);
    // The capture takes the first reason away, so this is the second's.
    bind(&mut monitor, BELL, "\x14");
    says(&monitor, why);
    assert_eq!(fs::read_to_string(&file).unwrap(), THEIRS);
    assert_eq!(backups(&package), Vec::<String>::new());
    exits_with_the_new_key(monitor);

    let mut monitor = empty_monitor(&package);
    monitor.send("\x1dq").unwrap();
    assert_eq!(monitor.wait_exit().unwrap(), 0);
    assert_eq!(fs::read_to_string(&file).unwrap(), THEIRS);
    package.assert_clean();
}

/// SET-08 (Monitor): a saved key bindings file that cannot be read when a
/// key is changed is left as it was, and the key bindings screen says why
/// the key was not saved; the key holds for the run. Once the file can be
/// read again, another key's change is saved, and touches only its own
/// entry.
#[test]
fn set_08_the_screen_says_why_a_key_was_not_saved() {
    let (package, file) = with(THEIRS);
    let mut monitor = screen(empty_monitor(&package));
    let Some(unreadable) = make_unreadable(&file) else {
        return exited(monitor);
    };
    bind(&mut monitor, EXIT, "\x01");
    says(
        &monitor,
        "Could not save key bindings: cannot read keybindings.toml: ",
    );
    drop(unreadable);
    assert_eq!(fs::read_to_string(&file).unwrap(), THEIRS);
    bind(&mut monitor, BELL, "\x14");
    let saved = format!("{THEIRS}\"bell.toggle\" = [\"Ctrl+T\"]\n");
    give_up::wait_for("the second key saved", || {
        (fs::read_to_string(&file).ok()? == saved).then_some(())
    });
    assert_eq!(backups(&package), Vec::<String>::new());
    exits_with_the_new_key(monitor);
    package.assert_clean();
}

/// [`empty_monitor`] where no file can be given a second name, as on a
/// filesystem without hard links: the thread that starts it has the kernel
/// refuse that system call, which every process it starts inherits.
#[cfg(target_os = "linux")]
fn monitor_without_second_names(package: &Package) -> Terminal {
    let starting = std::thread::scope(|scope| {
        let starting = scope.spawn(|| {
            refuse_second_names();
            collapsed::monitor(package, ROWS, &[], &[])
        });
        starting.join()
    });
    let monitor = starting.unwrap();
    says(&monitor, "No sessions");
    monitor
}

/// Has the kernel answer `linkat` with "Operation not permitted" for this
/// thread and what it starts, for good.
#[cfg(target_os = "linux")]
fn refuse_second_names() {
    let instruction = |code: u32, jf: u8, k: u32| {
        let code = u16::try_from(code).unwrap();
        libc::sock_filter { code, jt: 0, jf, k }
    };
    let linkat = u32::try_from(libc::SYS_linkat).unwrap();
    let refused = libc::SECCOMP_RET_ERRNO | u32::try_from(libc::EPERM).unwrap();
    let mut filter = [
        // The call's number is the first field of what a filter reads.
        instruction(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, 0, 0),
        instruction(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, 1, linkat),
        instruction(libc::BPF_RET | libc::BPF_K, 0, refused),
        instruction(libc::BPF_RET | libc::BPF_K, 0, libc::SECCOMP_RET_ALLOW),
    ];
    let program = libc::sock_fprog {
        len: u16::try_from(filter.len()).unwrap(),
        filter: filter.as_mut_ptr(),
    };
    // SAFETY: prctl reads `program` and the filter it points to, which live
    // past both calls, and changes only this thread.
    let set = unsafe {
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
            && libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) == 0
    };
    assert!(set, "{}", std::io::Error::last_os_error());
}

/// SET-08 (Fault): a saved key bindings file that is not TOML is not
/// replaced when no backup of it can be kept, with none there and with an
/// earlier one: the key bindings screen says why the key was not saved, the
/// key holds for the run, and the file and the earlier backup are as they
/// were. Where a backup can be kept the same change is saved beside it.
#[cfg(target_os = "linux")]
#[test]
fn set_08_the_screen_says_a_backup_could_not_be_kept() {
    const DAMAGED: &str = "version = \n# mine\n";
    const EARLIER: &str = "keybindings.toml.1.bak";
    let (package, file) = with(DAMAGED);
    let earlier = file.with_file_name(EARLIER);
    for kept in [&[][..], &[EARLIER]] {
        let mut monitor = screen(monitor_without_second_names(&package));
        bind(&mut monitor, EXIT, "\x01");
        says(
            &monitor,
            "Could not save key bindings: cannot keep a backup of keybindings.toml: ",
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), DAMAGED);
        assert_eq!(backups(&package), kept);
        exits_with_the_new_key(monitor);
        fs::write(&earlier, "earlier").unwrap();
    }
    let mut monitor = screen(empty_monitor(&package));
    bind(&mut monitor, EXIT, "\x01");
    let second = "keybindings.toml.2.bak";
    give_up::wait_for("the key saved", || {
        fs::read_to_string(&file)
            .ok()?
            .contains("Ctrl+A")
            .then_some(())
    });
    assert_eq!(backups(&package), [EARLIER, second]);
    assert_eq!(fs::read_to_string(&earlier).unwrap(), "earlier");
    let backup = fs::read_to_string(file.with_file_name(second)).unwrap();
    assert_eq!(backup, DAMAGED);
    exits_with_the_new_key(monitor);
    package.assert_clean();
}
