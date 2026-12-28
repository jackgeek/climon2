# Monitor text selection, copying and Snapshot mode

**Agreed specification, implemented** ([as built](#as-built)), from
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455),
which gathers the decisions of
[Chart the TUI improvements drawn from the web view prototype](https://github.com/jackgeek/climon2/issues/1284);
this page states its resolution
[#1298](https://github.com/jackgeek/climon2/issues/1298). It is part of the
monitor interface whose design record is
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
- Where no [session frame](chrome.md#the-session-frame) shows, a drag may
  have no row beyond the session to be held on: with chrome off the
  session's last row is the host's last, and with the drawers
  [hidden](chrome.md#hiding-every-drawer) its first row is the host's first
  too. There a drag that reaches the session's first row is at the top edge,
  and one that reaches its last row is at the bottom edge, and each scrolls
  history as a drag held past that edge does. With the session frame showing,
  only a drag past the session's rows scrolls.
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

- While there is a text selection, a right-click anywhere in the session's
  area copies it and ends the text selection; the click need not land on the
  selected text. A right-click with no text selection does nothing.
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

### A right-click that the host also pastes on

Some hosts paste their clipboard on a right-click even while the monitor
takes the mouse: VS Code on Windows does with its default settings. That
paste reaches the monitor after the right button's press and before its
release. So once a right button's press has copied, the monitor drops the
first bracketed paste (text the host marks as pasted) that begins before that
button's release ([#2048](https://github.com/jackgeek/climon2/issues/2048)):

- It is dropped whole, though its end comes after the release, and wherever
  the host's reads split it. No time limit is involved.
- It reaches neither the session nor a dialog, does not end
  [Snapshot mode](#snapshot-mode), and counts as typing for nothing: control,
  viewing and attention do not change.
- The rule holds for a text selection, in a live view or read-only history,
  and for every right-click that copies in Snapshot mode, the copy of the
  whole screen included. A press whose copy is too large to write counts too:
  the user meant to copy.
- A right-click that copies nothing, and the Copy selection command, drop no
  paste.

If the host never reports the release, anything else that shows the click to
be over ends the wait, and a paste after it arrives as usual: any mouse
button's press, motion with no button held, any key, or the host losing the
focus. With none of those either, one paste at most is dropped.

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
`History`. With chrome off the status bar's control slot keeps what it said,
and turning the mode on shows the notice
`Snapshot: select and right-click to copy, type to return` for 3 seconds.

A **marker** says the mode is on wherever the screen does not show the word
`Snapshot` whole in the control slot: ` Snapshot `, bold and in reverse
video, at the right end of the host's first row. So for as long as the mode
is on, the control slot or the marker says so, and never both. There is one
rule, taken from what the frame draws, and it covers every case:

- with chrome off, where the status bar shows;
- while the drawers are [hidden](chrome.md#hiding-every-drawer), with chrome
  on or off;
- while the band is still sliding in;
- on a host too small to show a session;
- where [`tui.status_bar.items`](chrome.md#choosing-the-items) leaves the
  control slot out, or sets it a width under the word's 8 cells, which cuts
  it;
- on a host so [narrow](chrome.md#too-narrow) that the header drops the
  control slot.

The marker shows from the frame that turns the mode on until the mode ends,
on a host of any size. A host narrower than the marker shows as much of it
as fits. The marker is the monitor's own and is drawn over the picture last,
over the command palette too, so nothing a session prints can remove or
cover it.

Where the marker shows on the row of the band or the status bar, the header
is drawn as on a host narrower by the marker's 10 cells, and follows the
usual [rules for a narrow row](chrome.md#too-narrow). So the marker covers no
notice, links slot or palette hint: each stops short of it, or gives way as
on a narrower host.

A copy always takes the picture as it was captured, without the cue and
without the marker: the cells under the marker copy as the text they showed
when the mode was turned on.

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

## As built

Built ([#1505](https://github.com/jackgeek/climon2/issues/1505),
[#1506](https://github.com/jackgeek/climon2/issues/1506),
[#1507](https://github.com/jackgeek/climon2/issues/1507),
[#1508](https://github.com/jackgeek/climon2/issues/1508)): every
[gesture](#gestures), [who owns a press](#who-owns-a-press),
[rows and history](#rows-and-history),
[what ends a text selection](#what-ends-a-text-selection), the
[drawing](#drawing), the press [from the sessions drawer](#from-the-sessions-drawer),
the [copy](#copying) by a right-click or by the Copy selection command,
with its notices and its 64 KiB limit, and [Snapshot mode](#snapshot-mode). Run from the palette, the command
copies the text selection made before the palette opened, as the session
shows it when the command runs; a text selection that ends while the palette
is open leaves the command unavailable there, with `No text selected`. A text selection is its session's alone, on the screen, normal or
alternate, it was made on; while the other screen shows, it waits and is
there again on the way back. The characters that draw nothing are those
Unicode says a display ignores by default (`Default_Ignorable_Code_Point`);
one that fills a cell of its own copies as a space, as a concealed cell does.
A copy with no text in it writes nothing.

Where the specification is silent, the monitor does this:

- **Clicks.** A press counts on from the one before it when it lands on the
  same cell within 500 ms. A fourth is a single click again. A word and a
  logical line carry on across soft wraps; a double-click on a cell that
  shows no word character selects that cell. Alt makes a rectangle only of a
  single press's drag.
- **The drag past an edge.** Past means above the session's first row or
  below its last. The first row of history scrolls at once and one more every
  50 ms while the drag is held there, on the monitor's own clock.
- **The first and last rows as edges**
  ([#2029](https://github.com/jackgeek/climon2/issues/2029)). No session
  frame shows with chrome off, on a host under 8 rows, or while the drawers
  are hidden. There the session's first and last rows are edges at the same
  pace, once the drag has been on a row between them: a press on such a row,
  and a drag along it, scroll nothing, so text on the first row can be
  selected without the history moving. A drag that began on such a row
  scrolls once it has left the row and come back. A session of one or two
  rows has no row between, and there only a drag past its rows scrolls.
- **What a text selection is held to.** The monitor remembers what each
  selected line showed and finds those lines again after output moved them.
  It ends the text selection when it cannot, so a copy always holds text
  that was shown selected. Two results follow. A line that moved whole, as
  when the program clears the screen into history, keeps its text selection.
  And when a selected cell is rewritten while lines further back show the
  very same text, the text selection moves to those lines instead of ending;
  its copy is the same text either way.
- **A paste** that reaches the session ends the text selection, as a key
  does.
- **The paste a host makes of a right-click.** While the monitor waits for
  that [paste](#a-right-click-that-the-host-also-pastes-on), it holds an
  Escape that ends a read until the next byte arrives, since that Escape may
  begin the paste. A command prefix pressed before the click is used up by
  the dropped paste, as by any paste, and the session does not receive it.
  If the session shown changes between the press and the paste, the paste is
  dropped all the same.
- **A session that stops showing its view**, as when another client takes
  control of it, ends the text selection.

In Snapshot mode, where the specification is silent, the monitor does this:

- **The picture** is the frame the monitor draws as the mode turns on: the
  screen as it is then, without the palette the command may have been run
  from and without the session's text selection, which turning the mode on
  ends. The monitor keeps the characters of that frame and nothing else. What
  the session prints afterwards is never drawn on the picture and is never in
  a copy of it.
- **Gestures.** A drag selects a run, and with Alt held at the press a
  rectangle. A double-click and a triple-click select nothing more than a
  press does. A press ends the text selection, and so does its copy: a second
  right-click then copies the whole screen.
- **Rows.** A row's copy ends at its last character that shows: the blank
  cells after it are left out, and blank cells before more text stay. A row
  that shows nothing copies as an empty line. A concealed cell copies as a
  space and a character that draws nothing is left out, as in any copy.
- **Keys.** Any key that runs no command ends the mode, and so does a paste,
  other than [the one a host makes of a right-click that
  copied](#a-right-click-that-the-host-also-pastes-on). Each then goes where it would have gone without the mode: to the session
  when it takes input. A key typed into the open palette is the palette's and
  leaves the mode on. A command that cannot run leaves the mode as it is.
- **The mouse over the open palette** is the palette's, as outside the mode.
- **The session's program** is told its window lost the focus, where it asked
  to be told, as when a dialog covers it, and is told again when the mode
  ends.
- **Another client taking control** of the session, or the session's view
  otherwise changing from live to not live, ends the mode, as the session
  ending does.
- **The notices.** `Sent to your terminal's clipboard` and the other notices
  show in the band over the picture while the mode is on. With the drawers
  hidden there is no band, and the [marker](#the-cue) says the mode is on
  ([#2030](https://github.com/jackgeek/climon2/issues/2030)). Every notice is
  a toast there, so a copy's notice waits with the other toasts until the
  mode ends.
- **The marker's place.** With the drawers hidden every cell of the host is
  the session's, so the marker covers ten cells of the session's first row
  while the mode is on. Their text is in the picture and in a copy of it. A
  text selection drawn over those cells does not show under the marker.
- **A toast showing when the mode starts** stays in the picture as it was
  drawn then, and a click on it does not dismiss it.

## Out of scope

Selecting and copying with the keyboard alone
([#1301](https://github.com/jackgeek/climon2/issues/1301)) is its own effort.

## Acceptance

CLP-04 for text selection and copying, and CLP-05 for Snapshot mode, in the
[acceptance matrix](acceptance.md#monitor-notifications-clipboard-and-configuration).
