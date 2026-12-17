# Monitor sessions drawer

**Agreed specification, not implemented**, from
[Specify the sessions drawer in place of the selector](https://github.com/jackgeek/climon2/issues/610),
part of the redesigned monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). It replaces the
[selector](selector.md). That page stays the specification of what ships
today until the redesign ships; [what changes](#what-changes-from-the-selector)
says, rule by rule, which of its rules this page keeps, changes or drops. The
[chrome specification](chrome.md) defines chrome, drawers, the status drawer
and the selected session; this page builds on those terms.

## Terms

The **sessions drawer** is the drawer on the left that lists every session the
monitor tracks, one entry per session, called a **row** as in the selector. It
is in one of three **states**:

- **hidden**: not drawn;
- **small**: a narrow list of titles and statuses that **shrinks** the
  session: the session is narrowed and its text reflows;
- **large**: every column and a search, which **covers** the session and is
  **modal**: while it is open, keys and clicks go only to it.

The **highlighted row** is the row the cursor is on while browsing; Enter,
Delete and the arrow keys act on it. It may differ from the selected session.
**Switching** to a row makes its session the selected session, with the
selector's Enter rules: see [Enter and history](#enter-and-history).

## States, focus and saving

`Ctrl+S` opens the drawer small with the keyboard focus in it; with the small
drawer already open it moves focus into it; with focus already in it, it closes
the drawer. `Ctrl+G`, or prefix `G`, opens it large. Any state can move
to any other. Opening goes to the state last used, or small on first use.

The large drawer never resizes the session. Opened from small, it keeps the
small state's narrowing, so moving between small and large leaves the session
as it was. Opened from hidden, it covers the full-width session without
narrowing it: the drawer is modal, so the session cannot be seen while it is
open. Closing the large drawer returns it to the state it was opened from,
small or hidden, again without resizing the session.

The drawer's state is saved in `<climon2 home>/monitor-preferences.toml`,
written each time it changes: only `hidden` or `small`. A large drawer saves
the state it was opened from. While every drawer is hidden (see
[chrome](chrome.md#hiding-every-drawer)), the state saved is the one the drawer
will return to. The monitor starts in the saved state, hidden when nothing is
saved. A saved small drawer starts with the session already at its narrowed
width, so the session never reflows at start-up, and it slides in with the
status drawer; with animations off both are simply there. Focus starts in the
session, never in the drawer.

The small drawer's width is saved in the same file when the user changes it,
with `+`, `-` or by dragging the drawer's right border; the
[design](../../../tui/drawers.md#widths) gives the width settings and limits.

## Animation

With [animations](chrome.md#animation) on, the small drawer slides in from
the left while the session's text slides right with it. The session is
resized once, when the drawer stops. Closing resizes the session to full
width first, then the drawer slides out. Between small and large the
drawer's text fades out, the drawer moves, and the new text fades in once it
stops; when the terminal did not report its colours, the old text is clipped
as the drawer moves and the new text appears when it stops. Keys pressed
during a move act on its end state at once.

## What a row shows

**Small layout.** Each row takes three lines: the status line, the start of
the title, and a `─` separator in bright black. A named session adds its name
on a line between the status line and the title. The status line holds the
status label on the left and, for a remote session, the machine name aligned
to the right with one space after it (`Running    laptop `); a local session shows no machine. An
inverted label takes only its own width plus one space on each side, never the
whole line. At least one space separates label and machine; when space is
short the machine name is cut first, then the label, each with `…`.

**Large layout.** One line per row, as in the selector: the status column, the
machine column while a relay is remembered, then `name • title`, or the title
alone for an unnamed session. The search is the first line inside the drawer,
and the monitor-links status strip, as in the selector, is the last. There is
no key-hint footer.

The drawer is split down the middle by a `│` in bright black. The left half
holds the list. The right half shows the highlighted row's annotations,
read-only: its name in its colour and bold, or `Unnamed` in italic, then its
note wrapped to the pane's width and cut with `…` on the last line that fits,
or `No note` in italic; for a daemon without `annotations-v1`, `This session's
daemon cannot store a name, colour or note.` Moving the highlight changes it.
The search line and the links strip span both halves. With under 60 cells
inside the drawer there is no right half, and the list takes the whole width.

**Both.** The highlighted row is drawn in reverse video across the drawer's
full width, every line of it in the small layout, except its status label,
which keeps its state's style. A `▌` bar in the session's colour, or
magenta without one, marks the selected session's lines, and its title is
bold. Link-down labels (`Link lost`, `On hold`, `Relay full`, `Upgrade`,
`Disconnected`, `Dialling`) and the pending Delete labels (`Terminating`, then `Removing`)
show in the status position in both layouts. The small layout has no links
status strip: a down relay still shows in its rows' labels, in the status
drawer's error slot while one of its sessions is selected, in the colour of
its mark in the status drawer's [links slot](chrome.md#the-links-slot), and in
the large drawer.
`Relay full` is drawn as `On hold` is, in its own setting (ST-19 in the
[label colours](../session-status.md#how-the-labels-are-drawn)).

**Chrome on**, the drawer has a rounded border in the selected session's
colour, or bright black without one, with ` sessions ` set into its top border.
**Chrome off**, it has no border: its background is a tint that sets it apart
from the session, or, where the tint cannot be made, a bright black `│` edge
against the session. [Chrome](chrome.md#chrome-on-and-off) defines both.

The drawer runs from just below the status drawer, or the status bar, to the
bottom of the host. While the [annotations editor](annotations.md#layout) is
open, it grows the status drawer or bar downward over the session, and an
open sessions drawer starts below the editor instead, as the
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)
set.

## Keys

Configured prefix handling runs first, as in the selector. These keys act
while the drawer has focus:

| Key | Small drawer | Large drawer |
|---|---|---|
| Up / Down | Move the highlight one row | The same |
| PageUp / PageDown | Move the highlight a page | The same |
| Home / End | Move the highlight to the first or last row | Move the cursor in the search |
| Typed or pasted characters | Ignored, never sent to the session | Edit the search |
| Backspace, Left / Right | Ignored | Edit the search |
| `/` | Opens the drawer large with the search focused | Edits the search |
| `+` / `-` | Widen or narrow the drawer by one cell | Edit the search |
| Tab / Shift+Tab | Nothing | Nothing |
| Delete | Opens the [Delete confirmation](#delete) for the highlighted row | The same |
| Enter | Switches to the highlighted row; focus returns to the session; the drawer stays open | Switches to the highlighted row; the drawer returns to the state it came from |
| Escape | Focus returns to the session; the drawer stays open; nothing else changes | The drawer returns to the state it came from; the selected session does not change |

The highlight never wraps, and the list scrolls to keep it in view. Moving the
highlight never switches sessions: only Enter or a click does.

While the small drawer has focus, Send prefix to session and Send next key to
session stay available and act on the selected session, not the highlighted
row, as [keys](keys.md#what-session-commands-act-on) says.

When the prefix is `Ctrl+[`, a bare Escape is taken by the prefix and cannot
return focus or close the drawer; this limitation, accepted for the selector,
stays. Prefix `X` still exits and prefix `J` still jumps (see
[attention](#focus-viewing-and-attention)).

## Mouse

- A click on any line of a row, in either layout, switches to it, as Enter does.
- A click on the session while the small drawer has focus moves focus to the
  session. That click is used up and does not reach the session's program.
- A click outside the large drawer does nothing; Escape closes it.
- The wheel over the drawer scrolls the list without moving the highlight,
  whether or not the drawer has focus.
- Dragging the small drawer's right border changes its width; the session is
  resized once, when the drag ends.

## Search

Only the large drawer has a search. It opens with an empty search and the
highlight on the selected session, or on the first row when none is selected.
The search matches as the selector's does, with the same matcher and the same
rules for typing, pasting and the order of rows, against one string: the
displayed status, a space, then the displayed `name • title`, or the title
alone for an unnamed session. So `apibld` matches a session named `api` titled
`Build`. A [remote session](../../../../GLOSSARY.md#monitor-links)'s string
puts its machine and `: ` after the status, as its label in the status drawer
does: `Running laptop: api • Build`. A local session's string has no
machine.

## Live updates

Status, title, name and discovery changes apply while the drawer is open,
in both layouts. Reordering keeps the highlighted row. Except for the
fallback after a confirmed Delete, if an update removes the highlighted row,
or, in the large drawer, its search match, the highlight clears and Enter does
nothing until the user moves it or clicks a row; a row that comes to match
afterwards does not take it back. In the large drawer, while nothing has been
highlighted since the search last changed or the drawer opened (because no
row matched), the first row an update brings to match is highlighted, as a
changed search highlights its first match
([#663](https://github.com/jackgeek/climon2/issues/663)). So a row whose title
arrives after the search was typed is highlighted, and Enter switches to it.
Highlighting never acquires
control, routes input to a session or acknowledges attention.

## Enter and history

Switching follows the selector's rules, unchanged:

- a connected row not known to be final is acquired;
- a Starting, Awaiting resources or Unavailable row without a connected client
  is selected without acquiring;
- a disconnected or final row opens its retained history read-only.

The [selector's history rules](selector.md#confirmed-selection-and-history)
apply as written, with "chrome" now meaning the status drawer or status bar.

The monitor's own enclosing session is never listed. A row never seen
connected is dropped once its session is proven gone. Rows keep the
effective-status, time and internal-GUID order of the
[session-status mechanics](../session-status.md#reporting-ordering-and-initial-selection),
and initial selection at start-up is unchanged; it never moves an open
drawer's highlight.

## Focus, viewing and attention

- **Small drawer open, focus in the session:** the session has the keyboard and
  counts as [viewed](../../../../GLOSSARY.md#status-and-attention), because the
  drawer shrinks it rather than covering it.
- **Focus in the small drawer:** the session's program gets a focus-out and the
  session is not viewed. Returning focus gives it a focus-in and viewing
  resumes.
- **Large drawer:** modal, so the session is never viewed while it is open.

Attention that is pending on the selected session is acknowledged when focus
returns from the drawer to it, or the large drawer closes back to it, once it
is ready and unobstructed, as the selector's close did.

The attention jump, prefix `J`, first closes a large drawer back to its previous
state, or moves focus from a small drawer to the session, which leaves the
drawer open; then it jumps as today.

## Delete

Delete, and the command "Delete session" (prefix `K`), open the
[selector's Delete confirmation](selector.md#delete-terminate-and-remove) for
the highlighted row while the drawer has focus, and for the selected session
otherwise. Everything in that section applies as written, in both layouts:
the immutable target, the default Cancel, the pending row, the removal
fallback, and no rediscovery in the same run. After either answer, focus
returns to the drawer.

## What changes from the selector

Each section of [selector.md](selector.md):

| Selector section | Here |
|---|---|
| Key introduction and help | Dropped. The key bindings screen, the single command-palette hint and the first-run toast replace it: see [keys](keys.md). |
| Selector: the overlay that never resizes | Changed: hidden, small (shrinks) and large (covers) states. |
| Selector: double border, separator, two columns | Changed: the rounded border with a title, or no border with chrome off; the large layout's columns as before. |
| Selector: key-hint footer | Dropped. |
| Selector: label, no GUIDs, names | Kept, with names now shown and searched. |
| Selector: row order | Kept. |
| Selector: opening, search always focused | Kept for the large drawer; the small drawer has no search. |
| Selector: Tab does nothing | Kept in both. |
| Selector: navigation without wrapping | Kept, with Home and End added in the small drawer. |
| Selector: a click only highlights | Changed: a click switches. |
| Selector: search matching | Changed: the label part is `name • title`, after `machine: ` for a remote session and with no machine for a local one. |
| Selector: live updates and highlight clearing | Kept, in both layouts. |
| Selector: Escape cancels; the `Ctrl+[` limitation | Changed as in [Keys](#keys); the limitation is kept. |
| Selector: a click outside cancels | Changed: it does nothing. |
| Confirmed selection and history | Kept. |
| Delete: terminate and remove | Kept; reachable from both layouts and from the command. |
| Toasts and bell | Placement, look and the bell setting moved to [toasts](toasts.md); acknowledgement on close changes as in [Focus, viewing and attention](#focus-viewing-and-attention). |
| Monitor-to-host attention | Kept, unchanged. |
| Automated acceptance obligations | Replaced by DRW-01 to DRW-11 in the [acceptance matrix](acceptance.md#sessions-drawer-redesigned-interface). |
