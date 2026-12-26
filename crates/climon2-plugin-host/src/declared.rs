//! The `[options.<key>]` tables of a metadata file (#977, items 20 to 22):
//! what its author says of each option, for display only. The host never
//! checks a user's options against them.
use crate::plain;
use toml::{Table, Value};

/// The most characters of an option's description the host shows.
const LONGEST_DESCRIPTION: usize = 500;

/// One option as its plugin's metadata file declares it. Its text is a
/// third party's, made plain as every text of a plugin's is, so that each
/// part of it is safe to show on one line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Declared {
    pub key: String,
    /// Cut short where it is very long.
    pub description: Option<String>,
    /// `<key> = <value>` as an options file holds it, with the default or,
    /// where that is not a fixed value, the example. The file's own size cap
    /// bounds it: a value cut short would be a wrong one.
    pub setting: Option<String>,
    /// Still accepted by the plugin, and no longer used.
    pub retired: bool,
}

/// The options `tables` declares, by key, the retired ones last. Anything
/// in another shape than the contract's is left out.
pub(crate) fn read(tables: Option<Value>) -> Vec<Declared> {
    let Some(Value::Table(tables)) = tables else {
        return Vec::new();
    };
    let mut options: Vec<Declared> = tables.iter().map(declared).collect();
    options.sort_by_key(|option| option.retired);
    options
}

fn declared((key, said): (&String, &Value)) -> Declared {
    let description = said.get("description").and_then(Value::as_str);
    let value = said.get("default").or_else(|| said.get("example"));
    Declared {
        key: plain::seen(key),
        description: description.map(cut).filter(|words| !words.is_empty()),
        setting: value.map(|value| setting(key, value)),
        retired: said.get("retired").and_then(Value::as_bool) == Some(true),
    }
}

/// The first [`LONGEST_DESCRIPTION`] characters of `words` made plain.
fn cut(words: &str) -> String {
    let seen = plain::seen(words);
    seen.chars().take(LONGEST_DESCRIPTION).collect()
}

/// `<key> = <value>` on one line: a table of that one pair, written inline,
/// without its braces.
fn setting(key: &str, value: &Value) -> String {
    let pair = Table::from_iter([(key.to_owned(), value.clone())]);
    let inline = Value::Table(shown_table(&pair)).to_string();
    let pair = inline
        .strip_prefix("{ ")
        .and_then(|it| it.strip_suffix(" }"));
    pair.unwrap_or(&inline).to_owned()
}

/// `value` with every text it holds made plain.
fn shown(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(plain::seen(text)),
        Value::Array(items) => Value::Array(items.iter().map(shown).collect()),
        Value::Table(table) => Value::Table(shown_table(table)),
        plain => plain.clone(),
    }
}

fn shown_table(table: &Table) -> Table {
    let pairs = table.iter();
    pairs
        .map(|(key, value)| (plain::seen(key), shown(value)))
        .collect()
}
