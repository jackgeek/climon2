//! A setting the file does not set (#1059): the text with one new line
//! for it, or a new file. Only text is added, at a place found by the
//! byte spans of the read-only `toml_edit` document; the caller checks
//! the result as it checks every edit.
//!
//! - **Its table has a header.** The line goes directly below the last
//!   comment line in that table that is this setting commented out, as a
//!   saved `c2 config --defaults` has. Without one it goes after the
//!   table's last live setting, or after the header.
//! - **Only a table above it has a header**, and the nearest such table
//!   has such a comment, as `# margin.rows = 1` under `[tui.toast]`: the
//!   line goes below it, with the same dotted key. The top of the file,
//!   before its first header, is the table above every other.
//! - **Otherwise** a blank line, the header and the line end the file.
//!   Where the file writes the table with dotted keys or inline, that
//!   header names the table twice, and the caller's check refuses it.
//! - **No file.** A pointer comment, a blank line, the header and the line.
use super::splice::lookup;
use std::ops::Range;
use toml::{Table, Value};
use toml_edit::{Document, Item};

/// The first line of a file `c2 config set` creates.
const POINTER: &str = "# climon2 settings. Run `c2 config` to see every setting and its default.";

/// A setting to add, as one line of the table at the first `table` of
/// its keys: `keys[table..]` is the line's key, dotted when it is more
/// than one.
#[derive(Clone, Copy)]
pub(super) struct Line<'a> {
    keys: &'a [String],
    table: usize,
    value: &'a Value,
}

impl<'a> Line<'a> {
    /// The setting at `keys`, holding `value`, as a line of its own
    /// table.
    pub(super) fn new(keys: &'a [String], value: &'a Value) -> Self {
        let table = keys.len().saturating_sub(1);
        Self { keys, table, value }
    }

    /// The table's name, as its header and a message write it.
    pub(super) fn table(&self) -> String {
        dotted(&self.keys[..self.table])
    }

    /// The line itself, without its ending.
    pub(super) fn text(&self) -> String {
        format!("{} = {}", dotted(&self.keys[self.table..]), self.value)
    }

    /// A new file that sets only this.
    pub(super) fn alone(&self) -> String {
        format!("{POINTER}\n\n[{}]\n{}\n", self.table(), self.text())
    }

    /// `source`, which is TOML and does not set this, with the line
    /// added.
    pub(super) fn added(&self, source: &str) -> String {
        let ending = ending(source);
        let (at, new) = match self.place(source) {
            Some((at, line)) => (at, format!("{}{ending}", line.text())),
            None => (source.len(), self.headed(source, ending)),
        };
        let (head, tail) = source.split_at(at);
        [head, missing(head, ending), &new, tail].concat()
    }

    /// The line under a new header, after a blank line unless `source`
    /// holds nothing.
    fn headed(&self, source: &str, ending: &str) -> String {
        let gap = if blank(source) { "" } else { ending };
        format!("{gap}[{}]{ending}{}{ending}", self.table(), self.text())
    }

    /// Where in `source` the setting goes when a table with a header can
    /// take it, and the line to put there: the start of the line after
    /// the one it follows.
    fn place(&self, source: &str) -> Option<(usize, Self)> {
        let document = Document::parse(source).ok()?;
        let spans = Spans::of(document.as_item());
        let top = document.as_item();
        let found = match self.body(top, &spans, source) {
            Some(body) => Some((self.follows(source, &body, &spans), *self)),
            None => self.lent(top, &spans, source),
        };
        found.map(|(after, line)| (next_line(source, after), line))
    }

    /// The setting as a line of the nearest table above its own that has
    /// a header, and the comment there that it follows, when there is
    /// one. A table further up cannot take it: its dotted key would name
    /// the nearer table a second time.
    fn lent(&self, top: &Item, spans: &Spans, source: &str) -> Option<(usize, Self)> {
        let mut headed = self.above().filter_map(|line| {
            let body = line.body(top, spans, source)?;
            Some((line, body))
        });
        let (line, body) = headed.next()?;
        Some((line.commented(source, &body, spans)?, line))
    }

    /// The setting as a line of each table above its own, the nearest
    /// first and the top of the file, which needs no header, last.
    fn above(self) -> impl Iterator<Item = Self> {
        let tables = (0..self.table).rev();
        tables.map(move |table| Self { table, ..self })
    }

