# Monitor chrome: the band, frames, dialogs and hiding drawers

**Agreed specification, implemented**, from
[Specify chrome, the status drawer and hiding drawers](https://github.com/jackgeek/climon2/issues/609),
part of the monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). It replaced the earlier permanent top row.
The [owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574) amended it: there is no
drawer at the bottom. The owner's decision of 2026-12-17 on
[#1211](https://github.com/jackgeek/climon2/issues/1211) reopened
[the links slot](#the-links-slot): it shows where the selected session comes
from, where it showed which relays were linked.
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455),
which gathers the map
[#1284](https://github.com/jackgeek/climon2/issues/1284), amended it again:
the three-row status drawer became the one-row [band](#the-band), the
session gained a [frame](#the-session-frame), dialogs share
[one look](#dialogs), a remote machine is a [chip](#the-machine-chip), and the
monitor sets [the host's title](#the-hosts-title).

## Terms

The **selected session** is the one session the monitor presents.
**Chrome** is everything the monitor draws that is not the selected session's
own content. A **drawer** is a panel that slides in from an edge of the
[host](../../../../GLOSSARY.md#sessions) and either shrinks the session's
area or covers it. The one drawer is the [sessions drawer](sessions-drawer.md)
on the left. The **band** is the monitor's top row: the sessions drawer's
heading and the **header**, which shows the selected session's label, status,
control and key mode. The **status bar** is the band as chrome off draws it.
**Chrome on** and **chrome off** are the two ways the monitor draws its
chrome, described below. The **session frame** is the line chrome on draws
round the session. A **dialog** is a box drawn over everything else that
takes every key while it is open: the [command palette](keys.md#command-palette),
the sessions list (the large sessions drawer), the
[key bindings screen](keys.md#key-bindings-screen), the
[links dialog](links-dialog.md) and confirmations. The **key mode** is Direct
or Prefixed: whether a command's keys run it directly or only after the
[client escape prefix](../../../../GLOSSARY.md#attachment-and-control). The
[annotations editor](annotations.md), where a session's name, colour and note
are edited, is neither a drawer nor a dialog: it sits under the session frame,
beside the sessions drawer, and resizes the session.

## Chrome on and off

**Chrome on** draws the [session frame](#the-session-frame) round the session
in the selected session's colour, and each [dialog](#dialogs) with one gray
rounded line (`╭─╮│╰╯`), its title set into the top edge. The band is a
plain row above the frame. A host under 8 rows draws neither frame nor
padding, as chrome off does, and shows the [status bar](#the-status-bar).

**Chrome off** draws no session frame and no dialog line: a dialog shows a
bold heading inside its box instead. The band shows as the status bar. Each
drawer, the status bar and every dialog are set apart from the session by
their background instead: a **tint** that blends the terminal's background 8%
toward its foreground, from the colours the monitor
[queries at start-up](../../../tui/terminal-queries.md). Toasts keep their
borders either way. The tint is themed as `tui.theme.drawer.background`:
`"auto"`, the default, is the blend, and any other
[colour](../../../tui/colours.md#other-elements) is used as given. When
`"auto"` cannot be made, because the terminal did not report its colours or
colour is off, the sessions drawer draws a one-cell `│` edge in bright black
where it meets the session, the annotations editor a `─` edge along its top,
and the status bar is drawn in reverse video. The tint is computed once per
run: a later change of the terminal's theme leaves it stale until the monitor
restarts.

The command "Toggle chrome", in the command palette and with no default key,
switches between them. The choice is saved in
`<climon2 home>/monitor-preferences.toml`; a home with nothing saved starts
with chrome on. There is no configuration setting for it.

## Colour

The monitor draws in the terminal's own colours, so it follows the user's
theme. Its colours and styles are themed under `tui.theme` in the
[configuration](../../guide/configuration.md#the-terminal-interface-tui):
each element takes its setting, and a missing field its default. The session
frame, the selected drawer row's frame and the band's label take the selected
session's colour. A session with no colour takes `tui.theme.drawer.selected`,
whose default is `{ color = "bright-black", bold = true }` (it was magenta,
the colour of an earlier marker). Its colour is the frame's alone, and the
selected row's title takes only its `bold` and `italic`: the title is the
session's own text, so no setting reverses or fills it, which would let it
look like a [machine chip](#the-machine-chip). Dialog lines never take a session's colour:
see [Dialogs](#dialogs). The exception is
[a black session](annotations.md#a-black-or-bright-black-session): its frames
are black, but its label and name are bright black, so that they can be read.

- **No dim.** The monitor never draws text dim (SGR 2), which can make it
  unreadable.
- **Bright black is for lines.** Bright black is too dark on many dark themes
  and too pale on many light ones, so it draws only lines: rules, the frames
  of a session with no colour, the chrome-off edge, the dialog line and the
  scroll bar track where their RGB mixes cannot be made, and the borders of
  the overflow and notice toasts. Text the user reads uses the default
  foreground. The exceptions are the status labels whose
  [state](../session-status.md#how-the-labels-are-drawn) is bright black, the
  machine on a [small drawer row](sessions-drawer.md#what-a-row-shows), and
  the name and label of a
  [black or bright black session](annotations.md#a-black-or-bright-black-session).
- **The contrast check.** When the terminal reports the colours of bright
  black and the background, and their contrast is below 4.5:1 (the WCAG
  ratio for normal text), the bright black status labels, the text of a black
  or bright black session and the `drawer.separator` lines are drawn in the
  default foreground instead. For the labels and the separators this applies
  only where their colour is left at its default; `Disconnected`,
  `Pair again` and `No transport` are not bright black by default, so it does
  not cover them. The first frame never waits for the reply, so the screen repaints once
  when it changes them.
- **Monochrome.** With `tui.color` set to `"never"`, or the `NO_COLOR`
  environment variable set and not empty, nothing has a colour and nothing is
  filled, brightened or darkened. Bold and inverted still apply, so of the
  status labels only `Needs attention` stands out, and the
  [machine chip](#the-machine-chip) and the highlight stay reversed.

**Single elements.** `tui.theme.drawer.title` styles the title of the sessions
list, the large sessions drawer; every other dialog's title stays bold in the
default foreground. `drawer.separator` styles the small drawer's `─` rules. The
selected row's frame and the
[out-of-sight cue](sessions-drawer.md#the-out-of-sight-cue) lie over those
rules in their own style. `palette.match`, `palette.keys` and `palette.unavailable` style the
[command palette](keys.md#command-palette), and `palette.match` the
[key bindings screen's](keys.md#key-bindings-screen) search too. On a reversed
highlight an inverted one is drawn the other way about, as the machine chip
is. In [the header](#the-header), `bar.control` styles the control slot, in
the default foreground unless set, `bar.mode` the key mode, cyan by default,
and `bar.error` an error of the session, red by default. On a status bar in
reverse video their cells take that style alone, as a status label's do.

**Fill and brighten.** Every themed element of the
`{ color, bold, inverted, italic }` shape also takes two boolean keys,
`false` unless its default sets them:

- `fill` draws the text in its colour on that colour mixed 30% into the
  terminal's background: a quiet fill, as the default `Running` label has.
  `inverted` wins over `fill`.
- `brighten` draws the cells on the terminal's background moved 22% toward
  its foreground, every character keeping its own colour: the **brightened
  fill**. While it is drawn, `inverted` is ignored; where it cannot be drawn,
  `inverted` is used instead.

Both are drawn only where the host reported its colours and takes 24-bit
colour, and never in monochrome. The **highlight**, the mark on the row the
keys would act on, takes the brightened fill: `tui.theme.drawer.highlight`
and `tui.theme.palette.highlight` default to
`{ brighten = true, inverted = true }` (they were `{ inverted = true }`), so a
host without the fill shows the highlight reversed, as before. Under the
brightened highlight a `Needs attention` label, and a label with `fill`,
brighten with the row. The focused [button](#dialogs) and a
[text selection](text-selection.md#text-selection) take the same fill. A
settings file without the new keys keeps working.

## What covers what

From the bottom up: the session, with the band, the session frame, a small
or collapsed sessions drawer and the
[annotations editor](annotations.md#layout) round it, none of which overlap; the dialogs that are full panels, which are the sessions list,
the key bindings screen and the links dialog; the
[command palette](keys.md#command-palette); confirmations, such as Delete's;
toasts. So the palette can open over the key bindings screen, a confirmation
shows over whatever opened it, the palette included, and toasts show over all
of them, kept clear of a confirmation's buttons as
[toasts](toasts.md#keeping-clear) say. A dialog darkens everything below it,
toasts excepted, as [the backdrop](#the-backdrop) says. The too-small screen
and the exit screen replace everything, toasts included.

A click or wheel event goes to the topmost element under the pointer. While
a dialog is open it is **modal**: it takes every key and click. A click
outside the topmost dialog closes it and does nothing else; for a
confirmation it is Cancel, and a form (a links form, or a key being captured
on the key bindings screen) stays open. A click on a toast dismisses it,
whatever is open. The wheel over the darkened backdrop does nothing. The
annotations editor is modal only while it holds the keys: a click in the
session or on a drawer row then saves the focused field and gives the keys
back, as [annotations](annotations.md) says.

## The band

<a id="status-drawer-or-status-bar"></a><a id="the-status-drawer"></a>
The band is the top row whenever a drawer shows; while every drawer is
[hidden](#hiding-every-drawer) there is none. It puts two things on one line,
with a rule under it:

- **The drawer's heading**, over the small or collapsed sessions drawer and
  as wide as it: `c2` at the left, then `⌕` and `≪` at its right. `⌕` opens
  the sessions list. `≪` runs Toggle collapsed sessions drawer, which folds
  the drawer into the [collapsed drawer](sessions-drawer.md#the-collapsed-drawer);
  there the heading is `≫` alone, which restores it. A drawer shown collapsed
  only because the host is narrow has nothing to restore, and its heading is
  `c2` ([small hosts](sessions-drawer.md#small-hosts)). While the sessions
  drawer is hidden, the header takes the whole row.
- **The header**, beside it.

Under the drawer's heading runs the sessions drawer's bright black `─` rule;
with chrome on, the session frame's top edge runs under the header.

```text
 c2                       ⌕ ≪  api • vim notes.txt   Needs attention   Controlling   Direct        ○○●○ laptop   Ctrl+P: Commands
```

A host under 4 rows or 5 columns shows only the too-small screen, and the
exit screen replaces everything during shutdown; neither shows the band.

### The header

The header holds the label, then the slots below with three spaces between
them, unless the [status bar items](#choosing-the-items) are set, and the
command-palette hint against the right edge.

**The label** is the session's name, ` • ` (U+2022) and its title, in the
session's colour. A session with no name shows only the title; with no title,
the command and arguments, as today. The label carries no machine: the
[links slot](#the-links-slot) says where the selected session comes from.
With no session selected the label is `No session selected`. While the
annotations editor picks a colour, the label
[previews it](#the-session-frame).

| Slot | Width | Shows |
|---|---|---|
| Status | 18 cells, or the label's width when wider | The session's status label in its state's colour and style, padded one space each side as [every label](../session-status.md#how-the-labels-are-drawn) is. Only a Windows status code shown in hexadecimal, such as `Failed (0xC000013A)`, is wider than 18 cells; it shows whole, and the error slot gives up the cell it takes |
| Control | 15 cells | `Controlling`, `Not controlling`, `Acquiring` or `Restoring`, as today; `History` over a live session scrolled back; `Read-only` over [retained history](#read-only-history); `Snapshot` in [Snapshot mode](text-selection.md#snapshot-mode), which wins over both |
| Key mode | 8 cells, or the cue's width | `Direct` or `Prefixed`, always, cyan by default; while the prefix waits, the [pending-prefix cue](#the-pending-prefix-cue) |
| Error | The rest | Today's notices and errors, in today's priority (the jump notice, then the session's error, then late discovery), clipped. Only the session's error takes `bar.error`, red by default; a notice and late discovery keep the row's own style |
| Links | Its content | The [links slot](#the-links-slot), only while a relay is remembered |

**The palette hint**, while key hints are on, names the command palette's
key for the key mode: `Ctrl+P: Commands` in Direct mode,
`Ctrl+5 then Ctrl+P: Commands` in Prefixed mode, spelled for the actual
prefix. While the [annotations editor](annotations.md#layout) is open the
hint is hidden; it returns when the editor closes. The links slot sits just
before the hint, against the right edge with it.

With chrome off, turning Snapshot mode on shows the notice
`Snapshot: select and right-click to copy, type to return` instead of the
`Snapshot` control slot. Wherever the screen does not show `Snapshot` whole
in the control slot, Snapshot mode's [marker](text-selection.md#the-cue)
says the mode is on, at the right end of the host's first row: with chrome
off, where the band does not show, where the
[items set](#choosing-the-items) leave the control slot out or cut its word,
and where a [narrow](#too-narrow) header drops it. The header then keeps
clear of the marker's 10 cells, as on a host narrower by them.

### The links slot

While the [climon2 home](../../../../GLOSSARY.md#installation) remembers at
least one [relay](../../../../GLOSSARY.md#monitor-links), a program that
offers another machine's sessions to this monitor over a link, the header
holds the links slot. It shows where the selected session comes from, in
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
 api • vim notes.txt   Running   Controlling   Direct   <error>    ○○●○ laptop   Ctrl+P: Commands
 logs • tail -f server.log   Idle   Controlling   Direct   <error>  ●○○○ local   Ctrl+P: Commands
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
dialog, unless a dialog is open.

### In each monitor state

| State | Label | Status and control | Under the band |
|---|---|---|---|
| Starting up | `No session selected` | Blank | `Connecting to N sessions (M ready)`, as today |
| No sessions | `No session selected` | Blank | `No sessions to show.` and any discovery-incomplete lines; no exit hint |
| Rows, none selected | `No session selected` | Blank | `No session selected.` |
| Selected, not connected (Starting, Awaiting resources, Unavailable, Disconnected before history) | The label | The status label; control blank | `No terminal content is available.`, as today |
| The take control screen | The label | Status; `Not controlling` | The take control screen's text, without a take-control hint |
| Acquiring, restoring, controlling, scrolled back | The label | Status; control as today, `History` when scrolled back | The session |
| A final, disconnected or link-lost session's retained history | The label | The outcome or label; `Read-only` | The history, with the [read-only history](#read-only-history) tab |
| Snapshot mode | As it was | As it was; `Snapshot`, or the [marker](text-selection.md#the-cue) where the slot does not show the word | The frozen picture |

### The status bar

With chrome off, or on a host under 8 rows, the band is the status bar: the
same row on the drawer [tint](#chrome-on-and-off), or in reverse video where
the tint cannot be made. Under 8 rows it replaces the chrome-on band at once,
without sliding, until the host has 8 rows again.

On a bar in reverse video, the cells of a coloured session's label are not in
reverse video: they take the session's colour alone, as a status label's cells
take its state's style. Without colour (see [Monochrome](#colour)) the label is in
reverse video with the rest of the bar.

### Choosing the items

The setting `tui.status_bar.items` in the
[configuration](../../guide/configuration.md#the-status-bar-items) chooses
what the header shows, in what order and how wide, on the band and the status
bar alike. Its **items** are:

| Item | Shows |
|---|---|
| `status` | The status slot |
| `control` | The control slot |
| `key_mode` | The key-mode slot |
| `error` | The error slot |
| `links` | The [links slot](#the-links-slot) |
| `label` | The label: name and title |
| `palette_hint` | The command-palette hint |

**With no setting**, the header is exactly as above: the label, the slots at
their widths, then the links slot and the hint against the right edge. That
layout counts as the list `label`, `status`, `control`, `key_mode`, `error`,
`links`, `palette_hint`.

**With the setting**, the list order is the display order, left to right,
three spaces apart, and an item left out of the list is hidden. An empty list
hides every item.

**Widths.** An item's `width` is a number of cells, or a percentage such as
`"20%"` of the header. A set width reserves exactly that space: shorter
content is padded with spaces, longer content is cut with `…` at a cell-safe
width. With no width an item takes its natural width, the width of what it
shows now: so an item without a width moves the ones after it as its content
changes. A percentage rounds down, and is at least 1 cell.

The setting is read once at start-up, as every `tui` setting is; there is no
command to change it while the monitor runs. An unknown item, an item listed
twice or a bad width stops start-up with an error naming the entry, as every
bad `tui` setting does (SET-01, SET-04). It applies to the TUI only: the planned web
monitor does not read it.

### Too narrow

**With no setting**, when the header cannot fit its items, the palette hint
goes first, then the error slot, then the links slot, then the key-mode,
control and status slots in turn. Last, the label is cut with `…` from its
end: the title first, then the name.

**With the setting**, items are dropped from the end of the list first, one
at a time, until the rest fit. When the first item alone does not fit, it is
cut with `…`, a label from its end as above.

Either way, when it is the [links slot's](#the-links-slot) turn and the
setting gives it no width, what follows its marks goes first, the name and
`changes not followed` together; the marks go only when they do not fit
either. The [pending-prefix cue](#the-pending-prefix-cue) is never dropped
while it shows. There are no other cut rules, and nothing marquees.

## The session frame

With chrome on, on a host of at least 8 rows, half blocks frame the session in
the selected session's colour, or in `tui.theme.drawer.selected` without one:
`▄` along the top edge, `▀` along the bottom edge and `█` at each side. One
cell of padding sits inside it, so the frame and padding cost the session four
rows and four columns. The selected row of the small sessions drawer is
framed the same way and joins the session frame like a tab, as
[the sessions drawer](sessions-drawer.md#what-a-row-shows) shows. With chrome
off, or under 8 rows, there is no frame and no padding, and the drawer keeps
its tint or its bright black `│` edge.

**The drawer focus cue.** While the sessions drawer has the keys,
`Keys go to the sessions drawer · Esc returns to the session` sits centred in
the frame's bottom edge, so it covers no output, reversed in the colour the
session's name is drawn in, or in the default colours without one. Without
the frame it is drawn reversed in the default colours on the session's last
line. It is cut with `…` where it does not fit. It goes when the keys leave
the drawer, to a dialog or a confirmation too.

**Colour preview.** While a colour is being picked in the
[annotations editor](annotations.md), the session frame, the selected row's
frame and name, and the band's label all show it.

The [read-only history](#read-only-history) tab sits in the frame's top edge.

## The machine chip

A remote session's machine, the name this climon2 home remembers its relay
by, is drawn as a **chip**: reversed in the default colours, padded one space
each side (` laptop `). A chip is at most 16 cells wide, padding included; a
longer name is cut with `…` at a cell-safe width. It appears:

- in the sessions list's machine column;
- in toasts about a session: the chip, a space, then the label, where
  `laptop: ` used to start the label, and where a copy toast names the relay;
- in the Delete confirmation;
- in [link toasts](toasts.md#link-toasts): the relay's chip, then what
  happened, such as ` buildbox ` then `Link lost`.

The small drawer's rows keep the machine as plain bright black text, the
collapsed drawer and the band show no machine, and a local session has no
chip: its cell in the sessions list is blank. The sessions search still
matches a machine's text. The chip's style is `tui.theme.machine`, whose
default is `{ inverted = true }`; a user may set it quieter. In a toast the
chip fades with the toast's text.

Text that comes from a session or a relay, such as a title, a name or a
note, is never drawn reversed in the chrome as a run of its own, so nothing a
session writes can pass for a chip: a title or name that holds a machine's
name and `: ` draws no chip (STA-10). A reversed highlight across a whole row
is not such a run, nor is a [brightened](#colour) one. On the highlighted row
of the sessions list the chip still stands apart from the name and title
beside it: where the row is brightened the chip stays reversed, and where the
row is reversed the chip is drawn the other way about, as the row's status
label is. In the small drawer the machine on a brightened row keeps its
bright black, and on a reversed row it takes the row's own style.

The monitor draws a chip only from the machine it holds for the row or the
relay, never from a label's text. With colour off the chip stays reversed,
because reversing is not a colour, so it is told apart as it is with colour
on. Four limits remain:

- The chip shows a name, not a proof. The name is the one the user accepted
  or typed when pairing, and no two relays of one home share a name, but two
  names may look alike, and two long names cut to 16 cells may read the same.
  The [links dialog](links-dialog.md) shows each relay's whole name and key
  fingerprint.
- A user who sets `tui.theme.machine` to a style with nothing reversed, bold
  or coloured gives up the difference: the chip is then padded plain text.
- A user who sets `tui.theme.bar.error` to an inverted style has an error,
  which may hold a relay's name, drawn reversed in the header's error slot. No
  chip is ever drawn there.
- The session's own screen is the session's to draw. Reversed text there is
  inside the session frame, not in the chrome.

## The pending-prefix cue

From the moment the prefix is pressed until the next key is taken, or until
a second prefix sends one prefix through, the key-mode slot reads
`Direct · prefix…` or `Prefixed · prefix…` in bold, in the key mode's
colour, so the user knows the next key is a command. Where the header is too
narrow the cue is `prefix…` alone. It is never dropped while it shows: the
header drops its other items first. The status bar shows the same cue. With
every drawer hidden there is no header, and so no cue. KEY-15 covers it.

## Read-only history

Over the retained history of a final, disconnected or link-lost session, a
tab is set into the session frame's top edge, two cells in, bold and reversed
in the frame's colour. With chrome off, or under 8 rows, it takes the
history's top row at the left instead. It is cut with `…` at the frame's
width. It reads:

| State | Tab |
|---|---|
| Succeeded | `Succeeded · read-only history` |
| Failed | `Failed (exit 2) · read-only history` |
| Disconnected | `Disconnected · Reconnecting... · read-only history` |
| A relay's link lost | `Link lost · Reconnecting... · read-only history` |
| While dialled | `Dialling · Reconnecting... · read-only history` |
| Recovery stopped | `<label> · Not reconnecting: <why> · read-only history` |
| Proven gone | `Session no longer exists` |

`Failed` shows its label as the status slot does, signal or hexadecimal code
included. `<label>` is the session's status label, and `<why>` is the reason
recovery stopped. The tab replaces the banner that was drawn reversed over the
history's top row with `Reconnecting...`, `Not reconnecting: <reason>` or
`Session no longer exists`, the wording
[ADR 0007](../../../adr/0007-daemon-owned-virtual-terminal.md) records.
`Older history is not shown` is unchanged. The tab has no theme element of
its own.

While the tab shows, the control slot reads `Read-only`. `History` stays for
a live session scrolled back, and `Snapshot` wins over both. A key meant for
the session flashes the tab, which turns plain for a beat, as
[dropped keys](keys.md#dropped-keys) says.

## Dialogs

The dialogs are the command palette, the sessions list, the key bindings
screen, the links dialog and confirmations. They share one look.

- **The line.** With chrome on, one rounded line (`╭─╮│╰╯`) runs round a box
  on the drawer tint, with the dialog's title set into its top edge. Rules
  inside the box join the line (`├─┤`). The line is gray: the default
  foreground moved 35% toward the background where the host reported its
  colours and takes 24-bit colour, and bright black otherwise. It never takes
  the session's colour. With chrome off there is no line, only a bold heading
  inside, on the tint.
- **Placement.** A dialog is centred, and never drawn over the band. It is at
  most 72 cells wide for the palette, 92 for the links dialog, 96 for the key
  bindings screen, which is also at most 80% of the host's height, and 110
  for the sessions list. Below its cap a dialog takes the screen less one
  cell on each side. On a host too small even for that, it fills the area
  under the band. Its lists scroll and its text is cut with `…`. The links
  dialog's table keeps its own narrowing (LNK-07).
- **The palette** has no title: its `[ Type a command ]` field is its first
  row. It is centred on its full height, so the field stays put while the
  list filters.

### The backdrop

Behind a dialog, every cell, at the colours the host would draw it in, moves
50% toward black, or 40% behind a confirmation. A dialog over a dialog darkens
the first one again. Toasts are not darkened. This happens only where the
host reported its colours and takes 24-bit colour; otherwise nothing is
darkened.

### Closing with a click

A click outside a dialog closes it and does nothing else. For a confirmation
it is Cancel. A form, a links form or a key being captured, stays open.

### Placeholders

An empty field in a dialog shows a
[placeholder](../../../../GLOSSARY.md#attachment-and-control): italic text in
the default foreground, inside the brackets after the cursor cell, saying what
the field is for. It shows whether or not key hints are on and goes at the
first character typed. The sessions list's search shows `Search sessions`,
with no `Search ` label before it; the palette `Type a command`; the key
bindings screen `Search commands`; the links forms `8 digits` and
`host:port`. The annotations editor's fields have none.

### Buttons

Buttons take the focus. The links dialog's commands are always-shown buttons
(`[ P Pair ] [ E Edit ] … [ Esc Close ]`, the key letters only while key
hints are on); a form ends with `[ Cancel ] [ Pair ]`, `[ Cancel ] [ Save ]`
or `[ Keep name ]`; a confirmation ends with
`[ Cancel ] [ Terminate and remove ]`, the second in red.

- Tab and Shift+Tab walk the list or the fields, then the buttons.
- Left and Right move between buttons, and Space or Enter presses the
  focused one. A click presses one too.
- Enter in a field still does the form's default, and a relay command's
  letter still works.
- The focused button is bold on the highlight's [brightened fill](#colour),
  or reversed where that cannot be drawn.
- A row of buttons too wide for its dialog drops its key letters first, then
  whole buttons from its end, whose keys still work. The focused button is
  never dropped, so no key presses a button out of sight; moving the focus to
  a dropped button shows it.

## Scroll bars

Every scroll bar, in the annotations editor's note, the sessions list, the
palette, the links table, the key bindings screen and a session scrolled into
its history, draws its thumb with the eighth blocks `▁▂▃▄▅▆▇█`, so each end
of the thumb can stop at an eighth of a cell. The track is quiet: an RGB mix
where the colours are known, bright black otherwise. The thumb is the default
foreground, and at least one cell tall. With nothing to scroll only the track
shows.

- **The track's colour** is the terminal's background moved 30% toward its
  default foreground, where the host reported both and takes 24-bit colour.
  On any other host it is bright black, and with `NO_COLOR` it has no colour,
  so only the thumb shows.
- **The thumb's ends.** An eighth block fills its cell from the bottom. The
  thumb's top end is such a block on the track. Its bottom end is the block
  of the track under it with the two colours swapped (reverse video), which
  every host can draw.
- **Its length and place.** The thumb is as long as the share of the lines in
  view, and as far down the track as the share of the hidden lines above. It
  never leaves the track.
- **Where a bar is.** A dialog's list has its bar in the padding inside the
  dialog's right side, beside the list's rows; a highlight stops before it.
  The note's bar is the annotations editor's last column. A session's bar
  shows only while the session is scrolled into its history: in the padding
  inside the session frame's right side, or with no session frame over the
  last column of the session's area.
- **Nothing draws over a bar.** A bar is one cell wide and replaces whatever
  its cells held, so no text of a session or of another machine shows in
  them. A wide character that would end in a bar's cell is not drawn.

A click or a drag on a bar does nothing of its own.

## The session's area

The session's area is the host minus the band's row, or nothing while every
drawer is hidden; minus, with the session frame, the frame's and padding's
four rows and four columns; minus a small or collapsed sessions drawer's
width; and minus the [annotations editor's](annotations.md#layout) rows
while it is open, since the editor resizes the session and never covers it.
Dialogs and toasts never change it. Only a change of the host's size, of chrome, of a
drawer that shrinks the session, or of the annotations editor opening,
closing or showing or clearing its message row resizes the selected
controlled session.

A resize that narrows the session reflows its text as a terminal does: the
session's rows keep their distance from its last row. So each row a line
gains by wrapping moves the session's first row into its history, even while
the rows below the cursor are free. Nothing is lost: scrolling back shows the
row, and it returns when the session is made as wide again.

## Hiding every drawer

The command "Hide all drawers" (`Ctrl+O` in Direct mode, the prefix then
`Ctrl+O` in Prefixed mode, by default) hides the band, the session frame and
a small or collapsed sessions drawer, and gives the session the whole host. A
drawer that had the keys gives them to the session, which keeps them when the
same command brings the drawers back.
While the sessions list is open, or the annotations editor holds the keys, the
command is unavailable, and the command palette says why. An annotations editor
that is open without the keys stays open, under the session.

Running it again brings every hidden drawer back as it was, and so does any
command that gives the small drawer or the annotations editor the keys.
Opening the sessions list does not: it is a dialog, and the drawers stay hidden
under it and once it closes (owner decision of 2026-12-25 on
[#1455](https://github.com/jackgeek/climon2/issues/1455)).

The hidden state is saved in `<climon2 home>/monitor-preferences.toml` with
each drawer's state from before it, and survives restarts. A monitor that
starts hidden gives the session the whole host from its first frame, without
sliding, and shows one notice toast, `Drawers hidden: <keys> shows them`, with
the command's keys spelled for the actual prefix and key mode, only while key
hints are on. "Toggle chrome" while hidden changes and saves the choice, shows
a notice toast `Chrome on` or `Chrome off`, and leaves the drawers hidden.

While hidden, each notice the error slot would have shown appears as a toast
instead, with a bright black border (`tui.theme.toast.notice`). Other toasts
appear as usual. Snapshot mode, which holds toasts back, shows its
[marker](text-selection.md#the-cue) at the right end of the host's first row
instead.

## The host's title

The monitor sets the host's window title to `🔗 climon2 (n)` while n sessions
need attention, and to `🔗 climon2` while none do. n counts
[host attention](../../../../GLOSSARY.md#status-and-attention) as the
monitor's attention report does: every connected session the monitor shows,
local or remote, whose status is `Needs attention`. The search, chrome, a
text selection, toasts and the bell do not change it. The title is separate
from that [attention report](../../protocol/monitor-host/README.md).

The title is written once after the terminal is set up, then only when n
changes. A session's own title never reaches the host's title. At start the
monitor pushes the host's title on the host's title stack, and at orderly
exit it pops it, as it clears its attention report; a host without a title
stack keeps `🔗 climon2` after exit. There is no setting
for the title, and the bell setting does not affect it. The bytes are in the
[monitor-to-host title](../../protocol/monitor-host/title.md) page.

## Mouse

On the band:

- a click on the palette hint opens the command palette;
- a click on the label opens the annotations editor;
- a click on the links slot opens the links dialog;
- a click on `⌕` opens the sessions list, and on `≪` or `≫` runs Toggle
  collapsed sessions drawer.

Any other click or wheel event on the band or the session frame does nothing
and never reaches the session. A click outside a dialog closes it, as
[Dialogs](#closing-with-a-click) says. The wheel anywhere over the palette,
the sessions list, the key bindings screen or the links dialog moves the
highlight one row a notch, without wrapping and without acting; it does
nothing while a key is being captured, while a links form is open, over a
confirmation, or over the backdrop. A drag in the session selects text, as
[text selection](text-selection.md#text-selection) says, and in
[Snapshot mode](text-selection.md#snapshot-mode) every press anywhere on the
screen selects text.

## Animation

`tui.animations` turns animations on (the default) or off. With animations
on, the band slides down at start-up and when the drawers come back from
hidden, and slides up when they are hidden. Switching between the chrome-on
band and the status bar at the 8-row threshold, and exit, never animate.

The sessions list, which covers the session, does not slide: it opens at once,
and its text fades out before it goes. When the terminal did not report its
colours, nothing fades. An animation never blocks input,
switching, resize or exit, and input during one acts on its end state at
once: a key pressed while a drawer opens goes to the drawer. The session is
resized once per change, never once per frame. The annotations editor neither slides nor fades. With animations off every
change is immediate.

## Acceptance

CHR-01 to CHR-12 in the
[acceptance matrix](acceptance.md#chrome-redesigned-interface); STA-09 for
the status labels' colours and STA-10 for the machine chip; KEY-15 for the
pending-prefix cue; LNK-07 and LNK-09 for the links slot and a remote
session's label; CHR-13 to CHR-16 for the status bar items; CLP-05 for
Snapshot mode's cue; INP-06 for the read-only history tab's flash; and NOT-04
for the host's title.
