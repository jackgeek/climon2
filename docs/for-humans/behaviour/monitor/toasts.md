# Monitor toasts: placement, look and bell

**Agreed specification, implemented**, from
[Specify toast placement and colours](https://github.com/jackgeek/climon2/issues/612),
part of the monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). It replaces the placement, shape and
bell setting of the [selector's toasts](selector.md#toasts-and-bell), and the
four-row toast lane decided on
[#115](https://github.com/jackgeek/climon2/issues/115). [Chrome](chrome.md)
defines the drawers, the band and the dialogs, the
[sessions drawer](sessions-drawer.md) the small, collapsed and large drawers,
[keys](keys.md) the command palette and modal elements, and the
[annotations editor](annotations.md) the panel under the session that edits
a session's name, colour and note.
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
amended the borders, the machine chip, link toasts' colours, and toasts behind
dialogs and in Snapshot mode.

## Terms

A **toast** is a small box the monitor shows for a few seconds over everything
else, to report an event, or a tip. A **tip** is one short piece of advice
about using climon2; [Tips](#tips) says which there are. The **viewport** is the part of the
[host](../../../../GLOSSARY.md#sessions) a toast is placed in. It starts below
the [band](chrome.md#the-band), the
[session frame](chrome.md#the-session-frame)'s top edge and the padding under
it, or below the status bar where no frame shows; while every drawer is hidden
it starts at the host's first row. It leaves out a small or collapsed sessions
drawer's width. The frame's other three edges are inside it, so a toast may lie
over them. Drawers that
cover the session, and the annotations editor, do not change the viewport; a
toast is drawn over them.

## Unchanged

These rules of the selector's toasts apply as written: what raises a toast,
once per unviewed attention episode or final outcome; the queue of three, the
shown one among them, and the overflow toast
`More events occurred. Check sessions list`; dismissal by a click, Enter or
the attention jump on its session, which never acknowledges; and the
animation's order and its never blocking input, switching, resize or exit.
The timings come from the `toast_*` values of `tui.animation_ms`, except how
long a [tip](#tips) stays. A tip has a place of its own behind the queue: it is
not one of the three, and never part of the overflow toast.

## Placement

`tui.toast.position` names one of nine spots in the viewport: `top`, `center`
or `bottom`, then `-left`, `-middle` or `-right`; `bottom-right` by default.
For `middle` and `center` an odd leftover cell goes to the right or the
bottom. `tui.toast.margin` (default 1 row and 2 columns, each 0 to 10) keeps
the toast from the viewport's edges.

A toast is its widest line plus 4 cells wide, at most 40% of the viewport's
width, and 3 rows tall; one with a second line, or one whose text breaks into
more lines, is as many rows taller. When the viewport cannot fit it with its margin, the
margin shrinks first; when it still cannot fit, the toast waits in the queue.
The too-small and exit screens show no toast, and the queue waits, a tip with
it.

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

One line of text, cut with `…` at a cell-safe width, inside the border. Three
kinds take more lines instead: a [tip](#tips), a toast about
[keys that may not have arrived](#keys-that-may-not-have-arrived), and one
about a [transport plugin](#transport-toasts).

- **A session's toast:** its label, `name • title` with the name in the
  session's colour, or the title alone for an unnamed session. A remote
  session's toast starts with its machine as a
  [machine chip](chrome.md#the-machine-chip), then a space, then the label:
  ` laptop ` then `web • npm run dev`. The chip is styled by
  `tui.theme.machine`, reversed by default. A local session has no chip.
- **A copy toast** names its session the same way, so a remote session's
  starts with the chip: ` laptop ` then `web • npm run dev: copied 1.2 KiB`.
- **Notices:** the notice text.

There is no hint row: the jump hint goes, as do the key hints of the
copy toasts ([#476](https://github.com/jackgeek/climon2/issues/476)). The
toast for a copy too large for its session keeps its second line, `the
previous copy is still available`, when the monitor knows of an earlier
copy. That line is information, not a key hint, and makes the toast 4 rows
tall. [Clipboard copy toasts](selector.md#clipboard-copy-toasts) lists what
each copy toast says.

### Keys that may not have arrived

When a session's connection is lost, or a paste is cut short, the monitor can
be unable to tell whether the last keys typed into the session, or text pasted,
arrived. It never sends them again, because they may have. A toast says so,
whether or not the session is viewed
([#2114](https://github.com/jackgeek/climon2/issues/2114)):

`Some keys may not have reached build. Check before typing them again.`

`build` stands for the session's name, or its title without one. A remote
session's machine chip comes first. The text breaks at spaces into at most four
lines, and where it does not fit, the name is cut with `…`, never the words
around it. With no room for one cell of the name the toast waits, as any does.
A toast identical to one shown or queued is not queued again. A session without
a row has none, and neither has one whose command has ended.

## Toasts not about a session

The first-run toast, the notices shown while every drawer is hidden, the
`Drawers hidden` toast at start-up, the `Bell on` and `Bell off` toasts, the
`Host too small` notice raised when the host shrinks under 5 rows and closes
the [annotations editor](annotations.md#layout) (held back while a failed
save's draft keeps the editor open), and the
[link toasts](#link-toasts) and [transport toasts](#transport-toasts) join the
same queue and count towards the overflow toast. A notice identical to one shown or queued is not queued again.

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

### Transport toasts

A relay may be reached through a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts), an
optional program that finds the way to it. The links dialog shows the
[plugin's state](links-dialog.md#the-transport-line). Three events that need
the user raise a notice toast, never a failure's
([#2407](https://github.com/jackgeek/climon2/issues/2407)):

| Event | Toast |
|---|---|
| The plugin starts to [ask its user something](links-dialog.md#what-a-transport-plugin-asks) | `transport <name>: sign-in needed` |
| The plugin becomes `Not loaded` or `Failed` | `transport <name>: not loaded` or `transport <name>: failed` |
| A relay enters [`No transport`](links-dialog.md#a-relay-that-needs-its-transport), also when the monitor starts | The relay's chip, a space, then `No transport` |

A plugin that starts, is up, tries again or is started again raises none. The
band's [links slot](chrome.md#the-links-slot) does not change for a plugin.

**No word of the plugin's is in a toast.** It holds the plugin's name and
climon2's own words. What the plugin says is in the links dialog.

**One cause raises one toast.** A plugin that is not loaded can leave a relay
with no way to be reached. Then only the relay's toast shows, one for each such
relay, since it names what the user cannot reach; the dialog says why. The
plugin's own toast shows when its relays can still be dialled at their stored
address. A plugin that is looked at again every minute and is still not loaded
raises nothing new, and neither does a relay that its user disconnects and
reconnects meanwhile. A plugin's trouble is over once it is up, and a relay's
once its state is another than `No transport`, but for being dialled or
disconnected.

**A plugin cannot fill the screen.** For each plugin at most one toast in five
minutes says that it asks something, and at most one that it is not loaded or
has failed. For each relay at most one in five minutes says `No transport`. What
happens again sooner is told once the five minutes are over, if it still holds
then. The five minutes are fixed.

The two toasts that name a plugin break at their spaces into at most three
lines where they do not fit on one. When a long name leaves no room for that,
the text is cut on one line, so the toast never waits for a wider host.

## Tips

Each start of the monitor shares at most one tip, in a toast. These are the
tips, with the keys a new climon2 home has in Direct mode:

| Tip | Shows |
|---|---|
| `Press Ctrl+F to jump to a session that needs attention` | While key hints are on and "Jump to session needing attention" has a key |
| `Press Ctrl+E to name and colour a session` | While key hints are on and "Edit annotations" has a key |
| `Toggle snapshot mode, in the command palette, freezes the screen to copy text from it` | Always |
| `Press Ctrl+L to link another machine and see its sessions here` | While key hints are on and "Monitor links" has a key |
| `VS Code can show how many sessions need attention on the tab: see the user guide` | In VS Code's own terminal |

A tip names its command's first key as it is bound and in the key mode the
monitor starts in, so in Prefixed mode the first says
`Press Ctrl+5 then Ctrl+F to jump to a session that needs attention`.
[Key hints](keys.md#key-hints-and-the-first-run-toast) are on unless
`tui.show_key_hints` is false.

**Which one.** The monitor picks one at random among the tips that apply and
have shown fewer than twice. When there is none, no toast shows. No tip shows:

- while `tui.show_tips` is false;
- at the start that shows the
  [first-run toast](keys.md#key-hints-and-the-first-run-toast);
- in a run that [could not read the preferences file](saved-files.md#a-file-that-cannot-be-read),
  because the monitor cannot know how often each has shown.

**VS Code's terminal** is the one that sets `TERM_PROGRAM` to `vscode`. A
terminal multiplexer (tmux, GNU Screen or Zellij) and a climon2 session draw
the tab's contents themselves, so a monitor inside one shares no VS Code tip.
Over SSH the variable does not usually reach the other machine, so none shows
there either. VS Code's own remote terminals set it, and there the tip shows.

**When it counts as shown.** A tip counts once a frame with its full text has
been written to the host, not after its hold. The monitor then adds one to
that tip's count in the
[preferences file](saved-files.md#the-preferences-file). A tip dismissed, or a
monitor that exits, before then leaves the count as it was. A tip counts once a
start, however often it is drawn again.

**How long it stays.** A tip stays for 8 seconds, or until it is dismissed as
any toast is: by a click, or by going to a session it covers with Enter or the
attention jump. The 8 seconds are fixed: `tui.animation_ms.toast_hold` sets how
long every other toast stays, and changes nothing for a tip, even at 0. The
border and the fade take `toast_border` and `toast_fade`, as every toast's do.

**It is never cut.** A tip breaks at its spaces into at most three lines within
the toast's width. When it does not fit whole, or has no clear spot, it waits
until it does. With the keys a new climon2 home has, every tip fits in a
viewport 80 columns wide.

**It gives way.** A tip shows only when no other toast shows or waits. When any
other toast is due, it takes the tip's place at once, and the tip does not come
back in that run. In [Snapshot mode](#behind-dialogs-and-in-snapshot-mode) a
tip waits or stays in the picture as any toast does. A tip never rings the
bell. While it covers a cell of the selected session, that session does not
count as viewed, as [under any toast](#viewing-and-the-mouse).

Two monitors that run at once each count from what the file said when they
started, so a tip may then show once more than twice. The web monitor shows no
tips.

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
| Keys that may not have arrived | the session's error's colour, red | `theme.bar.error` |
| Any other notice, the store notice and the toasts that name a transport plugin included | bright black | `theme.toast.notice` |
| The first-run toast, or a tip | magenta | `theme.toast.hint` |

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
title is first written to the host, as today. Copy, notice, first-run, tip and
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

TST-01 to TST-10 in the
[acceptance matrix](acceptance.md#toasts-redesigned-interface), and LNK-08
for the link toasts. PLG-05, PRM-02 and TLK-15 in the
[transport plugins' matrix](../transport-plugin/README.md) are for the
transport toasts. TST-01 and TST-02 hold on small hosts as written.
