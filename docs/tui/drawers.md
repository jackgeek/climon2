# Drawers

How the TUI lays out its chrome around a session. Decided with the owner on
2026-11-29, amended by the [owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)
(2026-12-11), which replaced the bottom drawer with the annotations editor,
and by [Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
(2026-12-18), which gathered the decisions of the map
[#1284](https://github.com/jackgeek/climon2/issues/1284): the band, the
session frame, three-line rows framed like a tab, the collapsed drawer, the
sessions list's four columns, the annotations editor under the session, and
rules for small hosts.

## Drawers and chrome

A **drawer** is a panel that slides in from an edge of the host terminal: top,
left or right. **Chrome** is everything the TUI draws that is not the
session.

Two drawers have contents:

- the **status drawer**, at the top, holds the status. It is now the header
  on the band (see [below](#the-status-drawer-and-the-status-bar));
- the **sessions drawer**, on the left, lists every session. It
  replaces today's session menu (the selector).

The right drawer is a reserved name with no contents; there is no right
drawer yet. There is no bottom drawer.

The session's [name, colour and note](annotations.md) are edited in the
**annotations editor**, which is neither a drawer nor a dialog: it sits under
the session, beside the sessions drawer, and resizes the session. See
[the annotations editor](#the-annotations-editor) below.

The sides stay clear: nothing is drawn on the left or right unless the user
opens a side drawer, and a side drawer never opens by itself, not even for
attention. The sessions drawer never covers the band or the annotations
editor.

## The status drawer and the status bar

Published in full in the
[chrome specification](../for-humans/behaviour/monitor/chrome.md#the-band).

The status drawer is now the **header** on **the band**, the top line. On
the left is the sessions drawer's heading: `c2`, then `⌕` and `≪` (`≫`
while the drawer is collapsed) at the drawer's right edge. Then comes the
header:

```text
 c2                       ⌕ ≪  api • vim notes.txt   Needs attention   Controlling  Direct   …   Ctrl+P: Commands
```

The label is set at the left of the header and carries no machine. The only
key hint is how to open the [command palette](keyboard.md), at the right,
shown only while key hints are on and spelled for the current keyboard mode
(`Ctrl+5 then Ctrl+P: Commands` in Prefixed mode): see
[keyboard](keyboard.md#key-hints). Between them are the status (coloured as
in [colours](colours.md)), the control state, the keyboard mode, the error
slot and the links slot. A rule runs under the band.

**Chrome on.** The session is framed in half blocks (`▄`, `▀`, `█`) in the
selected session's colour, or bright black without one, with one cell of
padding inside: the frame costs four rows and four columns. The selected row
of the sessions drawer joins it like a tab. The focus cue and the read-only
history tab sit in its edges.

**Chrome off.** There is no session frame and no padding. Every drawer, the
status bar included, sits on a background **tint** instead: the terminal's
background blended 8% toward its foreground, `tui.theme.drawer.background`
(`"auto"` by default; see [colours](colours.md#the-drawer-tint)). Where the
tint cannot be made, side drawers draw a bright black `│` edge against the
session and the status bar is reversed. Toasts keep their borders.

The command "Toggle chrome" (palette only, no default key) switches between
them and saves the choice in `<climon2 home>/monitor-preferences.toml`. A home
with nothing saved starts with chrome on. There is no setting; the earlier
`tui.show_chrome` is dropped.

The items, their order and widths can be set with `tui.status_bar.items`
([#840](https://github.com/jackgeek/climon2/issues/840)); with no setting the
layout is as above. The
[chrome specification](../for-humans/behaviour/monitor/chrome.md#choosing-the-items)
has the rule, and says what a narrow or short host drops.

At start-up the band slides down. At exit nothing animates: the exit screen
appears at once.

### The annotations editor

Edit annotations (`Ctrl+E`, or a click on the label), Rename session
(`Ctrl+R`), Colour session (`Ctrl+U`) and Edit session note (prefix `N`) open
the annotations editor under the session's frame, beside the sessions drawer
(small or collapsed), in the session's colour. It is not a dialog: it
**resizes** the session rather than covering it, and so do opening and
closing it and showing and clearing its message row.

Its heading reads `Annotations` and the session's label. Captions sit above
the fields: Name and Colour in a 24-cell column, and the note beside them in
a fixed four-line field that wraps and scrolls. Under 16 rows, or with under
60 cells beside the drawer, it is compact, one row per field; with under 40
cells beside the drawer it takes the host's whole width under the drawer.

It holds the keys only while it has the focus. A click in the session or on
a drawer row saves the focused field and gives the keys back, leaving the
editor open; a click on it, prefix `Tab`, or its command again gives them
back to it. Escape closes it only while it has the keys. Under 5 rows it
cannot open, and a host that shrinks under 5 rows closes it, as before. The
[annotations specification](../for-humans/behaviour/monitor/annotations.md)
has the full rules.

## The sessions drawer

### States

It has four states: **hidden** (the default), **small**, **collapsed** and
**large**. Any state can move to any other, hidden to large included; which
moves have keys is decided in [keyboard](keyboard.md). Opening goes to the
state last used, small or collapsed, or small on first use.

The state, `hidden` or `small`, is saved in `monitor-preferences.toml` each
time it changes, and whether the drawer shows collapsed is saved apart from
it, as `sessions_drawer_collapsed`; a large drawer saves the state it came
from. The monitor starts in the saved state: a saved small or collapsed
drawer starts with the session at its narrowed width and slides in with the
band, focus in the session. The full rules are in the
[sessions drawer specification](../for-humans/behaviour/monitor/sessions-drawer.md).

| State | Effect on the session | Modal | Search |
|---|---|---|---|
| Hidden | None | | |
| Small | **Shrinks** it: the session is narrowed and its text reflows | No | No |
| Collapsed | Shrinks it, less than small does | No | No |
| Large | **Covers** it: the session keeps the width it had | Yes | Yes |

The large drawer never resizes the session. Opened from small or collapsed it
keeps that state's reflow, so moving between it and large leaves the session
as it was; opened from hidden it covers the full-width session without
narrowing it, since a modal drawer hides the session anyway. Choosing a
session in the large drawer returns the drawer to the state it came from,
small, collapsed or hidden, again without resizing the session.

The drawer runs from just below the band to the bottom of the host. With
chrome on it has no border of its own: its heading is on the band, and its
selected row joins the session frame. With chrome off it sits on the tint.

### Small layout

Each session takes three lines, with a bright black `─` rule after it:

```text
▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄
█ api       Needs attention  ██
█▶                          ◀██ $ ls
█ vim notes.txt       laptop ██ src
▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀█ $
 cargo test --work…  Running  █
                              █
──────────────────────────────█
```

1. The name, bold in the session's colour, or the title for an unnamed
   session, bold in the default colour; the status label at the right.
2. Empty, except on the selected row.
3. A named session's title, never coloured, and a remote session's machine
   at the right as plain bright black text.

Text keeps a blank cell from the drawer's edge and from any frame. The
machine is cut first, then the title, each with `…`. Only `Needs attention`
is solid, and nothing else marks it. Rows keep today's order. (The look
prototype of #615 had a status line, a name line and a title line, with a
`▌` marker; [#1285](https://github.com/jackgeek/climon2/issues/1285)
replaced them.)

### The collapsed drawer

`≪` on the band collapses the drawer, and `≫` restores it: both run
**Toggle collapsed sessions drawer** (`sessions.collapse`), which has no
default key ([#1302](https://github.com/jackgeek/climon2/issues/1302)). Each
session shows as a three-cell block in its colour, bright black without one,
holding a status letter in black or white (`N` Needs attention, `R` Running,
`I` Idle, `S` Succeeded, `F` Failed, and so on). `▶ ◀` mark the selected
block. Keys, clicks and the wheel act as in the small drawer; `+` and `-` do
nothing, and `Ctrl+S` widens it again, as it collapses the small drawer when
that has the focus. The full table
of letters, and what the command does from each state, are in the
[sessions drawer specification](../for-humans/behaviour/monitor/sessions-drawer.md#the-collapsed-drawer).

### Large layout

The large drawer is the **sessions list**, drawn as a dialog: centred, never
over the band, in one gray rounded line
([#1286](https://github.com/jackgeek/climon2/issues/1286)). Top to bottom:
the search, the list, the highlighted session's annotations, and the
monitor-links status strip. There is no key-hint footer. Everything else
today's selector shows, and every action it offers, stays.

The list has one line per session in four columns with no headings: name (at
most 24 cells), title (the rest), machine (at most 16 cells, as a chip, only
while a relay is remembered) and status. Gaps are 2 cells on a list at least
80 cells wide, and 1 under that. A narrower list drops the machine column
once the title would get under 10 cells, then merges name and title as
`name • title`.

The annotations pane under the list is read-only: the name in its colour or
`Unnamed` in italic, the colour's name, and the note wrapped and cut with
`…`, or `No note` in italic; for a daemon without `annotations-v1`,
`This session's daemon cannot store a name, colour or note.` It takes 30% of
the panel below the search and its rule, at least 5 rows, and goes first when
the list would get under 6 rows. The earlier split down the middle, with the
annotations in the right half and its 60-cell rule, is gone.

### Highlighted row and selected session

- The **highlighted row** is where the cursor is while browsing; Enter, Delete
  and the arrow keys act on it, and it may differ from the selected session.
  It shows only while the drawer has the keys. Where the host reports its
  colours and takes 24-bit colour, its lines inside the margins are
  brightened (the background moved 22% toward the foreground) and every
  character keeps its colour, the status label included; otherwise they are
  reversed. The rule and the frame are never highlighted.
- The **selected session** is the one on screen. Its row is framed in half
  blocks in the session's [colour](annotations.md#colour), or bright black
  when it has none: `▄` above, `▀` below, `█` at each side and `▶ ◀` inside
  on the middle line. Its title is bold. In the sessions list `▶` marks it.

While the drawer has the keys, `Keys go to the sessions drawer · Esc returns
to the session` shows in the session frame's bottom edge, or reversed on the
session's last line with chrome off.

Both are themed, as `tui.theme.drawer.highlight` and `tui.theme.drawer.selected`
([colours](colours.md#other-elements)).

### Focus and viewing

- **Small or collapsed drawer open, focus in the session:** the session has
  the keyboard and counts as
  [viewed](../../GLOSSARY.md#status-and-attention), because the drawer
  shrinks it rather than covering it.
- **Focus in the small or collapsed drawer:** the session gets a focus-out and
  is not viewed, as when today's menu is open. Returning focus restores both.
- **Large drawer:** modal, so the session is never viewed while it is open.

Prefix `Tab` and prefix `Shift+Tab` move the focus between the session, the
drawer and the annotations editor while it is open; see
[keyboard](keyboard.md).

### Clicking a session

Clicking any line of a session in the drawer, in any form, switches to that
session, as Enter on it does. Focus goes to the session; a small or collapsed
drawer stays open, and a large one returns to the state it came from. A click
outside the sessions list closes it.

A press on the session while the drawer has the focus moves the focus there
and, while the session's program takes no mouse reports, starts a text
selection
([text selection](../for-humans/behaviour/monitor/text-selection.md)).

### Scrolling

With focus in the drawer, the arrow keys move the highlight and the list
scrolls to follow it; PageUp and PageDown move a page. The mouse wheel over
the small or collapsed drawer scrolls the list one session a notch without
moving the highlight or the focus, whether or not the drawer has focus. Over
the sessions list each notch moves the highlight one row, never wrapping and
never switching session
([#1291](https://github.com/jackgeek/climon2/issues/1291)).

While sessions lie out of sight, `▲` or `▼` shows on the drawer's first or
last row (`▼ 5 more` where it fits), bright black, or red and bold when one
of them needs attention.

### Changing the small width

With focus in the small drawer, `+` and `-` widen or narrow it by one cell.
Dragging its right border also changes it: the drawer follows the mouse, and
the session is resized once, when the drag ends. Neither widens it past the
point where the session beside it keeps 60 cells, so neither can make it show
collapsed (owner decision of 2026-12-23 on
[#1481](https://github.com/jackgeek/climon2/issues/1481)). The
[other limits](#widths) apply too.

The chosen width is saved in cells in `<climon2 home>/monitor-preferences.toml` (see
[the files the monitor saves](../for-humans/behaviour/monitor/saved-files.md)),
and survives restarts. The setting
is only the starting width until the user changes it. Only the small width can
be changed this way; the large width comes from the setting.

### Widths

A width is either a number, an exact width in cells, or a string `"N%"`, a
percentage of the host terminal's width rounded down, with N from 1 to 100.
The small drawer's default is `"15%"`, and `small.min_width` (30 cells by
default) floors a percentage width; it never raises a width set in cells, and
a width the user saved may be under it. The
result is clamped to at least 8 cells and at most the host width minus 10, so a
strip of the session stays visible. If large ends up narrower than small, it
takes small's width. The sessions list is capped at 110 cells.

### Small hosts

The host's size picks only how the drawer is shown; the saved state and width
never change ([#1306](https://github.com/jackgeek/climon2/issues/1306)).
While the session would get under 60 cells beside a small drawer, its frame
and padding counted, the drawer shows collapsed, the band reads `c2` instead of `≫`, and `+` and `-` do
nothing; under 15 columns there is no collapsed drawer. Under 14 rows each
row is one line, name or title then status, and the selected row keeps its
tab frame.

## Hiding every drawer

One command, in the command palette and with a key binding, hides every
drawer, the band included. The session then gets the whole host, with no
status bar; toasts still appear, and notices the band would have shown
appear as toasts. Running it again, or any command that gives the small
drawer or the annotations editor the keys, restores each drawer to its previous
state; the sessions list opens over the whole host and leaves them hidden. It is unavailable while the large
sessions drawer or the annotations editor is open. The hidden state is saved and survives restarts, with a notice
toast at start-up saying how to bring the drawers back; see the
[chrome specification](../for-humans/behaviour/monitor/chrome.md#hiding-every-drawer).

## Animation

When animations are on (`tui.animations`, see [colours](colours.md#settings)):

- **A drawer that covers** never moves: it opens at once, as every dialog
  does, and closing fades its text out before the drawer goes. A
  `drawer_text_fade_in` over 0 fades its text in as well.
- **A drawer that shrinks** slides in while the session's canvas slides right
  with it, clipped at the right edge. The session is resized once, when the
  slide ends, and its text reflows then. Closing resizes the session to full
  width first, then slides the drawer out while the canvas slides left.
  Resizing on every frame would make the application redraw at the frame rate.
  Collapsing it narrows it to its blocks and restoring it widens it back in
  the same way, its left edge still.

Without RGB values for the colours involved, fades are not attempted: the
small drawer still slides, and the large one is simply there or gone. With animations off every change is immediate.

Timing is by elapsed time at the monitor's frame cap
(`monitor.limits.ui.fps`). Frames that fall behind are skipped. An animation
never blocks input, switching, resize or exit, and input during one acts on its
end state at once: a key pressed while the drawer opens goes to the drawer.

## Settings

```toml
[tui.chrome_dimensions.session_drawer]
small = { width = "15%", min_width = 30 }
large = { width = "80%" }

[tui.animation_ms]
drawer_slide = 150
drawer_text_fade_out = 100
drawer_text_fade_in = 0
toast_border = 400
toast_hold = 2000
toast_fade = 300
key_dropped = 350
```

Each `animation_ms` value is 0 to 5000; 0 makes that step immediate. The toast
values replace today's fixed toast timings. `toast_hold` is a pause, not a
movement, but lives here with the others. `key_dropped` is the flash of a
dropped key; 0 turns it off, and it still applies when `tui.animations` is
false.
