# Monitor chrome: the status drawer, the status bar and hiding drawers

**Agreed specification, not implemented**, from
[Specify chrome, the status drawer and hiding drawers](https://github.com/jackgeek/climon2/issues/609),
part of the redesigned monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). It replaces today's permanent top row.
The [owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574) amended it: the status
drawer or the status bar grows downward to edit annotations, and there is no
drawer at the bottom. The owner's decision of 2026-12-17 on
[#1211](https://github.com/jackgeek/climon2/issues/1211) reopened
[the links slot](#the-links-slot): it shows where the selected session comes
from, where it showed which relays were linked.

## Terms

The **selected session** is the one session the monitor presents.
**Chrome** is everything the monitor draws that is not the selected session's
own content. A **drawer** is a panel that slides in from an edge of the
[host](../../../../GLOSSARY.md#sessions) and either shrinks the session's
area or covers it. The **status drawer** is the drawer at the top that shows
the selected session's label, status, control and key mode. The
**status bar** is the single row that shows the same when chrome is off or
the status drawer does not fit. **Chrome on** and **chrome off** are the two
ways the monitor draws its drawers, described below. The **key mode** is Direct or Prefixed: whether
a command's Ctrl or Alt keys run it directly or only after the
[client escape prefix](../../../../GLOSSARY.md#attachment-and-control). The
other drawer, the sessions drawer, is specified in its own page. So is the
[annotations editor](annotations.md), which is not a drawer of its own: it is
the status drawer, or the status bar, grown downward over the session to edit
a session's name, colour and note.

## Chrome on and off

**Chrome on** draws each drawer with a rounded border (`╭─╮│╰╯`) in the
selected session's colour, or bright black when it has none, and its title set
into the top border. The status drawer shows as the three-row drawer.

**Chrome off** draws no drawer borders, for the sessions drawer, the
annotations editor and the command palette too, and shows the status bar in
place of the status drawer. Each drawer, the status bar included, is set apart
from the session by its background instead: a **tint** that blends the
terminal's background 8% toward its foreground, from the colours the monitor
[queries at start-up](../../../tui/terminal-queries.md). Toasts keep their
borders either way. The tint is themed as `tui.theme.drawer.background`:
`"auto"`, the default, is the blend, and any other
[colour](../../../tui/colours.md#other-elements) is used as given. When
`"auto"` cannot be made, because the terminal did not report its colours or
colour is off, each side drawer draws a one-cell `│` edge in bright black where
it meets the session, the annotations editor's fields a `─` edge along their
bottom, and the status bar is drawn in reverse video. The tint
is computed once per run: a later change of the terminal's theme leaves it
stale until the monitor restarts.

The command "Toggle chrome", in the command palette and with no default key,
switches between them. The choice is saved in
`<climon2 home>/monitor-preferences.toml`; a home with nothing saved starts
with chrome on. There is no configuration setting for it.

## Colour

The monitor draws in the terminal's own colours, so it follows the user's
theme. Its colours and styles are themed under `tui.theme` in the
[configuration](../../guide/configuration.md#the-terminal-interface-tui):
each element takes its setting, and a missing field its default. Drawer
borders and their titles have no setting: they take the selected session's
colour, or bright black when it has none. The exception is
[a black session](annotations.md#a-black-or-bright-black-session): its borders
are black, but the titles set into them are bright black, so that they can be
read.

- **No dim.** The monitor never draws text dim (SGR 2), which can make it
  unreadable.
- **Bright black is for lines.** Bright black is too dark on many dark themes
  and too pale on many light ones, so it draws only lines: separators, the
  borders of a drawer whose session has no colour, the chrome-off edge, and
  the borders of the overflow and notice toasts. Text the user reads uses the
  default foreground. The two exceptions are the status labels whose
  [state](../session-status.md#how-the-labels-are-drawn) is bright black, and
  the name and titles of a
  [black or bright black session](annotations.md#a-black-or-bright-black-session).
- **The contrast check.** When the terminal reports the colours of bright
  black and the background, and their contrast is below 4.5:1 (the WCAG
  ratio for normal text), the bright black status labels, the text of a black
  or bright black session and the `drawer.separator` lines are drawn in the
  default foreground instead. For the labels and the separators this applies
  only where their colour is left at its default. The first frame
  never waits for the reply, so the screen repaints once when it changes
  them.
- **Monochrome.** With `tui.color` set to `"never"`, or the `NO_COLOR`
  environment variable set and not empty, nothing has a colour. Bold and
  inverted still apply, so live statuses stay inverted.

## What covers what

From the bottom up: the session; the drawers; the full panels, which are the
key bindings screen and the links dialog; the
[command palette](keys.md#command-palette); confirmations, such as Delete's;
toasts. So the palette can
open over the key bindings screen, a confirmation shows over whatever opened
it, the palette included, and toasts show over all of them, kept clear of a
confirmation's buttons as [toasts](toasts.md#keeping-clear) say. The
too-small screen and the exit screen replace everything, toasts included.

A click or wheel event goes to the topmost element under the pointer. While a
modal element is open (one that takes every key and click: the large
sessions drawer, the annotations editor, a full panel, the palette or a
confirmation), a click below it is ignored, except on a toast, which
the click dismisses. A click outside a modal element does not close it.

## Status drawer or status bar

Chrome on shows the status drawer; chrome off shows the status bar. A host
under 8 rows shows the status bar with chrome on too, at once and without
sliding, until it has 8 rows again. A host under 4 rows or 5
columns shows only the too-small screen, and the exit screen replaces
everything during shutdown; neither shows the drawer or the bar. While the
[annotations editor](annotations.md#layout) is open, the drawer or the bar
grows downward over the session to hold it, and hides its command-palette
hint until the editor closes; on a host under 5 rows the editor cannot open,
and one that shrinks under 5 rows closes it, unless it holds a draft whose
save failed, which keeps it open.

### The status drawer

Three rows: a top border, one inside row and a bottom border, drawn as
[chrome on](#chrome-on-and-off) draws every drawer.

```text
╭─ api • vim notes.txt ──────────────────────────────── Ctrl+P: commands ─╮
│ Running              Controlling       Direct     <error, if any>       │
╰─────────────────────────────────────────────────────────────────────────╯
```

**The top border.** The label is set into it on the left: the session's name,
` • ` (U+2022) and its title, in the session's colour. A session with no name
shows only the title; with no title, the command and arguments, as today. A
remote session's label starts with its machine, the name of the relay it is
reached through, and `: `, as its toasts' labels do
(`laptop: web • npm run dev`); a local session's has no machine. The only
other part of the drawer that names the machine is the
[links slot](#the-links-slot). With
no session selected the label is `No session selected`. The command-palette
hint is set into it on the right, naming the shorter key for the key mode
(`Ctrl+P: commands` in Direct mode, `Ctrl+5 then P: commands` in Prefixed
mode, for the actual prefix), while key hints are on. While the
[annotations editor](annotations.md#layout) is open, the border shows only its
` annotations: <label> ` title, without the hint, which returns when the
editor closes. When the border cannot fit both, [too narrow](#too-narrow) says
what goes.

**The inside row**, left to right, with three spaces between slots, unless
the [status bar items](#choosing-the-items) are set:

| Slot | Width | Shows |
|---|---|---|
| Status | 18 cells, or the label's width when wider | The session's status label in its state's colour and style, an inverted label padded as in [colours](../../../tui/colours.md#session-state-colours). Only a Windows status code shown in hexadecimal, such as `Failed (0xC000013A)`, is wider than 18 cells; it shows whole, and the error slot gives up the cell it takes |
| Control | 15 cells | `Controlling`, `Not controlling`, `Acquiring`, `Restoring` or `History`, as today |
| Key mode | 8 cells | `Direct` or `Prefixed`, always |
| Error | The rest | Today's notices and errors, in today's priority (the jump notice, then the session's error, then late discovery), clipped |
| Links | Its content | The [links slot](#the-links-slot), against the right edge, only while a relay is remembered |

### The links slot

While the [climon2 home](../../../../GLOSSARY.md#installation) remembers at
least one [relay](../../../../GLOSSARY.md#monitor-links), a program that
offers another machine's sessions to this monitor over a link, the inside row
ends with the links slot. It shows where the selected session comes from, in
the default foreground:

- one mark for this machine, then one per relay, in the
  [links dialog's](links-dialog.md) order. The mark of the machine the
  selected session comes from is `●`, and every other mark is `○`;
- a space and that machine's name: the relay's, or `local` for a session of
  this machine;
- while the [store notice](links-dialog.md#the-store-notice) holds, a space
  and `changes not followed`.

With no session selected every mark is `○` and no name follows.

```text
│ Running              Controlling       Direct     <error>     ○○●○ laptop │
│ Running              Controlling       Direct     <error>      ●○○○ local │
```

A relay whose link is down, for whatever reason, has its mark in the colour
of the `Link lost`
[status](../session-status.md#how-the-labels-are-drawn), whether the mark is
filled or not. A relay its user disconnected is not down here, nor is one
that shows `Dialling`. Where the [status bar](#the-status-bar) is in reverse
video, the cell of such a mark takes that colour alone, as a status label's
cells do. Without colour (see [Monochrome](#colour)) a down relay's mark
looks like any other. The slot does not name a down relay: its
[toast](toasts.md#link-toasts), the status of its sessions and the links
dialog tell of the loss, with colour or without.

The error slot takes what the links slot leaves. When the row is too narrow,
[too narrow](#too-narrow) says what goes. A click on the slot opens the links
dialog, unless a modal element is open.

### In each monitor state

| State | Label | Status and control | Below the drawer |
|---|---|---|---|
| Starting up | `No session selected` | Blank | `Connecting to N sessions (M ready)`, as today |
| No sessions | `No session selected` | Blank | `No sessions to show.` and any discovery-incomplete lines; no exit hint |
| Rows, none selected | `No session selected` | Blank | `No session selected.` |
| Selected, not connected (Starting, Awaiting resources, Unavailable, Disconnected before history) | The label | The status label; control blank | `No terminal content is available.`, as today |
| The placeholder | The label | Status; `Not controlling` | The placeholder text, without a take-control hint |
| Acquiring, restoring, controlling, scrolled back | The label | Status; control as today | The session |
| A final or disconnected session's retained history | The label | The outcome or label; control blank | The read-only history, as today |

### The status bar

One row on the drawer [tint](#chrome-on-and-off), or in reverse video where
the tint cannot be made: the label in the session's colour on the left,
then the status, control and key-mode slots, the error slot and the links
slot as in the status drawer, and the palette hint on the right. While the
[annotations editor](annotations.md#layout) is open the bar hides the hint,
because the palette cannot open from inside it; the hint returns when the
editor closes.

On a bar in reverse video, the cells of a coloured session's label are not in
reverse video: they take the session's colour alone, as a status label's cells
take its state's style. Without colour (see [Monochrome](#colour)) the label is in
reverse video with the rest of the bar.

### Choosing the items

The setting `tui.status_bar.items` in the
[configuration](../../guide/configuration.md#the-status-bar-items) chooses
what the status drawer's inside row and the status bar show, in what order and
how wide. One list drives both. Its **items** are:

| Item | Shows |
|---|---|
| `status` | The status slot |
| `control` | The control slot |
| `key_mode` | The key-mode slot |
| `error` | The error slot |
| `links` | The [links slot](#the-links-slot) |
| `label` | The label: name and title, with any machine |
| `palette_hint` | The command-palette hint |

**With no setting**, the drawer and the bar are exactly as above: the label
and the hint in the drawer's top border, the inside row's slots at their
widths, and the bar's order of label, slots, links and hint. That layout
counts as two lists for [too narrow](#too-narrow): the top border's `label`,
`palette_hint`, and the inside row's `status`, `control`, `key_mode`,
`error`, `links`; the bar's list is `label`, `status`, `control`, `key_mode`,
`error`, `links`, `palette_hint`.

**With the setting**, the list order is the display order, left to right,
three spaces apart, and an item left out of the list is hidden. In the status
drawer, `label` and `palette_hint` stay set into the top border, on the left
and the right, and the other items fill the inside row in the list's order;
in the status bar every item is in the one row. An empty list hides every
item.

**Widths.** An item's `width` is a number of cells, or a percentage such as
`"20%"` of the row it is in: the inside row, or the whole bar. A set width
reserves exactly that space: shorter content is padded with spaces, longer
content is cut with `…` at a cell-safe width. With no width an item takes its
natural width, the width of what it shows now: so an item without a width
moves the ones after it as its content changes. A percentage rounds down, and
is at least 1 cell.

The setting is read once at start-up, as every `tui` setting is; there is no
command to change it while the monitor runs. An unknown item, an item listed
twice or a bad width stops start-up with an error naming the entry, as every
bad `tui` setting does (SET-01, SET-04). It applies to the TUI only: the planned web
monitor does not read it.

### Too narrow

When a row cannot fit its items, items are dropped from the end of its list
first, one at a time, until the rest fit, with or without the setting. When
it is the [links slot's](#the-links-slot) turn and the setting gives it no
width, what follows its marks goes first, the name and
`changes not followed` together; the marks go only when they do not fit
either. There are no other cut rules. When the first item alone does not fit,
it is cut with `…`. The label is cut from its end: the title first, then the name, and
the machine last. Nothing marquees.

## The session's area

The session's area is the host minus the status drawer's 3 rows, or the status
bar's 1 row, or nothing while drawers are hidden, and minus a small sessions
drawer's width. Drawers that cover the session, the annotations editor, the
command palette and toasts never change it. Only a change of the host's size, of chrome, or of a drawer
that shrinks the session resizes the selected controlled session.

## Hiding every drawer

The command "Hide all drawers" (prefix `H` by default) hides the status drawer
or status bar and a small sessions drawer, and gives the session the whole
host. While the large sessions drawer or the annotations editor is open the
command is unavailable, and the command palette says
why.

Running it again, or any command that opens a drawer, brings every hidden
drawer back as it was.

The hidden state is saved in `<climon2 home>/monitor-preferences.toml` with
each drawer's state from before it, and survives restarts. A monitor that
starts hidden gives the session the whole host from its first frame, without
sliding, and shows one notice toast, `Drawers hidden: <keys> shows them`, with
the command's keys spelled for the actual prefix and key mode, only while key
hints are on. "Toggle chrome" while hidden changes and saves the choice, shows
a notice toast `Chrome on` or `Chrome off`, and leaves the drawers hidden.

While hidden, each notice the error slot would have shown appears as a toast
instead, with a bright black border (`tui.theme.toast.notice`). Other toasts
appear as usual.

## Mouse

A click on the palette hint opens the command palette. A click on the label
opens the annotations editor. A click on the links slot opens the links
dialog. Any other click or wheel event on the status
drawer or status bar does nothing and never reaches the session.

## Animation

`tui.animations` turns animations on (the default) or off. With animations
on, the status drawer slides down at start-up and when the drawers come back
from hidden, and slides up when they are hidden. Switching between drawer and
bar at the 8-row threshold, and exit, never animate.

A drawer that covers the session, and the annotations editor, fade the cells
they cover as they reach them, and closing reverses it. When the terminal did
not report its colours, nothing fades: the cells are simply covered. An animation never blocks input,
switching, resize or exit, and input during one acts on its end state at
once: a key pressed while a drawer opens goes to the drawer. The session is
resized once per change, never once per frame. With animations off every
change is immediate.

## Acceptance

CHR-01 to CHR-12 in the
[acceptance matrix](acceptance.md#chrome-redesigned-interface), STA-09
for the status labels' colours, and LNK-07 and LNK-09 for the links slot and
the machine in the label, and CHR-13 to CHR-16 for the status bar items.
