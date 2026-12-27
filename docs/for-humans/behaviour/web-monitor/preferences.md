# Web view preferences

The choices that the web monitor remembers for its user, and the file it
keeps them in. The scenarios are
[WPREF-01 to WPREF-04](acceptance-interface.md#preferences).

**Status: the web monitor reads, saves and sends them
([#1345](https://github.com/jackgeek/climon2/issues/1345)). The page acts on
`sidebar`, `sidebar_width` and `drawers_hidden`
([#1341](https://github.com/jackgeek/climon2/issues/1341)), and on
`font_size_wide` and `font_size_phone`
([#1349](https://github.com/jackgeek/climon2/issues/1349)). It shows and
changes `key_row` ([#1393](https://github.com/jackgeek/climon2/issues/1393),
[#1394](https://github.com/jackgeek/climon2/issues/1394)). It shows
`key_mode`. Each of the others arrives with the part of the page it belongs
to.**

## Terms

A **web view preference** is a choice the user makes in a web view that the
web monitor remembers. There is one set for the climon2 home, shared by every
paired browser, a phone included. A change applies at once in every open web
view, and a newly paired browser gets the same set. Nothing of it is saved in
a browser.

The **web preferences file** is `<climon2 home>/web-preferences.toml`, a
[TOML](https://toml.io/en/v1.0.0) file that the web monitor writes and that a
user may edit while no web monitor runs. The TUI monitor has
[a file of its own](../monitor/saved-files.md#the-preferences-file), and
neither reads the other's. Revoking every browser keeps the file.

## The fields

```toml
version = 1
sidebar = "collapsed"
font_size_phone = 14
key_row = ["Esc", "Tab", "F5", "web.settings"]
```

The **registry of web view preferences**
([`web_preferences.rs`](../../../../crates/climon2-core/src/web_preferences.rs))
is the one list of these fields. The table below is generated from it.

<!-- The table below is generated from the registry of web view preferences. -->

| Field | Values | When missing | Changed by |
|---|---|---|---|
| `version` | A whole number, at least 1 | The file counts as missing | A write, which raises it to 1, this release's version, and never lowers it |
| `key_mode` | `"direct"` or `"prefixed"` | The setting `tui.keys.mode` | The key mode commands |
| `sidebar` | `"expanded"` or `"collapsed"` or `"closed"` | `"expanded"` | Expanding and collapsing the sidebar |
| `sidebar_width` | A whole number, 1 to 65535 | `250` | Dragging the sidebar's edge |
| `annotations_height` | A whole number, 1 to 65535 | `240` | Dragging the annotations drawer's top edge |
| `drawers_hidden` | `true` or `false` | `false` | "Hide all drawers" |
| `font_size_wide` | A whole number, 6 to 40 | `13` | The font size in the wide layout |
| `font_size_phone` | A whole number, 6 to 40 | `12` | The font size in the phone layout |
| `key_row` | A list of [key row names](#the-key-row) | [The default row](#the-key-row) | The key row's tab in Settings |
| `bell` | `true` or `false` | `false` | "Toggle bell" |
| `first_run_hint_shown` | `true` or `false` | `false` | The first-run hint, once it was drawn in full |
| `strip_decorations` | `true` or `false` | `true` | Settings |
| `screen_reader_mode` | `true` or `false` | `false` | "Toggle screen reader mode", and the tab This browser in Settings |
| `minimum_contrast` | `true` or `false` | `false` | Settings |
| `phone_zoom` | `true` or `false` | `false` | Settings |

<!-- End of the generated table. -->

- `sidebar` is the list of sessions beside the session in the wide layout.
  Collapsed, it shows one circle for each session. Closed, it does not show
  until the user opens it. The page does not choose `"closed"` any more, and
  keeps one that was saved.
- `sidebar_width` and `annotations_height` are in CSS pixels. The page keeps
  each within its layout's limits whenever it draws, so a value that fits one
  window is not lost in a smaller one.
- `font_size_wide` and `font_size_phone` are the size of the session's text,
  in CSS pixels, in the wide layout and in the phone layout.

## The key row

The **key row** is the row of keys that a page shows on a touch screen.
`key_row` lists its keys and buttons in order:

| Name | Key or button |
|---|---|
| `"Esc"`, `"Tab"`, `"Ctrl"`, `"Alt"`, `"Shift"`, `"Enter"`, `"Left"`, `"Down"`, `"Up"`, `"Right"`, `"PageUp"`, `"PageDown"`, `"Home"`, `"End"`, `"Delete"`, `"F1"` to `"F12"`, `"|"`, `"/"`, `"-"`, `"~"`, `":"` | That key |
| `"prefix"` | The escape prefix |
| `"web.compose"` | Compose |
| `"web.copy"` | Select and copy |
| `"web.font_smaller"`, `"web.font_larger"` | Smaller and larger text |
| `"web.full_screen"` | Full screen, in a browser that has it |
| `"web.settings"` | Settings |

The default row holds all of these but `"F1"` to `"F12"` and the five symbols,
starting with `"Esc"` and ending with Settings. In the file a name that this
release does not know is skipped, and so is one that comes again. Settings can
move and never leave: when the file lacks it, it is put last.

`"sessions.large"` was a name of the row until its button went to the title bar
([#2386](https://github.com/jackgeek/climon2/issues/2386)). It is skipped too,
and will never name anything else.

## The file

The file follows the rules of the TUI monitor's
[saved files](../monitor/saved-files.md): what a release does not know stays
in the file, a name is never dropped or changed
([ADR 0022](../../../adr/0022-config-toml-compatibility.md)), and `version`
never goes down.

**Reading.** The web monitor reads the file once, when it starts:

- A missing file means that nothing is saved.
- A file that is not valid TOML, or whose `version` is missing or not a whole
  number of at least 1, counts as missing. Every field has its default.
- A file that is there and cannot be read gives defaults too, and this run
  never replaces it.
- One field with a value it may not have takes its default. The others are
  kept.

The web monitor says the first problem in one line on its terminal and in one
record of its log. Both name the field or what kind of mistake it is, and
never what the file holds:

```text
c2 web: web view preferences: sidebar must be "expanded" or "collapsed" or "closed"; using defaults
```

**Writing.** The web monitor writes the file only when a choice changes:

- It reads the file again, changes that one field, writes a new file beside
  it that only the user can read, and renames that over the old one. Every
  other byte stays as it was.
- When there is no file, it starts one with the value of every field.
  `key_mode` is left out until the user chooses it, so that the setting
  `tui.keys.mode` still decides.
- A file that counts as missing but is there is kept as a backup first,
  `web-preferences.toml.1.bak` or the next number that is free.

**A choice that cannot be saved** applies all the same in every web view, and
in one that connects later, until the web monitor stops. The web view that
made it is told why, and the log has a record that names the field. Making the
choice again tries again.
