//! The plugin stand-in of the Host layer, for a monitor (#2399): transport
//! plugins in memory that keep the contract's hub end, each answering
//! `resolve` as its test says, and a home to install them in. No process
//! is started. It is written from the contract and uses none of the
//! host's code but the [`Pipes`] and the [`Launch`] it is reached through.
use climon2_core::layout::HomeLayout;
use climon2_monitor::{Transports, links::Hosting};
use climon2_platform::plugin_file::{Facts, Kind, Source};
use climon2_plugin_host::{Check, Files, Launch, Pipes, Places, Read, Snapshot};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// The user the supplied file facts say the monitor runs as.
const USER: u32 = 1000;

/// The file facts this layer supplies: whatever exists is its user's own,
/// and only they may write it, but for an executable a test left
/// [`Plugins::exposed`].
struct Owned(Plugins);

impl std::fmt::Debug for Owned {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Owned")
    }
}

impl Source for Owned {
    fn user(&self) -> u32 {
        USER
    }

    fn resolved(&self, path: &Path) -> io::Result<PathBuf> {
        fs::metadata(path).map(|_| path.to_owned())
    }

    fn link(&self, _: &Path) -> io::Result<Option<PathBuf>> {
        Ok(None)
    }

    fn facts(&self, path: &Path) -> io::Result<Facts> {
        let kind = if fs::metadata(path)?.is_dir() {
            Kind::Folder
        } else {
            Kind::File
        };
        let file = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = file.strip_prefix("climon2-transport-");
        let whole = path.extension().is_none_or(|kind| kind != "toml");
        let exposed = name.is_some_and(|name| self.0.with(name, |plugin| plugin.exposed));
        Ok(Facts {
            kind,
            owner: USER,
            mode: if whole && exposed { 0o777 } else { 0o755 },
        })
    }
}

/// The contract's `ready`.
const READY: &str = r#"{"jsonrpc":"2.0","method":"ready"}"#;

/// What a plugin answers one `resolve` with.
#[derive(Clone, Debug)]
pub enum Says {
    /// The address it was asked about as its one candidate, or none when
    /// that is no host and port.
    Stored,
    /// These candidates, each a host and a port.
    Candidates(Vec<(String, u16)>),
    /// This error code.
    Error(&'static str),
    /// Nothing, until [`Plugins::offer`].
    Silent,
}

impl Says {
    /// The candidates `addresses` are, in their order.
    pub fn dial<A: ToString>(addresses: &[A]) -> Self {
        let candidate = |address: &A| {
            let address = address.to_string();
            let (host, port) = address.rsplit_once(':').unwrap();
            (host.to_owned(), port.parse().unwrap())
        };
        Self::Candidates(addresses.iter().map(candidate).collect())
    }
}

/// One plugin, by its name: how it answers, and what every process of it
/// was sent.
#[derive(Default)]
struct Plugin {
    /// What each `resolve` to come is answered with, the last one for
    /// every one after it. With none, every `resolve` gets no candidates.
    script: Vec<Says>,
    /// Every line its host wrote to it, whole, whichever process read it.
    heard: Vec<String>,
    /// How many processes of it were started.
    starts: usize,
    /// The id of each `resolve` its running process has not answered.
    unresolved: Vec<Value>,
    /// What its running process wrote and its host has not read.
    output: Vec<u8>,
    /// What it wrote to its standard error and its host has not read.
    errors: Vec<u8>,
    exited: bool,
    /// Whether it ignores `stop` and its standard input closing, so that
    /// only a kill ends it.
    stubborn: bool,
    /// Whether it breaks the contract in answer to `hello`.
    garbled: bool,
    /// Whether others than its user may write its executable.
    exposed: bool,
    /// How often its host found it saying `ready` again, while it says so
    /// without end.
    flood: Option<u16>,
}

impl Plugin {
    fn send(&mut self, message: &Value) {
        self.output
            .extend_from_slice(format!("{message}\n").as_bytes());
    }

