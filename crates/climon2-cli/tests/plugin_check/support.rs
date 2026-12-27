//! A version folder with the CLI in it, a climon2 home, and the plugin
//! stand-in installed in the home as `foo`. When a test ends the
//! stand-in's blanket checks are made: nothing is left running, and no
//! secret of the test is in a file of the home or in what was printed.
use climon2_cli::plugin::check::{self, Check, Findings, Verdict};
use climon2_core::{layout::HomeLayout, plugin::PluginName};
use climon2_plugin_host::Places;
use climon2_plugin_stand_in::{Behaviour, EVERYTHING, GiveUp, PluginStandIn};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    env::consts::EXE_SUFFIX,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};

/// What every options file here holds, and no plugin may be told.
pub const SECRET: &str = "correct horse battery staple";

pub struct Setup {
    root: tempfile::TempDir,
    pub stand_in: PluginStandIn,
    printed: RefCell<Vec<String>>,
}

/// What a run of the command came to.
pub struct Ran {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// A plugin that keeps the contract, with no option of its own.
pub fn exact() -> Behaviour {
    Behaviour::exact().knowing(&[])
}

impl Setup {
    /// An empty version folder and an empty home.
    pub fn new() -> Self {
        let setup = Self {
            root: tempfile::tempdir().unwrap(),
            stand_in: PluginStandIn::new(),
            printed: RefCell::default(),
        };
        setup.stand_in.always(exact());
        for folder in [setup.version(), setup.home()] {
            fs::create_dir_all(&folder).unwrap();
            own(&folder, 0o755);
        }
        setup
    }

    /// The same with the stand-in installed, declaring `metadata`.
    pub fn declaring(metadata: &str) -> Self {
        let setup = Self::new();
        fs::create_dir(setup.plugins()).unwrap();
        own(&setup.plugins(), 0o755);
        setup.stand_in.install(&setup.plugins(), "foo", metadata);
        setup
    }

    pub fn installed() -> Self {
        Self::declaring(EVERYTHING)
    }

    fn root(&self) -> PathBuf {
        climon2_platform::runtime::canonical_home(self.root.path()).unwrap()
    }

    /// The version folder, which holds the CLI once a test runs it.
    pub fn version(&self) -> PathBuf {
        self.root().join("install").join("1.2.3")
    }

    pub fn home(&self) -> PathBuf {
        self.root().join("home")
    }

    pub fn plugins(&self) -> PathBuf {
        self.home().join("plugins")
    }

    pub fn program(&self) -> PathBuf {
        let file = format!("climon2-transport-foo{EXE_SUFFIX}");
        self.plugins().join(file)
    }

    pub fn metadata(&self) -> PathBuf {
        self.plugins().join("climon2-transport-foo.toml")
    }

    pub fn write_options(&self, text: &str) {
        fs::write(self.home().join("transport-foo.toml"), text).unwrap();
    }

    /// The file whose text is the command's clock (`CLIMON2_CLI_CLOCK`).
    pub fn clock(&self) -> PathBuf {
        self.root().join("clock")
    }

    /// Runs `c2` with `arguments` on a clock that stands still, so that no
    /// machine is too slow for it.
    pub fn run(&self, arguments: &[&str]) -> Ran {
        self.run_while(arguments, || {})
    }

    /// The same, while the test does `meanwhile`.
    pub fn run_while(&self, arguments: &[&str], meanwhile: impl FnOnce()) -> Ran {
        let command = self
            .command(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        meanwhile();
        self.ran(command)
    }

    /// `c2` with `arguments`, on a clock that stands still, not yet run.
    pub fn command(&self, arguments: &[&str]) -> Command {
        let cli = self.version().join(format!("climon2-cli{EXE_SUFFIX}"));
        if !cli.exists() {
            copy_executable(Path::new(env!("CARGO_BIN_EXE_climon2-cli")), &cli);
        }
        fs::write(self.clock(), "=0").unwrap();
        let mut command = Command::new(cli);
        command
            .args(arguments)
            .env("CLIMON2_HOME", self.home())
            .env("CLIMON2_CLI_CLOCK", self.clock())
            .env_remove("CLIMON2_LOG");
        command
    }

    /// What `command` came to, once it has ended.
    pub fn ran(&self, command: Child) -> Ran {
        let output = command.wait_with_output().unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        let ran = Ran {
            code: output.status.code(),
            stdout: text(output.stdout),
            stderr: text(output.stderr),
        };
        self.has_printed(&ran.stdout);
        self.has_printed(&ran.stderr);
        ran
    }

    /// Keeps `text` to be looked through for the test's secret.
    pub fn has_printed(&self, text: &str) {
        self.printed.borrow_mut().push(text.to_owned());
    }

    /// The home, and where its plugins are.
    pub fn found(&self) -> (HomeLayout, Places) {
        let home = HomeLayout::at(&self.home()).unwrap();
        let places = Places::new(&self.version(), &home);
        (home, places)
    }

    /// Checks `foo` in this process, on `clock`.
    pub fn check_on(&self, clock: &mut dyn FnMut() -> Duration) -> Findings {
        let (home, places) = self.found();
        let name = PluginName::parse("foo").unwrap();
        let give_up = GiveUp::new();
        let mut clock = || {
            give_up.unless_hung("the check of a plugin");
            clock()
        };
        let findings = check::check(&home, &places, &name, Some(&mut clock)).unwrap();
        self.printed.borrow_mut().push(findings.to_string());
        findings
    }

    /// The same on a clock that stands still.
    pub fn check(&self) -> Findings {
        self.check_on(&mut || Duration::from_secs(1000))
    }

    /// Every path of the home, with what each file holds.
    pub fn tree(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        tree(&self.home())
    }
}

fn tree(folder: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(tree(&path));
            found.insert(path, None);
        } else {
            let held = fs::read(&path).unwrap();
            found.insert(path, Some(held));
        }
    }
    found
}

impl Drop for Setup {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        // The options file is the one place the secret belongs.
        let _ = fs::remove_file(self.home().join("transport-foo.toml"));
        let printed = self.printed.borrow();
        self.stand_in.check(&[&self.home()], &printed, &[SECRET]);
    }
}

/// The checks that failed.
pub fn failures(findings: &Findings) -> Vec<Check> {
    let failed = findings.verdicts().filter_map(|(check, verdict)| {
        let failed = matches!(verdict, Verdict::Failed(_));
        failed.then_some(check)
    });
    failed.collect()
}

/// Gives `path` the Unix permission bits `mode`, whatever the umask.
#[cfg(unix)]
pub fn own(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}
#[cfg(windows)]
pub fn own(_path: &Path, _mode: u32) {}

#[cfg(unix)]
use climon2_test_term::copy_executable;
#[cfg(windows)]
fn copy_executable(from: &Path, to: &Path) {
    fs::copy(from, to).unwrap();
}
