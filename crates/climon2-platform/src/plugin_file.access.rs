//! The Windows form of the plugin file check (#2440; ADR 0028, "Windows"),
//! over file facts an [`AccessSource`] gives: `plugin_file.windows.rs` reads
//! them from the file system, and a test supplies its own through
//! [`Check::windows`](super::Check::windows), on any platform.
//!
//! It asks who may change a file, and so accepts more than the one exact
//! descriptor that ADR 0013 demands of files that hold secrets.
use super::{Checked, File, Kind, Refusal, UNREADABLE, absent};
use std::{
    fmt, io,
    path::{Path, PathBuf},
};

/// A Windows account or group, by its security identifier as text, such as
/// `S-1-5-18`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sid(pub String);

impl fmt::Display for Sid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// What an access list lets an account do.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Grant {
    pub account: Sid,
    /// The access mask.
    pub rights: u32,
}

/// What the Windows form reads of one path: of what is at the path itself,
/// never of what a link there leads to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessFacts {
    pub kind: Kind,
    /// Whether it is a reparse point, of any kind.
    pub link: bool,
    pub owner: Sid,
    /// What its access list grants, as [`grants`] reads it, or `None` when
    /// it has no access list.
    pub grants: Option<Vec<Grant>>,
}

/// Where the Windows form's file facts come from.
pub trait AccessSource: fmt::Debug + Send + Sync {
    /// The user the host runs as.
    fn user(&self) -> io::Result<Sid>;
    fn facts(&self, path: &Path) -> io::Result<AccessFacts>;
    /// The name a person knows `account` by.
    fn name(&self, account: &Sid) -> String;
}

/// What the Windows form refuses a plugin's file or folder for, and where.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Exposed {
    pub path: PathBuf,
    pub how: Exposure,
}

/// How a file or folder is exposed. Accounts are named as a person knows
/// them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Exposure {
    /// It is a link of some kind, or a placeholder for a file kept online.
    Link,
    /// It has no access list, so nothing limits who may change it.
    NoAccessList,
    OwnedBy(String),
    ChangeableBy(String),
}

/// Whom Windows itself trusts with every file: SYSTEM, Administrators and
/// TrustedInstaller. With the user they are the only ones who may own or
/// change a plugin's files.
const TRUSTED: [&str; 3] = [
    "S-1-5-18",
    "S-1-5-32-544",
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464",
];

/// "OWNER RIGHTS": in an access list it stands for whoever owns the file, who
/// is checked by themselves. Nothing can be owned by it.
const OWNER_RIGHTS: &str = "S-1-3-4";

/// The rights to read and to execute a file, and the generic rights that
/// stand for the two.
const READ_AND_EXECUTE: u32 = 0x0012_00A9 | 0x8000_0000 | 0x2000_0000;

pub(super) fn check(
    source: &dyn AccessSource,
    executable: &Path,
    metadata: &Path,
) -> Result<Checked, Refusal> {
    let user = source.user().map_err(|_| UNREADABLE)?;
    let form = Form { source, user };
    form.file(executable, File::Executable)?;
    form.file(metadata, File::Metadata)?;
    Ok(Checked {
        executable: executable.to_owned(),
        metadata: metadata.to_owned(),
    })
}

struct Form<'a> {
    source: &'a dyn AccessSource,
    user: Sid,
}

impl Form<'_> {
    /// One file's checks, then those of the folder it is in.
    fn file(&self, path: &Path, file: File) -> Result<(), Refusal> {
        self.file_alone(path, file)?;
        self.folder(path.parent().ok_or(UNREADABLE)?)
    }

    fn file_alone(&self, path: &Path, file: File) -> Result<(), Refusal> {
        let facts = self.source.facts(path);
        let facts = facts.map_err(|error| absent(&error, file))?;
        self.itself(path, &facts)?;
        if facts.kind != Kind::File {
            return Err(Refusal::NotRegular(file));
        }
        self.kept(path, &facts)
    }

    fn folder(&self, path: &Path) -> Result<(), Refusal> {
        let facts = self.source.facts(path).map_err(|_| UNREADABLE)?;
        self.itself(path, &facts)?;
        self.kept(path, &facts)
    }

    /// Whether what is at `path` is a file or folder itself, and no link.
    fn itself(&self, path: &Path, facts: &AccessFacts) -> Result<(), Refusal> {
        refuse_if(facts.link, path, || Exposure::Link)
    }

    /// Whether only the user and those Windows trusts can change `path`.
    fn kept(&self, path: &Path, facts: &AccessFacts) -> Result<(), Refusal> {
        let Some(grants) = &facts.grants else {
            return Err(exposed(path, Exposure::NoAccessList));
        };
        refuse_if(!self.trusts(&facts.owner), path, || {
            Exposure::OwnedBy(self.source.name(&facts.owner))
        })?;
        match grants.iter().find(|grant| self.excessive(grant)) {
            Some(grant) => {
                let name = self.source.name(&grant.account);
                Err(exposed(path, Exposure::ChangeableBy(name)))
            }
            None => Ok(()),
        }
    }

    fn excessive(&self, grant: &Grant) -> bool {
        grant.rights & !READ_AND_EXECUTE != 0
            && grant.account.0 != OWNER_RIGHTS
            && !self.trusts(&grant.account)
    }

    fn trusts(&self, account: &Sid) -> bool {
        *account == self.user || TRUSTED.contains(&account.0.as_str())
    }
}

fn refuse_if(fault: bool, path: &Path, how: impl FnOnce() -> Exposure) -> Result<(), Refusal> {
    if fault {
        Err(exposed(path, how()))
    } else {
        Ok(())
    }
}

fn exposed(path: &Path, how: Exposure) -> Refusal {
    let path = path.to_owned();
    Refusal::Exposed(Exposed { path, how })
}
