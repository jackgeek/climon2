//! The contract reference as the tests read it: its pages, the examples and
//! the tables in them.
use std::{fs, path::PathBuf};

/// The contract reference's folder.
pub fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/for-humans/protocol/transport-plugin")
}

/// The names of its pages' files.
pub fn pages() -> Vec<String> {
    let entries = fs::read_dir(folder()).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.filter(|name| name.ends_with(".md")).collect()
}

pub fn page(file: &str) -> String {
    fs::read_to_string(folder().join(file)).unwrap()
}

/// Every line of the JSON blocks of `page`, indented or not.
pub fn examples(page: &str) -> Vec<String> {
    let mut examples = Vec::new();
    let mut within = false;
    for line in page.lines().map(str::trim) {
        match line {
            "```json" => within = true,
            _ if line.starts_with("```") => within = false,
            _ if within => examples.push(line.to_owned()),
            _ => {}
        }
    }
    examples
}

/// The cells of each row of the first table after `mark` in `page`.
pub fn rows(page: &str, mark: &str) -> Vec<Vec<String>> {
    let after = page.split_once(mark).expect(mark).1;
    let table = after.lines().skip_while(|line| !line.starts_with('|'));
    let rows = table.take_while(|line| line.starts_with('|')).skip(2);
    let cells = |row: &str| {
        let cells = row.trim_matches('|').split('|');
        cells.map(|cell| cell.trim().to_owned()).collect()
    };
    rows.map(cells).collect()
}

/// A word written as code, without its marks.
pub fn bare(code: &str) -> &str {
    code.trim().trim_matches('`')
}
