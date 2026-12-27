//! The Plugin layer's harness: a climon2 home and a version folder of the
//! test's own, the plugin stand-in installed in them as a real program,
//! and the test's clock. When a scenario ends, however it was about, the
//! blanket checks are made: nothing of it is left running, and no secret
//! of it is in a file of the home or in what the host logged.
use climon2_core::{layout::HomeLayout, plugin::PluginName};
use climon2_plugin_host::{
    Event, Places, Plugin, Programs, Report, Serving, Snapshot, Standing, State,
};
use climon2_plugin_stand_in::{EVERYTHING, PluginStandIn, Run, wait_for};
use climon2_provider_stand_in::{Call, Program, ProviderStandIn};
use std::{
    cell::RefCell,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// The port a scenario names in `start`.
pub const PORT: u16 = 49_152;

/// A plugin its host keeps as a real program.
pub type Kept = Plugin<Programs>;

pub const LOADED: Standing = Standing::Running(Report::Starting);

pub struct Scenario {
    root: tempfile::TempDir,
    pub stand_in: PluginStandIn,
    /// The test's clock. No moment is special: it does not begin at zero.
    pub now: Duration,
    /// Every line a plugin's standard error gave the host's log.
    log: RefCell<Vec<String>>,
    secrets: Vec<&'static str>,
}

impl Scenario {
    /// An empty version folder and an empty home, with no `plugins`
    /// folder.
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for folder in ["version", "home"] {
            folder_at(&root.path().join(folder));
        }
        Self {
            root,
            stand_in: PluginStandIn::new(),
            now: Duration::from_millis(259_200_789),
            log: RefCell::default(),
            secrets: Vec::new(),
        }
    }

    /// A scenario with the stand-in installed as `foo`, declaring every
    /// role and end.
    pub fn installed() -> Self {
        let scenario = Self::new();
        scenario.install(EVERYTHING);
        scenario
    }

    fn root(&self) -> PathBuf {
        self.root.path().canonicalize().unwrap()
    }

    pub fn version(&self) -> PathBuf {
        self.root().join("version")
    }

    pub fn home(&self) -> PathBuf {
        self.root().join("home")
    }

    /// A folder beside the two, made as the file check wants one.
    pub fn elsewhere(&self) -> PathBuf {
        let folder = self.root().join("elsewhere");
        folder_at(&folder);
        folder
    }

    /// The home's `plugins` folder, made as its user makes it.
    pub fn plugins(&self) -> PathBuf {
        let folder = self.home().join("plugins");
        folder_at(&folder);
        folder
    }

    /// Installs the stand-in as `foo` in the home's `plugins` folder, with
    /// a metadata file that says `metadata`. Gives the executable.
    pub fn install(&self, metadata: &str) -> PathBuf {
        self.stand_in.install(&self.plugins(), "foo", metadata)
    }

    /// The metadata file of `foo`.
    pub fn metadata(&self) -> PathBuf {
        self.plugins().join("climon2-transport-foo.toml")
    }

    /// The options file of `foo`.
    pub fn options(&self) -> PathBuf {
        self.home().join("transport-foo.toml")
    }

    pub fn layout(&self) -> HomeLayout {
        HomeLayout::at(&self.home()).unwrap()
    }

    /// A host that starts now reads the home's options files and starts
    /// `foo` for `serving`, as a real program.
    pub fn start(&self, serving: Serving) -> Kept {
        self.start_with(&Snapshot::take(&self.layout()), serving)
    }

    /// The same for a host that read the options files earlier.
    pub fn start_with(&self, snapshot: &Snapshot, serving: Serving) -> Kept {
        self.start_named("foo", snapshot, serving)
    }

    /// The same for the plugin `name`.
    pub fn start_named(&self, name: &str, snapshot: &Snapshot, serving: Serving) -> Kept {
        let layout = self.layout();
        let places = Places::new(&self.version(), &layout);
        let name = PluginName::parse(name).unwrap();
        let launch = Programs::new(&layout);
        Plugin::start(launch, &places, snapshot, name, serving, self.now)
    }

    /// Installs climon2's own plugin `name` in the version folder, as a
    /// release does: the executable Cargo built, and the metadata file of
    /// its package. Gives the executable.
    pub fn package(&self, name: &str) -> PathBuf {
        let name = format!("climon2-transport-{name}");
        let test = env::current_exe().unwrap();
        let built = test.ancestors().nth(2).unwrap().join(&name);
        assert!(
            built.is_file(),
            "missing {}; build it with `cargo test -p {name} --no-run`",
            built.display()
        );
        let installed = self.version().join(&name);
        // Only `cp` holds the copy open for writing, never a process that
        // another test's thread may fork.
        let copied = Command::new("cp").arg(&built).arg(&installed).status();
        assert!(copied.unwrap().success());
        mode(&installed, 0o755);
        let file = format!("{name}.toml");
        let packages = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let metadata = self.version().join(&file);
        fs::copy(packages.join(&name).join(&file), &metadata).unwrap();
        mode(&metadata, 0o644);
        installed
    }

    /// Installs a provider stand-in where nothing looks for it by itself,
    /// for a plugin's `program` option to name.
    pub fn provider(&self, program: Program) -> ProviderStandIn {
        ProviderStandIn::install(program, &self.elsewhere())
    }

    /// What of this scenario runs now: every process started from a file of
    /// its folders, as `ps` words it.
    pub fn processes(&self) -> Vec<String> {
        let output = Command::new("ps").args(["-A", "-o", "args="]).output();
        let output = output.unwrap();
        assert!(output.status.success(), "{output:?}");
        let root = self.root();
        let root = root.to_str().unwrap();
        let processes = String::from_utf8_lossy(&output.stdout);
        let ours = processes.lines().filter(|line| line.starts_with(root));
        ours.map(str::to_owned).collect()
    }

    /// `foo` started for the web role and taken through the first
    /// exchange, and its one run.
    pub fn loaded(&self) -> (Kept, Run) {
        self.loaded_for(Serving::Web { port: PORT })
    }

    pub fn loaded_for(&self, serving: Serving) -> (Kept, Run) {
        let mut plugin = self.start(serving);
        self.load(&mut plugin);
        (plugin, self.stand_in.wait_for_run(1))
    }

    /// Takes turns until the plugin's process has acknowledged `start`.
    pub fn load(&self, plugin: &mut Kept) {
        self.until(plugin, "the plugin to be loaded", |plugin, _| {
            assert!(!plugin.finished(), "the plugin is {:?}", plugin.standing());
            let host = plugin.host();
            host.is_some_and(|host| matches!(host.state(), State::Loaded(_)))
        });
        assert_eq!(plugin.standing(), LOADED);
    }

    /// The host takes turns at the clock's time until `done` says so of
    /// the plugin and of every event of those turns. Gives the events.
    pub fn until(
        &self,
        plugin: &mut Kept,
        what: &str,
        mut done: impl FnMut(&mut Kept, &[Event]) -> bool,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        wait_for(what, || {
            events.extend(self.turn(plugin));
            done(plugin, &events).then_some(())
        });
        events
    }

    /// The host takes one turn at the clock's time.
    pub fn turn(&self, plugin: &mut Kept) -> Vec<Event> {
        let events = plugin.turn(self.now);
        let mut log = self.log.borrow_mut();
        log.extend(events.iter().filter_map(|event| match event {
            Event::Diagnostic(line) => Some(line.clone()),
            _ => None,
        }));
        events
    }

    /// Takes turns until the sentence the user reads of the packaged plugin
    /// `name` begins with `begins`, and gives it whole. A packaged plugin
    /// runs on the system's clock: on a slow machine it may first say that
    /// its provider's program did not answer in time, and asks it again.
    pub fn says(&self, plugin: &mut Kept, name: &str, begins: &str) -> String {
        let name = PluginName::parse(name).unwrap();
        let mut says = None;
        self.until(
            plugin,
            &format!("the plugin to say {begins:?}"),
            |plugin, _| {
                let Standing::Running(report) = plugin.standing() else {
                    panic!("the plugin is {:?}", plugin.standing());
                };
                says = report.why(&name).filter(|why| why.starts_with(begins));
                says.is_some()
            },
        );
        says.unwrap()
    }

    /// Takes turns until a plugin at the hub end has said that candidates
    /// are ready and is up: between the two it may have missed an answer.
    pub fn ready(&self, plugin: &mut Kept) {
        self.until(plugin, "the plugin to be ready", |plugin, events| {
            let up = matches!(plugin.standing(), Standing::Running(Report::Up(_)));
            up && events.contains(&Event::Ready)
        });
    }

    /// Waits until the packaged plugin at `executable` runs, once, as its
    /// host starts it. A process it is just starting still has its name, and
    /// its provider's program may run beside it.
    pub fn runs_once(&self, executable: &Path) {
        let executable = executable.to_str().unwrap();
        let serves = format!("{executable} serve");
        wait_for("the plugin to run once", || {
            let mut processes = self.processes();
            processes.retain(|process| process.starts_with(executable));
            (processes == [serves.as_str()]).then_some(())
        });
    }

    /// Moves the clock on by `time` with no turn taken.
    pub fn later(&mut self, time: Duration) {
        self.now += time;
    }

    /// Takes turns until nothing of the plugin runs and nothing will.
    pub fn finish(&self, plugin: &mut Kept) {
        self.until(plugin, "the plugin to be finished", |plugin, _| {
            plugin.finished()
        });
    }

    /// Names a secret the scenario uses, which the blanket checks look
    /// for.
    pub fn secret(&mut self, secret: &'static str) {
        self.secrets.push(secret);
    }

    /// Whether no stand-in was ever run, in any way.
    pub fn never_started(&self) -> bool {
        self.stand_in.runs().is_empty()
    }
}

