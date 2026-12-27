//! ngrok's configuration file: where it is, whether it changed, and the
//! settings of the plugin's own that go on top of it. The plugin never
//! opens the user's file, which holds the authtoken.
use climon2_plugin_base::Folder;
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// What every run of ngrok's agent is given on top of the user's own file:
/// no local control interface, which any local program could use.
const OURS: &str = "version: \"3\"\nagent:\n  web_addr: false\n";

/// Where ngrok keeps its file on `system`, by the variables `variable`
/// gives, as <https://ngrok.com/docs/agent/config/> says. `None` when they
/// do not say.
pub fn place(system: &str, variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    // One that is no full path is in the working directory.
    let folder = |name| {
        variable(name)
            .map(PathBuf::from)
            .filter(|at| at.is_absolute())
    };
    let settings = match system {
        "windows" => folder("LOCALAPPDATA"),
        "macos" => folder("HOME").map(|home| home.join("Library/Application Support")),
        _ => folder("XDG_CONFIG_HOME").or_else(|| folder("HOME").map(|home| home.join(".config"))),
    };
    settings.map(|settings| settings.join("ngrok").join("ngrok.yml"))
}

/// What tells one content of the file from the next, without reading it.
type Mark = Option<(SystemTime, u64)>;

/// The user's file, there or not.
pub struct Configuration {
    file: Option<PathBuf>,
    /// The file as it was when ngrok was last to read it.
    read: Mark,
}

impl Configuration {
    pub fn at(file: Option<PathBuf>) -> Self {
        Self { file, read: None }
    }

    /// Whether the file is another than ngrok was last to read.
    pub fn changed(&self) -> bool {
        self.mark() != self.read
    }

    /// The settings for a run that begins now.
    pub fn begin(&mut self) -> io::Result<Settings> {
        // Marked first: a change while ngrok reads it is seen later.
        self.read = self.mark();
        let users = self.file.clone().filter(|_| self.read.is_some());
        Settings::over(users)
    }

    fn mark(&self) -> Mark {
        let file = fs::metadata(self.file.as_ref()?).ok()?;
        Some((file.modified().ok()?, file.len()))
    }
}

/// The settings of one run: the user's file if there is one, and the
/// plugin's own in a private temporary folder that goes with this.
pub struct Settings {
    users: Option<PathBuf>,
    folder: Folder,
}

impl Settings {
    fn over(users: Option<PathBuf>) -> io::Result<Self> {
        let folder = Folder::new()?;
        fs::write(ours(folder.path()), OURS)?;
        Ok(Self { users, folder })
    }

    /// The arguments that have ngrok read them. Of two files the later one
    /// has the last word, so the plugin's own comes last.
    pub fn arguments(&self) -> impl Iterator<Item = OsString> {
        let files = self.users.iter().cloned().chain([ours(self.folder.path())]);
        files.flat_map(|file| ["--config".into(), file.into_os_string()])
    }
}

fn ours(folder: &Path) -> PathBuf {
    folder.join("climon2.yml")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full path on the system the test runs on.
    fn full(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    #[test]
    fn the_file_is_where_ngrok_documents_it_on_each_system() {
        let all = |name: &str| Some(full(name).into_os_string());
        for (system, expected) in [
            ("windows", full("LOCALAPPDATA")),
            ("macos", full("HOME").join("Library/Application Support")),
            ("linux", full("XDG_CONFIG_HOME")),
        ] {
            let expected = expected.join("ngrok").join("ngrok.yml");
            assert_eq!(place(system, all), Some(expected), "{system}");
            assert_eq!(place(system, |_| None), None, "{system}");
            let relative = |_: &str| Some("here".into());
            assert_eq!(place(system, relative), None, "{system}");
        }
        let home = |name: &str| (name == "HOME").then(|| full("HOME").into());
        let expected = full("HOME").join(".config/ngrok/ngrok.yml");
        assert_eq!(place("linux", home), Some(expected));
    }
}
