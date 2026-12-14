//! A setting the file does not set (#1059): the text with one new line
//! for it, or a new file. Only text is added, at a place found by the
//! byte spans of the read-only `toml_edit` document; the caller checks
//! the result as it checks every edit.
//!
//! - **Its table has a header.** The line goes directly below the last
//!   comment line in that table that is this setting commented out, as a
//!   saved `c2 config --defaults` has. Without one it goes after the
//!   table's last live setting, or after the header.
//! - **No header.** A blank line, the header and the line end the file.
//!   Where the file writes the table with dotted keys or inline, that
//!   header names the table twice, and the caller's check refuses it.
//! - **No file.** A pointer comment, a blank line, the header and the line.
use std::ops::Range;
use toml::{Table, Value};
use toml_edit::{Document, Item};

/// The first line of a file `c2 config set` creates.
const POINTER: &str = "# climon2 settings. Run `c2 config` to see every setting and its default.";

/// A setting to add: its table's keys, and its own.
pub(super) struct Line<'a> {
    table: &'a [String],
    key: &'a str,
    value: &'a Value,
}

impl<'a> Line<'a> {
    /// The setting at `keys`, holding `value`.
    pub(super) fn new(keys: &'a [String], value: &'a Value) -> Option<Self> {
        let (key, table) = keys.split_last()?;
        Some(Self { table, key, value })
    }

    /// The table's name, as its header and a message write it.
    pub(super) fn table(&self) -> String {
        let keys: Vec<String> = self.table.iter().map(|key| written(key)).collect();
        keys.join(".")
    }

    /// The line itself, without its ending.
    pub(super) fn text(&self) -> String {
        format!("{} = {}", written(self.key), self.value)
    }

    /// A new file that sets only this.
    pub(super) fn alone(&self) -> String {
        format!("{POINTER}\n\n[{}]\n{}\n", self.table(), self.text())
    }

    /// `source`, which is TOML and does not set this, with the line
    /// added.
    pub(super) fn added(&self, source: &str) -> String {
        let ending = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let line = format!("{}{ending}", self.text());
        let (at, new) = match self.place(source) {
            Some(at) => (at, line),
            None => (source.len(), self.headed(source, ending, &line)),
        };
        let (head, tail) = source.split_at(at);
        // Only the file's last line can lack its ending.
        let first = if head.ends_with('\n') || blank(head) {
            ""
        } else {
            ending
        };
        [head, first, &new, tail].concat()
    }

    /// The line under a new header, after a blank line unless `source`
    /// holds nothing.
    fn headed(&self, source: &str, ending: &str, line: &str) -> String {
        let gap = if blank(source) { "" } else { ending };
        format!("{gap}[{}]{ending}{line}", self.table())
    }

    /// Where in `source` the line goes, when its table has a header: the
    /// start of the line after the one it follows.
    fn place(&self, source: &str) -> Option<usize> {
        let document = Document::parse(source).ok()?;
        let mut spans = Spans::default();
        spans.walk(document.as_item());
        let header = header(document.as_item(), self.table)?;
        let next = spans.headers.iter().map(|other| other.start);
        let end = next.filter(|start| *start > header.start).min();
        let body = header.end..end.unwrap_or(source.len());
        let values = spans.values.iter();
        let ends = values.map(|value| value.end);
        let last = ends.filter(|end| body.start < *end && *end <= body.end);
        let after = self
            .commented(source, &body, &spans.values)
            .or(last.max())
            .unwrap_or(header.end);
        let rest = &source[after..];
        Some(
            rest.find('\n')
                .map_or(source.len(), |line| after + line + 1),
        )
    }

    /// Where the last line of `body` that is this setting commented out
    /// starts. A line inside one of `values` is part of that value.
    fn commented(
        &self,
        source: &str,
        body: &Range<usize>,
        values: &[Range<usize>],
    ) -> Option<usize> {
        let mut start = body.start;
        let lines = source[body.clone()].split_inclusive('\n').map(|line| {
            let at = start;
            start += line.len();
            (at, line)
        });
        let ours = lines.filter(|(at, line)| {
            self.is_commented(line) && !values.iter().any(|value| value.contains(at))
        });
        ours.last().map(|(at, _)| at)
    }

    /// Whether `line` is a comment that, without its `#`, is one line of
    /// TOML setting this key.
    fn is_commented(&self, line: &str) -> bool {
        let text = line.trim_start().strip_prefix('#');
        let table = text.and_then(|text| text.parse::<Table>().ok());
        table.is_some_and(|table| table.len() == 1 && table.contains_key(self.key))
    }
}

/// Whether `source` holds nothing but, perhaps, a byte order mark.
fn blank(source: &str) -> bool {
    source.trim_start_matches('\u{feff}').is_empty()
}

/// `key` as TOML writes it: bare when it can be, else in quotes.
fn written(key: &str) -> String {
    let bare = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if !key.is_empty() && key.chars().all(bare) {
        key.to_owned()
    } else {
        Value::String(key.to_owned()).to_string()
    }
}

/// The bytes of the header of the table at `keys`, when it has one of its
/// own: not a table that only its sub-tables' headers name, and not one
/// written with dotted keys or inline.
fn header(top: &Item, keys: &[String]) -> Option<Range<usize>> {
    let mut item = top;
    for key in keys {
        item = item.as_table()?.get(key)?;
    }
    let table = item.as_table()?;
    let own = !table.is_implicit() && !table.is_dotted();
    table.span().filter(|_| own)
}

/// Where every header and every value of a document is.
#[derive(Default)]
struct Spans {
    headers: Vec<Range<usize>>,
    values: Vec<Range<usize>>,
}

impl Spans {
    fn walk(&mut self, item: &Item) {
        match item {
            Item::Value(value) => self.values.extend(value.span()),
            Item::Table(table) => self.table(table),
            Item::ArrayOfTables(tables) => tables.iter().for_each(|table| self.table(table)),
            Item::None => {}
        }
    }

    fn table(&mut self, table: &toml_edit::Table) {
        if !table.is_dotted() && !table.is_implicit() {
            self.headers.extend(table.span());
        }
        table.iter().for_each(|(_, item)| self.walk(item));
    }
}
