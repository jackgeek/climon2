//! The host's sentence for each thing the file check before every start
//! refuses a plugin for (#2389, #938 item 6). The check itself is the
//! platform seam's.
//!
//! On Windows a sentence names the path at fault, and the account that owns
//! it or can change it: nothing else there says what to put right.
use crate::{Exposed, Exposure, File, How, Part, Refusal, Unchecked, plain};

pub(crate) fn sentence(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Exposed(exposed) => self::exposed(exposed),
        _ => unexposed(refusal).to_owned(),
    }
}

fn unexposed(refusal: &Refusal) -> &'static str {
    match refusal {
        Refusal::Missing(file) => missing(*file),
        Refusal::NotRegular(file) => irregular(*file),
        Refusal::Replaceable(part, how) => replaceable(*part, *how),
        Refusal::Unchecked(Unchecked::Unreadable) | Refusal::Exposed(_) => {
            "its files cannot be checked"
        }
    }
}

/// The user did not choose the name of another account, so it is shown as
/// text and nothing else.
fn exposed(exposed: &Exposed) -> String {
    let why = match &exposed.how {
        Exposure::Link => {
            "is a link or an online-only file: put the file or folder itself there".to_owned()
        }
        Exposure::NoAccessList => "has no access list, so any account can change it".to_owned(),
        Exposure::OwnedBy(account) => {
            format!("is owned by {account}: its owner must be you or Administrators")
        }
        Exposure::ChangeableBy(account) => {
            format!("can be changed by {account}: only you and Administrators may change it")
        }
    };
    plain::seen(&format!("{} {why}", exposed.path.display()))
}

fn missing(file: File) -> &'static str {
    match file {
        File::Executable => "not installed",
        File::Metadata => "its metadata file is missing",
    }
}

fn irregular(file: File) -> &'static str {
    match file {
        File::Executable => "not a regular executable file",
        File::Metadata => "its metadata file cannot be read",
    }
}

fn replaceable(part: Part, how: How) -> &'static str {
    match how {
        How::OwnedByAnother => owned_by_another(part),
        How::Writable => writable(part),
    }
}

fn owned_by_another(part: Part) -> &'static str {
    match part {
        Part::Executable => "owned by another user",
        Part::Metadata => "its metadata file is owned by another user",
        Part::Folder => "in a directory owned by another user",
    }
}

fn writable(part: Part) -> &'static str {
    match part {
        Part::Executable => "writable by group or others",
        Part::Metadata => "its metadata file is writable by group or others",
        Part::Folder => "in a directory writable by group or others",
    }
}
