//! Every workflow file is YAML GitHub accepts (#1111): a strict YAML 1.2
//! parser reads each file in .github/workflows, and any parse error or
//! duplicate mapping key fails the test, naming the file and line. GitHub
//! rejects such a file whole and runs none of its jobs, so the other workflow
//! tests, which read the files as text, cannot see the fault.

use std::{collections::HashSet, fs, path::Path};

use saphyr_parser::{Event, Parser, ScanError, Span};

/// What a parse or duplicate-key fault says: `line:column: message`, with the
/// line counted from 1 and the column from 1.
fn yaml_problem(text: &str) -> Option<String> {
    let mut keys = KeyCheck::default();
    for item in Parser::new_from_str(text) {
        let (event, span) = match item {
            Ok(event) => event,
            Err(error) => return Some(scan_problem(&error)),
        };
        if let Some(problem) = keys.event(&event, span) {
            return Some(problem);
        }
    }
    None
}

fn scan_problem(error: &ScanError) -> String {
    let mark = error.marker();
    format!("{}:{}: {}", mark.line(), mark.col() + 1, error.info())
}

/// One open collection: a mapping holds the keys seen so far and whether the
/// next node is a key; a sequence holds nothing.
enum Frame {
    Mapping {
        seen: HashSet<String>,
        key_next: bool,
    },
    Sequence,
}

/// Follows the event stream and reports a key a mapping already holds.
#[derive(Default)]
struct KeyCheck {
    open: Vec<Frame>,
}

impl KeyCheck {
    fn event(&mut self, event: &Event<'_>, span: Span) -> Option<String> {
        match event {
            Event::Scalar(value, ..) => self.node(Some(value), span),
            Event::Alias(_) => self.node(None, span),
            Event::MappingStart(..) => {
                self.node(None, span);
                self.open.push(Frame::Mapping {
                    seen: HashSet::new(),
                    key_next: true,
                });
                None
            }
            Event::SequenceStart(..) => {
                self.node(None, span);
                self.open.push(Frame::Sequence);
                None
            }
            Event::MappingEnd | Event::SequenceEnd => {
                self.open.pop();
                None
            }
            _ => None,
        }
    }

    /// A node inside the innermost collection; `key` is its text when it is a
    /// scalar. A non-scalar key is not compared.
    fn node(&mut self, key: Option<&str>, span: Span) -> Option<String> {
        let Some(Frame::Mapping { seen, key_next }) = self.open.last_mut() else {
            return None;
        };
        let is_key = *key_next;
        *key_next = !is_key;
        let key = key.filter(|_| is_key)?;
        if seen.insert(key.to_owned()) {
            return None;
        }
        Some(format!(
            "{}:{}: duplicate key `{key}` in a mapping",
            span.start.line(),
            span.start.col() + 1
        ))
    }
}

fn workflows_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows")
}

#[test]
fn every_workflow_file_is_strict_yaml_without_duplicate_keys() {
    let mut files: Vec<_> = fs::read_dir(workflows_dir())
        .expect("read .github/workflows")
        .map(|entry| entry.expect("a workflow entry").path())
        .filter(|path| {
            matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("yml" | "yaml")
            )
        })
        .collect();
    files.sort();
    assert!(
        files.len() >= 7,
        "expected every workflow file, found {files:?}"
    );
    let problems: Vec<String> = files
        .iter()
        .filter_map(|path| {
            let text = fs::read_to_string(path).expect("read workflow");
            let name = path.file_name().unwrap().to_string_lossy();
            yaml_problem(&text).map(|problem| format!(".github/workflows/{name}:{problem}"))
        })
        .collect();
    assert!(
        problems.is_empty(),
        "invalid workflow YAML:\n{}",
        problems.join("\n")
    );
}

/// The step 45abad49 (#1103) put in check.yml, which GitHub rejected: `:: `
/// in a plain scalar starts a mapping value.
const BROKEN_STEP: &str = "\
jobs:
  dist:
    steps:
      - name: Test the PE checks and the dist code
        run: cargo test --locked -p xtask --bin xtask --no-fail-fast -- pe:: dist::
";

#[test]
fn the_unquoted_colon_from_45abad49_fails_on_its_line() {
    let problem = yaml_problem(BROKEN_STEP).expect("a parse error");
    assert!(problem.starts_with("5:"), "{problem}");
    assert!(
        problem.contains("mapping values are not allowed"),
        "{problem}"
    );
}

#[test]
fn the_block_scalar_fix_from_0a5d893a_parses() {
    let fixed = "\
jobs:
  dist:
    steps:
      - name: Test the PE checks and the dist code
        run: |
          cargo test --locked -p xtask --bin xtask --no-fail-fast -- pe:: dist::
";
    assert_eq!(yaml_problem(fixed), None);
}

#[test]
fn a_duplicate_key_fails_on_its_second_line() {
    let duplicate = "\
jobs:
  test:
    runs-on: ubuntu-24.04
    steps:
      - run: true
    runs-on: macos-15
";
    assert_eq!(
        yaml_problem(duplicate).as_deref(),
        Some("6:5: duplicate key `runs-on` in a mapping")
    );
}

#[test]
fn equal_keys_in_different_mappings_and_equal_values_are_not_duplicates() {
    let distinct = "\
a:
  name: one
  x: same
b:
  name: two
  y: same
c: [name, name]
d: {name: same, other: same}
";
    assert_eq!(yaml_problem(distinct), None);
}

#[test]
fn a_duplicate_key_in_a_flow_mapping_fails() {
    assert_eq!(
        yaml_problem("x: {a: 1, a: 2}\n").as_deref(),
        Some("1:11: duplicate key `a` in a mapping")
    );
}
