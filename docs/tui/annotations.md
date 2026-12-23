# Annotations: name, colour and note

A session's **annotations** are its name, colour and note. The annotations
editor lets the user name a session, give it a colour and write a note about
it, to remember what the session is for. Decided with the owner on
2026-11-29; where the editor sits was amended by the
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574) on 2026-12-11,
the colours by the owner's decision of 2026-12-17 ([#1210](https://github.com/jackgeek/climon2/issues/1210)),
where a colour shows in the sessions drawer and the status bar by another
of the same day ([#1250](https://github.com/jackgeek/climon2/issues/1250)),
and the editor, where a name and colour show and the default keys by
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
on 2026-12-18 (map [#1284](https://github.com/jackgeek/climon2/issues/1284),
editor [#1287](https://github.com/jackgeek/climon2/issues/1287)).

Not built yet: the editor holding the keys only while focused ([#1495](https://github.com/jackgeek/climon2/issues/1495)); the
Revert cue, the colour preview outside the picker, limits without a message,
another monitor's change replacing the draft, and the wheel over the note
([#1496](https://github.com/jackgeek/climon2/issues/1496)); and `Tab` moving on from the editor to the drawer ([#1500](https://github.com/jackgeek/climon2/issues/1500)).
[What happens today](../for-humans/behaviour/monitor/annotations.md#not-built-yet)
is in the specification.

## Where they live

The session daemon holds the name, colour and note in memory for the
session's whole life and sends them, and every change, to every connected
client, as it does the title. They survive monitors coming and going, not the
session ending. They are never written to the session metadata file, which
stays write-once ([ADR 0005](../adr/0005-frozen-session-metadata-core.md),
[ADR 0015](../adr/0015-session-annotations-live-in-the-session-daemon.md)).

When sessions persist across reboots (not yet designed), these fields must be
persisted to disk with them.

This needs a new optional daemon capability, `annotations-v1`, with a Set
request, a Changed event and a matching native record, published in the
[daemon wire reference](../for-humans/protocol/daemon-client/README.md). When a session's daemon
lacks it, the editor is read-only and says "This session's daemon cannot store
a name, colour or note."

Any monitor connected to the session may change them, controlling or not: they
describe the session and are not input to it. The last save wins. If a field
being edited changes on another monitor, the new value replaces the draft at
once, with no message, and becomes what Revert field restores; the user never
fights their own edits from another monitor (#1287). The colour has no
draft: the picker moves to the new colour and drops any choice still waiting.

A hub monitor reads and edits a relay's sessions' fields the same way. The
link carries `annotations-v1` in link revision 1 as Set annotations `0x4c`
and Annotations `0x90`, and the relay forwards them unchanged. The hub
monitor selects the family whenever the relay's Stream opened lists it, and
checks every relayed value against the limits; a bad record ends that
session's stream. A relay session whose daemon lacks the family shows the
daemon's reason, and the relay's own screen shows no annotations
([#616](https://github.com/jackgeek/climon2/issues/616), amending
[#488](https://github.com/jackgeek/climon2/issues/488)). Local sessions do not
wait for it.

When a session ends or its connection is lost, the monitor keeps the last
values it received, with the retained history. They are read-only then, and
the editor says why: "The session has ended" or "Not connected".

## The annotations editor

Published in full in the
[annotations editor specification](../for-humans/behaviour/monitor/annotations.md).
It is not a dialog and not a drawer of its own: a panel under the session's
frame, beside the small or collapsed sessions drawer
([drawers](drawers.md#the-annotations-editor)). There is no bottom drawer.
Until #1287 it was the status drawer grown downward over the session; it
moved so that the user can still see the session's output, as in the web
view.

- **Resizes** the session, never covers it: opening and closing it, and
  showing and clearing its message row, each resize the session once.
- **Holds the keys only while focused.** It is an area, with Name, Colour and
  Note as its stops, and is modal only while it holds the keys. A click in the
  session or on a drawer row saves the focused field and gives the keys back;
  the editor stays open with no cursor and follows the selected session,
  which is viewed and acknowledged as usual meanwhile. A click on the editor,
  prefix `Tab` to it, or its command again gives it the keys back. A field
  that cannot be saved keeps the keys and shows its message. Escape closes
  the editor only while it holds the keys; otherwise Escape is the session's.
- **Layout.** A heading row, `Annotations` in bold then the label bold in the
  session's colour, with the Revert cue at the right
  (`Ctrl+R: Revert field`, or `Revert field` with key hints off), shown only
  once the focused field has changed, never while read-only, and clickable.
  Captions sit above the fields, the focused one bold; the old 7-cell label
  column is gone. A 24-cell left column holds the name field, the `Colour`
  caption with the colour's name (or `none`) at its right, so that `Colour`
  and `bright magenta` keep a gap, and the two-row picker. The note sits two
  cells to the right: a fixed 4-line field that wraps and scrolls, with a
  [scroll bar](../for-humans/behaviour/monitor/chrome.md#scroll-bars), and
  never grows, so typing never resizes the session. The message row shows
  only while there is a message: 6 rows, plus that row.
- **Compact** under 16 rows, or with under 60 cells beside the drawer: one
  row per field, inline labels in a 7-cell column, a one-line note, no
  heading and no Revert cue (`Ctrl+R` still works); 4 rows, plus the message
  row. With under 40 cells beside the drawer it takes the host's whole width
  under the drawer.
- **Chrome off, or under 8 rows,** it sits on the tint with no frame; without
  the tint, a bright black `─` edge runs along its top. The floor rules are
  unchanged: under 5 rows Edit annotations, Rename, Colour and Note are
  unavailable with the reason `Host too small`; where rows run short a
  message takes the note line's place until the next keypress; a host that
  shrinks under 5 rows closes the editor as Escape does, with a
  `Host too small` notice toast, unless a draft whose save failed is pending,
  which keeps it open and holds the toast back
  ([what shows at each height](../for-humans/behaviour/monitor/annotations.md#where-rows-run-short)).
- **Messages.** Only the read-only reasons, a failed save's error,
  `Not saved. Esc again discards it` and `Not connected: changes not saved`
  remain. The limit messages are gone: a key past a limit is ignored, and a
  paste is cut to the longest start that fits, on whole UTF-8 characters.
- **The wheel** over the note scrolls it a line a notch, without moving the
  cursor or taking the keys; elsewhere over the editor it does nothing.

Tab and Shift+Tab move between the three fields, and Tab from Note or
Shift+Tab from Name goes on to the sessions drawer. Clicking a field focuses
it. The name and note are saved when focus leaves them and when the editor
closes; the colour is saved the moment it is chosen. Escape saves and closes.
There is no undo key, because `Ctrl+Z` cannot be bound; "Revert field"
(`Ctrl+R` in the editor) restores the field's value from when it was focused.

### Name

One line, up to 64 characters, with no control characters, typed or pasted.
Empty means unnamed. Search in the large sessions drawer matches names as well
as titles, against `status name • title`, or `status machine: name • title`
for a remote session.

Where a name shows:

- **Small sessions drawer:** the first line of the session's three-line row,
  bold in the session's colour, with the title on the third line; an unnamed
  session shows its title on the first line instead
  ([drawers](drawers.md#small-layout)).
- **Sessions list (the large drawer):** the name column, bold in the
  session's colour, up to 24 cells; on a narrow list name and title share one
  `name • title` column, with U+2022 between them.
- **The band and the chrome-off status bar:** `name • title`; when space runs
  short the title is cut first, so the name survives.

An unnamed session looks as it does today.

### Colour

None, or one of the 16 ANSI colours: black, red, green, yellow, blue, magenta,
cyan and white, or the bright form of any of them. White and bright white were
added on the look prototype (#615). Black and bright black were first left out
because they vanish on one theme or another; the owner reopened that on
2026-12-17 ([#1210](https://github.com/jackgeek/climon2/issues/1210)), so that
the TUI and the web view offer the same colours. The colour field is a **colour
picker** of seventeen choices in two rows: none and the eight colours, then the
bright form of each under it. Left and Right move along a row and wrap within
it; Up and Down move between a colour and its bright form, and do nothing on
none. It saves each choice at once, and Enter or Tab only moves on (owner
decision, 2026-12-16,
[#1203](https://github.com/jackgeek/climon2/issues/1203), so that the TUI and
the web view behave alike). While the picker has the keys, the colour under
its bracket previews on the session's frame, the selected row's frame and
name, the band's label and the editor's heading, before the daemon reports it
(#1287); #1203 had shown only the stored colour.

The colour paints:

- the half-block frame round the session and the selected row's tab frame
  joined to it, and the `▶ ◀` and `▶` marks of the selected session. With no
  session colour they are bright black. Dialogs never take a session's
  colour: they share one gray line (#1289);
- the session's own name in the sessions drawer, whichever session is
  selected: on the small drawer's first line, and in the sessions list and
  its annotations pane. Its title there stays in the default foreground,
  which keeps the list calm, so an unnamed session's colour does not show in
  its text;
- the session's block in the collapsed drawer;
- the whole label, name and title, in the band, the chrome-off status bar
  and the annotations editor's heading. Where the bar is in reverse video, a
  coloured session's label is drawn in its colour without the reverse video,
  so that it can still be told from the rest of the bar; in monochrome it
  stays in reverse video.

A black session's text is bright black, so that it can be read, while its
frames, edges and marks are black; a bright black session uses bright black
for everything
([the rule](../for-humans/behaviour/monitor/annotations.md#a-black-or-bright-black-session)).

The colour never changes a status label, which keeps its
[state colour](colours.md#session-state-colours).

### Note

Free-form text over several lines, up to 4096 bytes of UTF-8. Enter starts a
new line. A paste goes in as typed text, dropping control characters other
than newline and tab. The note shows in the annotations editor, wrapped in a fixed
four-line field that scrolls, and, read-only, in the annotations pane under
the sessions list for the highlighted row
([drawers](drawers.md#large-layout)); it is not in the small drawer or the
band, and its first line is not used as a summary.

## Commands

| ID | Name | Default key |
|---|---|---|
| `session.annotations` | Edit annotations | `Ctrl+E` |
| `session.rename` | Rename session | `Ctrl+R` |
| `session.colour` | Colour session | `Ctrl+U` |
| `session.note` | Edit session note | prefix `N` |
| `session.revert_field` | Revert field | `Ctrl+R`, in the annotations editor only |

One default key a command (#1455): Direct mode presses the Ctrl key alone, and
Prefixed mode presses the prefix, then the same key. Edit session note has no
free Ctrl key, so it is the prefix, then `N`, in both modes. The old prefix
`D`, `R` and `C` are gone. Inside the editor, while it holds the keys,
`Ctrl+R` is Revert field, which wins over Rename session there.

`session.annotations` opens the editor; the next three open it with their field
focused. With the editor open but not holding the keys, each gives it the keys
back.

## Out of scope

The command line: `c2 exec` sets these at start (`--name`, `--color`,
`--note`) and `c2 list` shows the name, as
[#600](https://github.com/jackgeek/climon2/issues/600) decided. The TUI does not
depend on it.
