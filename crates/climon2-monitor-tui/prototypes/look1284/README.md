# PROTOTYPE: the whole TUI in the web view's look

Throwaway, never merged. The shared terminal prototype of
[Chart the TUI improvements drawn from the web view prototype](https://github.com/jackgeek/climon2/issues/1284).
It answers: what does the redesigned terminal monitor look like, everywhere,
when it borrows the web view's look as far as a character grid allows? It
is to the TUI what `prototypes/web-view-look` on `prototype/web-view-look-1139`
is to the web view.

The look is variant E: the owner's mockup of 2026-12-17 and every change
agreed on it since, as
[Shape the small sessions drawer's row and its highlight](https://github.com/jackgeek/climon2/issues/1285#issuecomment-7824586034)
records. Behaviour follows the agreed specification in
`docs/for-humans/behaviour/monitor/` and the design record in `docs/tui/`.
Where the spec and the look disagree, the look wins; where neither settles
something, the web view's answer is used and listed below.

## Run

```sh
python3 crates/climon2-monitor-tui/prototypes/tui_look_1284.py
```

Python 3, standard library only, in a terminal. It asks the terminal for its
colours at start (OSC 10, 11 and the 16 palette entries), as the monitor
does; with `COLORTERM=truecolor` (or `24bit`) and a reply it draws the tint,
the brightened highlight and the quiet `Running` fill in RGB.

Headless checks, from `crates/climon2-monitor-tui/prototypes`:

```sh
python3 -m look1284.check                      # every scenario at 7 sizes, chrome on and off
python3 -m look1284.check dump large 117 31    # print one scenario's screen as text
python3 -m look1284.check dump ann 60 14 off
```

## Real and fake

Real: the key routing (the prefix, Direct and Prefixed modes, commands while
a modal element is open), every command and its availability, the palette's
matching, the sessions search, the drawers' keys, the annotations editor's
fields, picker and saving rules, the links dialog's table and forms, the key
bindings screen with capture, confirmations, toasts with their queue and
bell, the mouse (SGR), bracketed paste, small hosts.

Fake: every session, relay, address, PIN and fingerprint; the sessions'
output; a shell that echoes what is typed and answers Enter (`ls`, `date`,
`echo …`, `clear`); pairing (any 8-digit PIN works, `00000000` has no
invitation open, `11111111` fails, an address containing `unreachable` is
unreachable); nothing is saved to disk.

## Keys

The monitor's own keys in Direct mode, with the default prefix `Ctrl+]`
(shown `Ctrl+5`). One default key a command: in Prefixed mode press the
prefix, then the same key (`Ctrl+5` then `Ctrl+E`); a key given here as
prefix then a key is the same in both modes.

| Key | Does |
|---|---|
| `Ctrl+P` | Command palette (every command, unavailable ones with their reason) |
| `Ctrl+S` | Opens the small sessions drawer with the keys in it; again: keys into it; again: closes it |
| `Ctrl+G`, `/` in the drawer | Sessions list (the large drawer) with its search |
| `Alt+Down` / `Alt+Up`, prefix `Down` / `Up` | Next and previous session |
| `Ctrl+F` | Jump to the session needing attention |
| `Ctrl+Y` | Copy session clipboard (a stub: a cyan toast) |
| `T` on the placeholder | Take control |
| `Ctrl+K` | Delete session (Cancel, then Terminate and remove, or Remove) |
| `Ctrl+E`, `Ctrl+R`, `Ctrl+U`, prefix `N` | Annotations editor on the name, name, colour, note |
| `Ctrl+R` in the editor | Revert field (the editor's own key wins over Rename session there) |
| prefix prefix | Send one prefix to the session |
| `Ctrl+O` | Hide all drawers |
| prefix `Tab`, prefix `Shift+Tab` | Keys to the sessions drawer (opening it); from the drawer, back to the session |
| `Ctrl+B` | Key bindings (typing searches; Enter captures a key, Delete removes one; Reset and Reset all are buttons) |
| `Ctrl+L` | Links dialog (`P` pair, `E` edit, `D` disconnect, `R` reconnect, `Delete` forget) |
| prefix `1`, `2` | Direct and Prefixed key modes |
| prefix `X` | Exit (the exit screen, then quits) |

In the sessions drawer: Up, Down, PageUp, PageDown, Home, End move the
highlight; Enter switches; Escape gives the keys back; `+` and `-` change the
width; Delete deletes. Typed characters never reach a session there.

Mouse: a click on a row switches; on the label opens the annotations
editor; on the hint opens the palette; on the links slot opens the links
dialog; `⌕` opens the sessions list and `≪` collapses the drawer (`≫` restores it); dragging the
drawer's right edge changes its width; the wheel scrolls the drawer without
moving the highlight, and scrolls a session back into its history (the
control slot reads `History`; `logs` shows `Older history is not shown` at
the top); a click on a toast dismisses it.

## The prototype menu

`F12` (or `Ctrl+\`) opens it. F-keys cannot be bound in the monitor, so it
never takes a key the monitor uses. The bar at the bottom right says
`F12 prototype`.

Scenes: a session needs attention; laptop's link is lost and comes back; a
session ends; the selected session is deleted elsewhere; annotations change
on another monitor; a new session appears; another monitor takes control;
five events at once (the overflow toast); the next annotations save fails;
yak no longer remembers this home (`Pair again`); the pairing store cannot
be read.

Look: chrome on and off; pretend the host gave no colour reply (no tint, the
reverse-video highlight and status bar, the `│` edge); highlight brightened
or reversed; names in their colour or plain; key hints on and off; the
selected session's program takes the mouse (`m`) or is on the alternate
screen (`a`), for selecting text; pretend
host sizes (80x24, 60x14, 40x10, 30x6, 20x4, 12x3) drawn in the corner of the
real one; the old row variants A to D for comparison (Left and Right switch,
Escape returns); hide the bar; quit.

## What the owner asked for, and where it is

- Variant E's look everywhere: the band with `c2 ⌕ ≪` and the header, the
  half-block frame round the session in its colour with a cell of padding,
  three-line rows, the selected row framed like a tab joined to the session's
  frame, the annotations editor under the session.
- The web view's status pills: one shape, `Needs attention` the one solid
  pill, `Running` a quiet green fill, the rest coloured text; a space between
  a label and the frame.
- The chosen colour's name at the right of the Colour caption's line, with
  room between them: the Name and Colour column is 24 cells, so
  `Colour` and `bright magenta` keep a gap of four.
- The highlight brightened in 24-bit colour, the status pill included,
  reverse video otherwise; shown only while the element has the keys.
- Every scroll bar (the note field, the sessions list, the palette, the links
  table, the key bindings, a session scrolled into its history) draws its
  thumb with the eighth blocks `▁▂▃▄▅▆▇█`, so its ends land on eighths of a
  cell: a lower block in the thumb's colour for its top end, the
  complementary lower block in the track's colour on the thumb (reverse
  video) for its bottom end. The track is quiet (an RGB mix where known,
  bright black otherwise), the thumb the default foreground, at least a cell
  tall; with nothing to scroll only the track shows. This replaces the
  mockup's `▲ █ ▒ ▼`.

- Selecting text in the session with the mouse, and copying it with a
  right-click (2026-12-18; the owner's round-1 answers on
  [#1298](https://github.com/jackgeek/climon2/issues/1298), the same day).
  Only the session's own cells, never the chrome; a press in the drawer or
  the band never starts one. It never interferes with the session's
  program: it works only while that program takes no mouse reports (then
  today's monitor throws those presses away); when the program does take
  the mouse, every press, drag and right-click goes to it as today (try it
  with `F12` `m`), with no modifier to override it, and the host's own
  bypass (Shift-drag) still selects. Nothing is sent to the session and
  control does not change.
  - A plain drag selects a run of text; **Alt-drag** a rectangle. The
    press decides which.
  - **Double-click** selects a word (letters, digits and `-_./~:@%+=#?&`,
    so paths and URLs come whole, across a soft wrap); **triple-click** the
    logical line, every row it wrapped onto. A drag after either extends by
    words or by lines.
  - **Soft-wrapped rows are joined** when copied, with no line break; a
    real line end keeps its break, and trailing spaces go only there. The
    `web` session has a URL the program wrote while the session was 40
    columns wide: the model is never reflowed, so it stays wrapped at 40.
  - The selection is tied to the session's lines, not to screen cells. A
    drag **held past the top edge scrolls back into history** a row at a
    time (past the bottom edge, toward live), so one selection can span
    history and the screen; it works the same in history and in read-only
    history. On the alternate screen (`F12` `a`) there is no history: the
    drag stays at the edge.
  - It ends on a key that reaches the session (the key still goes to it),
    any left click, switching session, a resize, a copy, the program
    rewriting a selected cell, or its lines leaving history. The wheel,
    command keys (the palette, the drawer) and output that only scrolls
    keep it, to copy later.
  - A right-click on the session copies the selection as one OSC 52 write
    and ends it, with the copy command's notice, `Sent to your terminal's
    clipboard`, for 3 seconds where notices go: no size, not a toast, and
    no other cue (round 2). Over 64 KiB copies nothing and the notice reads
    `Selection too large to copy (over 64 KiB)`. **A right-click without a
    selection does nothing.** For keys there is **Copy selection**
    (`selection.copy`) in the palette, with no default key, available only
    while there is a selection; the copy command keeps its name, *Copy
    session clipboard*.
  - A press on the session while the small drawer has the keys gives them
    to the session and starts a selection in the same gesture; a plain
    click only moves the keys (round 2).
  - Drawn with the highlight's fill (`F12` `h` to compare). What is copied
    is what is shown: a concealed cell as a space, characters that draw
    nothing left out. More than 65,536 bytes is refused with a toast.

- The colour being picked in the annotations editor previews on the
  selected row's frame and name in the small drawer and on the band's label,
  with the session's frame (2026-12-18).
- Dialogs (the palette, the sessions list, key bindings, links,
  confirmations) as the web view draws its own (2026-12-18): one gray line
  with rounded corners round a tinted box, never the session's colour; the
  title set into the top edge; rules inside joined to the line; centred on
  the screen, never over the band. The palette is centred on its height
  with every command listed, so its field stays put while the list shrinks
  to the matches. The palette
  has no title: its `[ Type a command ]` field is the first row. The
  annotations editor is not a dialog and keeps the session's colour, as the
  web view's does.
- Buttons take the focus (2026-12-18). The links dialog's commands are
  buttons, always shown, as the web view's (`[ P Pair ] [ E Edit ] …
  [ Esc Close ]`, the letters only with key hints on); its forms end with
  `[ Cancel ] [ Pair ]`, `[ Cancel ] [ Save ]` or `[ Keep name ]`; a
  confirmation with `[ Cancel ] [ Terminate and remove ]`, the second red.
  Tab and Shift+Tab walk the list or fields and then each button, Left and
  Right move between buttons, Space or Enter presses the focused one, a
  click presses one. Enter in a field still does the form's default, and a
  relay command's letter still works. The focused button is bold on the
  highlight's fill.
- The sessions list split top and bottom, as the web view's (2026-12-18):
  search, the list, then the highlighted session's annotations (name,
  colour's name at the right, the note), then the links strip. The
  annotations take 30% of the height, rule included, at least 5 rows, as
  the web view's pane, and go first when the list would get under 6 rows
  ([#1286](https://github.com/jackgeek/climon2/issues/1286)).
- The sessions list's columns as the web view's table (2026-12-18, #1286):
  name (up to 24 cells), title, machine (up to 16), status, with 2-cell
  gaps, 1 under 80 cells inside the list; status pills left-aligned in
  their column. A narrower list loses the wider gaps, then the machine
  column, then puts name and title in one `name • title` column.

- The prefix then Tab moves the keys to the sessions drawer (2026-12-18),
  as in the web view: from the session it opens the drawer if it is closed
  or hidden, with the highlight on the selected session; from the drawer it
  goes on to the annotations editor while it is open, else back to the
  session. These are the web view's `Focus next area` (prefix `Tab`) and
  `Focus previous area` (prefix `Shift+Tab`); the areas are the session, the
  sessions drawer and the annotations editor while it is open.
- The annotations editor no longer holds the keys while it is open
  (2026-12-18), as the web view's drawer does not. A click in the session
  (or on a drawer row) saves the focused field, gives the keys back and
  leaves the editor open without a cursor; typing then reaches the session.
  A click on the editor, prefix `Tab` to it, or its own command again gives
  it the keys. While it has no keys it follows the selected session. A field
  that cannot be saved keeps the keys, with its message. Escape closes it
  only while it has the keys; in the session Escape is the session's.
- The wheel over the list of the sessions list, the palette, key bindings
  and the links dialog moves the highlight one row a notch (2026-12-18), as
  the web view's lists do; the list scrolls only to keep the highlighted row
  in sight. Over the small drawer it still scrolls without moving the
  highlight.

- A click outside a dialog closes it (2026-12-18), as a tap on the web
  view's backdrop does, and does nothing else: outside a confirmation it is
  Cancel. A form stays open (a links form, a key being captured), as the
  web view's forms do.
- Behind a dialog everything is darkened (2026-12-18), as the web view's
  backdrop darkens it: each cell's colours, worked out as the host would
  draw them (its reported palette, xterm's for an entry it did not report),
  moved halfway to black, 40% behind a confirmation; a dialog over a dialog
  darkens the first again. Only where the host told its colours and takes
  24-bit colour; otherwise nothing is darkened. Toasts stay on top, not
  darkened.

- Key bindings searches as the palette does (2026-12-18), in the TUI and
  the web view alike: a field at the top takes what is typed, the commands
  are filtered with the palette's matcher (the letters in order, the
  matched ones in bold yellow, the best match first within its group), and
  a group's heading shows only while a command is left under it. Headings
  are bright: bold bright white on a band between the tint and the
  highlight (bold, underlined, with no 24-bit colour). Since letters now
  search, `R` and `Shift+R` are buttons: `[ Change ] [ Remove ] [ Reset ]
  [ Reset all ] [ Close ]` under the list, which Tab reaches; Enter still
  captures a key and Delete still removes one. The prefix and legacy-keys
  note moved into the title.

- Dialogs stop growing on a wide host (2026-12-18), as the web view caps
  its dialogs: at most 72 cells across for the palette, 92 for links, 96
  for key bindings and 110 for the sessions list; key bindings at most 80%
  of the height. A row of buttons too wide for its dialog loses its key
  letters first, then the buttons that do not fit (their keys still work).

- A relay command chosen in the palette while the links dialog is closed
  (it says `Open the links dialog first`) opens the dialog (2026-12-18), in
  the TUI and the web view alike. Pair goes on to its form; Edit,
  Disconnect, Reconnect and Forget need a relay, so the focus waits on that
  command's button while Up and Down choose one, and stays on it as the
  buttons change with the relay's state (Close if it has gone). These rows
  are no longer drawn as unavailable, and show their key (`P in the
  dialog`) instead of `Open the links dialog first`.

- Direct mode has its own Ctrl key for every command it can (2026-12-18),
  in the TUI and the web view alike: the free default Ctrl keys, `Ctrl+E`
  Edit annotations, `Ctrl+O` Hide all drawers, `Ctrl+F` Jump to session
  needing attention, `Ctrl+L` Monitor links, `Ctrl+B` Key bindings,
  `Ctrl+K` Delete session, `Ctrl+R` Rename session, `Ctrl+U` Colour
  session. `Ctrl+H` cannot be one: a terminal sends
  it as Backspace. Note and Exit keep the prefix alone, as no free key is
  left. Each takes its key from the session's program in Direct mode; the
  prefix then the key still sends it through. Inside the annotations editor
  `Ctrl+R` stays Revert field.

- One default key a command (2026-12-18), in the TUI and the web view
  alike: Direct mode presses it alone where a free key exists, and
  Prefixed mode presses the prefix then the same key, so the same key works
  in both and is the one to remember. The second defaults (prefix `P`, `G`,
  `Down`, `Up`, `J`, `K`, `D`, `R`, `C`, `H`, `?`, `L`) are gone. A command
  with no free key has the prefix then a key in both modes: `1`, `2`, `N`,
  `X`, `Tab`, `Shift+Tab` and the prefix itself. The band's hint follows:
  `Ctrl+5 then Ctrl+P: Commands` in Prefixed mode, which a narrower host
  drops sooner than the old `Ctrl+5 then P: Commands`. The one exception:
  next and previous session keep prefix `Down` and `Up` beside `Alt+Down`
  and `Alt+Up`, which macOS sends only when Option is set to send Alt.

- `≪` collapses the sessions drawer rather than hiding it (2026-12-18), as
  the web view's collapse shrinks its panel to circles in each session's
  colour. Here each session is a block three cells wide in its colour, with
  a letter for its status as climon1 showed one: `N` Needs attention, `R`
  Running, `I` Idle, `S` Succeeded, `F` Failed, `A` Acknowledged, `B`
  Starting, `L` Link lost (and Dialling), `D` Disconnected, `T`
  Terminating, `X` Removing, `W` Awaiting resources, `H` On hold, `U`
  Unavailable, `Q` Relay full, `G` Upgrade. The letter is black or white,
  whichever reads on the colour; a session with no colour is bright black.
  `▶ ◀` mark the selected session, in its frame colour; the focused row has
  the highlight fill. `≪` becomes `≫`, which restores the drawer to its
  width. Keys, clicks and the wheel work as in the drawer; `+` and `-` do
  not resize the rail. Ctrl+S hides and reopens it collapsed, as it was.
  A terminal narrower than 15 columns shows no rail.

- **Snapshot mode** (2026-12-18, the owner's answers on
  [#1298](https://github.com/jackgeek/climon2/issues/1298)): **Toggle
  snapshot mode** (`session.snapshot`) in the palette, no default key.
  - The **whole screen freezes** as it was: the session, the drawer, the
    band, the frames, any toast. Every press, drag and right-click anywhere
    on it selects on that picture: a click on a drawer row selects, it does
    not switch. It works even while the program takes the mouse (`F12`
    `m`). The session keeps running under it; new toasts wait and show
    once the mode is off; the bell still rings.
  - The screen only, no history: the wheel does nothing.
  - Each screen row copies as one line, nothing joined; characters as
    shown (box drawing, pills, the scroll bar), no colours. A plain drag
    selects a run across the whole screen, Alt-drag a rectangle;
    double- and triple-click a word and a row. The 64 KiB cap holds.
  - A right-click **with no selection copies the whole screen**, chrome
    and all (`Ctrl+O` first hides it); Copy selection with no selection
    does the same. Outside the mode a right-click without a selection
    still does nothing. A copy keeps the mode.
  - The cue: with the band showing, its control slot reads `Snapshot`;
    with every drawer hidden (`Ctrl+O`), turning the mode on shows the
    notice `Snapshot: select and right-click to copy, type to return`. What
    is copied is always the picture as captured, before any cue was drawn.
    The session counts as not viewed while frozen.
  - The palette opens over the frozen picture; running Copy selection or
    Toggle snapshot mode from it keeps or toggles the mode, and any other
    command turns the mode off first, then runs.
  - A key that would reach the session turns the mode off, returns to live
    and goes to the session. Switching session, a resize, the session
    ending or losing its link turn it off too.
  - In the prototype a notice in the mode is drawn over the frozen band,
    after the key-mode slot, or on the bottom row when there is no band.

## Variants: labelling read-only history (#1304)

**The owner chose B, with D's `Read-only` in the control slot (2026-12-18),
and this wording; the web view keeps its banner with the same words.** B is
the default; the others stay for comparison.

`F12` `l` cycles them; the bar says `history A` to `D`. Select `deploy`
(Succeeded), `make test` (Failed), `make all` (buildbox: Link lost), or use
scene `2` (laptop's link is lost), `0` (Pair again: not reconnecting), `4`
(deleted elsewhere) and `logs` scrolled to the top (the cut). One wording in
all four: the status, what happens next, then `read-only history`, such as
`Link lost · Reconnecting... · read-only history`.

- **A, the web view's banner.** A tinted row across the history's top row,
  centred, the status as its pill; it covers that row. Reversed without the
  tint. As `look.css`'s `.banner`.
- **B, a tab in the frame.** Set into the session frame's top edge, reversed
  in the frame's colour, as the drawer-focus cue sits in its bottom edge; it
  covers nothing. Without the frame (chrome off, under 8 rows) the same tab
  takes the history's top row.
- **C, a rule after the last line.** `── Succeeded · read-only history ───`
  in the status's colour, appended to the history so it marks where the
  output stopped, and scrolls with it; the cut is a bright black rule at the
  top.
- **D, the band only.** Nothing over the session: the control slot, blank
  today, reads `Read-only`, and the error slot says `Reconnecting...` or why
  not. With every drawer hidden there is no label at all.

## Variants: small and short hosts (#1306)

For [Settle the small drawer's default width and the rules for hosts too
small for the new layouts](https://github.com/jackgeek/climon2/issues/1306).
`F12` `z` steps through pretend host sizes (100x24, 80x24, 60x14, 100x12,
40x10, 30x6, 20x4, 12x3); the menu's footer names the variants in use. The
drawer's saved state and width never change with the host's size: the size
only picks how the drawer is shown, and a wider or taller host brings the
saved form back.

- `F12` `w`, **a narrow host**. A: today's rule, the drawer keeps its width
  up to the host less 10 cells, squeezing the session. B: the drawer shows
  collapsed while the session would get under 40 cells beside it. C (the
  default here): the same under 60 cells, so a 30-cell drawer collapses
  under 90 columns, about where the web view drops its sidebar (700 px).
  The collapsed form's band shows `c2`, not `≫`: there is nothing to
  restore until the host is wider. `+` and `-` do nothing while it shows.
- `F12` `r`, **a short host**: under 14 rows, where fewer than three
  three-line rows fit. A: three-line rows, scrolled. B (the default here):
  one line a row (name, status) on a two-line pitch, the selected row
  framed like a tab, joined to the session's frame. C: collapsed.
- **Sessions out of sight**, in every form: a `▲` or `▼` on the drawer's
  first or last row (`▼ 5 more` where it fits), red and bold when one of
  them needs attention.
- No collapsed drawer under 15 columns, as before.

**The owner chose (2026-12-18):** the small drawer's default width is 15%
of the host, at least 30 cells; dragging its edge or `+` and `-` can still
make it narrower (or wider), and that width is saved in cells. On a narrow
host C: collapsed while the session would get under 60 cells. On a short
host B: one-line rows. The header keeps the spec's rule: the hint drops
first.

## Left as the prototype has it

Not settled by the spec, E or the web view; free to change.

1. With chrome off, dialogs have no line: a bold heading inside, on the
   tint.
2. The sessions list's rows in E's style: the name in its colour, then the
   title, the machine, and the status pill; `▶` in the session's colour
   marks the selected session.
3. The header drops the links slot first, then the error, before the
   palette hint, so the mockup's `Ctrl+P: Commands` stays at its width; the
   spec drops from the end of its list (the hint first).
4. The links slot is #1139's: this machine's mark, then one per relay, the
   filled one where the selected session comes from, red while down, then the
   relay's name or `local`. No machine in the label.
5. The annotations editor's `Revert` is `Ctrl+R: Revert field` at the right
   of its heading, shown only once the focused field has changed. Its message
   line is under the fields and takes a row only while it has a message. On a
   host under 16 rows, or with under 60 cells beside the drawer, it is compact
   (one row each, a one-line note); with under 40 cells beside the drawer it
   takes the full width.
6. How read-only history is labelled is being decided on
   [Shape how the TUI labels ended and link-lost history](https://github.com/jackgeek/climon2/issues/1304):
   see the variants below.
7. The placeholder has no take-control line (the spec drops it with key
   hints); `T` still takes control.
8. Acknowledgement waits for 2 s of viewing, so `Needs attention` can be seen
   on the selected session at start.
9. The copy is a stub with reason `Nothing copied in this session` for
   sessions that hold no copy; the toast says the size and the session.
10. Toasts have rounded borders in their colour, bottom right of the
    viewport, held 5 s, no animation.
11. The key bindings screen says `Legacy keys` (the prototype reads no kitty
    protocol) and marks Alt with an arrow with `⁺`; capture covers the
    prefix, F-keys, Tab, Enter, Backspace, Ctrl+Alt and take control, and
    asks before taking another command's key.
12. The sessions drawer's `≪` hid the drawer; it now collapses it (see the
    owner's requests).
13. A switch acquires with `Acquiring`, then `Restoring`, for about 0.7 s.

## Missing or rough

No animations (slides, fades, the toast border's fade); no saved
preferences or key bindings; the search, palette and fields take a paste as
one line but no kitty keyboard protocol; the contrast check for bright black
is not done; `tui.status_bar.items` is not read; the first-run toast always
shows.
