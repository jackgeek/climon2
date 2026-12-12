# `toml_edit` and a commented `config.toml` edited in place

Research for
[Establish what toml_edit keeps and exposes when a commented config.toml is edited in place (#965)](https://github.com/jackgeek/climon2/issues/965),
a child of the map in [issue 964](https://github.com/jackgeek/climon2/issues/964).

Surveyed 2026-12-12 with `toml_edit` 0.25.21+spec-1.1.0 (the version pinned on
`monitor-ui-redo/land-main`), its parser `toml_parser` 1.1.7+spec-1.1.0, and Rust 1.96.0 on
x86_64 Linux. Claims were read in the crate source and then run, except where
[Not verified](#not-verified) says otherwise.

## Answer

`toml_edit` gives two views of a parsed file, and they differ in what they keep.

- **`DocumentMut`, written back with `to_string()`, is not byte-identical.** An untouched
  document comes back changed when the file has CRLF line endings (all become LF), no final
  newline (one is added), a byte order mark (dropped), dotted keys that are not next to
  each other (regrouped), or a dotted-key or header prefix spelled two ways (the first
  spelling wins). Spacing, comments, blank lines, quoting and number forms do survive. The
  first four follow from how the document is stored: for one, the line ending after every
  key and header is not stored at all.
- **`Document` keeps the original text and a byte span for every piece of it.** Keys,
  values, table headers and each run of comments and blank lines all report
  `start..end` into the source. `Document` cannot be edited or printed, but an updater can
  read the spans and change the source text itself. Done that way, every byte the updater
  does not touch is kept, whatever the line endings, with or without a BOM or a final
  newline.

So the specification's "everything the user wrote is kept byte for byte" can be met with
`toml_edit`, but only by **using `Document` to locate and the source text to edit**, never
by printing a `DocumentMut`.

Comments are opaque text. `toml_edit` has no notion of a commented-out setting. A comment
is stored in the "decor" of the item that **follows** it, so a commented line under a
header with no live key belongs to the next header in the file, and the last comments of
the file belong to the document. Finding a comment's table, and deciding whether a comment
is a setting, is the updater's work.

The soundest way to recognise a commented setting line, of the three the ticket names, is
a combination of two of them: take the comment lines from the parser's own spans (not from
a scan of raw lines), then parse the text after `#` with `toml_edit` as a one-line TOML
document and accept it only when it is a single `key = value` whose key the registry
lists for the table the line sits in. A syntax tree crate (`taplo`) adds nothing to this
and disagrees with the loader about which files are valid.

### Facts later tickets depend on

- **Never write the file from `DocumentMut::to_string()`** if byte-for-byte is the rule.
  It loses CRLF, a missing final newline, a BOM and the order of interleaved dotted keys
  ([Round trip](#1-round-trip)).
- **`Document::parse(text)` then text splices at spans keeps everything**
  ([The update done by spans](#9-the-update-done-by-spans)). The edited text must be parsed
  again before it is written, to prove it is still valid and that every live value is
  unchanged.
- **A comment belongs to what follows it.** Above a key: that key's `leaf_decor` prefix.
  Above a header, which includes every comment after the last live key of the table
  before: that header's table `decor` prefix. After the last item: `Document::trailing`
  ([Where comments live](#2-where-comments-live)).
- **The table a comment line sits in must be computed from positions**: it is the last
  header whose span starts before the line. `toml_edit` does not record it.
- **A live header with nothing live under it still defines something.** `[a.b]` makes an
  empty table. `[[a.b]]` makes an array with one empty table, so a commented default for an
  array of tables cannot sit under a live `[[...]]` header.
- **A live header conflicts with the user's dotted or inline form of the same table.**
  `[monitor.limits.memory]` next to `monitor.limits.memory.x = 1`, or next to
  `memory = { x = 1 }`, is a parse error ("duplicate key"). The updater can see which form
  the user chose (`Table::is_dotted`, `Value::InlineTable`) and must not add the header
  then ([Other forms](#6-dotted-keys-inline-tables-sub-tables-apart)).
- **A commented default that spans several lines cannot be recognised line by line.**
  Every default written on one line can.
- **Parsing tells a setting line from prose, not the updater's line from the user's.** A
  user who comments out their own `history_bytes = 1000` writes the same shape the
  template uses. A description comment is prose and no parser recognises it. Both need a
  rule from the map: for example the exact text or value of a default climon2 has shipped,
  or a marker in the line.
- **A file that does not parse yields no document at all**, only one error with a byte
  span. The updater cannot update such a file and must leave it as it is
  ([Unparseable files](#7-unparseable-files)).
- **The loader and `toml_edit` share one parser.** `toml` 1.2.3 and `toml_edit` 0.25.21
  both parse with `toml_parser` 1.1.7 (TOML 1.1), so the updater and the loader agree on
  which files are valid.

## How to read this note

Source references are to the published crates, as unpacked under
`~/.cargo/registry/src/`:

- **te** is `toml_edit-0.25.21+spec-1.1.0/src/`, browsable at
  `https://docs.rs/toml_edit/0.25.21/src/toml_edit/<file>.html#<line>`.
- **tp** is `toml_parser-1.1.7+spec-1.1.0/src/`, at
  `https://docs.rs/toml_parser/1.1.7/src/toml_parser/<file>.html#<line>`.
- **taplo** is `taplo-0.14.0/src/`, at `https://docs.rs/taplo/0.14.0/src/taplo/<file>.html`.

"Probe N" is one of nine small programs run for this note. Their key code and their output
are quoted in place. They were throwaway and are not in the repository;
[Reproducing](#reproducing) says how to rebuild them.

"The sample" is this file, used by probes 2 to 4:

```toml
# file header comment

top = 1 # after top

# Limits for memory.
[monitor.limits.memory]   # after header
# How much history is kept.
# history_bytes = 8388608

live_a = 1
# Between a and b.
# between = 2
live_b = 2   # after b
# After the last live key of the table.
# tail_setting = 3

[monitor.limits.disk]
# Only commented lines under this header.
# disk_bytes = 5

[tui]
theme = "dark"
arr = [
  1, # inside array
  # own line inside array
  2,
]
# last comment in the file
# final_setting = true
```

## The two document types

| | `Document<S>` | `DocumentMut` |
| --- | --- | --- |
| Made by | `Document::parse(text)` (te `document.rs:25-38`) | `text.parse::<DocumentMut>()`, which is `Document::parse(s)?.into_mut()` (te `document.rs:205-213`) |
| Holds the source | yes, `raw()` (te `document.rs:87-89`) | no |
| Decor, key and value text | byte spans into the source: `RawString::span()` is `Some`, `as_str()` is `None` (te `raw_string.rs:20-46`) | owned strings: `as_str()` is `Some`, `span()` is `None`; `into_mut` converts every span (te `document.rs:94-100`, `raw_string.rs:78-92`) |
| `Key::span`, `Value::span`, `Table::span` | `Some(start..end)` (te `key.rs:132`, `value.rs:213`, `table.rs:289`) | `None` (te `table.rs:293-301`) |
| Can be changed | no: only `&` accessors | yes |
| Can be printed | no `Display` impl | `Display` (te `encode.rs:178-203`) |

`Table::span` is the header, from `[` to `]` (te `parser/document.rs:461`). The docs say of
`span()` "This generally requires a `Document`" and of `as_str()` "This generally requires
a `DocumentMut`" (te `raw_string.rs:17-39`).

## 1. Round trip

Probe 1 parses each input as `DocumentMut`, prints it, and compares bytes:

```rust
let out = input.parse::<DocumentMut>()?.to_string();
let raw_same = Document::parse(input).map(|d| d.raw() == input).unwrap_or(false);
```

`Document::raw()` was identical for every input. `DocumentMut::to_string()`:

| Input | Result |
| --- | --- |
| LF, plain | identical |
| Odd spacing: leading blank lines, `a   =   1    # c1  `, tabs, `[ t . "q k" ]   # hdr  `, a multi-line array with a trailing comma, trailing blank lines | identical |
| The commented template (headers, description comments, commented settings) | identical |
| Only comments; empty file; trailing blank lines and spaces | identical |
| Hex, `1_000`, `1e3`, `+1`, date-times; literal, escaped and multi-line strings; quoted keys | identical |
| Inline tables with uneven spacing; arrays of tables; sub-table before its parent; sub-tables apart | identical |
| **CRLF** `"a = 1\r\n# c\r\n[t]\r\nb = 2\r\n"` | **`"a = 1\n# c\n[t]\nb = 2\n"`** |
| **Mixed endings** `"a = 1\r\nb = 2\nc = 3\r\n"` | **all LF** |
| **CRLF with a multi-line string** `"s = \"\"\"a\r\nb\"\"\"\r\n"` | **`"s = \"\"\"a\r\nb\"\"\"\n"`**: CRLF kept inside the string, LF after it. The value is unchanged (`"a\r\nb"` before and after). |
| **No final newline** after a value, a value with a comment, or a header: `"a = 1\nb = 2"` | **newline added** |
| No final newline after an own-line comment: `"a = 1\n# end"` | identical |
| **BOM** `"\u{feff}a = 1\n"` | **BOM dropped** |
| **Interleaved dotted keys** `"a.x = 1\nb = 2\na.y = 3\n"` | **`"a.x = 1\na.y = 3\nb = 2\n"`** |
| **Dotted prefix spelled twice** `"a.b = 1\n\"a\".c = 2\n"`, `"a.b = 1\na . c = 2\n"`, `"['a']\n[a.b]\nx = 1\n"` | **`a.c`**, **`a. c`**, **`['a'.b]`** |

Why, from the source:

- **CRLF.** The line ending after a key/value or a header is not part of any decor: the
  parser stops the suffix at the newline event and drops it (te
  `parser/document.rs:224-259`, the `break` at 252-254). Printing writes `\n` there with
  `writeln!` (te `encode.rs:308`, `325`, `336`). Line endings inside a decor (between
  comment lines) are kept by the parser but every `\r` is removed when decor is printed:
  `for part in raw.split('\r') { buf.write_str(part)?; }` (te `raw_string.rs:104-115`).
  Values are printed from their own text without that step (te `encode.rs:75-84`), which
  is why a multi-line string keeps its CRLF. Upstream:
  [toml-rs/toml#1213](https://github.com/toml-rs/toml/issues/1213), open.
- **Final newline.** The same `writeln!`. Listed under "Limitations" in the crate docs (te
  `lib.rs:64-69`), with [toml-rs/toml#1158](https://github.com/toml-rs/toml/issues/1158),
  open. A file ending in an own-line comment survives because that comment is the
  document's `trailing` text, printed as stored (te `encode.rs:201`).
- **BOM.** The lexer steps over a leading `EF BB BF` before the first token (tp
  `lexer/mod.rs:35-43`, `81`), so no span covers it and nothing prints it. It is accepted,
  not an error.
- **Dotted keys.** A dotted key is stored as a nested table marked `dotted`, so
  `a.x` and `a.y` are neighbours in table `a` and print together (te `table.rs:78-104`).
  Listed under "Limitations" (te `lib.rs:68`) with
  [toml-rs/toml#163](https://github.com/toml-rs/toml/issues/163), open. The second group
  of cases is [toml-rs/toml#1214](https://github.com/toml-rs/toml/issues/1214), open: each
  prefix segment has one stored spelling.

An updater that printed a `DocumentMut` could put back a BOM, a missing final newline and
uniform CRLF itself. It could not put back mixed line endings or the order and spelling of
dotted keys.

## 2. Where comments live

All layout text is "decor": a `prefix` and a `suffix`, each an optional `RawString`,
"including comments, whitespaces and newlines" (te `repr.rs:183-190`). Decor exists on
every `Key` (two of them: `leaf_decor` for the line, `dotted_decor` between dots, te
`key.rs:33-38`), every `Value` (te `value.rs:160-190`), and every `Table` ("Comments/spaces
before and after the header", te `table.rs:13-15`). The document has one more string,
`trailing`, "Trailing comments and whitespaces" (te `document.rs:10-11`, `80-82`).

The parser fills them like this (te `parser/document.rs`):

- Whitespace, comments and newlines between items collect in one pending run (lines
  113-115, 271-274).
- At a key, the pending run becomes that key's `leaf_decor` **prefix** (lines 62, 88). The
  spaces before `=` are its suffix (89), the spaces after `=` the value's prefix (91-108),
  and a same-line comment after the value the value's suffix (104-109).
- At a header, the pending run becomes that table's `decor` **prefix**, and a same-line
  comment after `]` its suffix (lines 52-57).
- At the end of the file, the pending run becomes `trailing` (line 121).

Probe 2 dumps every decor of the sample, through `Document` so that spans show:

```rust
fn raw(r: Option<&RawString>, src: &str) -> String {
    match r {
        None => "<default>".into(),
        Some(r) => match (r.as_str(), r.span()) {
            (Some(s), _) => format!("{s:?}"),
            (None, Some(span)) => format!("{:?} = {:?}", span.clone(), &src[span]),
            (None, None) => "<none>".into(),
        },
    }
}
// for each table: t.span(), t.position(), t.decor(); for each key: t.key(k).leaf_decor(), value.decor()
```

Output (the `Document` half; the `DocumentMut` half shows the same text as owned strings
and every span as `None`):

```text
TABLE [] header span Some(0..0) position None implicit false dotted false
 KEY top key span Some(23..26) value span Some(29..30)
  key leaf decor: prefix 0..23 = "# file header comment\n\n"
  key leaf decor: suffix 26..27 = " "
  value decor: prefix 28..29 = " "
  value decor: suffix 30..42 = " # after top"
TABLE [monitor] header span Some(66..73) position None implicit true dotted false
TABLE [monitor.limits] header span Some(74..80) position None implicit true dotted false
TABLE [monitor.limits.memory] header span Some(65..88) position Some(1) implicit false dotted false
  table decor: prefix 43..65 = "\n# Limits for memory.\n"
  table decor: suffix 88..105 = "   # after header"
 KEY live_a key span Some(161..167) value span Some(170..171)
  key leaf decor: prefix 106..161 = "# How much history is kept.\n# history_bytes = 8388608\n\n"
 KEY live_b key span Some(205..211) value span Some(214..215)
  key leaf decor: prefix 172..205 = "# Between a and b.\n# between = 2\n"
  value decor: suffix 215..227 = "   # after b"
TABLE [monitor.limits.disk] header span Some(288..309) position Some(2) implicit false dotted false
  table decor: prefix 228..288 = "# After the last live key of the table.\n# tail_setting = 3\n\n"
TABLE [tui] header span Some(370..375) position Some(3) implicit false dotted false
  table decor: prefix 310..370 = "# Only commented lines under this header.\n# disk_bytes = 5\n\n"
 KEY theme key span Some(376..381) value span Some(384..390)
 KEY arr key span Some(391..394) value span Some(397..451)
TRAILING 452..502 = "# last comment in the file\n# final_setting = true\n"
```

What this shows:

- A comment is owned by the item **after** it. `# tail_setting = 3`, written under
  `[monitor.limits.memory]`, is in the decor of `[monitor.limits.disk]`.
  `# disk_bytes = 5`, the only content of `[monitor.limits.disk]`, is in the decor of
  `[tui]`; the disk table itself has no keys and its own decor holds the memory table's
  tail.
- The byte between one item's suffix and the next prefix (42, 105, 171, 227 above) is the
  line ending that no decor holds. See [Round trip](#1-round-trip).
- Comments inside an array are inside the value's span (397..451) and in the array's own
  inner decor. They never appear in a key's or a header's decor.
- Implicit parent tables (`monitor`, `monitor.limits`) have no decor and no position. Their
  span is their key inside the header that named them.

## 3. Finding, reading and replacing a commented line

Both cases the ticket asks about work, and the neighbours are not disturbed. Probe 3, on
the sample.

Through `DocumentMut`, by reading a decor string and setting a changed one:

```rust
// (a) between live_a and live_b: the comment is live_b's leaf-decor prefix.
let memory = doc["monitor"]["limits"]["memory"].as_table_mut().unwrap();
let mut key = memory.key_mut("live_b").unwrap();
let old = key.leaf_decor().prefix().unwrap().as_str().unwrap().to_owned();
key.leaf_decor_mut().set_prefix(old.replace("# between = 2\n", "# between = 7\n"));

// (b) under [monitor.limits.disk], which has no live key: the comment is the
// decor prefix of the NEXT header, [tui].
let tui = doc["tui"].as_table_mut().unwrap();
let old = tui.decor().prefix().unwrap().as_str().unwrap().to_owned();
tui.decor_mut().set_prefix(old.replace("# disk_bytes = 5\n", "# disk_bytes = 9\n"));

// (c) after the last item of the file: Document trailing.
let old = doc.trailing().as_str().unwrap().to_owned();
doc.set_trailing(old.replace("# final_setting = true\n", "# final_setting = false\n"));
```

```text
(a) decor read: "# Between a and b.\n# between = 2\n"
(b) disk table: len 0 decor prefix Some("# After the last live key of the table.\n# tail_setting = 3\n\n")
(b) decor read from [tui]: "# Only commented lines under this header.\n# disk_bytes = 5\n\n"
(c) trailing read: "# last comment in the file\n# final_setting = true\n"
A. DocumentMut edit, changed lines:
  + line 12: "# between = 7"
  - line 12: "# between = 2"
  + line 19: "# disk_bytes = 9"
  - line 19: "# disk_bytes = 5"
  + line 29: "# final_setting = false"
  - line 29: "# final_setting = true"
```

Through `Document`, by span:

```rust
let doc = Document::parse(SAMPLE).unwrap();
let memory = doc["monitor"]["limits"]["memory"].as_table().unwrap();
let span = memory.key("live_b").unwrap().leaf_decor().prefix().unwrap().span().unwrap();
let at = span.start + SAMPLE[span.clone()].find("# between = 2").unwrap();
let mut text = SAMPLE.to_owned();
text.replace_range(at..at + "# between = 2".len(), "# between = 7");
```

```text
B. span splice at byte 191, changed lines:
  + line 12: "# between = 7"
  - line 12: "# between = 2"
```

`toml_edit` offers the decor as one string or one span. Splitting it into lines, finding
the line, and knowing which of three places to look in (next key, next header, document
trailing) is the caller's code. The API calls are `Table::key`/`key_mut` (te
`table.rs:274-284`), `Key::leaf_decor`/`leaf_decor_mut` (te `key.rs:110-122`),
`Table::decor`/`decor_mut` (te `table.rs:264-271`), `Decor::prefix`/`set_prefix` (te
`repr.rs:213`, `232`) and `DocumentMut::trailing`/`set_trailing` (te `document.rs:185-192`).

## 4. Inserting a key with a comment above it

Probe 4, on the sample. A key carries its comment as its leaf-decor prefix:

```rust
fn commented_key(name: &str) -> Key {
    Key::new(name).with_leaf_decor(Decor::new("# What new_key does.\n", " "))
}
memory.insert_formatted(&commented_key("new_key"), value(42));
```

- **A table's keys are an `IndexMap`** (te `table.rs:543`). `Table::insert` and
  `insert_formatted` put a new key after the last one (te `table.rs:429-459`). There is no
  insert-at-index.
- **The only reordering calls are `sort_values` and `sort_values_by`** (te
  `table.rs:153-205`). A comparator over a wanted order places the key anywhere among the
  live keys. Removing the later keys with `remove_entry` (which returns the `Key` with its
  decor, te `table.rs:467`) and inserting them again does the same.
- **"After the last live key" is before that table's trailing comments**, because those
  belong to the next header. In a table with no live key the new key lands directly under
  the header, above every commented line.
- **A place among commented lines is not a place in the model.** To put a live key after
  `# tail_setting = 3` the caller cuts the next header's decor in two and gives the upper
  part to the new key.

```text
4.1 append to [monitor.limits.memory]:
  + line 14: "# What new_key does."
  + line 15: "new_key = 42"
4.2 insert into [monitor.limits.disk] (no live keys):
  + line 18: "# What new_key does."
  + line 19: "new_key = 42"
4.3 insert between live_a and live_b by sort_values_by:
  + line 11: "# What new_key does."
  + line 12: "new_key = 42"
4.4 insert between live_a and live_b by remove + re-insert:
  + line 11: "# What new_key does."
  + line 12: "new_key = 42"
4.5 insert after `# tail_setting = 3` by moving decor:
  + line 16: "# What new_key does."
  + line 17: "new_key = 42"
4.6 commented setting after live_a by text splice at byte 172:
  + line 11: "# What new_key does."
  + line 12: "# new_key = 42"
```

The updater's own case is 4.6: a new setting arrives **commented**, so no key is inserted
at all. It is text added to whichever decor holds the wanted place. With spans that is one
insertion at the end of the anchor's line:

```rust
let value_end = memory["live_a"].as_value().unwrap().span().unwrap().end;
let line_end = value_end + SAMPLE[value_end..].find('\n').unwrap() + 1;
text.insert_str(line_end, "# What new_key does.\n# new_key = 42\n");
```

Through `DocumentMut` the same insertion means first working out which item follows the
anchor in the file (the next key, or the next header of any table, or the document) and
editing the front of that item's decor.

## 5. Inserting a table

A table prints where its `position` says. The parser numbers headers 1, 2, 3 in file order
(te `parser/document.rs:456-460`). A table made in code has `None` (te `table.rs:20-23`,
`254-261`), and `Table::set_position` overrides it (te `table.rs:247-252`). When printing,
tables are walked in tree order, a table with no position takes the position of the table
walked just before it, and the list is sorted by position with ties left in walk order (te
`encode.rs:183-199`).

Probe 5, on `[a]`, `[b]`, `[c]`:

```text
parsed positions: a=Some(1) b=Some(2) c=Some(3)
5.1 top-level, position None      -> [a] [b] [c] [n]
5.2 a.sub, position None          -> [a] [a.sub] [b] [c]
5.3 top-level n, position Some(1) -> [a] [n] [b] [c]
5.4 a.sub, position Some(3)       -> [a] [b] [a.sub] [c]
5.5 a.sub at 5 after renumbering  -> [a] [b] [a.sub] [c]
```

- With no position, a new top-level table goes last and a new sub-table goes straight
  after its parent.
- A position equal to an existing table's is a tie, and the tie goes to whichever is
  earlier in the tree: `n` at 1 lands after `a` (5.3), but `a.sub` at 3 lands **before**
  `c` (5.4). Exact placement needs a free number: renumber every table first (5.5 doubles
  them), then use the gap.
- The comment above a new table is its decor prefix. The default prefix is one blank line
  (`"\n"`, te `table.rs:562`), dropped for the first table of a file (te
  `encode.rs:310-315`). 5.1 with `t.decor_mut().set_prefix("\n# The new table.\n")` ends:

  ```toml
  [c]
  z = 3

  # The new table.
  [n]
  k = 1
  ```

- A header with no key under it prints when the table is not `implicit`; parents marked
  `set_implicit(true)` print no header of their own (te `encode.rs:276-285`,
  `table.rs:207-231`). 5.7 built `[monitor.limits.memory]` alone that way.
- **Indexing does not make tables.** `doc["m"]["limits"]["k"] = value(1)` on a missing
  path writes `m = { limits = { k = 1 } }` as the first line of the file, because
  `IndexMut` on a missing item makes an inline table (te `index.rs:46-52`). A header table
  must be inserted as `Item::Table`.
- An array of tables takes an index: `ArrayOfTables::insert(index, table)` (te
  `array_of_tables.rs:98-104`).

In the span approach a new table is text inserted at a chosen byte offset, and positions
do not come into it.

## 6. Dotted keys, inline tables, sub-tables apart

Probe 6 writes `monitor.limits.memory.history_bytes` in each form, reports what
`toml_edit` sees, and inserts a live key through `TableLike`, the trait both table kinds
implement (te `table.rs:572-634`, `Item::as_table_like_mut` te `item.rs:311`):

```rust
fn memory_mut(doc: &mut DocumentMut) -> &mut dyn TableLike {
    let mut cur: &mut dyn TableLike = doc.as_table_mut();
    for part in ["monitor", "limits", "memory"] {
        cur = cur.get_mut(part).unwrap().as_table_like_mut().unwrap();
    }
    cur
}
memory_mut(&mut doc).insert("new_key", value(42));
```

| The user wrote | `memory` is | A new live key lands |
| --- | --- | --- |
| `[monitor.limits.memory]` | `Table`, `implicit=false`, `dotted=false`, `position=Some(n)`, header span | under that header, after its last key |
| `monitor.limits.memory.history_bytes = 1` at the top | `Table`, `implicit=true`, `dotted=true`, no position; span is the word `memory` | `monitor.limits.memory.new_key = 42` on the line after its sibling |
| `[monitor]` then `limits.memory.history_bytes = 1` | the same, dotted | `limits.memory.new_key = 42` after its sibling, under `[monitor]` |
| the same, with another key between two dotted ones | the same | after the regrouped siblings; **the untouched file already fails the round trip** |
| `[monitor.limits]` then `memory = { history_bytes = 1 }` | `Value::InlineTable`, span of `{...}` | `memory = { history_bytes = 1 , new_key = 42 }` |
| `monitor = { limits = { memory = { ... } } }` | `Value::InlineTable` at each level | inside the innermost braces |
| a multi-line inline table (TOML 1.1) with a comment | `Value::InlineTable` | `history_bytes = 1, new_key = 42 , # why` on the last entry's line |
| `[monitor.limits.memory]`, `[tui]`, `[monitor.limits.disk]`, then `[monitor]` | `Table` with a header; `monitor` is `position=Some(4)`; `limits` is implicit | under its own header; round trip identical |

So the form is visible (`Table::is_dotted`, `Table::is_implicit`, `Item::as_inline_table`),
and a live key can be added in every form. What does not exist in the dotted and inline
forms is a **place for a commented line**: there is no header and no region of the file
that is "the table". Where the template's commented settings go then is a decision for the
map. One thing is fixed by TOML: the header cannot be added beside the other form.

```text
--- live header + dotted at root
monitor.limits.memory.history_bytes = 1

[monitor.limits.memory]
# history_bytes = 8388608
  => PARSE ERROR: duplicate key
--- live header + dotted under [monitor]     => PARSE ERROR: duplicate key
--- live header + inline table               => PARSE ERROR: duplicate key
--- header twice                             => PARSE ERROR: duplicate key
--- dotted parent + header for a sibling sub-table
[monitor]
limits.memory.history_bytes = 1

[monitor.limits.disk]
disk_bytes = 2
  => parses; round trip identical
```

The checks are in te `parser/document.rs:304-325` (a dotted key into a table defined by a
header), `406-453` (a header for something already defined) and `514-546`. This cuts both
ways: a template that ships live headers makes the user's own dotted or inline spelling of
that table an error in their file.

A table cannot itself be split: a second `[monitor.limits.memory]` is the "header twice"
error. What can be apart are a parent's sub-tables, and that form round-trips and edits
normally.

## 7. Unparseable files

`Document::parse` and `str::parse::<DocumentMut>` return `Err(TomlError)` and no document
(te `document.rs:25-38`). There is no partial result to edit.

- **One error.** The sink keeps the first error reported and ignores the rest (te
  `error.rs:208-219`).
- **Precise to the byte.** `TomlError::span()` is a byte range into the input and
  `message()` a one-line description (te `error.rs:60-68`). `Display` adds the line, the
  column and the source line with a caret (te `error.rs:104-152`). The column counts
  characters, not bytes (te `error.rs:157-184`).
- **"First" means first reported, not first in the file.** Syntax errors are reported
  while tokens are parsed, value errors later while values are decoded (te
  `parser/mod.rs:17-36`). In `"a = \nb = 2\nc = = 3\n"` the error returned is line 3's.
- **Some messages mislead.** A missing value reports "string values must be quoted".

Probe 7:

```text
--- missing value: "a = 1\nb = \nc = 3\n"
  message: "string values must be quoted, expected literal string"  span: Some(10..10)
  | TOML parse error at line 2, column 5
  |   |
  | 2 | b = 
  |   |     ^
  | string values must be quoted, expected literal string
--- unclosed string: "a = 1\nb = \"oops\nc = 3\n"
  message: "invalid basic string, expected `\"`"  span: Some(15..15)       line 2, column 10
--- unclosed header: "a = 1\n[tui\nc = 3\n"
  message: "unclosed table, expected `]`"  span: Some(10..10)               line 2, column 5
--- bare word value: "a = 1\ntheme = dark\n"
  message: "string values must be quoted, expected literal string"  span: Some(14..18)
--- duplicate key: "a = 1\nb = 2\na = 3\n"
  message: "duplicate key"  span: Some(12..13)                              line 3, column 1
--- duplicate table: "[t]\na = 1\n[u]\n[t]\nb = 2\n"
  message: "duplicate key"  span: Some(15..16)                              line 4, column 2
--- key without =: "a = 1\njust some words\n"
  message: "key with no value, expected `=`"  span: Some(11..11)            line 2, column 6
--- non-ascii column: "é = 1\nü = = 2\n"
  message: "extra `=`, expected nothing"  span: Some(12..13)                line 2, column 5
--- lone CR: "a = 1\rb = 2\n"
  message: "carriage return must be followed by newline, expected newline"  span: Some(6..6)
--- two errors, only the first is reported: "a = \nb = 2\nc = = 3\n"
  message: "extra `=`, expected nothing"  span: Some(15..16)                line 3, column 5
--- toml_parser on "a = \nb = 2\nc = = 3\n[t\nd = 4\n": 3 errors, 30 events
  "extra `=`" at Some(15..16)
  "unexpected key or value" at Some(17..17)
  "unclosed table" at Some(21..21)
```

The last case calls `toml_parser` directly. It recovers from errors and reports each one
to a sink the caller supplies (tp `lib.rs:3-8`, `parser/document.rs:19-35`), so every
syntax error of a broken file can be listed. It still gives events, not a document, and it
does not report the missing value on line 1, which only the decoding step in `toml_edit`
finds.

## 8. Recognising a commented setting line

Two separate questions are inside this one: **which lines of the file are comments, and in
which table**, and **is this comment's text a setting**.

### Which lines are comments

A scan of raw lines for a leading `#` is wrong in two ways, and it must also re-implement
header parsing (quoted keys, spacing, `[[...]]`) to know the table. Probe 8, on a file
with a `#` line inside a multi-line string and a comment inside an array:

```text
naive line scan: 9 lines
from toml_edit decor spans: 7 lines
  [] 0..9 "# top = 0"
  [monitor.limits.memory] 157..184 "# How much history is kept."
  [monitor.limits.memory] 185..210 "# history_bytes = 8388608"
  [monitor.limits.memory] 223..237 "# indented = 2"
  [monitor.limits.memory] 238..259 "# after_last_live = 4"
  [monitor.limits.disk] 283..299 "# disk_bytes = 5"
  [tui] 306..322 "# theme = \"dark\""
  naive only: "# not a comment: inside a multi-line string"
  naive only: "  # comment inside an array"
```

The sound list comes from `Document`: the three kinds of decor that hold own-line comments
outside values, cut into lines, each given the last header that starts before it.

```rust
fn own_line_comments(doc: &Document<&str>) -> Vec<(String, Range<usize>)> {
    let src = doc.raw();
    let mut regions: Vec<Range<usize>> = Vec::new();
    let mut headers: Vec<(usize, String)> = vec![(0, String::new())];
    fn walk(path: &str, t: &Table, regions: &mut Vec<Range<usize>>, headers: &mut Vec<(usize, String)>) {
        if !path.is_empty() && !t.is_implicit() && !t.is_dotted() {
            headers.push((t.span().unwrap().start, path.to_owned()));
            regions.extend(t.decor().prefix().and_then(|r| r.span()));
        }
        for (k, item) in t.iter() {
            let p = if path.is_empty() { k.to_owned() } else { format!("{path}.{k}") };
            match item {
                Item::Value(_) => regions.extend(t.key(k).unwrap().leaf_decor().prefix().and_then(|r| r.span())),
                Item::Table(sub) => walk(&p, sub, regions, headers),
                Item::ArrayOfTables(a) => a.iter().for_each(|sub| walk(&p, sub, regions, headers)),
                Item::None => {}
            }
        }
    }
    walk("", doc.as_table(), &mut regions, &mut headers);
    regions.extend(doc.trailing().span());
    regions.sort_by_key(|r| r.start);
    headers.sort();
    let mut out = Vec::new();
    for region in regions {
        let mut at = region.start;
        for line in src[region.clone()].split_inclusive('\n') {
            let body = line.trim_end_matches(['\n', '\r']);
            let lead = body.len() - body.trim_start_matches([' ', '\t']).len();
            if body[lead..].starts_with('#') {
                let start = at + lead;
                let table = &headers.iter().rev().find(|(h, _)| *h <= start).unwrap().1;
                out.push((table.clone(), start..at + body.len()));
            }
            at += line.len();
        }
    }
    out
}
```

Same-line comments (`key = 1 # trailing = 3`) are in a value's or header's suffix and are
left out on purpose. A dotted key's line comment is on its leaf key, which the walk
reaches through the dotted table, and each `[[...]]` element is walked like a table. On
`[monitor]` with a dotted key, then two `[[items]]` elements:

```text
  [monitor] "# above dotted = 1"
  [monitor] "# after dotted = 2"
  [items] "# in first = 1"
  [items] "# in second = 2"
```

The path alone does not say which `[[items]]` element a line is in; the header's span does.

The same list can be had one level down. `toml_parser`'s lexer is lossless: its token
spans are contiguous from the end of the BOM to the end of the input, with `Comment` and
`Newline` (LF or CRLF) as token kinds (tp `lexer/token.rs:33-60`, `lexer/mod.rs:236-255`).
Probe 8 checked that on the sample and on a BOM, CRLF, no-final-newline input:

```text
  sample: token spans are contiguous to byte 323 of 323; 9 comment tokens
  bom+crlf, no final newline: token spans are contiguous to byte 20 of 20; 1 comment tokens
```

It is already in the dependency tree, but using it means tracking array and inline-table
depth and decoding header keys by hand, which `Document` has already done.

### Is this comment a setting

Opaque text can only be tested by parsing it. `toml_edit` parses the text after `#` as a
document of its own:

```rust
fn setting(comment: &str) -> Result<(Vec<String>, Value), String> {
    let text = comment.strip_prefix('#').unwrap();
    let doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.message().to_owned())?;
    if doc.iter().any(|(_, i)| match i {
        Item::Table(t) => !t.is_dotted(),
        Item::ArrayOfTables(_) => true,
        _ => false,
    }) {
        return Err("a table header, not a key".into());
    }
    let values = doc.get_values();
    match values.as_slice() {
        [(path, value)] => Ok((path.iter().map(|k| k.get().to_owned()).collect(), (*value).clone())),
        other => Err(format!("{} key/value pairs", other.len())),
    }
}
```

```text
  # history_bytes = 8388608                        => setting history_bytes = 8388608 (integer)
  #history_bytes=8388608                           => setting history_bytes = 8388608 (integer)
  #   history_bytes   =   8_388_608   # the default => setting history_bytes = 8_388_608   # the default (integer)
  # theme = "dark"                                 => setting theme = "dark" (string)
  # colours = { fg = "red", bg = "blue" }          => setting colours = { fg = "red", bg = "blue" } (inline table)
  # names = ["a", "b"]                             => setting names = ["a", "b"] (array)
  # limits.memory.history_bytes = 1                => setting limits.memory.history_bytes = 1 (integer)
  # "quoted = key" = 1                             => setting quoted = key = 1 (integer)
  # How much history is kept.                      => not a setting: key with no value, expected `=`
  # max = 10 (was 5)                               => not a setting: string values must be quoted, expected literal string
  # e.g. width = 80                                => setting e.g.width = 80 (integer)
  # TODO = fix                                     => not a setting: invalid boolean, expected `false`
  # note = true                                    => setting note = true (boolean)
  # a = 1, b = 2                                   => not a setting: unexpected key or value, expected newline, `#`
  ## history_bytes = 8388608                       => not a setting: 0 key/value pairs
  #                                                => not a setting: 0 key/value pairs
  # [tui]                                          => not a setting: a table header, not a key
  # [[tui.status_bar.items]]                       => not a setting: a table header, not a key
  # names = [                                      => not a setting: unclosed array, expected `]`
  #   "a",                                         => not a setting: key with no value, expected `=`
  # ]                                              => not a setting: missing table open, expected `[`
```

A multi-line default fails line by line but parses once the `#` is taken off a run of
lines and they are joined:

```text
  block of 4 comment lines => names = [    "a",    "b",  ]
```

### The three options and their limits

**1. Parse each comment line's text as TOML.** Sound for any one-line `key = value`
whatever its spacing, quoting or trailing comment. Limits:

- It needs the list of comment lines and their tables from somewhere else (above).
- Prose can be valid TOML: `# note = true`, and `# e.g. width = 80`, which is the dotted
  key `e.g.width`. The result must be checked against the registry: the key has to be a
  setting of the table the line sits in.
- A default over several lines is not recognised. Recognising one means guessing where a
  run of comment lines starts and ends. If every default is written on one line (an array
  or inline table on one line is valid TOML), the limit never arises.
- It answers "is this a setting line", not "is this the updater's line". A user's own
  commented-out value has the same shape. The value is available to compare
  (`Value` decoded, type included), so a rule such as "the value is a default some release
  shipped" can be applied, but the rule itself comes from outside the parser.
- Description comments are prose. Nothing here recognises them.
- A commented header (`# [tui]`) is recognised as a header, but it does not change which
  table the following lines sit in: that is fixed by live headers. A template with
  commented headers leaves the table of the lines under them ambiguous to any parser.

**2. A line-based pass before `toml_edit`.** On raw lines it is unsound (the two false
comments above) and has to parse headers itself. Fed with the lines from `Document`'s
spans it is sound, and it is then the cheapest test for a line the template wrote and
nobody touched: compare the line with the exact text the generator produces for that
setting. Limits:

- Exact text only matches the updater's own unmodified lines. A user's reformatting
  (`#history_bytes=1`) stops the match; whether that should count as the user's line is a
  decision for the map.
- To match lines written by older releases it needs the old default values, or it must
  fall back to option 1 for the value.
- A hand-rolled pattern for `key = value` that is looser than exact text re-implements
  TOML keys and values badly; option 1 is that pattern done by the real parser.

**3. A crate with a full syntax tree (`taplo` 0.14.0).** Evaluated in a second probe
crate. Its tree is lossless: for LF, CRLF, no final newline, BOM, odd spacing, interleaved
dotted keys and a broken file, the tree's text equalled the input, and a broken file gave
four errors with ranges instead of one. Limits:

- **A comment is one opaque token there too.** The lexer rule is `#[^\n\r]*` (taplo
  `syntax.rs:17-18`) and the tree holds `COMMENT@52..77 "# history_bytes = 838 ..."`. The
  text still has to be parsed as in option 1, by `taplo` or `toml_edit`.
- **The tree is flat.** Entries and comments are siblings of `TABLE_HEADER` under `ROOT`,
  not children of a table node, so the table of a comment is still "the last header before
  it".
- **It is a TOML 1.0 parser.** A multi-line inline table, valid in TOML 1.1 and accepted
  by the loader's `toml` 1.2.3 and by `toml_edit`, gives three errors ("newline is not
  allowed in an inline table", taplo `parser/mod.rs:818`). A leading BOM gives an
  "unexpected token" error. The updater would call files broken that the loader reads.
- **It has no edit API for this.** Changes would still be text splices at ranges.
- **Cost.** 51 crates, itself included, with default features off, against 8 for
  `toml_edit`, which the workspace already carries (`cargo tree -e normal`).

```text
crlf: tree text identical: true; errors: 0; comments: ["\"# c\"@7..10"]
no final newline: tree text identical: true; errors: 0; comments: []
bom: tree text identical: true; errors: 1; comments: []
   error 0..3: unexpected token
broken: tree text identical: true; errors: 4; comments: []
multi-line inline table (TOML 1.1): tree text identical: true; errors: 3; comments: ["\"# why\"@15..20"]
   error 5..6: newline is not allowed in an inline table
```

**The soundest** is option 2's source of lines with option 1's test: comment lines and
their tables from `Document` spans, the text after `#` parsed by `toml_edit`, the key
checked against the registry for that table. It uses one parser, the loader's, and no new
dependency. `taplo` offers only what `Document` already gives (positions of comments in a
lossless source), and brings a different grammar.

## 9. The update done by spans

Probe 9 runs one update both ways on a file with a BOM, CRLF endings, no final newline and
interleaved dotted keys: change a commented default, and add a new commented setting after
a live key.

```rust
let doc = Document::parse(SRC).unwrap();
let memory = doc["monitor"]["limits"]["memory"].as_table().unwrap();
let mut edits: Vec<(Range<usize>, String)> = Vec::new();

// 1. the commented default sits in live_a's leaf-decor prefix
let region = memory.key("live_a").unwrap().leaf_decor().prefix().unwrap().span().unwrap();
let old = "# history_bytes = 8388608";
let at = region.start + SRC[region.clone()].find(old).unwrap();
edits.push((at..at + old.len(), "# history_bytes = 16777216".to_owned()));

// 2. a new commented setting after the line of live_a, with that line's own ending
let value_end = memory["live_a"].as_value().unwrap().span().unwrap().end;
let nl = value_end + SRC[value_end..].find('\n').unwrap() + 1;
let ending = if SRC[..nl].ends_with("\r\n") { "\r\n" } else { "\n" };
edits.push((nl..nl, format!("# What new_key does.{ending}# new_key = 42{ending}")));

let mut text = SRC.to_owned();
edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
for (range, new) in edits {
    text.replace_range(range, &new);
}
```

```text
by spans:      "\u{feff}# my settings\r\na.x = 1\r\nb = 2\r\na.y = 3\r\n\r\n[monitor.limits.memory]\r\n# How much history is kept.\r\n# history_bytes = 16777216\r\nlive_a   =   1   # mine\r\n# What new_key does.\r\n# new_key = 42\r\nlive_b = 2"
  BOM kept: true; lone LF: false; final newline: false; live values equal: true
by DocumentMut: "# my settings\na.x = 1\na.y = 3\nb = 2\n\n[monitor.limits.memory]\n# How much history is kept.\n# history_bytes = 16777216\nlive_a   =   1   # mine\n# What new_key does.\n# new_key = 42\nlive_b = 2\n"
  BOM kept: false; CRLF left: 0; final newline: true; live values equal: true
```

"Live values equal" parses the old and the new text and compares every live key path and
value. Both ways keep the values. Only the span way keeps the bytes. The `DocumentMut` run
even set a decor containing `\r\n` and still printed LF.

What the span way leaves to the updater:

- applying edits from the end of the file backwards, so earlier spans stay valid;
- the line ending for new lines (probe 9 copies the anchor line's);
- a new line after the last line of a file with no final newline, which needs a line
  ending put in front of it;
- parsing the result again and comparing live values, since a splice can produce invalid
  TOML and `toml_edit` is not checking the edit as it is made.

## What `toml_edit` can do, cannot do, and what is outside it

**Can do**

- Parse a file with the loader's own parser and report, for every key, value, header and
  run of comments, its exact bytes (`Document`).
- Say which form the user chose for a table: header, dotted keys, inline table, or implicit.
- Parse a comment's text as TOML and decode the key path and typed value.
- Hold and print unusual spacing, quoting, number forms, comments and blank lines unchanged
  (`DocumentMut`), in a file with LF endings, a final newline, no BOM and no interleaved
  dotted keys.
- Read, replace and add comment text through decor, insert a live key with a comment, move
  it among live keys with `sort_values_by`, and place a new table with `set_position`.

**Cannot do**

- Print a `DocumentMut` byte for byte when the file has CRLF, no final newline, a BOM,
  interleaved dotted keys, or a dotted prefix spelled two ways.
- Edit or print a `Document`.
- Tell a commented-out setting from any other comment, or say which table a comment is in.
- Insert a key at an index, or address a place among comment lines.
- Give anything but one error for a file that does not parse.

**Must be done outside it**

- The edit itself, as text splices at spans, and the check afterwards.
- Listing own-line comments with their table (about 40 lines, in section 8).
- Deciding that a setting line is the updater's and not the user's, and recognising
  description comments: rules or markers the map chooses.
- Choosing where a new setting's lines go: after which anchor, and what to do when the
  user wrote the table with dotted keys or inline, where no place exists and a header
  cannot be added.
- Choosing line endings for new lines.

## Not verified

- **Windows.** All probes ran on Linux. Nothing in the code read depends on the platform:
  `writeln!` writes `\n` everywhere.
- **Later versions.** Only 0.25.21 was read and run. The four upstream issues cited were
  open on 2026-12-12; a later release could change any of them.
- **Arrays of tables.** Covered for the round trip, for where comments inside `[[...]]`
  elements are found, and for the one-empty-element fact. `ArrayOfTables::insert` was read
  in the source, not run, and no comment inside an element was edited. The parser treats
  their headers and keys as it does a standard table's (te `parser/document.rs:49-60`).
- **`taplo`'s DOM and formatter** were not evaluated, only its parser and syntax tree. No
  other syntax tree crate was evaluated.
- **Large or adversarial files.** No timing was done. `toml_edit` limits nesting to 80
  levels (te `parser/mod.rs:141-142`).
- **The exact text of the template.** Which lines climon2 will write is the map's decision,
  so exact-text matching (option 2) was reasoned about, not run against a real template.

## Reproducing

```text
cargo new --lib toml-edit-probe && cd toml-edit-probe
# Cargo.toml: toml_edit = "=0.25.21", toml_parser = "=1.1.7", edition 2024, an empty [workspace]
# one file per probe under src/bin/, built from the code quoted above
cargo run --bin p1_roundtrip      # and p2_decor ... p9_splice
```

The `taplo` probe is a second crate with `taplo = { version = "=0.14.0", default-features = false }`:

```rust
let parse = taplo::parser::parse(text);
let tree = parse.clone().into_syntax();
let comments = tree.descendants_with_tokens()
    .filter_map(|e| e.into_token())
    .filter(|t| t.kind() == taplo::syntax::SyntaxKind::COMMENT);
println!("{}", tree.to_string() == text);   // lossless?
println!("{:?}", parse.errors);            // each has .range and .message
println!("{tree:#?}");                     // the flat ROOT / TABLE_HEADER / COMMENT / ENTRY tree
```

Primary sources: the three crates' sources as cited, the `toml_edit` documentation at
<https://docs.rs/toml_edit/0.25.21/toml_edit/>, and the upstream issues
[#163](https://github.com/toml-rs/toml/issues/163),
[#1158](https://github.com/toml-rs/toml/issues/1158),
[#1213](https://github.com/toml-rs/toml/issues/1213) and
[#1214](https://github.com/toml-rs/toml/issues/1214) in <https://github.com/toml-rs/toml>.
