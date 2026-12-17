# Monitor annotations editor

**Agreed specification, not implemented**, from
[Specify the annotations drawer](https://github.com/jackgeek/climon2/issues/613),
amended by the
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574),
which moved the editing from a drawer at the bottom of the host into the
status drawer, by the owner's answers of 2026-12-11 on that ticket about
small hosts, chrome off and a host that shrinks while a draft is unsaved, by
the owner's decision of 2026-12-16
([#1203](https://github.com/jackgeek/climon2/issues/1203)) that a colour is
saved the moment it is chosen, with no preview, and by the owner's decision of
2026-12-17 ([#1210](https://github.com/jackgeek/climon2/issues/1210)) that a
session can have any of the 16 ANSI colours, black and bright black included.
It is part of the redesigned monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md).
[Chrome](chrome.md) defines drawers, the status drawer and the status bar,
chrome on and off and the drawer tint; [keys](keys.md) defines commands, modal
elements and what session commands act on; [toasts](toasts.md) and the
[sessions drawer](sessions-drawer.md) say where names and colours show.

## Terms

A session's [annotations](../../../../GLOSSARY.md#annotations) are its
[name](../../../../GLOSSARY.md#annotations),
[colour](../../../../GLOSSARY.md#annotations) and
[note](../../../../GLOSSARY.md#annotations). The session daemon holds them and
sends every change to each connection that selected the `annotations-v1`
family; a client changes them with
[Set annotations](../../protocol/daemon-client/request-set-annotations.md),
which also gives the limits. The **annotations editor** is where the user
edits them: the [status drawer](chrome.md#the-status-drawer), or the status
bar, grown downward to hold them. Each of its three parts is a **field**. The
**draft** of the name or the note is what the user has typed but not yet
saved; the colour has no draft, because it is
[saved as it is chosen](#the-colour-picker).

## Opening

The editor opens on one session, chosen as for every session command: the
highlighted row while the sessions drawer has focus, otherwise the selected
session. With none, its commands are unavailable. On a host under 5 rows
they are unavailable too, with the reason `Host too small`, shown in the
[command palette](keys.md#command-palette) as any unavailable command is.

| Command | Default keys | Opens on |
|---|---|---|
| Edit annotations | prefix `D`, or a click on the status drawer's label | The name |
| Rename session | prefix `R` | The name |
| Colour session | prefix `C` | The colour |
| Edit session note | prefix `N` | The note |

The status drawer, or the status bar, slides down over the session to make
room for the fields, fading the cells it covers; with animations off it
appears at once. The session keeps its size: the editor covers it and never
shrinks it. The editor is modal, and the session is not
[viewed](../../../../GLOSSARY.md#status-and-attention) while it is open. While
[every drawer is hidden](chrome.md#hiding-every-drawer), opening the editor
brings the drawers back first, as any command that opens a drawer does.

## Layout

Full width, at the top of the host. The status drawer's own row stays at the
top, and the fields appear beneath it; an open sessions drawer starts below
the editor.

**With chrome on**, the fields sit inside the status drawer's rounded border,
which grows downward around them. The border is in the session's stored
colour, or bright black without one, and its title becomes
` annotations: <label> `, the label being that session's `name • title`. The
border shows only that title: the
[command-palette hint](chrome.md#the-status-drawer) leaves it while the editor
is open, and returns when the editor closes.

```text
╭─ annotations: api • vim notes.txt ─────────────────────────────────────╮
│ Running              Controlling       Direct                          │
│ Name   api                                                             │
│ Colour  ∅  ▌  ▌  ▌  ▌  ▌  ▌ [▌] ▌  cyan                                │
│            ▌  ▌  ▌  ▌  ▌  ▌  ▌  ▌                                      │
│ ─────────────────────────────────────────────────────────────────────  │
│ Deploys from main.                                                     │
│ Ask Sam before killing it.                                             │
│                                                                        │
│ Changed on another monitor                                             │
╰────────────────────────────────────────────────────────────────────────╯
```

1. The status drawer's inside row, as [chrome](chrome.md#the-status-drawer)
   describes it.
2. `Name`, then the name field, one line.
3. `Colour`, then the colour picker, two lines.
4. A `─` separator in bright black.
5. The note, 3 lines, or fewer when the cap below leaves less room, but never
   fewer than one. The editor grows with the note up to half the host's
   height; beyond that the note scrolls inside it.
6. The message line, only while there is a message.

Where rows run short the separator, and then the note line, can give way, as
[where rows run short](#where-rows-run-short) says.

The labels are in the default foreground, in a 7-cell column.

The half-height cap limits only the note. The status row, `Name` and both
lines of `Colour` always show, and so does the separator wherever the host has
a row for it, even where they alone take more than half the host; the note
grows into the space left, up to half the host's height, then scrolls.

**With chrome off**, the status bar stays as it is, but for its
command-palette hint, and the fields sit below it on the drawer
[tint](chrome.md#chrome-on-and-off), with no frame. Where the tint cannot be
made, a `─` edge in bright black runs along the bottom of the fields, unless
the fields already reach the cap, or the limit of a small host below. The
status bar hides its command-palette hint while the editor is open, as the
border does with chrome on, because the palette cannot open from inside the
modal editor; the hint returns when the editor closes.

**On a small host**, under 8 rows, where the status bar shows even with
chrome on, the editor opens below the bar as it does with chrome off. The note
shrinks to one line that scrolls inside it. The editor leaves one row of the
session showing where it can, but the fields come first: it covers the whole
host at 5 and 6 rows, and at 7 rows while there is a message.

### Where rows run short

The status row, `Name` and both lines of the colour picker always show. When
the rest does not fit, the separator goes first. If there is still no row for
a message, the message takes the note line's place. What gave way to a message
comes back at the next keypress, which clears the message.

| Host | Without a message | With a message |
|---|---|---|
| 5 rows | No separator; the note line shows. The whole host is covered. | No separator, and the message replaces the note line. The whole host is covered. |
| 6 rows | Everything shows. The whole host is covered. | No separator; the note line and the message show. The whole host is covered. |
| 7 rows | Everything shows. One row of the session is left. | Everything shows. The whole host is covered. |
| 8 rows, chrome on | Everything shows inside the border. The whole host is covered. | No separator; the note line and the message show. The whole host is covered. |
| 9 rows, chrome on | Everything shows inside the border. One row of the session is left. | Everything shows. The whole host is covered. |

With chrome off there is no border to fit, so everything shows on every host
of 7 rows or more. On taller hosts than these nothing gives way.

Under 5 rows the editor does not open: its commands are unavailable, as
[opening](#opening) says. When the host shrinks under 5 rows while the editor
is open, the editor closes as Escape closes it, saving the focused name or
note, and a `Host too small`
[notice toast](toasts.md#toasts-not-about-a-session) says why.

**A failed save's draft is never lost to a shrinking host.** When the host
shrinks under 5 rows while the editor holds a draft whose save failed, the
state in which the first Escape only warns (see
[a failed save](#saving)), the editor does not close: it stays
open, modal, with the draft, the focus and the message. On a 4-row host it
shows the status bar, then only the field being edited (both lines of it for
the colour picker), then the message line
(`Not saved. Esc again discards it`), which is enough to save again or
discard. The `Host too small`
toast is held back while that draft is pending. Under 4 rows the
[too-small screen](chrome.md#status-drawer-or-status-bar) covers everything, the editor included, as
usual; when the host grows back, the editor shows again with the draft. Only
the user's own choice discards the text: the second Escape closes the editor
and discards the draft, as always, with no `Host too small` toast. If the
draft stops pending while the host is still under 5 rows, because a later
save succeeds, the editor then closes with the toast as above. Without a
failed save's draft, a shrinking host closes the editor as above.

## The colour picker

The picker shows 17 choices as swatches, in two rows:

- the first row is none (`∅`), then black, red, green, yellow, blue, magenta,
  cyan and white;
- the second row is the bright form of each of the eight colours, each under
  its ordinary one. The place under none is empty.

The current choice is bracketed, whichever row it is in, and its name follows
the first row's swatches.

Left and Right move along the row and wrap within it: Right from white goes to
none, and Right from bright white goes to bright black. Up and Down move
between a colour and its bright form; with two rows, either key changes row.
On none, Up and Down do nothing, because none has no bright form. A click on a
swatch chooses it.

**Each choice is saved at once.** The bracket moves as the key is pressed or
the swatch clicked, and the colour is sent then. A choice equal to the stored
colour sends nothing. There is no preview: the editor's border shows the
stored colour, so it changes when the session daemon reports the change.

**One colour is sent at a time.** While a colour the monitor sent is
unanswered, it sends no other; a newer choice waits, replacing any already
waiting. When the answer comes, the waiting choice is sent, unless it is the
stored colour by then. Holding an arrow key therefore never floods the daemon.
Escape closes the editor once the waiting choice is saved too. `exit`, the
attention jump and a host that shrinks under 5 rows close it at once, so they
send a waiting choice first.

## A black or bright black session

A session's colour paints both text and lines. For a black session, the text
is bright black, so that it can be read, and the lines and marks are black:

- **Text:** the session's name and title wherever they show in its colour, and
  a title set into a border in that colour: ` sessions `, the status drawer's
  label and ` annotations: <label> `.
- **Lines and marks:** every border and edge that takes the session's colour,
  and the `▌` that marks the selected session.

The titles ` commands ` and ` links ` are in the default foreground for every
session, so a black one does not change them.

A bright black session uses bright black for everything. Its borders are then
the same as those of a session with no colour, which are bright black too.

[The contrast check](chrome.md#colour) applies to the text of both, as it does
to the bright black status labels: on a host that draws bright black with low
contrast, that text is in the default foreground. Their lines and marks do not
change.

## Keys

| Field | Key | Does |
|---|---|---|
| Name | Typing, Backspace, Delete, Left, Right, Home, End | Edit the name |
| | Enter | Saves it and moves to the colour |
| Colour | Left, Right | Choose the previous or next colour in the row, and save it |
| | Up, Down | Choose the colour's bright form, or the ordinary colour of a bright one, and save it |
| | Enter | Moves to the note |
| Note | Typing, Backspace, Delete, Left, Right | Edit the note |
| | Enter | Starts a new line |
| | Up, Down, Home, End | Move by line, or to the line's start or end |
| | PageUp, PageDown | Scroll the note |
| Any | Tab, Shift+Tab | Save the name or note being left and move to the next or previous field |
| | `Ctrl+R` (Revert field) | Restores the field's value from when it was focused; a restored colour is saved at once |
| | Escape | Saves the focused name or note and closes the editor |

A click on a field focuses it, saving the name or note being left. A click
outside the editor does nothing. Of the other commands, only `exit` and the
attention jump act while it is open: both save the focused name or note first,
then close the editor.

## Saving

The name and the note are saved when focus leaves them and when the editor
closes; the colour is saved [as it is chosen](#the-colour-picker), so leaving
it sends nothing. Saving sends only that field. A field left unchanged sends
nothing. Text is saved exactly as typed, with no trimming; a cleared field is
saved as unset.

**Limits.** A key that would take the name past 64 characters or the note past
4,096 bytes is ignored, and the message line says
`Names are at most 64 characters` or `Notes are at most 4096 bytes`. A paste
that would not fit is refused whole, with the same message. In a pasted name,
line breaks and tabs become spaces and other control characters are dropped.
In a pasted note, CR LF and CR become LF, tabs stay, and other control
characters are dropped. A tab cannot be typed into the note, because Tab moves
between fields.

**A failed save** of the name or note keeps the draft and the focus on that
field, and the message line shows the error, naming the field, never its
value. Escape then shows `Not saved. Esc again discards it`; a second Escape
closes the editor and discards the draft. A host that shrinks under 5 rows never closes the editor
while such a draft is pending, as [a small host](#layout) says.

A failed save of the colour puts the picker back on the stored colour, drops a
choice still waiting, and shows the error the same way. The focus stays where
it is, and there is nothing to discard: one Escape closes the editor, without
the warning.

A save whose connection is lost before its answer has failed, unless the
session daemon had already reported the new value.

**A change from elsewhere.** When the focused name or note changes on another
monitor, its draft stays and the message line says
`Changed on another monitor`; saving overwrites the other change, and Revert
field restores the new value. Fields not being edited update in place, and so
does the colour even while the picker has the focus, with no message: Revert
field still restores the colour from when the picker got the focus.

## Read-only

The editor opens read-only when the session's daemon lacks `annotations-v1`,
the session has ended or it is not connected. Tab still moves between fields,
but nothing can be edited, and the message line says why:

- `This session's daemon cannot store a name, colour or note.`
- `The session has ended`
- `Not connected`

The values shown are the last the monitor received. When the connection is
lost while a field is being edited, the draft stays visible but cannot be
saved, and the message says `Not connected: changes not saved`; closing
discards it.

## Closing

Escape, `exit` and the attention jump close the editor, and so does the host
shrinking under 5 rows, unless a failed save's draft is pending, as
[a small host](#layout) says: the status drawer, or
the status bar, slides back up to its usual size, uncovering the session, and
the command-palette hint returns to the drawer's border or the status bar. Any
acknowledgement the session was waiting for happens once it is ready and
unobstructed, as when the large sessions drawer closes.

## Acceptance

ANN-01 to ANN-10 in the
[acceptance matrix](acceptance.md#annotations-editor-redesigned-interface).