    /// The part of `source` that is the line's table, from the end of
    /// its header to the next header, when it has a header of its own.
    fn body(&self, top: &Item, spans: &Spans, source: &str) -> Option<Range<usize>> {
        let header = header(top, &self.keys[..self.table])?;
        let later = spans.headers.iter().map(|other| other.start);
        let next = later.filter(|start| *start >= header.end).min();
        Some(header.end..next.unwrap_or(source.len()))
    }

    /// What in `body` the line follows: the last comment that is the
    /// setting commented out, else the last live setting, else the
    /// header.
    fn follows(&self, source: &str, body: &Range<usize>, spans: &Spans) -> usize {
        let live = spans.values.iter();
        let last = live.filter(|value| body.contains(&value.start));
        let commented = self.commented(source, body, spans);
        let last = last.map(|value| value.end).max();
        commented.or(last).unwrap_or(body.start)
    }

    /// Where the last line of `body` that is this line commented out
    /// starts. A line inside a value is part of that value.
    fn commented(&self, source: &str, body: &Range<usize>, spans: &Spans) -> Option<usize> {
        let mut start = body.start;
        let lines = source[body.clone()].split_inclusive('\n').map(|line| {
            let at = start;
            start += line.len();
            (at, line)
        });
        let ours = lines.filter(|(at, line)| {
            self.is_commented(line) && !spans.values.iter().any(|value| value.contains(at))
        });
        ours.last().map(|(at, _)| at)
    }

    /// Whether `line` is a comment that, without its `#`, is one line of
    /// TOML setting this line's key.
    fn is_commented(&self, line: &str) -> bool {
        // The file's first line may start with a byte order mark.
        let line = line.trim_start_matches('\u{feff}').trim_start();
        let text = line.strip_prefix('#');
        let table = text.and_then(|text| text.parse::<Table>().ok());
        let key = &self.keys[self.table..];
        table.is_some_and(|table| table.len() == 1 && lookup(&table, key).is_some())
    }
}

/// Where the line after the one that holds byte `at` of `source` starts.
fn next_line(source: &str, at: usize) -> usize {
    let rest = &source[at..];
    rest.find('\n').map_or(source.len(), |line| at + line + 1)
}

/// The line ending `source` uses: its own when it has one.
fn ending(source: &str) -> &'static str {
    if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// What the text `head` lacks before a new line can follow it: `ending`,
/// when its last line has none. Only a file's last line can lack one.
fn missing<'a>(head: &str, ending: &'a str) -> &'a str {
    if head.ends_with('\n') || blank(head) {
        ""
    } else {
        ending
    }
}

/// Whether `source` holds nothing but, perhaps, a byte order mark.
fn blank(source: &str) -> bool {
    source.trim_start_matches('\u{feff}').is_empty()
}

/// `keys` as TOML writes a dotted key.
fn dotted(keys: &[String]) -> String {
    let keys: Vec<String> = keys.iter().map(|key| written(key)).collect();
    keys.join(".")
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
/// written with dotted keys or inline. The top of the file, with no keys,
/// has an empty one at its start.
fn header(top: &Item, keys: &[String]) -> Option<Range<usize>> {
    let table = table_at(top, keys)?;
    if table.is_implicit() || table.is_dotted() {
        return None;
    }
    table.span()
}

/// The table `keys` lead to from `top`, when each is a table that is not
/// inline.
fn table_at<'a>(top: &'a Item, keys: &[String]) -> Option<&'a toml_edit::Table> {
    let mut item = top;
    for key in keys {
        item = item.as_table()?.get(key)?;
    }
    item.as_table()
}

/// Where every header and every value of a document is.
#[derive(Default)]
struct Spans {
    headers: Vec<Range<usize>>,
    values: Vec<Range<usize>>,
}

impl Spans {
    fn of(top: &Item) -> Self {
        let mut spans = Self::default();
        spans.walk(top);
        spans
    }

    fn walk(&mut self, item: &Item) {
        self.values
            .extend(item.as_value().and_then(toml_edit::Value::span));
        let listed = item.as_array_of_tables().into_iter().flatten();
        let tables = item.as_table().into_iter().chain(listed);
        tables.for_each(|table| self.table(table));
    }

    fn table(&mut self, table: &toml_edit::Table) {
        // The top of the file is a table with no header: an empty span.
        // A table only its sub-tables' headers name has a span inside
        // one of theirs, which ends no table sooner than that header does.
        let headed = !table.is_dotted();
        let header = table.span().filter(|span| headed && !span.is_empty());
        self.headers.extend(header);
        table.iter().for_each(|(_, item)| self.walk(item));
    }
}