    fn result(&mut self, id: &Value, result: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn hears(&mut self, name: &str, line: &str) {
        self.heard.push(line.to_owned());
        let message: Value = serde_json::from_str(line).unwrap();
        let id = &message["id"];
        match message["method"].as_str() {
            Some("hello") if self.garbled => self.output.extend_from_slice(b"no contract\n"),
            Some("hello") => self.result(
                id,
                &json!({"version": 1, "name": name, "web": false, "link": ["hub"],
                    "capabilities": []}),
            ),
            Some("start") => self.result(id, &json!({})),
            Some("resolve") => self.resolves(id, &message["params"]["address"]),
            Some("stop") => self.stopped(),
            _ => {}
        }
    }

    /// What its host reads of a plugin that says `ready` without end: a
    /// hundred more each time, and an address it never reported before.
    fn floods(&mut self) -> Vec<u8> {
        let Some(turn) = &mut self.flood else {
            return Vec::new();
        };
        *turn = turn.wrapping_add(1);
        let reports = json!({"jsonrpc": "2.0", "method": "state", "params": {
            "state": "up", "addresses": [{"host": format!("host-{turn}"), "port": 7222}]}});
        let mut lines = format!("{READY}\n").repeat(100);
        lines.push_str(&format!("{reports}\n"));
        lines.into_bytes()
    }

    fn stopped(&mut self) {
        self.exited = !self.stubborn;
    }

    fn resolves(&mut self, id: &Value, address: &Value) {
        let says = match self.script.len() {
            0 => Says::Candidates(Vec::new()),
            1 => self.script[0].clone(),
            _ => self.script.remove(0),
        };
        match says {
            Says::Stored => {
                let port = |(host, port): (&str, &str)| Some((host.to_owned(), port.parse().ok()?));
                let stored = address.as_str().unwrap().rsplit_once(':').and_then(port);
                self.offers(id, &Vec::from_iter(stored));
            }
            Says::Candidates(candidates) => self.offers(id, &candidates),
            Says::Error(code) => self.send(&json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32000, "message": "", "data": {"code": code}}})),
            Says::Silent => self.unresolved.push(id.clone()),
        }
    }

    /// Answers the `resolve` of this `id` with `candidates`.
    fn offers(&mut self, id: &Value, candidates: &[(String, u16)]) {
        let candidates: Vec<_> = candidates
            .iter()
            .map(|(host, port)| json!({"host": host, "port": port}))
            .collect();
        self.result(id, &json!({"candidates": candidates}));
    }

    fn offer(&mut self, candidates: &[(String, u16)]) {
        let id = self.unresolved.remove(0);
        self.offers(&id, candidates);
    }
}

/// The plugins of one test's home, in memory: what the monitor under test
/// is given to start them with, and what the test holds to script them
/// and to read what they were sent.
#[derive(Clone, Default)]
pub struct Plugins(Arc<Mutex<BTreeMap<String, Plugin>>>);

impl Plugins {
    /// Puts both files of a hub-end plugin called `name` in the `plugins`
    /// folder of the home at `root`.
    pub fn install(root: &Path, name: &str) {
        let folder = root.join("plugins");
        fs::create_dir_all(&folder).unwrap();
        let file = format!("climon2-transport-{name}");
        let executable = format!("{file}{}", std::env::consts::EXE_SUFFIX);
        fs::write(folder.join(executable), "never run").unwrap();
        fs::write(folder.join(format!("{file}.toml")), "link = [\"hub\"]").unwrap();
    }

    /// What a monitor of the home at `root` is given: these plugins, found
    /// where the home's are, with the home's options as they are now.
    pub fn transports(&self, root: &Path) -> Transports {
        let (places, options) = self.found(root);
        Transports::launching(self.clone(), places, options)
    }

    /// What a command of the home at `root` that dials by itself is given
    /// (#2402): the same.
    pub fn hosting(&self, root: &Path) -> Hosting<Self> {
        let (places, options) = self.found(root);
        Hosting::launching(self.clone(), places, options)
    }

    fn found(&self, root: &Path) -> (Places, Snapshot) {
        let home = HomeLayout::at(root).unwrap();
        let places =
            Places::new(&root.join("version"), &home).checked_by(Check::unix(Owned(self.clone())));
        (places, Snapshot::take(&home))
    }

    fn with<T>(&self, name: &str, act: impl FnOnce(&mut Plugin) -> T) -> T {
        let mut plugins = self.0.lock().unwrap();
        act(plugins.entry(name.to_owned()).or_default())
    }

    /// The plugin `name` answers each `resolve` to come as `script` says
    /// in turn, and every one after them as its last entry says.
    pub fn script(&self, name: &str, script: &[Says]) {
        self.with(name, |plugin| plugin.script = script.to_vec());
    }

    /// The plugin `name` answers the oldest `resolve` it left unanswered
    /// with `candidates`.
    pub fn offer<A: ToString>(&self, name: &str, candidates: &[A]) {
        let Says::Candidates(candidates) = Says::dial(candidates) else {
            unreachable!("candidates")
        };
        self.with(name, |plugin| plugin.offer(&candidates));
    }

    /// The plugin `name` writes `line` to its host, as it is.
    pub fn say(&self, name: &str, line: &str) {
        self.with(name, |plugin| {
            plugin.output.extend_from_slice(line.as_bytes())
        });
    }

    /// The plugin `name` says `ready`, `times` over.
    pub fn ready(&self, name: &str, times: usize) {
        self.say(name, &format!("{READY}\n").repeat(times));
    }

