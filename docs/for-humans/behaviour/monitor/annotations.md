# Monitor annotations drawer

**Agreed specification, not implemented**, from
[Specify the annotations drawer](https://github.com/jackgeek/climon2/issues/613),
part of the redesigned monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). [Chrome](chrome.md) defines drawers,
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
which also gives the limits. The **annotations drawer** is where the user edits
them. Each of its three parts is a **field**; a field's **draft** is what the
user has typed but not yet saved.

## Opening

The drawer opens on one session, chosen as for every session command: the
highlighted row while the sessions drawer has focus, otherwise the selected
session. With none, its commands are unavailable.

| Command | Default keys | Opens on |
|---|---|---|
| Edit annotations | prefix `D`, or a click on the status drawer's label | The name |
| Rename session | prefix `R` | The name |
| Colour session | prefix `C` | The colour |
| Edit session note | prefix `N` | The note |

It slides up from the bottom and fades the cells it covers; with animations
off it appears at once. It is modal and covers the session, which is not
[viewed](../../../../GLOSSARY.md#status-and-attention) while it is open.

## Layout

Full width at the bottom of the host; an open sessions drawer ends above it.
With chrome on it has a rounded border in the session's colour, or bright
black without one, with ` annotations: <label> ` set into the top border, the
label being that session's `name • title`. With chrome off it has no frame and
sits on the drawer tint.

```text
╭─ annotations: api • vim notes.txt ─────────────────────────────────────╮
│ Name   api                                                             │
│ Colour ▌∅ ▌▌▌▌▌▌ ▌▌▌▌▌▌  cyan                                          │
│ ─────────────────────────────────────────────────────────────────────  │
│ Deploys from main.                                                     │
│ Ask Sam before killing it.                                             │
│                                                                        │
│ Changed on another monitor                                             │
╰────────────────────────────────────────────────────────────────────────╯
```

1. `Name`, then the name field, one line.
2. `Colour`, then the colour picker.
3. A `─` separator in bright black.
4. The note, at least 3 lines. The drawer grows with the note up to half the
   host's height; beyond that the note scrolls inside it.
5. The message line, only while there is a message.

The labels are in the default foreground, in a 7-cell column.

## The colour picker

The picker shows the 15 choices as swatches in order: none (`∅`), red, green,
yellow, blue, magenta, cyan, white, then the bright variant of each. The current
choice is bracketed and its name follows the swatches.

Left and Up go back, Right and Down go forward, wrapping from bright white to
none and back. While the user cycles, the drawer's border previews the colour;
nothing is sent until the field is saved. A click on a swatch chooses it.

## Keys

| Field | Key | Does |
|---|---|---|
| Name | Typing, Backspace, Delete, Left, Right, Home, End | Edit the name |
| | Enter | Saves it and moves to the colour |
| Colour | Left, Up / Right, Down | Cycle the colour |
| | Enter | Saves it and moves to the note |
| Note | Typing, Backspace, Delete, Left, Right | Edit the note |
| | Enter | Starts a new line |
| | Up, Down, Home, End | Move by line, or to the line's start or end |
| | PageUp, PageDown | Scroll the note |
| Any | Tab, Shift+Tab | Save the field being left and move to the next or previous |
| | `Ctrl+R` (Revert field) | Restores the field's value from when it was focused |
| | Escape | Saves the focused field and closes |

A click on a field focuses it, saving the one being left. A click outside the
drawer does nothing. Of the other commands, only `exit` and the attention jump
act while it is open: both save the focused field first, then close the drawer.

## Saving

A field is saved when focus leaves it and when the drawer closes. Saving
sends only that field. A field left unchanged sends nothing. Text is saved
exactly as typed, with no trimming; a cleared field is saved as unset.

**Limits.** A key that would take the name past 64 characters or the note past
4,096 bytes is ignored, and the message line says
`Names are at most 64 characters` or `Notes are at most 4096 bytes`. A paste
that would not fit is refused whole, with the same message. In a pasted name,
line breaks and tabs become spaces and other control characters are dropped.
In a pasted note, CR LF and CR become LF, tabs stay, and other control
characters are dropped. A tab cannot be typed into the note, because Tab moves
between fields.

**A failed save** keeps the draft and the focus on that field, and the message
line shows the error, naming the field, never its value. Escape then shows
`Not saved. Esc again discards it`; a second Escape closes the drawer and
discards the draft.

**A change from elsewhere.** When the focused field changes on another
monitor, its draft stays and the message line says
`Changed on another monitor`; saving overwrites the other change, and Revert
field restores the new value. Fields not being edited update in place.

## Read-only

The drawer opens read-only when the session's daemon lacks `annotations-v1`,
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

Escape, `exit` and the attention jump close the drawer. Any acknowledgement
the session was waiting for happens once it is ready and unobstructed, as when
the large sessions drawer closes.

## Acceptance

ANN-01 to ANN-08 in the
[acceptance matrix](acceptance.md#annotations-drawer-redesigned-interface).
