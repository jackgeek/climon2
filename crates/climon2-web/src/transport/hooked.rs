//! A transport that a test sets, in a test build alone: the file
//! `CLIMON2_WEB_TRANSPORT` names lists the addresses it reports, one on
//! each line, with nothing said of who reads or reaches them. It is
//! installed under every name, so the test chooses one with `web.transport`
//! or `--transport` as a user does. It carries nothing itself: a test's
//! own proxy does.
//!
//! An address that the file lists no longer is withdrawn, once and for the
//! run. While the file cannot be read nothing is, so a test puts a changed
//! file in its place whole.
use super::{Plugin, Plugins, Report};
use climon2_core::config::web::PluginName;
use std::{fs, io, path::PathBuf};

/// The transport, whose addresses the file at `path` lists.
#[derive(Clone, Debug)]
pub(super) struct Hooked {
    path: PathBuf,
    /// The addresses it reported and has not withdrawn.
    reported: Vec<String>,
}

impl Hooked {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            reported: Vec::new(),
        }
    }

    /// The addresses that the file lists now.
    fn listed(&self) -> io::Result<Vec<String>> {
        let text = fs::read_to_string(&self.path)?;
        Ok(text.lines().map(str::to_owned).collect())
    }
}

impl Plugins for Hooked {
    fn installed(&self, _: &PluginName) -> Option<Box<dyn Plugin>> {
        Some(Box::new(self.clone()))
    }
}

impl Plugin for Hooked {
    fn start(&mut self, _: u16) -> Vec<Report> {
        self.reported = self.listed().unwrap_or_default();
        let reported = self.reported.iter().cloned();
        let report = |address| Report {
            address,
            reads: None,
            reach: None,
        };
        reported.map(report).collect()
    }

    fn withdrawn(&mut self) -> Vec<String> {
        let Ok(listed) = self.listed() else {
            return Vec::new();
        };
        let gone = |address: &mut String| !listed.contains(address);
        self.reported.extract_if(.., gone).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The transport reports what its file lists when it starts. Each
    /// address that the file lists no longer is withdrawn once, and none
    /// is while the file is gone or for a line that was added.
    #[test]
    fn an_address_that_its_file_lists_no_longer_is_withdrawn_once() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("transport");
        fs::write(&file, "https://a.example\nhttps://b.example\n").unwrap();
        let name = PluginName::parse("mytunnel").unwrap();
        let mut plugin = Hooked::new(file.clone()).installed(&name).unwrap();
        let reports = plugin.start(7280);
        let report = |address: &str| Report {
            address: address.to_owned(),
            reads: None,
            reach: None,
        };
        let both = ["https://a.example", "https://b.example"];
        assert_eq!(reports, both.map(report));
        assert_eq!(plugin.withdrawn(), [""; 0]);
        fs::remove_file(&file).unwrap();
        assert_eq!(plugin.withdrawn(), [""; 0]);
        fs::write(&file, "https://b.example\nhttps://c.example\n").unwrap();
        assert_eq!(plugin.withdrawn(), ["https://a.example"]);
        assert_eq!(plugin.withdrawn(), [""; 0]);
        fs::write(&file, "").unwrap();
        assert_eq!(plugin.withdrawn(), ["https://b.example"]);
    }
}