    /// The plugin `name` says `ready` from now on whenever its host reads,
    /// and reports another address each time.
    pub fn floods(&self, name: &str) {
        self.with(name, |plugin| plugin.flood = Some(0));
    }

    /// The plugin `name` writes `line` to its standard error.
    pub fn complain(&self, name: &str, line: &str) {
        self.with(name, |plugin| {
            plugin.errors.extend_from_slice(line.as_bytes())
        });
    }

    /// The running process of the plugin `name` exits.
    pub fn crash(&self, name: &str) {
        self.with(name, |plugin| plugin.exited = true);
    }

    /// The plugin `name` stops only when it is killed.
    pub fn ignores_stop(&self, name: &str) {
        self.with(name, |plugin| plugin.stubborn = true);
    }

    /// The plugin `name` answers `hello` with a line that is not the
    /// contract's.
    pub fn garbles(&self, name: &str) {
        self.with(name, |plugin| plugin.garbled = true);
    }

    /// Whether others than its user may write the executable of the plugin
    /// `name`, from now on.
    pub fn exposed(&self, name: &str, exposed: bool) {
        self.with(name, |plugin| plugin.exposed = exposed);
    }

    /// Whether a process of the plugin `name` runs.
    pub fn running(&self, name: &str) -> bool {
        self.with(name, |plugin| plugin.starts > 0 && !plugin.exited)
    }

    /// How many processes of the plugin `name` were started.
    pub fn starts(&self, name: &str) -> usize {
        self.with(name, |plugin| plugin.starts)
    }

    /// Every message the plugin `name` was sent, by all its processes.
    pub fn heard(&self, name: &str) -> Vec<Value> {
        let heard = self.with(name, |plugin| plugin.heard.clone());
        let read = |line: &String| serde_json::from_str(line).unwrap();
        heard.iter().map(read).collect()
    }

    /// The `params` of every `method` message the plugin `name` was sent.
    pub fn sent(&self, name: &str, method: &str) -> Vec<Value> {
        let heard = self.heard(name).into_iter();
        let named = heard.filter(|message| message["method"] == method);
        named.map(|message| message["params"].clone()).collect()
    }
}

/// One process of a plugin, as its host holds it.
pub struct Memory {
    plugins: Plugins,
    name: String,
    /// Which of the plugin's processes it is.
    start: usize,
    unread: Vec<u8>,
}

impl Memory {
    /// Acts on its plugin while this is its running process, or gives
    /// `gone`.
    fn running<T>(&self, gone: T, act: impl FnOnce(&mut Plugin) -> T) -> T {
        self.plugins.with(&self.name, |plugin| {
            if plugin.starts == self.start && !plugin.exited {
                act(plugin)
            } else {
                gone
            }
        })
    }
}

impl Launch for Plugins {
    type Pipes = Memory;

    /// Starts a process of the plugin whose checked executable `files`
    /// names.
    fn launch(&mut self, files: &Files) -> io::Result<Memory> {
        let file = files.executable.file_stem().unwrap().to_string_lossy();
        let name = file.strip_prefix("climon2-transport-").unwrap().to_owned();
        let start = self.with(&name, |plugin| {
            plugin.starts += 1;
            plugin.exited = false;
            plugin.unresolved.clear();
            plugin.output.clear();
            plugin.starts
        });
        Ok(Memory {
            plugins: self.clone(),
            name,
            start,
            unread: Vec::new(),
        })
    }
}

impl Pipes for Memory {
    fn write(&mut self, line: &[u8]) -> io::Result<()> {
        self.unread.extend_from_slice(line);
        while let Some(end) = self.unread.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = self.unread.drain(..=end).collect();
            let line = String::from_utf8(line).unwrap();
            let name = self.name.clone();
            let broken: io::Result<()> = Err(io::ErrorKind::BrokenPipe.into());
            self.running(broken, |plugin| {
                plugin.hears(&name, line.trim_end());
                Ok(())
            })?;
        }
        Ok(())
    }

    fn read(&mut self) -> Read {
        self.plugins.with(&self.name, |plugin| {
            if plugin.starts != self.start {
                return Read::Closed;
            }
            if !plugin.output.is_empty() {
                return Read::Bytes(std::mem::take(&mut plugin.output));
            }
            if plugin.exited {
                return Read::Closed;
            }
            let flood = plugin.floods();
            if flood.is_empty() {
                Read::Nothing
            } else {
                Read::Bytes(flood)
            }
        })
    }

    fn kill(&mut self) {
        self.running((), |plugin| plugin.exited = true);
    }

    fn close(&mut self) {
        self.running((), Plugin::stopped);
    }

    fn diagnostics(&mut self) -> Read {
        let errors = self.running(Vec::new(), |plugin| std::mem::take(&mut plugin.errors));
        if errors.is_empty() {
            Read::Nothing
        } else {
            Read::Bytes(errors)
        }
    }
}