/// The calls of `provider` that begin with `words` and still play, waited
/// for until there are `count`. A test finds a call this way and not by its
/// number: a packaged plugin whose provider's program answered late may have
/// ended an earlier one and begun again.
pub fn playing(provider: &ProviderStandIn, words: &[&str], count: usize) -> Vec<Call> {
    wait_for(&format!("{count} calls of {words:?} to play"), || {
        let mut calls = provider.calls();
        calls.retain(|call| call.end().is_none() && call.arguments().starts_with(&owned(words)));
        (calls.len() == count).then_some(calls)
    })
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

/// The blanket checks, after every scenario that did not already fail. A
/// test drops its plugins before its scenario, and a dropped plugin is
/// killed, so a process found here is one the host's kill did not end.
impl Drop for Scenario {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let home = self.home();
        let log = self.log.borrow();
        self.stand_in.check(&[&home], &log, &self.secrets);
        // A packaged plugin and a provider stand-in are found by their
        // files. A process is gone a moment after its kill.
        wait_for("everything of the scenario to be gone", || {
            self.processes().is_empty().then_some(())
        });
    }
}

fn folder_at(folder: &Path) {
    fs::create_dir_all(folder).unwrap();
    mode(folder, 0o755);
}

/// Makes `path` hold `mode` exactly.
pub fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// The host's sentence for a plugin it did not load.
pub fn sentence(plugin: &Kept) -> String {
    match plugin.standing() {
        Standing::NotLoaded(refusal) => refusal.to_string(),
        other => panic!("the plugin is {other:?}"),
    }
}

pub fn seconds(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

pub const MILLISECOND: Duration = Duration::from_millis(1);
