//! A transcript's file, as `transcripts/README.md` of the contract
//! reference describes it, read strictly: a line of no known form fails.
use serde_json::Value;
use std::{fs, path::PathBuf};

/// The contract reference's folder.
pub fn reference() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/for-humans/protocol/transport-plugin")
}

/// Something the host does that no line of the plugin's caused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Act {
    Resolve,
    Release,
    Dismiss,
    Answer,
    BackOut,
    CannotPrompt,
    Stop,
}

/// Each act by its word in a file.
const ACTS: [(&str, Act); 7] = [
    ("resolve", Act::Resolve),
    ("release", Act::Release),
    ("dismiss", Act::Dismiss),
    ("answer", Act::Answer),
    ("back-out", Act::BackOut),
    ("cannot-prompt", Act::CannotPrompt),
    ("stop", Act::Stop),
];

/// One line of an exchange. A message is without its line feed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Step {
    HostDoes(Act),
    HostSends(String),
    HostCloses,
    PluginSends(String),
    PluginCloses,
}

impl Step {
    /// The message this step sends, and whether the host sends it.
    pub fn message(&self) -> Option<(bool, Value)> {
        let (host, line) = match self {
            Self::HostSends(line) => (true, line),
            Self::PluginSends(line) => (false, line),
            _ => return None,
        };
        Some((host, serde_json::from_str(line).expect(line)))
    }

    /// Whether the host is what this step shows, and not what it is given.
    pub fn is_the_hosts(&self) -> bool {
        matches!(self, Self::HostSends(_) | Self::HostCloses)
    }
}

#[derive(Clone, Debug)]
pub struct Transcript {
    pub name: String,
    /// The values the host draws, in the order it first uses them.
    pub handles: Vec<String>,
    pub steps: Vec<Step>,
}

impl Transcript {
    pub fn parse(name: &str, text: &str) -> Self {
        let title = format!("# Contract version 1: {name}\n");
        assert!(text.starts_with(&title), "{name}: its first line");
        assert!(text.ends_with('\n') && !text.contains('\r'), "{name}: LF");
        let mut read = Self {
            name: name.to_owned(),
            handles: Vec::new(),
            steps: Vec::new(),
        };
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            match line.strip_prefix("handle ") {
                Some(handle) => read.handles.push(handle.to_owned()),
                None => read.steps.push(step(line)),
            }
        }
        read
    }

    /// The lines both sides write, in order.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.steps.iter().filter_map(|step| match step {
            Step::HostSends(line) | Step::PluginSends(line) => Some(line.as_str()),
            _ => None,
        })
    }
}

fn step(line: &str) -> Step {
    let act = |word| ACTS.iter().find(|(known, _)| *known == word);
    if let Some(message) = line.strip_prefix("host sends ") {
        Step::HostSends(message.to_owned())
    } else if let Some(message) = line.strip_prefix("plugin sends ") {
        Step::PluginSends(message.to_owned())
    } else if let Some((_, act)) = line.strip_prefix("host does ").and_then(act) {
        Step::HostDoes(*act)
    } else {
        match line {
            "host closes" => Step::HostCloses,
            "plugin closes" => Step::PluginCloses,
            other => panic!("no line of a transcript is {other:?}"),
        }
    }
}

/// Every transcript of contract version 1, by name.
pub fn all() -> Vec<Transcript> {
    let entries = fs::read_dir(reference().join("transcripts")).unwrap();
    let paths = entries.map(|entry| entry.unwrap().path());
    let mut files: Vec<PathBuf> = paths
        .filter(|path| path.file_name().unwrap() != "README.md")
        .collect();
    files.sort();
    let read = files.iter().map(|path| {
        assert_eq!(path.extension().unwrap(), "txt", "{}", path.display());
        let name = path.file_stem().unwrap().to_str().unwrap();
        Transcript::parse(name, &fs::read_to_string(path).unwrap())
    });
    read.collect()
}
