//! #2402 (PRM-04, PLG-05): what `pair --transport` does with the terminal it
//! is given, and without one. The plugin is a short shell script that uses
//! the shell's own commands only; every address refuses its dial, so what is
//! seen is the command's end.
use super::{give_up, installed, stderr};
use climon2_test_net::Refusing;
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::PermissionsExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::{Arc, Mutex},
    thread,
};

/// A plugin of the contract that says `$asked` when it is asked for
/// candidates, and offers none once its question is answered. It keeps the
/// answer in its working directory, the climon2 home.
const PLUGIN: &str = r#"#!/bin/sh
while read -r line; do
  id=${line#*\"id\":}
  id=${id%%[,\}]*}
  case $line in
    *'"method":"hello"'*)
      echo '{"jsonrpc":"2.0","id":'"$id"',"result":{"version":1,"name":"foo","web":false,"link":["hub"],"capabilities":[]}}' ;;
    *'"method":"start"'*)
      echo '{"jsonrpc":"2.0","id":'"$id"',"result":{}}' ;;
    *'"method":"resolve"'*)
      asked=$id
      echo '{"jsonrpc":"2.0","id":901,"method":"ask","params":{"text":"Your token?","hidden":true}}' ;;
    *'"method":"stop"'*)
      exit 0 ;;
    *901*)
      echo "$line" > answer
      [ -e silent ] || echo '{"jsonrpc":"2.0","id":'"$asked"',"result":{"candidates":[]}}' ;;
  esac
done
"#;

/// The command `pair <address> <args>` of a home that has the plugin `foo`.
struct Scene {
    root: tempfile::TempDir,
    refusing: Refusing,
}

impl Scene {
    fn new() -> Self {
        let scene = Self {
            root: tempfile::tempdir().unwrap(),
            refusing: Refusing::bind(),
        };
        let plugins = scene.home().join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        mode(&scene.home(), 0o700);
        mode(&plugins, 0o755);
        let program = plugins.join("climon2-transport-foo");
        fs::write(program.with_extension("toml"), "link = [\"hub\"]\n").unwrap();
        // Copied by `cp`, as the monitor is, so that no child forked
        // meanwhile holds it open for writing.
        let script = scene.root().join("script");
        fs::write(&script, PLUGIN).unwrap();
        let copied = Command::new("cp").arg(&script).arg(&program).status();
        assert!(copied.unwrap().success());
        mode(&program, 0o755);
        scene
    }

    fn root(&self) -> PathBuf {
        self.root.path().canonicalize().unwrap()
    }

    fn home(&self) -> PathBuf {
        self.root().join("home")
    }

    fn address(&self) -> String {
        self.refusing.address().to_string()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(installed(&self.root()));
        command
            .args(["pair", &self.address()])
            .args(args)
            .env_clear()
            .env("CLIMON2_HOME", self.home())
            // Coverage runs keep counting in the child.
            .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|file| ("LLVM_PROFILE_FILE", file)))
            .stderr(Stdio::piped());
        command
    }

    /// The command with the PIN and a pipe for its stdin, which stays open.
    fn piped(&self, args: &[&str]) -> Child {
        let mut command = self.command(args);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(b"12345678\n").unwrap();
        child
    }

    /// What the plugin heard as the answer to its question, waited for.
    fn answer(&self) -> String {
        let file = self.home().join("answer");
        give_up::wait_for("the plugin's answer", || {
            let answer = fs::read_to_string(&file).ok()?;
            answer.ends_with('\n').then_some(answer)
        })
    }

    /// The error of a pairing whose address was dialled in the end.
    fn dialled(&self, output: &Output, warning: &str) {
        assert_eq!(output.status.code(), Some(125), "{output:?}");
        let error = format!("cannot reach the relay at {}: ", self.address());
        let expected = format!("climon2: warning: {warning}\nclimon2: error: {error}");
        let text = stderr(output);
        let text = text.strip_prefix("PIN: ").unwrap_or(&text);
        assert!(text.starts_with(&expected), "{text}");
    }
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn ended(mut child: Child) -> Output {
    give_up::wait_for("the command's end", || child.try_wait().unwrap());
    child.wait_with_output().unwrap()
}

fn terminate(child: &Child) {
    let pid = libc::pid_t::try_from(child.id()).unwrap();
    // SAFETY: a signal to a child that was not waited for touches no memory.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
}

/// A pseudoterminal, and all that was written to it.
struct Pty {
    master: File,
    slave: File,
    shown: Arc<Mutex<Vec<u8>>>,
}

