# Monitor annotations editor

**Agreed specification, implemented** except for [what is not built yet](#not-built-yet), from
[Specify the annotations drawer](https://github.com/jackgeek/climon2/issues/613),
amended by the
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574),
by the owner's answers of 2026-12-11 on that ticket about small hosts, chrome
off and a host that shrinks while a draft is unsaved, by the owner's decision
of 2026-12-16 ([#1203](https://github.com/jackgeek/climon2/issues/1203)) that
a colour is saved the moment it is chosen, by the owner's decision of
2026-12-17 ([#1210](https://github.com/jackgeek/climon2/issues/1210)) that a
session can have any of the 16 ANSI colours, black and bright black included,
and by
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
([#1287](https://github.com/jackgeek/climon2/issues/1287)), which moved the
editor from the status drawer grown downward to a panel under the session
that resizes it, and which holds the keys only while it is focused.
It is part of the monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md).
[Chrome](chrome.md) defines drawers, [the band](chrome.md#the-band),
[the session frame](chrome.md#the-session-frame), chrome on and off and the
drawer tint; [keys](keys.md) defines commands, modal elements,
[areas and Tab](keys.md#areas-and-tab) and what session commands act on;
[toasts](toasts.md) and the [sessions drawer](sessions-drawer.md) say where
names and colours show.

## Not built yet

- **Moving on to the sessions drawer** ([#1500](https://github.com/jackgeek/climon2/issues/1500)). Today `Tab` and
  `Shift+Tab` wrap among the three fields. Prefix `Tab` does nothing while the
  editor holds the keys, and never gives them to it.
- **What [#1496](https://github.com/jackgeek/climon2/issues/1496) changes.** Today there is no Revert cue and no colour
  preview outside the picker. A key past a limit shows
  `Names are at most 64 characters` or `Notes are at most 4096 bytes`. When
  another monitor changes the focused name or note, the draft stays, the
  message row says `Changed on another monitor`, and Revert field restores the
  new value. The wheel does not scroll the note.

## Terms

A session's [annotations](../../../../GLOSSARY.md#annotations) are its
[name](../../../../GLOSSARY.md#annotations),
[colour](../../../../GLOSSARY.md#annotations) and
[note](../../../../GLOSSARY.md#annotations). The session daemon holds them and
sends every change to each connection that selected the `annotations-v1`
family; a client changes them with
[Set annotations](../../protocol/daemon-client/request-set-annotations.md),
which also gives the limits. The **annotations editor** is where the user
edits them: a panel under the session's frame, beside the small sessions
drawer, that takes its rows from the session. Each of its three parts is a
**field**. The **draft** of the name or the note is what the user has typed
but not yet saved; the colour has no draft, because it is
[saved as it is chosen](#the-colour-picker). While the editor is open it is
an [area](../../../../GLOSSARY.md#monitor-interface), a part of the
screen that can hold the keys, and its fields are its stops.

## Opening

The editor opens on one session, chosen as for every session command: the
highlighted row while the sessions drawer has focus, otherwise the selected
session. With none, its commands are unavailable. On a host under 5 rows
they are unavailable too, with the reason `Host too small`, shown in the
[command palette](keys.md#command-palette) as any unavailable command is.

| Command | Default key | Opens on |
|---|---|---|
| Edit annotations | `Ctrl+E`, or a click on the band's label | The name |
| Rename session | `Ctrl+R` | The name |
| Colour session | `Ctrl+U` | The colour |
| Edit session note | prefix `N` | The note |

These are the [default keys](keys.md#default-keys) in Direct mode. In
Prefixed mode each is the prefix, then the same key. Edit session note has no
free Ctrl key, so it is the prefix, then `N`, in both modes. Inside the
editor, `Ctrl+R` is Revert field, as [keys](#keys) says.

The editor opens holding the keys, on the command's field. It **resizes** the
session; it never covers it. Opening and closing the editor, and showing and
clearing its [message row](#layout), each resize the session once. While
[every drawer is hidden](chrome.md#hiding-every-drawer), opening the editor
brings the drawers back first, as any command that opens a drawer does.

While the editor is open, the band hides its command-palette hint, which
returns when the editor closes.

When the editor is already open on that session but does not hold the keys,
one of its commands gives it the keys back, on the command's field, rather
than opening it again.

## Layout

The editor sits under the session's frame and beside the small or
[collapsed](sessions-drawer.md#the-collapsed-drawer) sessions drawer, two
cells in from the drawer's edge, and reaches the host's right edge. It keeps
the session's colour: its heading's label is in that colour, and with chrome
on the session's frame in that colour runs along its top. With no drawer
showing it spans the host's width.

```text
  Annotations  api • vim notes.txt                      Ctrl+R: Revert field
  Name                      Note
  [ api                  ]  [ Deploys from main. Ask Sam before killing     ]
  Colour              cyan  [ it.                                           ]
   ∅ █ █ █ █ █ █[█]█        [                                               ]
     █ █ █ █ █ █ █ █        [                                               ]
  Not saved. Esc again discards it
```

1. **The heading row.** `Annotations` in bold, then the session's label, bold
   in its colour. At the right is the **Revert cue**,
   `Ctrl+R: Revert field`, or `Revert field` with key hints off, naming the
   key Revert field actually has. The cue shows only once the focused field
   differs from its value when it was focused, and never while the editor is
   [read-only](#read-only). A click on the cue reverts the field, as
   `Ctrl+R` does.
2. **Captions.** `Name` and `Note` sit above their fields, and `Colour` above
   the picker. The focused field's caption is bold.
3. **The left column**, 24 cells wide: the bracketed name field; then the
   `Colour` caption, with the colour's name, or `none`, at the column's
   right; then the [colour picker](#the-colour-picker)'s two rows.
4. **The note**, two cells to the right of the column: a bracketed field a
   fixed 4 lines tall, reaching the editor's right edge, that wraps long lines
   to its width. A [scroll bar](chrome.md#scroll-bars) runs down its right
   side. The field never grows: a longer note scrolls inside it.
5. **The message row**, under the fields, present only while there is a
   message.

So the editor is 6 rows tall, plus the message row while there is a message.
No field has a [placeholder](../../../../GLOSSARY.md#attachment-and-control),
an empty field's italic text.

**Compact.** On a host under 16 rows, or with under 60 cells beside the
drawer, the editor uses one row per field:

```text
  Name   [ api                ]  cyan
  Colour ∅ █ █ █ █ █ █[█]█
           █ █ █ █ █ █ █ █
  Note   [ Deploys from main. Ask Sam before killing it.      ]
```

The labels `Name`, `Colour` and `Note` sit inline in a 7-cell column, bold for
the focused field. The colour's name follows the name field where it fits.
The picker keeps its two rows, and the note is one line tall, wrapping and
scrolling as the four-line field does. There is no heading and no Revert cue,
but `Ctrl+R` still works. That is 4 rows, plus the message row.

**Full width.** With under 40 cells beside the drawer, the editor takes the
host's whole width under the drawer, which ends above it. It is then compact
too.

**Chrome on**, with the [session frame](chrome.md#the-session-frame) drawn,
the editor sits under the frame's bottom edge on the terminal's own
background, and the frame sets it apart from the session.

**Chrome off, or under 8 rows**, there is no session frame. The editor sits on
the drawer [tint](chrome.md#chrome-on-and-off), with no frame. Where the tint
cannot be made, a bright black `─` edge runs along its top, on a row of its
own, wherever the host leaves a row for it and at least one row of the
session; otherwise the edge does not show. With chrome on, the editor is drawn
the same way on a host where the session frame would leave the session no
row above the editor.

### Where rows run short

The band and every field always show. The editor leaves the session a row
where it can, but the fields come first, so the editor may take every row
under the band. If there is no row for a message, the message takes the note
line's place. What gave way to a message comes back at the next keypress,
which clears the message.

On a host under 16 rows the editor is compact, so it needs 4 rows, or 5 with a
message, under the band:

| Host | Without a message | With a message |
|---|---|---|
| 5 rows | The band and the editor. No row of the session is left. | The message replaces the note line. No row of the session is left. |
| 6 rows | One row of the session is left; there is no room for the `─` edge. | The band and the editor. No row of the session is left. |
| 7 rows | Two rows of the session are left, or one and the `─` edge. | One row of the session is left; there is no room for the `─` edge. |
| 8 rows or more | Everything shows, with at least one row of the session. | The same. |

With chrome on, the session frame takes 4 rows of its own, so it shows above
the editor only from 10 rows, or 11 with a message; on shorter hosts the
editor is drawn as with chrome off. On taller hosts nothing gives way: from
16 rows the full editor fits with rows of the session to spare.

Under 5 rows the editor does not open: its commands are unavailable, as
[opening](#opening) says. When the host shrinks under 5 rows while the editor
is open, the editor closes as Escape closes it, saving the focused name or
note, and a `Host too small`
[notice toast](toasts.md#toasts-not-about-a-session) says why.

**A failed save's draft is never lost to a shrinking host.** When the host
shrinks under 5 rows while the editor holds a draft whose save failed, the
state in which the first Escape only warns (see
[a failed save](#saving)), the editor does not close: it stays open, holding
the keys, with the draft, the focus and the message. On a 4-row host it shows
the band, then only the field being edited (both rows of it for the colour
picker), then the message row (`Not saved. Esc again discards it`), which is
enough to save again or discard. The `Host too small` toast is held back while
that draft is pending. Under 4 rows the too-small screen, described in
[chrome](chrome.md), covers everything, the editor included, as usual; when
the host grows back, the editor shows again with the draft. Only the user's
own choice discards the text: the second Escape closes the editor and
discards the draft, as always, with no `Host too small` toast. If the draft
stops pending while the host is still under 5 rows, because a later save
succeeds, the editor then closes with the toast as above. Without a failed
save's draft, a shrinking host closes the editor as above.

## The colour picker

The picker shows 17 choices as swatches, in two rows:

- the first row is none (`∅`), then black, red, green, yellow, blue, magenta,
  cyan and white;
- the second row is the bright form of each of the eight colours, each under
  its ordinary one. The place under none is empty.

The current choice is bracketed, whichever row it is in, and its name shows
beside the `Colour` caption.

Left and Right move along the row and wrap within it: Right from white goes to
none, and Right from bright white goes to bright black. Up and Down move
between a colour and its bright form; with two rows, either key changes row.
On none, Up and Down do nothing, because none has no bright form. A click on a
swatch chooses it.

**Each choice is saved at once.** The bracket moves as the key is pressed or
the swatch clicked, and the colour is sent then. A choice equal to the stored
colour sends nothing.

**The preview.** While the picker has the keys, the bracketed colour shows at
once, before the session daemon reports it, on the session's frame, the
selected row's frame and name in the small sessions drawer, the band's label
and the editor's heading. A failed save puts the picker back on the stored
colour, and the preview with it. When the picker loses the keys, they all
show the stored colour.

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

- **Text:** the session's name wherever it shows in its colour, the band's
  label and the editor's heading.
- **Lines and marks:** the session's frame, the selected row's frame, the
  `▶ ◀` and `▶` that mark the selected session, and its block in the collapsed
  drawer.

[Dialogs](chrome.md#dialogs) never take a session's colour, so a black one
does not change them.

A bright black session uses bright black for everything. Its frames are then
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
| | Up, Down, Home, End | Move a row of the wrapped note up or down, or to the row's start or end |
| | PageUp, PageDown | Scroll the note |
| Any | Tab, Shift+Tab | Save the name or note being left and move to the next or previous stop |
| | `Ctrl+R` (Revert field) | Restores the field's value from when it was focused; a restored colour is saved at once |
| | Escape | Saves the focused name or note and closes the editor |

`Ctrl+R` is Revert field in both key modes while the editor holds the keys,
and wins there over Rename session.

**Tab and the drawer.** Plain Tab and Shift+Tab walk the stops inside the
interface, as [areas and Tab](keys.md#areas-and-tab) says: Tab from the note,
and Shift+Tab from the name, go on to the small sessions drawer's list, saving
the field being left. With no small or collapsed drawer showing they wrap to
the other end of the editor. A field that cannot be saved keeps the keys.

**Prefix Tab.** The focus commands, prefix `Tab` and prefix `Shift+Tab`, move
a whole area at a time. Moving to the editor gives it the keys on the field it
last had; moving on from it saves the focused field, and a field that cannot
be saved keeps the keys.

**The mouse.** A click on a field focuses it, saving the name or note being
left. A click anywhere on the editor while it does not hold the keys gives it
the keys back, on the field clicked, or else on the field it last had. The
wheel over the note scrolls it one row a notch, without moving the cursor and
without taking the keys; elsewhere over the editor the wheel does nothing.

## Focus

The editor is modal only while it holds the keys. Then it takes every key,
and of the other commands only `exit`, the attention jump and the focus
commands act: `exit` and the attention jump save the focused name or note
first, then close the editor. The session is not
[viewed](../../../../GLOSSARY.md#status-and-attention) while the editor holds
the keys.

**Giving the keys back.** A click in the session, or on a row of the small
sessions drawer, saves the focused field and gives the keys back; a click on
a row also switches to that session. A field that cannot be saved keeps the
keys and shows its message, and the click does nothing more. Moving to another
area with prefix `Tab` or `Shift+Tab`, or with Tab from the note, does the
same. The editor stays open, with no focused field and no cursor. A click in
the session that gives the keys back does only that: the session's program
does not receive it.

The keys leave once the session daemon has answered the save, so that a save
that fails can keep them. Until then, as after Escape, the editor ignores what
is typed. With nothing to save they leave at once.

**While it does not hold the keys**, the editor is not modal: keys and
commands go where they would without it, Escape included, and the session is
viewed and acknowledged as usual. The editor follows the selected session,
showing the annotations of each session selected.

**Taking the keys again.** A click on the editor, prefix `Tab` to it, or one
of its commands again gives it the keys back.

## Saving

The name and the note are saved when focus leaves them and when the editor
closes; the colour is saved [as it is chosen](#the-colour-picker), so leaving
it sends nothing. Saving sends only that field. A field left unchanged sends
nothing. Text is saved exactly as typed, with no trimming; a cleared field is
saved as unset.

**Limits.** A key that would take the name past 64 characters or the note
past 4,096 bytes is ignored, with no message. A paste is cleaned up first: in
a pasted name, line breaks and tabs become spaces and other control
characters are dropped; in a pasted note, CR LF and CR become LF, tabs stay,
and other control characters are dropped. A paste that would then not fit is
cut to the longest start that fits, on whole UTF-8 characters, and the rest is
dropped, with no message. A tab cannot be typed into the note, because Tab
moves between stops.

**Messages.** Only these show in the message row: the
[read-only](#read-only) reasons, a failed save's error,
`Not saved. Esc again discards it` and `Not connected: changes not saved`.

**A failed save** of the name or note keeps the draft, the focus and the keys
on that field, and the message row shows the error, naming the field, never
its value. Escape then shows `Not saved. Esc again discards it`; a second
Escape closes the editor and discards the draft. A host that shrinks under 5
rows never closes the editor while such a draft is pending, as
[where rows run short](#where-rows-run-short) says.

A failed save of the colour puts the picker back on the stored colour, drops a
choice still waiting, and shows the error the same way. The focus stays where
it is, and there is nothing to discard: one Escape closes the editor, without
the warning.

A save whose connection is lost before its answer has failed, unless the
session daemon had already reported the new value.

**A change from another monitor.** When the focused field changes on another
monitor, the field shows the new value at once and its draft is dropped, with
no message. In the name or note, the cursor keeps its place, or moves to the
end if the new value is shorter. In the picker, the bracket moves to the new
colour and a choice still waiting is dropped. The new value is what Revert
field restores, and leaving the field sends nothing unless the user changes
it again. Fields not being edited update in place.

## Read-only

The editor opens read-only when the session's daemon lacks `annotations-v1`,
the session has ended or it is not connected. Tab still moves between fields,
but nothing can be edited, there is no Revert cue, and the message row says
why:

- `This session's daemon cannot store a name, colour or note.`
- `The session has ended`
- `Not connected`

The values shown are the last the monitor received. When the connection is
lost while a field is being edited, the draft stays visible but cannot be
saved, and the message says `Not connected: changes not saved`; closing
discards it.

## Closing

Escape, while the editor holds the keys, closes it, and so do `exit` and the
attention jump. While the editor does not hold the keys, the attention jump
switches session and the editor follows, and `exit` closes it with the
monitor. A host that shrinks under 5 rows closes it too, unless a failed
save's draft is pending, as
[where rows run short](#where-rows-run-short) says. The session takes back the
editor's rows and is resized once, and the command-palette hint returns to the
band. Any acknowledgement the session was waiting for happens once it is
ready and unobstructed.

## Acceptance

ANN-01 to ANN-10 in the
[acceptance matrix](acceptance.md#annotations-editor-redesigned-interface).
