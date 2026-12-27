# Monitor sessions drawer

**Agreed specification, implemented**, from
[Specify the sessions drawer in place of the selector](https://github.com/jackgeek/climon2/issues/610),
part of the monitor interface whose design record is
[`docs/tui/`](../../../tui/README.md). It replaced the
[selector](selector.md); [what changes](#what-changes-from-the-selector)
says, rule by rule, which of its rules this page keeps, changed or dropped. The
[chrome specification](chrome.md) defines chrome, drawers, the band, the
session frame, dialogs and the selected session; this page builds on those
terms.
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
amended it: three-line rows framed like a tab, a highlight shown only while
the drawer has the keys, a collapsed state, the sessions list's four columns,
and rules for small hosts.

## Terms

The **sessions drawer** is the drawer on the left that lists every session the
monitor tracks, one entry per session, called a **row** as in the selector. It
is in one of four **states**:

- **hidden**: not drawn;
- **small**: a narrow list of three-line rows that **shrinks** the session:
  the session is narrowed and its text reflows;
- **collapsed**: a column of one coloured block per session, narrower still,
  which shrinks the session as small does;
- **large**: the **sessions list**, a [dialog](chrome.md#dialogs) of one line
  per session with a search, which **covers** the session and is **modal**:
  while it is open, keys and clicks go only to it.

The drawer **has the focus**, or has the keys, while the keys go to it rather
than to the session. An [area](keys.md#areas-and-tab) is a part of the screen
that can have the focus: the session, the small or collapsed drawer, and the
annotations editor while it is open.

The **highlighted row** is the row the cursor is on while browsing; Enter,
Delete and the arrow keys act on it. It may differ from the selected session.
**Switching** to a row makes its session the selected session, with the
selector's Enter rules: see [Enter and history](#enter-and-history).

Keys are given as Direct mode presses them; in Prefixed mode the prefix comes
first, as [default keys](keys.md#default-keys) says.

## States, focus and saving

`Ctrl+S` opens the drawer with the focus in it; with the drawer already open
it moves the focus into it; with the focus already in it, it
[collapses](#the-collapsed-drawer) the drawer and gives the focus back to the
session (owner decision of 2026-12-24 on
[#1455](https://github.com/jackgeek/climon2/issues/1455)). With the drawer
collapsed it restores the small drawer, with the focus in it. `Ctrl+G` opens it large. Prefix `Tab` and prefix `Shift+Tab` move the
focus from the session into the small drawer, even when the drawer was last
large or is collapsed, and clear the saved collapse;
[areas and Tab](keys.md#areas-and-tab) gives the rest. Only [Hide all drawers](chrome.md#hiding-every-drawer)
hides a drawer that is open.

The large drawer never resizes the session. Opened from small or collapsed,
it keeps that state's narrowing, so moving between it and large leaves the
session as it was. Opened from hidden, it covers the full-width session
without narrowing it: the drawer is modal, so the session cannot be seen
while it is open. Closing the large drawer returns it to the state it was
opened from, small, collapsed or hidden, again without resizing the session.
Opened while [every drawer is hidden](chrome.md#hiding-every-drawer), it brings
none of them back.

The drawer's state is saved in the
[preferences file](saved-files.md#the-preferences-file),
`<climon2 home>/monitor-preferences.toml`, written each time it changes.
`sessions_drawer` holds only `hidden` or `small`, and
`sessions_drawer_collapsed`, `true` or `false`, says whether the drawer shows
collapsed. The two are kept apart, as `drawers_hidden` is, so a hidden drawer
remembers whether it was collapsed; a file without `sessions_drawer_collapsed`
behaves as one with `false`. A large drawer saves the state it was opened
from. While every drawer is hidden (see
[chrome](chrome.md#hiding-every-drawer)), the state saved is the one the drawer
will return to. The monitor starts in the saved state, hidden when nothing is
saved. A saved small or collapsed drawer starts with the session already at
its narrowed width, so the session never reflows at start-up, and it slides
in with the band; with animations off both are simply there. Focus starts in
the session, never in the drawer.

The small drawer's width is saved in the same file when the user changes it,
with `+`, `-` or by dragging the drawer's right border;
[small hosts](#small-hosts) gives its default, and the
[design](../../../tui/drawers.md#widths) gives the width settings and limits.

## The collapsed drawer

The collapsed drawer shows each session as a block three cells wide in the
session's colour, or bright black for a session without one, holding the
session's **status letter**. The letter is black or white, whichever has the
better contrast on the block's colour.

| Letter | Status |
|---|---|
| `N` | Needs attention |
| `R` | Running |
| `I` | Idle |
| `S` | Succeeded |
| `F` | Failed |
| `A` | Acknowledged |
| `B` | Starting |
| `L` | Link lost and Dialling |
| `D` | Disconnected |
| `T` | Terminating |
| `X` | Removing |
| `W` | Awaiting resources |
| `H` | On hold |
| `U` | Unavailable |
| `Q` | Relay full |
| `G` | Upgrade |

`Pair again` and `No transport` never show on a row, so they have no letter.

The drawer is five cells wide: the block and a cell either side for the marks
below. Each block takes one line, with a blank line and no rule between
blocks. Without colour no block can be drawn, so the letter alone shows, in
its status label's style, and only `Needs attention` stands out. With chrome
off the tint or the `│` edge sets the drawer apart as it does the small one,
and `◀` takes the edge's place on the selected row.

`▶` and `◀` either side of a block, in the colour of the selected row's frame
(see [What a row shows](#what-a-row-shows)), mark the selected session. While
the drawer has the focus, the highlighted block takes the highlight's fill,
across the drawer's whole width; where the highlight is inverted, only the
cells either side of the block are, and the block keeps its colours.
The full status label shows only in the band, for the selected session, and
the collapsed drawer shows no machine.

Keys, clicks and the wheel act in the collapsed drawer as in the small one,
except that `+` and `-` do nothing. `Ctrl+S`, and prefix `Tab` and prefix
`Shift+Tab` from the session, widen it to small with the focus in it, and
clear the saved collapse ([Areas and Tab](keys.md#areas-and-tab)).

The band shows `≪` above the small drawer and `≫` above the collapsed one. A
click on either runs **Toggle collapsed sessions drawer**
(`sessions.collapse`), which is also in the
[command palette](keys.md#command-palette). It has no default key; the user
can bind one.

| From | Result |
|---|---|
| Small | Collapsed |
| Collapsed | Small |
| Hidden | Opens collapsed |
| Large | Closes to collapsed |
| Every drawer hidden | Only the saved choice flips |

The focus stays where it was, except that focus in the large drawer moves
into the collapsed drawer, with the highlight on the selected session.

- **Resizing.** Each change resizes the session at most once. Large opened
  from collapsed closes to it without a resize, and with every drawer hidden
  nothing resizes: the drawer comes back in the form chosen meanwhile, or
  stays closed if it was closed.
- **Over the sessions list** the command works by its key, as one of the
  list's [own commands](keys.md#commands-while-a-modal-element-is-open). The
  palette does not open there.
- **On a [narrow host](#small-hosts)** that shows the small drawer collapsed,
  the command changes the user's own choice, small or collapsed, and not the
  form shown. The band changes between `c2` and `≫`, the session is not
  resized, and a wider host shows what was chosen.

## Animation

With [animations](chrome.md#animation) on, the small drawer slides in from
the left while the session's text slides right with it. The session is
resized once, when the drawer stops. Closing resizes the session to full
width first, then the drawer slides out. Collapsing the drawer narrows it to
its blocks and restoring it widens it back, its left edge still (owner decision
of 2026-12-25 on [#1455](https://github.com/jackgeek/climon2/issues/1455)):
collapsing resizes the session first, and restoring once the drawer stops. A
new width, set with `+`, `-` or a drag, is immediate.

The large drawer never moves (owner decision of 2026-12-24 on
[#1455](https://github.com/jackgeek/climon2/issues/1455)). It opens in its
place at once, as the command palette does; closing fades its text out, and
then it is gone. `tui.animation_ms.drawer_text_fade_in`, 0 by default, makes
its text fade in as well.
When the terminal did not report its colours nothing fades: the drawer is
simply there, or gone. Keys pressed during a slide or a fade act on its end
state at once.

## What a row shows

### The small drawer

Chrome on, with the drawer focused on its first row, the selected one:

```text
 c2                       ⌕ ≪  api • vim notes.t
▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄
█ api       Needs attention  ██
█▶                          ◀██ $ ls
█ vim notes.txt       laptop ██ src  docs  Cargo
▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀█ $ cargo build
 cargo test --work…  Running  █    Compiling cli
                              █     Finished dev
                              █ $
──────────────────────────────█
 web                 Running  █
                              █
 npm run dev           laptop █
──────────────────────────────█
```

Each row takes three lines, and every row is the same height:

1. The name, or the title for an unnamed session, at the left, and the status
   label at the right.
2. Empty, except on the selected row.
3. A named session's title at the left and, for a
   [remote session](../../../../GLOSSARY.md#monitor-links), its machine at the
   right as plain bright black text. A local session shows no machine.

A bright black `─` rule runs under the band and after each row. Text keeps one
blank cell from the drawer's edge, and anything at the right keeps one cell
from any frame. When space runs short, the machine is cut first, then the
title, each ending in `…`.

**Colour.** The name is bold in the session's colour, and an unnamed session's
first line is bold in the default colour. The title is never coloured. Every
status label is padded one space each side in its own style, as
[the labels](../session-status.md#how-the-labels-are-drawn) are everywhere.
Only `Needs attention` is drawn solid, and nothing else marks it.

**The selected row** is framed in half blocks in the session's colour, or
bright black without one: `▄` above, `▀` below, `█` at each side, and `▶ ◀`
just inside on its middle line. Its title is bold. With chrome on, the frame
joins the [session frame](chrome.md#the-session-frame), so the row reads as a
tab of it.

**The highlight** shows only while the drawer has the focus. It fills the
highlighted row's three lines inside the margins, never the rule or the
frame. Where the host reported its colours and takes 24-bit colour, the fill
is the terminal's background moved 22% toward its foreground, and every
character keeps its colour; the `Needs attention` label, and any label drawn
on a quiet fill of its colour, brighten with the row. Otherwise the row is
drawn in reverse video. The [theme](../../../tui/colours.md#other-elements)
styles the frame of a session without a colour as `tui.theme.drawer.selected`
and the highlight as `tui.theme.drawer.highlight`.

**The focus cue.** While the drawer has the focus,
`Keys go to the sessions drawer · Esc returns to the session` shows where
[the session frame](chrome.md#the-session-frame) places it, so it covers no
output.

**Labels.** Link-down labels (`Link lost`, `On hold`, `Relay full`,
`Upgrade`, `Disconnected`, `Dialling`) and the pending Delete labels
(`Terminating`, then `Removing`) show in the status position in every form.
The small drawer has no links status strip: a down relay still shows in its
rows' labels, in the band's error slot while one of its sessions is selected,
in the colour of its mark in the [links slot](chrome.md#the-links-slot), and
in the sessions list. `Relay full` is drawn as `On hold` is, in its own
setting (ST-19 in the
[label colours](../session-status.md#how-the-labels-are-drawn)).

**Chrome on**, the drawer has no border of its own: its heading (`c2`, `⌕`
and `≪` or `≫`) is on [the band](chrome.md#the-band), and the selected row's
frame joins the session frame. **Chrome off**, there is no session frame and
no padding; the drawer's background is a tint that sets it apart from the
session, or, where the tint cannot be made, it has a bright black `│` edge
against the session. [Chrome](chrome.md#chrome-on-and-off) defines both.

The drawer runs from just below the band to the bottom of the host. The
[annotations editor](annotations.md#layout) never covers it: the editor sits
beside it, under the session, and resizes the session. Only when fewer than
40 cells are left beside the drawer does the editor take the host's whole
width, and the drawer then ends above it.

With no sessions, the small drawer is blank.

### The sessions list

The large drawer is drawn as a [dialog](chrome.md#dialogs): centred, never
over the band, with the frame, backdrop and placement that page gives. Its
width is `tui.chrome_dimensions.session_drawer.large.width`, `"80%"` by
default, capped at 110 cells. Top to bottom it holds:

1. the search;
2. a rule, then the list;
3. a rule, then the annotations pane;
4. a rule, then the monitor-links status strip, as in the selector.

There is no key-hint footer.

**The list** has one line per row, in four columns with no headings:

| Column | Width and contents |
|---|---|
| Name | As wide as the longest name, at most 24 cells; blank for an unnamed session |
| Title | The rest of the width |
| Machine | As wide as the longest machine, at most 16 cells, and shown only while a relay is remembered. A remote session's machine is a [machine chip](chrome.md#the-machine-chip); a local session's cell is blank |
| Status | As wide as the widest label, with the labels left-aligned |

The gaps between columns are 2 cells while the list is at least 80 cells
wide inside the dialog, and 1 cell under that. The name is bold in its
colour; the title is plain, and bold for the selected session. `▶`, in the
colour of the selected row's frame, marks the selected session. The
highlighted row is brightened across the list's width as in the small drawer,
or reversed where that cannot be drawn. The list scrolls with a
[scroll bar](chrome.md#scroll-bars).

A narrower list gives way in this order: first the gaps go to one cell; then
the machine column goes, once the title would get under 10 cells; then the
name and title share one column as `name • title`, or the title alone for an
unnamed session.

With no sessions the list reads `No sessions to show.`; when the search
matches none, it reads `No session matches` in italic.

**The annotations pane** is read-only and follows the highlight. It takes 30%
of the rows below the search and its rule, rounded down, and at least 5 rows,
its own rule included:

```text
├──────────────────────────────────────────────────┤
│ Name    api                         Colour  cyan │
│ Note    Deploys from main. Ask Sam before        │
│         killing it.                              │
│                                                  │
```

It shows:

- `Name`, then the name in its colour, or `Unnamed` in italic;
- `Colour`, with the colour's name, or `none`, at the right of the same line;
- `Note`, then the note wrapped to the pane's width and cut with `…` on the
  last line that fits, or `No note` in italic.

The name and every line of the note start in one column, right of the words
`Name` and `Note`, so no text in them can pass for a rule or for one of those
words. A name too long is cut with `…`, and `Colour` goes where it would leave
the name under 10 cells. With no row highlighted the pane is blank.

For a daemon without `annotations-v1` it shows `This session's daemon cannot
store a name, colour or note.` instead.

A shorter dialog gives way in this order: first the pane goes, with its rule,
when keeping it would leave the list under 6 rows; then the rule over the
links strip, when the list would have none; then the list; then the strip. The
search stays.

## Small hosts

The small drawer's width is `tui.chrome_dimensions.session_drawer.small.width`,
`"15%"` of the host by default. `small.min_width`, 30 cells by default, is
the least a percentage width gives; it never raises a width set in cells. A
width the user sets with `+`, `-` or a drag is saved in cells as
`small_width`, and may be under `min_width`.

Which limit applies depends on where the width comes from:

- **Every width** is at least 8 cells.
- **`+` and a drag** widen the drawer only while the session beside it keeps
  60 columns, counted as for a narrow host below, so neither can make the
  drawer show collapsed (owner decision of 2026-12-23 on
  [#1481](https://github.com/jackgeek/climon2/issues/1481)). At that limit `+`
  changes and saves nothing, and a drag stops there, on screen and in the
  width it saves.
- **A width from `config.toml` or saved earlier** is never rewritten to fit.
  It counts as at most the host's width less 10, and while it leaves the
  session under 60 columns the drawer shows collapsed. The sessions list is at
  most the host's width less 10 too.

The host's size picks only how the drawer is shown. The saved state and width
never change, and when the shown form changes, the session is resized once.

- **Narrow.** While the session would get under 60 cells beside a small
  drawer, the drawer shows collapsed. The 60 count the session frame and its
  padding, so the default 30-cell drawer shows collapsed under 90 columns,
  with chrome on or off. A width from `config.toml`, or saved on a wider
  host, that leaves the session under 60 shows collapsed too, until the host is
  wider or the width is changed there. The band shows `c2` above it instead of
  `≫`, and `+` and `-` do nothing. A host under 15 columns shows no collapsed
  drawer.
- **Short.** On a host under 14 rows, each row is one line, the name or title
  then the status, with a rule after it. The selected row keeps its tab
  frame. There is no title line, no machine and no `▶ ◀`.

[The band](chrome.md#the-band) says what the header drops on a narrow host.

## The out-of-sight cue

In every form, while rows lie above what the drawer shows, `▲` shows on its
first row; while rows lie below, `▼` shows on its last. Where it fits, the
cue gives the count, as in `▼ 5 more`; in the collapsed drawer it is the
arrow alone. The cue is bright black, or red and bold while a session it
stands for needs attention. The drawer still scrolls to keep the highlighted
row in sight, or the selected row when none is highlighted.

A host 8 rows tall, showing the second to the fourth of six sessions, the
third one selected:

```text
 c2                       ⌕ ≪  api   Needs attention
────────── ▲ 1 more ──────────▄▄▄▄▄▄▄▄▄▄▄▄▄▄
 web                 Running  █
▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄█ $ ls
█ api       Needs attention  ██ src  docs
▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀█ $
 cargo test --work…  Running  █
────────── ▼ 2 more ──────────▀▀▀▀▀▀▀▀▀▀▀▀▀▀
```

- **Where it is drawn.** `▲` is in the middle of the rule over the first row,
  and `▼` in the middle of the drawer's last line. Each breaks a rule, or the
  selected row's frame where that is there. A last line that is neither
  becomes a rule while `▼` shows. Rules and frames run from the drawer's
  edge, where no name, title or machine is ever drawn, so no session's text
  can look like a cue.
- **What is in sight.** A row is in sight while its first line shows, as that
  holds its name and status. A row cut off below that line is in sight, and
  the cue does not count it; a row whose first line `▼` takes is not, and the
  cue counts it.
- **When the drawer scrolls back.** It does so when the highlighted or
  selected row is another one, moves in the list, or has less or more room, so
  the wheel can still scroll that row out of sight.
- **A drawer with one line for its rows** gives that line to a row and shows
  `▼` on the rule. With rows out of sight both ways it then shows one cue: the
  one that needs attention, or else `▲`.

## Keys

Configured prefix handling runs first, as in the selector. These keys act
while the drawer has focus:

| Key | Small or collapsed drawer | Large drawer |
|---|---|---|
| Up / Down | Move the highlight one row | The same |
| PageUp / PageDown | Move the highlight a page | The same |
| Home / End | Move the highlight to the first or last row | Move the cursor in the search |
| Typed or pasted characters | Ignored, never sent to the session | Edit the search |
| Backspace, Left / Right | Ignored | Edit the search |
| `/` | Opens the drawer large with the search focused | Edits the search |
| `+` / `-` | Widen or narrow the small drawer by one cell, within [its limits](#small-hosts); nothing while it shows collapsed | Edit the search |
| Tab / Shift+Tab | While the annotations editor is open, move the focus to its Name field, or with Shift+Tab its Note field; otherwise nothing | Nothing |
| Delete | Opens the [Delete confirmation](#delete) for the highlighted row | The same |
| Enter | Switches to the highlighted row; focus returns to the session; the drawer stays open | Switches to the highlighted row; the drawer returns to the state it came from |
| Escape | Focus returns to the session; the drawer stays open; nothing else changes | The drawer returns to the state it came from; the selected session does not change |

The highlight never wraps, and the list scrolls to keep it in view. Moving the
highlight never switches sessions: only Enter or a click does.

From the drawer, prefix `Tab` moves the focus on to the annotations editor
while it is open, and otherwise back to the session; prefix `Shift+Tab`
moves it back to the session. Plain `Tab` and `Shift+Tab` never reach the
session. [Areas and Tab](keys.md#areas-and-tab) has the full rules.

While the small drawer has focus, Send prefix to session and Send next key to
session stay available and act on the selected session, not the highlighted
row, as [keys](keys.md#what-session-commands-act-on) says. The prefix then a
key bound to nothing shows the notice `No command on Ctrl+5 then X`, as
[dropped keys](keys.md#dropped-keys) says.

When the prefix is `Ctrl+[`, a bare Escape is taken by the prefix and cannot
return focus or close the drawer; this limitation, accepted for the selector,
stays. Prefix `X` still exits and `Ctrl+F` still jumps (see
[attention](#focus-viewing-and-attention)).

## Mouse

- A click on any line of a row, in any form, switches to it, as Enter does,
  also on the line of a row in sight that
  [the out-of-sight cue](#the-out-of-sight-cue) takes. A click on a cue
  elsewhere does nothing.
- A press on the session while the small or collapsed drawer has focus moves
  focus to the session. While the session's program takes no mouse reports,
  a drag from that press starts a
  [text selection](text-selection.md#text-selection); a click without a drag
  only moves the focus. The press never reaches the session's program.
- A click on `⌕` in the band opens the sessions list, and a click on `≪` or
  `≫` runs Toggle collapsed sessions drawer.
- A click outside the sessions list closes it, as Escape does, and does
  nothing else.
- Dragging the small drawer's right border changes its width, within
  [its limits](#small-hosts); the session is resized once, when the drag ends.

In [Snapshot mode](text-selection.md#snapshot-mode) every press selects text,
so a click on a row selects instead of switching.

The wheel:

- Over the small or collapsed drawer, each notch scrolls the list one
  session, without moving the highlight or the focus, whether or not the
  drawer has focus.
- Anywhere over the sessions list, each notch moves the highlight one row.
  It stops at the ends, never wraps, and scrolls the list only to keep the
  highlight in sight. It never switches session or runs a command; the
  annotations pane follows the highlight, as for Up and Down.
- Over the backdrop around the sessions list it does nothing, and does not
  close the list.
- In Snapshot mode it does nothing.

## Search

Only the large drawer has a search. It opens with an empty search and the
highlight on the selected session, or on the first row when none is selected.
The empty field shows the
[placeholder](../../../../GLOSSARY.md#attachment-and-control)
`Search sessions` in italic, with no `Search ` label before it; it goes at the
first character typed. The search matches as the selector's does, with the
same matcher and the same rules for typing, pasting and the order of rows,
against one string: the displayed status, a space, then the name, ` • ` and
the title, or the title alone for an unnamed session. So `apibld` matches a
session named `api` titled `Build`. A remote session's string puts its
machine and `: ` after the status: `Running laptop: api • Build`. So the
search still matches the machine's text, though the list draws the machine as
a chip. A local session's string has no machine.

## Live updates

Status, title, name and discovery changes apply while the drawer is open,
in every form. Reordering keeps the highlighted row. Except for the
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
apply as written, with "chrome" now meaning the band or the status bar, and
the [read-only history](chrome.md#read-only-history) tab in place of the
selector's banner.

The monitor's own enclosing session is never listed. A row never seen
connected is dropped once its session is proven gone. Rows keep the
effective-status, time and internal-GUID order of the
[session-status mechanics](../session-status.md#reporting-ordering-and-initial-selection),
and initial selection at start-up is unchanged; it never moves an open
drawer's highlight.

## Focus, viewing and attention

- **Small or collapsed drawer open, focus in the session:** the session has
  the keyboard and counts as
  [viewed](../../../../GLOSSARY.md#status-and-attention), because the drawer
  shrinks it rather than covering it.
- **Focus in the small or collapsed drawer:** the session's program gets a
  focus-out and the session is not viewed. Returning focus gives it a
  focus-in and viewing resumes.
- **Large drawer:** modal, so the session is never viewed while it is open.

Attention that is pending on the selected session is acknowledged when focus
returns from the drawer to it, or the large drawer closes back to it, once it
is ready and unobstructed, as the selector's close did.

The attention jump, `Ctrl+F`, first closes a large drawer back to its previous
state, or moves focus from a small or collapsed drawer to the session, which
leaves the drawer open; then it jumps as today.

## Delete

Delete, and the command "Delete session" (`Ctrl+K`), open the
[selector's Delete confirmation](selector.md#delete-terminate-and-remove) for
the highlighted row while the drawer has focus, and for the selected session
otherwise. Everything in that section applies as written, from every form:
the immutable target, the default Cancel, the pending row, the removal
fallback, and no rediscovery in the same run. The confirmation is a
[dialog](chrome.md#dialogs), so a click outside it is Cancel. After either
answer, focus returns to the drawer.

## The web view

The planned [web view](../../../../GLOSSARY.md#web-monitor) keeps parity
with this drawer, and its own specification is amended to match
([#1300](https://github.com/jackgeek/climon2/issues/1300)). Its collapsed
sidebar shows each session's status letter in the session's circle, with the
full label as the circle's hover title and accessible name; its Collapse
button runs `sessions.collapse`, and the collapse is saved. One point is still to
reconcile there: the third `Ctrl+S` press closes its wide sidebar, where here
it collapses the drawer.

## What changes from the selector

Each section of [selector.md](selector.md):

| Selector section | Here |
|---|---|
| Key introduction and help | Dropped. The key bindings screen, the single command-palette hint and the first-run toast replace it: see [keys](keys.md). |
| Selector: the overlay that never resizes | Changed: hidden, small and collapsed (which shrink) and large (which covers) states. |
| Selector: double border, separator, two columns | Changed: three-line rows framed like a tab in the small drawer, status blocks in the collapsed drawer, and four columns in the sessions list, drawn as a dialog. |
| Selector: key-hint footer | Dropped. |
| Selector: label, no GUIDs, names | Kept, with names now shown and searched. |
| Selector: row order | Kept. |
| Selector: opening, search always focused | Kept for the large drawer; the small and collapsed drawers have no search. |
| Selector: Tab does nothing | Kept in the large drawer; in the small and collapsed drawers Tab and Shift+Tab move to the annotations editor while it is open. |
| Selector: navigation without wrapping | Kept, with Home and End added in the small drawer, and the wheel moving the sessions list's highlight without wrapping. |
| Selector: a click only highlights | Changed: a click switches. |
| Selector: search matching | Changed: the label part is `name • title`, after `machine: ` for a remote session and with no machine for a local one. |
| Selector: live updates and highlight clearing | Kept, in every form. |
| Selector: Escape cancels; the `Ctrl+[` limitation | Changed as in [Keys](#keys); the limitation is kept. |
| Selector: a click outside cancels | Kept: a click outside the sessions list closes it, as Escape does. |
| Confirmed selection and history | Kept. |
| Delete: terminate and remove | Kept; reachable from every form and from the command. |
| Toasts and bell | Placement, look and the bell setting moved to [toasts](toasts.md); acknowledgement on close changes as in [Focus, viewing and attention](#focus-viewing-and-attention). |
| Monitor-to-host attention | Kept, unchanged. |
| Automated acceptance obligations | Replaced by DRW-01 to DRW-13 in the [acceptance matrix](acceptance.md#sessions-drawer-redesigned-interface). |