impl Pty {
    fn open() -> Self {
        let (mut master, mut slave) = (-1, -1);
        let _allocation = climon2_platform::pty::allocation().unwrap();
        let null = std::ptr::null_mut();
        // SAFETY: openpty writes both descriptors, which are then owned by
        // the files alone; it accepts null for the rest.
        let (master, slave) = unsafe {
            let opened = libc::openpty(&mut master, &mut slave, null, null.cast(), null.cast());
            assert_eq!(opened, 0, "{}", std::io::Error::last_os_error());
            (File::from_raw_fd(master), File::from_raw_fd(slave))
        };
        let shown = Arc::<Mutex<Vec<u8>>>::default();
        let (mut reader, kept) = (master.try_clone().unwrap(), Arc::clone(&shown));
        thread::spawn(move || {
            let mut bytes = [0; 1024];
            while let Ok(count @ 1..) = reader.read(&mut bytes) {
                kept.lock().unwrap().extend_from_slice(&bytes[..count]);
            }
        });
        Self {
            master,
            slave,
            shown,
        }
    }

    fn end(&self) -> Stdio {
        self.slave.try_clone().unwrap().into()
    }

    fn shown(&self) -> String {
        String::from_utf8_lossy(&self.shown.lock().unwrap()).into_owned()
    }

    fn wait_for(&self, text: &str) {
        let found = give_up::poll_for(|| self.shown().contains(text).then_some(()));
        assert!(found.is_some(), "no {text:?} in {:?}", self.shown());
    }

    /// Whether the terminal echoes and edits lines by itself, as a shell
    /// leaves it.
    fn cooked(&self) -> bool {
        // SAFETY: a termios is plain numbers, which tcgetattr fills in.
        let modes = unsafe {
            let mut modes: libc::termios = std::mem::zeroed();
            assert_eq!(libc::tcgetattr(self.slave.as_raw_fd(), &mut modes), 0);
            modes
        };
        let both = libc::ECHO | libc::ICANON;
        modes.c_lflag & both == both
    }
}

/// The command in a terminal, up to its plugin's question.
fn asked(scene: &Scene) -> (Pty, Child) {
    let mut pty = Pty::open();
    let mut command = scene.command(&["--transport", "foo"]);
    let child = command.stdin(pty.end()).stdout(pty.end()).spawn().unwrap();
    assert!(pty.cooked());
    pty.master.write_all(b"12345678\n").unwrap();
    pty.wait_for("Answer (hidden): ");
    assert!(!pty.cooked(), "the terminal would echo a hidden answer");
    (pty, child)
}

/// PRM-04: a prompt is drawn in the command's terminal, which is raw while
/// the plugin runs and as it was afterwards. A warning comes once it is.
#[test]
fn prm_04_the_terminal_is_raw_for_a_prompt_and_given_back() {
    let scene = Scene::new();
    let (mut pty, child) = asked(&scene);
    let heading = "From the transport plugin foo, not from climon2:\r\n  Your token?\r\n";
    pty.wait_for(heading);
    pty.master.write_all(b"s3cret\r").unwrap();
    pty.wait_for("Answer (hidden): ••••••");
    assert!(scene.answer().contains("\"answer\":\"s3cret\""));
    let output = ended(child);
    assert!(pty.cooked(), "the terminal was left raw");
    assert!(!pty.shown().contains("s3cret"), "{}", pty.shown());
    scene.dialled(&output, "transport foo: it offers no address");
}

/// PRM-04: Ctrl+C at a prompt, and a signal, stop the command with their
/// status, without a word, and give the terminal back.
#[test]
fn prm_04_a_stop_gives_the_terminal_back() {
    for (typed, status) in [(true, 130), (false, 143)] {
        let scene = Scene::new();
        let (mut pty, child) = asked(&scene);
        match typed {
            true => pty.master.write_all(b"\x03").unwrap(),
            false => terminate(&child),
        }
        let output = ended(child);
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        assert_eq!(stderr(&output), "PIN: ");
        assert!(pty.cooked(), "the terminal was left raw");
    }
}

/// PRM-04: with no terminal a prompt is `unsupported`, what stdin holds is
/// never read as its answer, and a signal still stops the command.
#[test]
fn prm_04_without_a_terminal_a_prompt_is_unsupported() {
    let scene = Scene::new();
    let output = ended(scene.piped(&["--transport", "foo"]));
    assert!(scene.answer().contains("unsupported"));
    scene.dialled(&output, "transport foo: it offers no address");

    let scene = Scene::new();
    fs::write(scene.home().join("silent"), "").unwrap();
    let child = scene.piped(&["--transport", "foo"]);
    scene.answer();
    terminate(&child);
    let output = ended(child);
    assert_eq!(output.status.code(), Some(143), "{output:?}");
    assert_eq!(stderr(&output), "");
}

/// PLG-05: a plugin that is not there and a word that names none are each
/// one warning, and the address is dialled.
#[test]
fn plg_05_an_unusable_name_is_a_warning() {
    let scene = Scene::new();
    for (name, warning) in [
        ("other", "transport other not loaded: not installed"),
        ("No!", "transport \"No!\" not loaded: not a plugin name"),
    ] {
        scene.dialled(&ended(scene.piped(&["--transport", name])), warning);
    }
    let output = ended(scene.piped(&["--transport", "none"]));
    let text = stderr(&output);
    assert!(text.starts_with("climon2: error: cannot reach"), "{text}");
}
