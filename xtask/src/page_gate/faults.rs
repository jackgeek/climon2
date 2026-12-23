//! The faults that a check of the page's TypeScript finds, and the proof that
//! it finds them: a fixture whose comments name the fault of each line.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// What a comment of a fixture names its line's faults after.
const MARK: &str = "fault: ";

/// A fault: where it is, the name of its rule, and what the
/// rule says.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Fault {
    pub(super) file: PathBuf,
    pub(super) line: u64,
    pub(super) rule: String,
    pub(super) message: String,
}

pub(super) fn listed(faults: &[Fault]) -> String {
    let line = |fault: &Fault| {
        let file = fault.file.display();
        format!("{file}:{} {}: {}", fault.line, fault.rule, fault.message)
    };
    faults.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Fails unless `found` has the faults that the comments of `fixture` name,
/// `marked`, at their lines, and no other.
pub(super) fn prove(fixture: &str, marked: &[Fault], found: &[Fault]) -> io::Result<()> {
    let places = |faults: &[Fault]| {
        let place = |fault: &Fault| (fault.file.clone(), fault.line, fault.rule.clone());
        let mut places: Vec<_> = faults.iter().map(place).collect();
        places.sort();
        places
    };
    if !marked.is_empty() && places(marked) == places(found) {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the check proves nothing: the comments of {fixture} name\n{}\nand it found\n{}",
        listed(marked),
        listed(found)
    )))
}

/// The faults that the comments of `fixture` name in the scripts of
/// `folders`, each at its own line.
pub(super) fn marked(fixture: &Path, folders: &[&str]) -> io::Result<Vec<Fault>> {
    let mut files = Vec::new();
    for folder in folders {
        super::scripts(fixture, Path::new(folder), &mut files)?;
    }
    let mut faults = Vec::new();
    for file in files {
        let text = fs::read_to_string(fixture.join(&file))?;
        for (line, text) in (1..).zip(text.lines()) {
            let rules = text.split_once(MARK).map_or("", |(_, rules)| rules);
            faults.extend(
                rules
                    .split(' ')
                    .filter(|rule| !rule.is_empty())
                    .map(|rule| Fault {
                        file: file.clone(),
                        line,
                        rule: rule.to_owned(),
                        message: String::new(),
                    }),
            );
        }
    }
    Ok(faults)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fault(line: u64, rule: &str) -> Fault {
        Fault {
            file: "a.ts".into(),
            line,
            rule: rule.into(),
            message: "what to do".into(),
        }
    }

    #[test]
    fn a_proof_needs_each_marked_fault_at_its_line_and_no_other() {
        let marked = [fault(1, "sleep"), fault(2, "real-clock")];
        let mut found = [fault(2, "real-clock"), fault(1, "sleep")];
        found[0].message = "another text".into();
        prove("a fixture", &marked, &found).unwrap();
        for wrong in [
            vec![],
            vec![fault(1, "sleep")],
            vec![fault(1, "sleep"), fault(3, "real-clock")],
            vec![fault(1, "sleep"), fault(2, "sleep")],
            [&found[..], &[fault(4, "sleep")]].concat(),
        ] {
            let error = prove("a fixture", &marked, &wrong).unwrap_err().to_string();
            assert!(error.contains("a.ts:2 real-clock"), "{error}");
        }
        assert!(
            prove("a fixture", &[], &[]).is_err(),
            "a fixture with no fault"
        );
    }
}
