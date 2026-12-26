//! The host's sentence for each thing the file check before every start
//! refuses a plugin for (#2389, #938 item 6). The check itself is the
//! platform seam's.
use crate::{File, How, Part, Refusal, Unchecked};

pub(crate) fn sentence(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Missing(file) => missing(file),
        Refusal::NotRegular(file) => irregular(file),
        Refusal::Replaceable(part, how) => replaceable(part, how),
        Refusal::Unchecked(why) => unchecked(why),
    }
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

fn unchecked(why: Unchecked) -> &'static str {
    match why {
        Unchecked::Unreadable => "its files cannot be checked",
        Unchecked::NoForm => "its files cannot be checked on Windows yet",
    }
}
