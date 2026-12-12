# Drawers

How the TUI lays out its chrome around a session. Decided with the owner on
2026-11-29, and amended by the [owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)
(2026-12-11), which replaced the bottom drawer with the annotations editor.

## Drawers and chrome

A **drawer** is a panel that slides in from an edge of the host terminal: top,
left or right. **Chrome** is everything the TUI draws that is not the
session.

Two drawers have contents:

- the **status drawer**, at the top, holds the status;
- the **sessions drawer**, on the left, lists every session. It
  replaces today's session menu (the selector).

The right drawer is a reserved name with no contents; there is no right
drawer yet. There is no bottom drawer.

The session's [name, colour and note](annotations.md) are edited in the
**annotations editor**, which is not a drawer of its own: the status drawer,
or the status bar, grows downward over the session to hold the fields. See
[the annotations editor](#the-annotations-editor) below.

The sides stay clear so the user can copy text from the session with the host
terminal's own selection: nothing is drawn on the left or right unless the user
opens a side drawer, and a side drawer never opens by itself, not even for
attention. The sessions drawer never covers the status drawer or the
annotations editor: while the editor is open, an open sessions drawer starts
below it.

## The status drawer and the status bar

Published in full, state by state, in the
[chrome specification](../for-humans/behaviour/monitor/chrome.md).

**Chrome on** draws every drawer with a rounded border in the selected
session's colour (bright black without one) and its title in the top border.
**Chrome off** draws no drawer borders; every drawer, the status bar included,
sits on a background **tint** instead: the terminal's background blended 8%
toward its foreground, `tui.theme.drawer.background` (`"auto"` by default; see
[colours](colours.md#the-drawer-tint)). Where the tint cannot be made, side
drawers draw a bright black `│` edge against the session and the status bar is
reversed. Toasts keep their borders.

The command "Toggle chrome" (palette only, no default key) switches between
them and saves the choice in `<climon2 home>/monitor-preferences.toml`. A home
with nothing saved starts with chrome on. There is no setting; the earlier
`tui.show_chrome` is dropped.

**Chrome on.** A btop-style box three rows tall:

```text
╭─ vim notes.txt ────────────────────────────────────── Ctrl+P: commands ─╮
│ Running   Controlling   Direct   <error, if any>                         │
╰──────────────────────────────────────────────────────────────────────────╯
```

The session's label is set into the top border on the left. The only key hint
is how to open the [command palette](keyboard.md), on the right of the top
border, shown only while key hints are on and spelled for the current keyboard
mode, and dropped while the annotations editor is open. It is the TUI's only key hint anywhere: see
[keyboard](keyboard.md#key-hints). The row inside holds the status (coloured as in [colours](colours.md)),
the control state, the keyboard mode, and the error slot. The session gets the
host's rows below the drawer.

**Chrome off.** A single status row on the tint, with the same slots.

The items, their order and widths can be set with `tui.status_bar.items`,
one list for the drawer's inside row and the bar
([#840](https://github.com/jackgeek/climon2/issues/840)); with no setting the
layout is as above. The
[chrome specification](../for-humans/behaviour/monitor/chrome.md#choosing-the-items)
has the rule.

At start-up the status drawer slides down. At exit nothing animates: the exit
screen appears at once. A host under 8 rows cannot fit the three-row drawer and
a usable session, so the TUI shows the one-row status bar instead, without
sliding, until the host is large enough again.

### The annotations editor

Edit annotations (prefix `D`, or a click on the label), Rename (`R`), Colour
(`C`) and Note (`N`) grow the status drawer downward inside its own border.
The status row stays at the top, with the Name, Colour, separator, note and
message rows beneath it, and the title becomes ` annotations: <label> `. The
expanded part slides down over the session without resizing it; it is modal,
and the session is not viewed while it is open. Escape, `exit` or the
attention jump collapse it back to the status drawer. The note grows it up to
half the host's height, then scrolls; that cap limits only the note, so the
status row, Name, Colour and separator always show. While it is open the
border shows only the ` annotations: <label> ` title, without the
command-palette hint, which returns when it closes.

With chrome off the status bar expands the same way: the fields sit on the
tint below the bar, with a bright black `─` edge along their bottom where the
tint cannot be made. On a host under 8 rows, where the status bar shows even
with chrome on, the editor opens below the bar as with chrome off, takes up
to the host's height minus one row, and the note shrinks to one line that
scrolls. With chrome off, and on those small hosts, the status bar hides its
command-palette hint while the editor is open, as the border does. On a
5-row host there is no row for the message line, so a message replaces the
note line until the next keypress. Under 5 rows Edit annotations, Rename,
Colour and Note are unavailable, and the palette gives the reason
`Host too small`; a host that shrinks under 5 rows while the editor is open
closes it as Escape does, saving the focused field, with a `Host too small`
notice toast, unless it holds a draft whose save failed, which keeps it open
with the draft and holds the toast back. The
[annotations specification](../for-humans/behaviour/monitor/annotations.md)
has the full rules.

## The sessions drawer

### States

It has three states: **hidden** (the default), **small** and **large**. Any
state can move to any other, hidden to large included; which moves have keys is
decided in [keyboard](keyboard.md). Opening goes to the state last used, or
small on first use.

The state, `hidden` or `small`, is saved in `monitor-preferences.toml` each
time it changes; a large drawer saves the state it came from. The monitor
starts in the saved state: a saved small drawer starts with the session at its
narrowed width and slides in with the status drawer, focus in the session. The
full rules are in the
[sessions drawer specification](../for-humans/behaviour/monitor/sessions-drawer.md).

| State | Effect on the session | Modal | Search |
|---|---|---|---|
| Hidden | None | | |
| Small | **Shrinks** it: the session is narrowed and its text reflows | No | No |
| Large | **Covers** it: the session keeps the width it had | Yes | Yes |

The large drawer never resizes the session. Opened from small it keeps the
small state's reflow, so moving between small and large leaves the session as
it was; opened from hidden it covers the full-width session without narrowing
it, since a modal drawer hides the session anyway. Choosing a session in the
large drawer returns the drawer to the state it came from, small or hidden,
again without resizing the session.

The drawer runs from just below the status drawer (or the status bar) to the
bottom of the host, or from just below the annotations editor while it is
open. With chrome on it is framed btop style: a rounded border
(`╭─╮│╰╯`) in the selected session's [colour](annotations.md#colour), or
bright black when it has none, the title ` sessions ` set into the top border,
and its right border the edge against the session. With chrome off it has no
border and sits on the tint.

### Small layout

Each session takes three lines:

```text
│ Running   laptop│
│vim notes        │
│─────────────────│
│Failed (exit 2)  │
│make test        │
│─────────────────│
```

1. The status line: the status label on the left and, for a remote session,
   the machine name aligned right with one space after it, and at least one
   space between. An
   inverted label takes its own width plus one space on each side, not the
   whole line. The machine name is cut first, then the label, with `…`, so
   `Awaiting resources` becomes, for example, `Awaiting…`.
2. The start of the title, cut to fit and ending in `…` when cut.
3. A `─` separator in bright black.

A local session shows no machine name (owner decisions on the look prototype,
#615).
Rows keep today's order. The list scrolls to keep the highlighted session in
view.

### Large layout

One line per session, as today's selector: the status column, the machine
column (with monitor links), then the label. The search field is the first line
inside the drawer. The monitor-links status strip is at the bottom. There is no
key-hint footer. Everything else today's selector shows, and every action it
offers, stays.

The drawer is split down the middle by a `│` in bright black. The left half
holds the list. The right half shows the highlighted row's annotations,
read-only: its name in its colour and bold, or `Unnamed` in italic, then its
note wrapped to the pane's width and cut with `…` on the last line that fits,
or `No note` in italic; for a daemon without `annotations-v1`, `This session's
daemon cannot store a name, colour or note.` Moving the highlight changes it.
The search line and the links strip span both halves. With under 60 cells
inside the drawer there is no right half, and the list takes the whole width. (Owner decision on the look prototype, #615.)

### Highlighted row and selected session

- The **highlighted row** is where the cursor is while browsing; Enter, Delete
  and the arrow keys act on it, and it may differ from the selected session.
  All of its lines (small) or
  the whole row (large) are drawn in reverse video across the drawer's width;
  the status label keeps its own style (owner decision on the look prototype,
  #615).
- The **selected session** is the one on screen. A `▌` bar marks it in the
  drawer's first inner column on each of its lines, and its title is bold. The
  bar takes the session's [colour](annotations.md#colour), or magenta when
  it has none.

A named session has an extra line, between the status line and the title, in
the small layout and shows
`name • title` in the large one; see [annotations](annotations.md#name).

Both are themed, as `tui.theme.drawer.highlight` and `tui.theme.drawer.selected`
([colours](colours.md#other-elements)).

### Focus and viewing

- **Small drawer open, focus in the session:** the session has the keyboard
  and counts as [viewed](../../GLOSSARY.md#status-and-attention), because the
  drawer shrinks it rather than covering it.
- **Focus in the small drawer:** the session gets a focus-out and is not
  viewed, as when today's menu is open. Returning focus restores both.
- **Large drawer:** modal, so the session is never viewed while it is open.

### Clicking a session

Clicking any line of a session in the drawer, small or large, switches to that
session, as Enter on it does. Focus goes to the session; a small drawer stays
open, and a large one returns to the state it came from.

### Scrolling

With focus in the drawer, the arrow keys move the highlight and the list
scrolls to follow it; PageUp and PageDown move a page. The mouse wheel over the
drawer scrolls the list without moving the highlight, whether or not the drawer
has focus.

### Changing the small width

With focus in the drawer, `+` and `-` widen or narrow it by one cell. Dragging
its right border also changes it: the drawer follows the mouse, and the session
is resized once, when the drag ends. The width stays within the
[limits](#widths).

The chosen width is saved in `<climon2 home>/monitor-preferences.toml` (see
[the files the monitor saves](../for-humans/behaviour/monitor/saved-files.md)),
and survives restarts. The setting
is only the starting width until the user changes it. Only the small width can
be changed this way; the large width comes from the setting.

### Widths

A width is either a number, an exact width in cells, or a string `"N%"`, a
percentage of the host terminal's width rounded down, with N from 1 to 100. The
result is clamped to at least 8 cells and at most the host width minus 10, so a
strip of the session stays visible. If large ends up narrower than small, it
takes small's width.

## Hiding every drawer

One command, in the command palette and with a key binding, hides every
drawer, the status drawer included. The session then gets the whole host, with no
status bar; toasts still appear, and notices the status drawer would have shown
appear as toasts. Running it again, or any command that opens a drawer,
restores each drawer to its previous state. It is unavailable while the large
sessions drawer or the annotations editor is open. The hidden state is saved and survives restarts, with a notice
toast at start-up saying how to bring the drawers back; see the
[chrome specification](../for-humans/behaviour/monitor/chrome.md#hiding-every-drawer).

## Animation

When animations are on (`tui.animations`, see [colours](colours.md#settings)):

- **A drawer that covers**, or the annotations editor as it grows, slides in while the cells it will cover fade to the
  background colour as its edge reaches them. Closing reverses it.
- **A drawer that shrinks** slides in while the session's canvas slides right
  with it, clipped at the right edge. The session is resized once, when the
  slide ends, and its text reflows then. Closing resizes the session to full
  width first, then slides the drawer out while the canvas slides left.
  Resizing on every frame would make the application redraw at the frame rate.
- **Small to large and back:** the drawer's text fades to the background
  colour, the drawer moves, and the new text fades in once it stops.

Without RGB values for the colours involved, fades are not attempted: the
drawer still slides, covered cells are simply covered, and between small and
large the old text is clipped as the drawer moves and the new text appears when
it stops. With animations off every change is immediate.

Timing is by elapsed time at the monitor's frame cap
(`monitor.limits.ui.fps`). Frames that fall behind are skipped. An animation
never blocks input, switching, resize or exit, and input during one acts on its
end state at once: a key pressed while the drawer opens goes to the drawer.

## Settings

```toml
[tui.chrome_dimensions.session_drawer]
small = { width = "20%" }
large = { width = "80%" }

[tui.animation_ms]
drawer_slide = 150
drawer_text_fade_out = 100
drawer_text_fade_in = 100
toast_border = 400
toast_hold = 2000
toast_fade = 300
```

Each `animation_ms` value is 0 to 5000; 0 makes that step immediate. The toast
values replace today's fixed toast timings. `toast_hold` is a pause, not a
movement, but lives here with the others.
