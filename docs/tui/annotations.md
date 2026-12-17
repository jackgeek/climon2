# Annotations: name, colour and note

A session's **annotations** are its name, colour and note. The annotations
editor lets the user name a session, give it a colour and write a note about
it, to remember what the session is for. Decided with the owner on
2026-11-29; where the editor sits was amended by the
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574) on 2026-12-11,
the colours by the owner's decision of 2026-12-17 ([#1210](https://github.com/jackgeek/climon2/issues/1210)),
and where a colour shows in the sessions drawer and the status bar by another
of the same day ([#1250](https://github.com/jackgeek/climon2/issues/1250)).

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
being edited changes on another monitor, the draft is kept with the notice
"Changed on another monitor", and saving overwrites the other change. The
colour has no draft, so it only updates in place.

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
It is not a drawer of its own: the status drawer, or the status bar, grows
downward to hold it ([drawers](drawers.md#the-annotations-editor)). There is
no bottom drawer.

- **Modal** and **covers** the session, like the large sessions drawer, without
  resizing it; the session is not viewed while it is open.
- Spans the full host width at the top. The status row stays at the top, with
  the fields beneath it. An open sessions drawer starts below it.
- As tall as the status row, the name line, the two colour lines, the
  separator and the note need, plus its border; it grows with the note up to half the host's
  height, then the note scrolls inside it. The cap limits only the note: the
  status row, name and both colour lines always show. On a host under 8 rows
  the note is one line that scrolls. Where rows run short the separator goes
  first, then a message takes the note line's place until the next keypress;
  the editor may then cover the whole host
  ([what shows at each height](../for-humans/behaviour/monitor/annotations.md#where-rows-run-short)).
  Under 5 rows it does not open: Edit annotations, Rename, Colour and Note are unavailable with the
  reason `Host too small`. A host that shrinks under 5 rows while it is open
  closes it as Escape does, saving the focused name or note, and a
  `Host too small` notice toast says why. A draft whose save failed is never
  lost this way: the editor stays open with it, the toast is held back while it is pending,
  a 4-row host shows the status bar, the field being edited and the message
  line, the too-small screen covers it under 4 rows, and it shows again with the
  draft when the host grows.
- With chrome on, inside the status drawer's border, with only the title
  ` annotations: <label> `: the command-palette hint leaves the border while
  the editor is open and returns when it closes. With chrome off, on the tint
  below the status bar, which hides its command-palette hint the same way.
- Slides down and fades the cells it covers, as
  [drawers](drawers.md#animation) describes; closing collapses it back to the
  status drawer or bar.

Tab and Shift+Tab move between the three fields, and clicking a field focuses
it. The name and note are saved when focus leaves them and when the editor
closes; the colour is saved the moment it is chosen. Escape saves and closes.
There is no undo key, because `Ctrl+Z` cannot be bound; the palette's "Revert
field" restores the field's value from when it was focused.

### Name

One line, up to 64 characters, with no control characters, typed or pasted.
Empty means unnamed. Search in the large sessions drawer matches names as well
as titles, against `status name • title`, or `status machine: name • title`
for a remote session.

Where a name shows:

- **Small sessions drawer:** an extra line after the status line holds the name, in the
  session's colour and cut with `…`, so a named session takes four lines.
- **Large sessions drawer:** the label column shows `name • title`, with
  U+2022 between them, the name in the session's colour. When it is too long
  for the list it is cut at its end with `…`, so the title is cut first.
- **Status drawer border and the chrome-off status bar:** `name • title`; when
  space runs short the title is cut first, so the name survives.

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
none. It saves each choice at once; the editor's
border shows the stored colour, with no preview, and Enter or Tab only moves
on (owner decision, 2026-12-16,
[#1203](https://github.com/jackgeek/climon2/issues/1203), so that the TUI and
the web view behave alike).

The colour paints:

- the borders of the status drawer, the sessions drawer, the annotations
  editor and the palette while the session is the selected one. With no
  session colour the borders are bright black. There is no theme setting for
  borders: they always follow the session;
- the session's own name in the sessions drawer, whichever session is
  selected: on the small drawer's name line, and in the large one's list and
  the annotations it shows of the highlighted row. Its title there stays in
  the default foreground, which keeps the list calm, so an unnamed session's
  colour does not show in its text;
- the whole label, name and title, in the status drawer and the chrome-off
  status bar. Where the bar is in reverse video, a coloured session's label is
  drawn in its colour without the reverse video, so that it can still be told
  from the rest of the bar; in monochrome it stays in reverse video;
- the selected session's `▌` marker, which is magenta when there is no session
  colour.

A black session's text is bright black, so that it can be read, while its
borders, edges and marks are black; a bright black session uses bright black
for everything
([the rule](../for-humans/behaviour/monitor/annotations.md#a-black-or-bright-black-session)).

The colour never changes a status label, which keeps its
[state colour](colours.md#session-state-colours).

### Note

Free-form text over several lines, up to 4096 bytes of UTF-8. Enter starts a
new line. A paste goes in as typed text, dropping control characters other
than newline and tab. The note shows in the annotations editor and, read-only,
in the right half of the large sessions drawer for the highlighted row
([drawers](drawers.md#large-layout)); it is not in the small drawer or the
status drawer, and its first line is not used as a summary.

## Commands

| ID | Name | Default keys |
|---|---|---|
| `session.annotations` | Edit annotations | prefix `D` |
| `session.rename` | Rename session | prefix `R` |
| `session.colour` | Colour session | prefix `C` |
| `session.note` | Edit session note | prefix `N` |
| `session.revert_field` | Revert field | `Ctrl+R`, in the annotations editor only |

`session.annotations` opens the editor; the next three open it with their field
focused.

## Out of scope

The command line: `c2 exec` sets these at start (`--name`, `--color`,
`--note`) and `c2 list` shows the name, as
[#600](https://github.com/jackgeek/climon2/issues/600) decided. The TUI does not
depend on it.
