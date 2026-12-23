# Monitor toasts: placement, look and bell

**Agreed specification, mostly implemented**, from
[Specify toast placement and colours](https://github.com/jackgeek/climon2/issues/612),
part of the redesigned monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). It replaces the placement, shape and
bell setting of the [selector's toasts](selector.md#toasts-and-bell), and the
four-row toast lane decided on
[#115](https://github.com/jackgeek/climon2/issues/115). [Chrome](chrome.md)
defines the drawers, the band and the dialogs, the
[sessions drawer](sessions-drawer.md) the small, collapsed and large drawers,
[keys](keys.md) the command palette and modal elements, and the
[annotations editor](annotations.md) the panel under the session that edits
a session's name, colour and note.
Today's monitor shows every toast here, the link toasts since
[#863](https://github.com/jackgeek/climon2/issues/863), and does not yet
narrow the viewport for a small sessions drawer.
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
amends the borders, the machine chip, link toasts' colours, and toasts behind
dialogs and in Snapshot mode. Today's monitor draws the machine chip
([#1474](https://github.com/jackgeek/climon2/issues/1474)), the rounded
borders and link toasts' colours
([#1492](https://github.com/jackgeek/climon2/issues/1492)), and holds toasts
in Snapshot mode ([#1508](https://github.com/jackgeek/climon2/issues/1508));
the rest is agreed, not implemented.

## Terms

A **toast** is a small box the monitor shows for a few seconds over everything
else, to report an event. The **viewport** is the part of the
[host](../../../../GLOSSARY.md#sessions) a toast is placed in: the host minus
the [band](chrome.md#the-band) or the status bar (neither while every
drawer is hidden), and minus a small or collapsed sessions drawer's width. Drawers that
cover the session, and the annotations editor, do not change the viewport; a
toast is drawn over them.

## Unchanged

These rules of the selector's toasts apply as written: what raises a toast,
once per unviewed attention episode or final outcome; the queue of three, the
shown one among them, and the overflow toast
`More events occurred. Check sessions list`; dismissal by a click, Enter or
the attention jump on its session, which never acknowledges; and the
animation's order and its never blocking input, switching, resize or exit.
The timings come from the `toast_*` values of `tui.animation_ms`.

## Placement

`tui.toast.position` names one of nine spots in the viewport: `top`, `center`
or `bottom`, then `-left`, `-middle` or `-right`; `bottom-right` by default.
For `middle` and `center` an odd leftover cell goes to the right or the
bottom. `tui.toast.margin` (default 1 row and 2 columns, each 0 to 10) keeps
the toast from the viewport's edges.

A toast is its widest line plus 4 cells wide, at most 40% of the viewport's
width, and 3 rows tall. When the viewport cannot fit it with its margin, the
margin shrinks first; when it still cannot fit, the toast waits in the queue.
The too-small and exit screens show no toast, and the queue waits.

### Keeping clear

There is no toast lane. A toast never covers:

- any part of a confirmation box;
- the command palette's query line;
- the key bindings screen's capture prompt;
- the focused field of the annotations editor.

When its spot would, it moves one row at a time away from its edge: a bottom
spot moves up, a top spot down, and a centre spot tries down first, then up.
With no clear spot it waits in the queue.

### When the layout changes

When a drawer opens or closes, a confirmation appears or the host is resized
while a toast shows, the toast is placed again at once, without animating. If
it no longer fits or has no clear spot, it is erased at once and goes back to
the front of the queue, to be shown again in full later, without a second
bell.

## What a toast says

One line of text, cut with `…` at a cell-safe width, inside the border:

- **A session's toast:** its label, `name • title` with the name in the
  session's colour, or the title alone for an unnamed session. A remote
  session's toast starts with its machine as a
  [machine chip](chrome.md#the-machine-chip), then a space, then the label:
  ` laptop ` then `web • npm run dev`. The chip is styled by
  `tui.theme.machine`, reversed by default. A local session has no chip.
- **A copy toast** names its session the same way, so a remote session's
  starts with the chip: ` laptop ` then `web • npm run dev: copied 1.2 KiB`.
- **Notices:** the notice text.

There is no hint row: the jump hint goes, as do the key hints of the planned
copy toasts ([#476](https://github.com/jackgeek/climon2/issues/476)). The
toast for a copy too large for its session keeps its second line, `the
previous copy is still available`, when the monitor knows of an earlier
copy. That line is information, not a key hint, and makes the toast 4 rows
tall. [Clipboard copy toasts](selector.md#clipboard-copy-toasts) lists what
each copy toast says.

## Toasts not about a session

The first-run toast, the notices shown while every drawer is hidden, the
`Drawers hidden` toast at start-up, the `Bell on` and `Bell off` toasts, the
`Host too small` notice raised when the host shrinks under 5 rows and closes
the [annotations editor](annotations.md#layout) (held back while a failed
save's draft keeps the editor open), and the
[link toasts](#link-toasts) join the same queue and count towards the
overflow toast. A notice identical to one shown or queued is not queued again.

### Link toasts

A [relay](../../../../GLOSSARY.md#monitor-links) offers another machine's
sessions to this monitor over a link, and the
[links dialog](links-dialog.md) lists the relays the climon2 home remembers.
Three events about them raise a notice toast, wherever the user is:

| Event | Toast |
|---|---|
| A relay's link that was up goes down, for any reason but its user's disconnect or forget | The relay's chip, a space, then the label its rows now show (` buildbox ` then `Link lost`, ` yak ` then `Relay full`) |
| A relay is marked as no longer remembering this home | The relay's chip, a space, then `Pair again` |
| The monitor cannot read the home's pairing store | `relay changes not followed: <error>`, when the [store notice](links-dialog.md#the-store-notice) starts |

The relay's name is drawn as a [machine chip](chrome.md#the-machine-chip),
styled by `tui.theme.machine`. A failed redial, a link coming back up and a
successful pairing raise none. Identical notices merge, as every notice does.

## Border colour

Every toast has a rounded border (`╭─╮│╰╯`) in its colour:

| Raised by | Border | Setting |
|---|---|---|
| Attention | `Needs attention`'s colour, yellow | `theme.status.needs_attention` |
| A failed outcome | `Failed`'s colour, red | `theme.status.failed` |
| A succeeded outcome | `Succeeded`'s colour, green | `theme.status.succeeded` |
| A clipboard copy | cyan | `theme.toast.copy` |
| The overflow toast | bright black | `theme.toast.overflow` |
| A link toast about a relay's link or `Pair again` | its label's colour (`Link lost`'s, `Relay full`'s, `Pair again`'s, …) | the label's `theme.status` entry |
| Any other notice, the store notice included | bright black | `theme.toast.notice` |
| The first-run toast | magenta | `theme.toast.hint` |

A border takes only the colour, never the state's bold, inverted or fill
style. The
border draws clockwise from the top-left wherever the toast is. It fades from
its colour to the background when both RGB values are known, and otherwise in
one step.

## Behind dialogs and in Snapshot mode

Toasts show over [dialogs](chrome.md#dialogs) and are never darkened with
what lies behind a dialog.

While [Snapshot mode](text-selection.md#snapshot-mode) freezes the screen, a
toast showing when it started stays in the picture, and new toasts wait in the
queue until the mode ends. The bell still rings, and attention can still
arrive, meanwhile: a toast that would ring rings when it is held, and not
again when it shows after the mode ends.

As built, a toast is held from the moment it is queued in Snapshot mode, or
from the moment the mode starts when its full title had not been written by
then. Past the three toasts the queue holds, later ones are merged into the
overflow toast as always, and those never ring.

## The bell

Attention and final-outcome toasts ring the host bell once, when their full
title is first written to the host, as today. Copy, notice, first-run and
overflow toasts never ring.

The command "Toggle bell", in the command palette with no default key, turns
the bell on or off and saves the choice in
`<climon2 home>/monitor-preferences.toml`; a home with nothing saved has it on.
The palette names the current state, `Toggle bell (on)`, and toggling shows a
notice toast, `Bell on` or `Bell off`. The `monitor.bell` setting is retired:
`config.toml` may still set it, to any value, and it is ignored.
Turning the bell off changes neither the toasts nor the monitor's
attention reports to the host.

## Viewing and the mouse

These are unchanged:

- A toast covering any of the selected session's cells stops the session
  counting as [viewed](../../../../GLOSSARY.md#status-and-attention); hiding
  it restores viewing without acknowledging. The centre spots make this more
  likely.
- A click on a toast only dismisses it, even over a modal element, and reaches
  nothing beneath.
- A toast that appears during a drag never takes the drag.

## Acceptance

TST-01 to TST-08 in the
[acceptance matrix](acceptance.md#toasts-redesigned-interface), and LNK-08
for the link toasts. TST-01 and TST-02 hold on small hosts as written.
