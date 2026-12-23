# Monitor text selection, copying and Snapshot mode

**Agreed specification, partly implemented** ([what is built](#what-is-built)), from
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455),
which gathers the decisions of
[Chart the TUI improvements drawn from the web view prototype](https://github.com/jackgeek/climon2/issues/1284);
this page states its resolution
[#1298](https://github.com/jackgeek/climon2/issues/1298). It is part of the
redesigned monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). [Chrome](chrome.md) defines the
session frame, the control slot and chrome on and off;
[keys](keys.md) defines commands, the palette and modal elements; the
[sessions drawer](sessions-drawer.md) defines the small drawer and its
highlight. The web view follows the same rules; its pages are amended
separately ([#1300](https://github.com/jackgeek/climon2/issues/1300)).

## Terms

A [text selection](../../../../GLOSSARY.md#restoration-and-presentation) is
text the user marks with the mouse to copy to the
[host](../../../../GLOSSARY.md#sessions)'s clipboard. It is never called a
bare "selection", which means the selected session. A **run** is text from
one cell to another in reading order; a **rectangle** is the same columns
across several rows. A session's program **takes mouse reports** while it has
asked its terminal to report presses and moves (as vim or tmux do with the
mouse on). A **soft wrap** is where a line too long for the screen carries on
to the next row; a **hard break** is where the program ended a line. A
**logical line** is the rows between two hard breaks.
[Snapshot mode](../../../../GLOSSARY.md#restoration-and-presentation) freezes
the monitor's whole screen so that anything on it can be selected and copied.
A **notice** is a short line the monitor shows in the place its other notices
go, outside the toast queue.

## Text selection

### Who owns a press

The monitor selects in the session only while the session's program takes no
mouse reports. While the program takes them, every press goes to the program,
and no modifier changes that. The user has two ways round it: the host's own
bypass gesture, Shift-drag in many terminals, which selects with the host's
native selection and never reaches the monitor; and
[Snapshot mode](#snapshot-mode). A press owns its gesture until its release,
whatever happens on screen meanwhile.

### Gestures

- A plain drag selects a run.
- An Alt-drag selects a rectangle.
- A double-click selects a word: letters, digits and the characters
  `-_./~:@%+=#?&`, so paths and addresses come whole.
- A triple-click selects the logical line, across its soft wraps.
- A drag after a double-click extends the text selection by words, and after
  a triple-click by lines.

### Rows and history

- Soft wraps are joined without a line break, and hard breaks stay. Trailing
  spaces are trimmed only at hard breaks.
- A text selection is tied to the session's lines, not to screen rows, so
  output that scrolls them moves it with them.
- On the normal screen, a drag held past the top or bottom edge of the
  session scrolls history one row at a time, so one text selection can span
  more than a screen. On the alternate screen it stays at the edge.
- Selecting works the same in history and in
  [read-only history](chrome.md#read-only-history).

### What ends a text selection

A text selection lasts until something makes it meaningless:

- a key that reaches the session (the key still goes to it);
- any left click;
- switching session;
- a resize;
- a copy;
- the program rewriting a selected cell;
- the selected lines leaving history.

The wheel, command keys and output that only scrolls keep it.

### Drawing

A text selection takes the
[highlight](sessions-drawer.md)'s fill. Where the host reports its colours
and takes 24-bit colour, that fill is the terminal's background brightened,
and each selected cell keeps its own text colour on it. Elsewhere the
selected cells are reversed. Nothing on screen says that a right-click
copies.

### From the sessions drawer

A press on the session while the small sessions drawer has the keys moves the
keys to the session and starts a text selection, in one gesture. A click
without a drag only moves the keys.

## Copying

- A right-click on a text selection copies it and ends the text selection. A
  right-click with no text selection does nothing.
- **Copy selection** (`selection.copy`), in the Session group, does the same
  from the keyboard or the palette. It has no default key and can be bound.
  It is available only while there is a text selection, or in
  [Snapshot mode](#snapshot-mode).
- Each copy is one [OSC 52 write](../../protocol/monitor-host/README.md) to
  the host. The monitor never reads the host's clipboard.
- After a copy the monitor shows the notice `Sent to your terminal's
  clipboard` for 3 seconds. It is a notice, not a toast.
- The copy is what is shown: a concealed cell becomes a space, and characters
  that draw nothing are left out.
- A copy over 65,536 bytes (64 KiB) copies nothing, and the notice reads
  `Selection too large to copy (over 64 KiB)`.
- Nothing is sent to the session. Control,
  [viewing](../../../../GLOSSARY.md#status-and-attention) and attention do not
  change.
- *Copy session clipboard* (`clipboard.copy`), which copies what a session's
  program asked to put on the clipboard, keeps its name and its key.

## Snapshot mode

**Toggle snapshot mode** (`session.snapshot`), in the Session group, has no
default key and can be bound.

### What it freezes

Turning the mode on freezes the whole screen as it was: the session, the
[drawers](chrome.md), the [band](chrome.md#the-band) at the top, frames and
[toasts](toasts.md).

- The session keeps running and its output is received, but not drawn.
- New toasts wait until the mode ends. The bell still rings, and attention
  can still arrive.
- The cursor is hidden, and the session counts as not viewed.
- The wheel does nothing: there is no history in Snapshot mode.

### The mouse

Every press anywhere on the screen selects, even over a program that takes
mouse reports. A click on a drawer row selects text instead of switching
session.

### Copying in Snapshot mode

- Runs and rectangles span the whole screen.
- Each screen row copies as one line, with its characters as shown and no
  styles, under the same 64 KiB cap.
- A right-click, or Copy selection, with no text selection copies the whole
  screen.
- Copying keeps the mode on.

### The cue

With chrome on, the [control slot](chrome.md) reads `Snapshot`, over `Read-only` and
`History`. With chrome off, turning the mode on shows the notice
`Snapshot: select and right-click to copy, type to return`. A copy always
takes the picture as it was captured, without the cue.

### Commands

The palette opens over the frozen picture. Copy selection keeps the mode on,
and Toggle snapshot mode turns it off. Any other command turns the mode off,
then runs.

### What turns it off

- Toggle snapshot mode.
- A key that would reach the session: the view returns to live and the key
  goes on to the session.
- Switching session.
- A resize.
- The session ending or losing its link.

## What is built

Built so far ([#1505](https://github.com/jackgeek/climon2/issues/1505),
[#1507](https://github.com/jackgeek/climon2/issues/1507)): the
drag and the Alt-drag, [who owns a press](#who-owns-a-press), the
[drawing](#drawing), and the [copy](#copying) by a right-click or by the
Copy selection command, with its notices and its 64 KiB limit. Run from the
palette, the command copies the text selection made before the palette
opened, as the session shows it when the command runs. Until Snapshot mode
is built, the command is available only while there is a text selection. A text selection is its session's alone, on the screen,
normal or alternate, it was made on. The characters that draw nothing are
those Unicode says a display ignores by default
(`Default_Ignorable_Code_Point`); one that fills a cell of its own copies as
a space, as a concealed cell does. A copy with no text in it writes nothing.

Not built yet: the double and triple click, the drag past an edge, read-only
history, the rest of [what ends a text selection](#what-ends-a-text-selection)
beyond a left click and a copy, the press from the sessions drawer and
[Snapshot mode](#snapshot-mode).

## Out of scope

Selecting and copying with the keyboard alone
([#1301](https://github.com/jackgeek/climon2/issues/1301)) is its own effort.

## Acceptance

CLP-04 for text selection and copying, and CLP-05 for Snapshot mode, in the
[acceptance matrix](acceptance.md#monitor-notifications-clipboard-and-configuration).
