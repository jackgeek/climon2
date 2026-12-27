# Colours

How the TUI uses colour. Decided with the owner on 2026-11-29, and amended by
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
(map [#1284](https://github.com/jackgeek/climon2/issues/1284), 2026-12-18):
only `Needs attention` is solid, the highlight is brightened rather than
reversed, dialogs share one gray line, and two style keys, `fill` and
`brighten`, are added.

## Palette

The TUI uses the terminal's own colours, so it follows the user's theme:

- the default foreground and background;
- the eight normal ANSI colours, indexes 1 to 7, and bright black, index 8,
  the theme's muted colour.

It never uses index 0 as "the background colour": only some themes (Omarchy's,
for one) map index 0 to the background. Defaults use no other bright variant
(9 to 15), no 256-colour index and no RGB value. A user may choose any of them
in the [settings](#settings), and any of the 16 for a session's own
[colour](annotations.md#colour).

## Resting colours and moving colours

Every cell at rest uses an ANSI colour or a default, so a theme change in the
terminal recolours it at once. RGB values are used while something moves, the
toast fade-in and fade-out and later transitions, and for these resting
exceptions, each drawn only where the terminal reported its colours and takes
24-bit colour:

- the [drawer tint](#the-drawer-tint), behind drawers, the status bar and
  dialogs;
- the [brightened fill](#fill-and-brighten) of the highlight, the focused
  button and a text selection;
- the quiet [fill](#fill-and-brighten), as the default `Running` label has;
- the dialog line's gray: the default foreground moved 35% toward the
  background;
- the backdrop behind a dialog: each cell moved 50% toward black, 40% behind a
  confirmation;
- a scroll bar's quiet track: the background moved 30% toward the default
  foreground.

Each has an ANSI fallback, given where it is described: the reversed
highlight, no fill, a bright black line or track, and no darkening.

To move smoothly between two colours the TUI needs their RGB values. It gets
them by querying the terminal (below), or from the setting when the user chose
`#rrggbb`. When an RGB value it needs is unknown, it does not attempt the
transition: it sticks strictly to the ANSI palette.

## Querying the terminal's colours

At start-up the TUI asks the host terminal for:

- OSC 4 for indexes 0 to 15;
- OSC 10, the default foreground;
- OSC 11, the default background.

It reads the replies from its input stream, accepting both BEL and ST
terminators and any number of hex digits per channel. When it sends them, how
long it waits and how replies are told from typed keys are in
[host queries](terminal-queries.md). A terminal that does not
answer leaves those colours unknown. The values are a snapshot: they can go
stale when the theme changes.

The bytes, with `ESC` the escape byte and `ST` the string terminator
`ESC \`:

| Query | Asks for | Example reply |
|---|---|---|
| `ESC ] 4 ; 1 ; ? ST` | Palette index 1 (red); one per index 0 to 15 | `ESC ] 4 ; 1 ; rgb:ffff/5555/5555 ST` |
| `ESC ] 10 ; ? ST` | Default foreground | `ESC ] 10 ; rgb:… ST` |
| `ESC ] 11 ; ? ST` | Default background | `ESC ] 11 ; rgb:… ST` |

A reply may end in BEL instead of ST. Each channel has 1 to 4 hex digits;
convert a channel of `n` digits with value `c` to 8 bits as
`round(c * 255 / (16^n - 1))`, so `ffff/5555/5555` is `#ff5555`. The values are
the configured colours, not the pixels shown after transparency or compositor
effects. See the
[XTerm control sequences](https://invisible-island.net/xterm/ctlseqs/ctlseqs.html).

Acceptance scenario TRM-02 allows these queries; the host is never queried
on a session's behalf, and no session byte causes a query.

The TUI does not query colours in [monochrome](#monochrome), where nothing
needs RGB values. Otherwise it always queries, with animations off too: the
bright black contrast check and the resting exceptions above need the values
at rest, and the
[drawer tint](#the-drawer-tint) needs them whenever chrome may be turned off,
which can happen at any time. (Until #1455 it also skipped the queries with
animations off and `theme.drawer.background` set to a colour.)

## The drawer tint

Dialogs sit on a tint in both chrome modes. With chrome off, drawers have no
borders, so each one, the status bar included, sits on the same background,
which sets it apart from the session. By default
(`theme.drawer.background` `"auto"`) it is the queried default background
blended 8% toward the queried default foreground, per channel: lighter on a
dark theme, darker on a light one. Any other colour in that setting is used as
given. It goes stale when the
terminal's theme changes, until the monitor restarts.

When `"auto"` cannot be made (the terminal did not answer OSC 10 or 11, or in
monochrome), side drawers draw a one-cell `│` edge in bright black against the
session instead, the annotations editor a `─` edge along its top, and the
status bar is drawn in reverse video.

## Session state colours

Each state's label has a colour, and may be bold, **inverted** or
**filled**. Inverted means the state's colour is the background and the
terminal's background colour is the text. The TUI draws it as the colour as
foreground plus reverse video (SGR 7), so it needs neither index 0 nor a
queried background. Filled means the text in its colour on a
[quiet fill](#fill-and-brighten) of that colour.

Only `Needs attention` is solid, so it is the one label that stands out, as
the web view's pills do. `Running` is green on a quiet fill: visible but calm.
Every other label is plain text in its colour. Until the 2026-12-18
amendment all four live daemon statuses (ST-01 to ST-04) were inverted
(owner decision on the
[look prototype](https://github.com/jackgeek/climon2/issues/615),
2026-11-30); seven defaults changed, as the
[changed defaults](../for-humans/behaviour/session-status.md#the-changed-defaults)
list.

| ID | Label | Setting key | Colour | Style |
|---|---|---|---|---|
| ST-01 | `Needs attention` | `needs_attention` | yellow | bold, inverted |
| ST-02 | `Acknowledged` | `acknowledged` | cyan | |
| ST-03 | `Running` | `running` | green | fill |
| ST-04 | `Idle` | `idle` | white | |
| ST-05 | `Failed (exit <code>)` | `failed` | red | |
| ST-06 | `Failed (signal <number>)` | `failed` | red | |
| ST-07 | `Succeeded` | `succeeded` | green | |
| ST-08 | `Starting` | `starting` | bright-black | |
| ST-09 | `Awaiting resources` | `awaiting_resources` | bright-black | |
| ST-10 | `Unavailable` | `unavailable` | red | |
| ST-11 | `Disconnected` | `disconnected` | white | |
| ST-12 | `Link lost` | `link_lost` | red | |
| ST-13 | `On hold` | `on_hold` | bright-black | |
| ST-14 | `Upgrade` | `upgrade` | magenta | |
| ST-15 | `Disconnected` (link) | `link_disconnected` | white | |
| ST-16 | `Dialling` | `dialling` | white | |
| ST-17 | `Terminating` | `terminating` | red | |
| ST-18 | `Removing` | `removing` | bright-black | |
| ST-19 | `Relay full` | `relay_full` | bright-black | |
| ST-20 | `Pair again` (links dialog) | `pair_again` | white | |
| ST-21 | `No transport` (links dialog) | `no_transport` | white | |

Green was kept for success so that `Running` could not be mistaken for
`Succeeded`; the quiet fill now tells them apart, as the web view's pills do.
ST-05 and ST-06 share one setting; their text tells them apart. ST-11 and
ST-15 have one text but separate settings, because they mean different things.
ST-19 is drawn as `On hold`, and ST-20 and ST-21 as `Disconnected`, each with
its own setting; `Pair again` and `No transport` show only in the links dialog's STATE column, where
`Linked` takes the default foreground
([#838](https://github.com/jackgeek/climon2/issues/838)).

Only the label's own cells take the colour, wherever the label appears: the
sessions drawer, the band or status bar, the Delete confirmation and the
links dialog. Every label, whatever its style, is drawn with one space on
each side in the same style (` Running `), so all labels have one shape and a
column of labels is two cells wider than its longest label. The
session's title and other columns keep the default colours. One other thing
takes a state's colour, without its style: in the header's
[links slot](../for-humans/behaviour/monitor/chrome.md#the-links-slot), the
mark of a relay whose link is down is in the colour of `Link lost`
([#1211](https://github.com/jackgeek/climon2/issues/1211)).

### Bright black is for lines

Bright black, index 8, is too dark to read on many dark themes and too pale on
many light ones. So the TUI uses it only for lines: separators, the frames of
a session with no colour, the chrome-off edge, the dialog line and scroll bar
track where their RGB mixes cannot be made, and the overflow and notice
toasts' borders. Text the user reads (machine names, field labels,
table headings, reasons, the palette's key column) uses the default
foreground; headings are bold, and an unavailable palette entry is italic.

A black or bright black session's name and titles are one exception: they
are bright black text ([colour](annotations.md#colour)), and take the check
below as the state labels do. The machine on a small sessions drawer row,
plain bright black text, is another.

The state labels left bright black (`Starting`, `Awaiting resources`,
`On hold`, the link's `Disconnected`, `Relay full`, `Removing`) are text.
`Disconnected` and `Pair again` are white by default since the 2026-12-18
amendment, so the check below no longer covers them. When the TUI knows the RGB
values of bright black and the background, it checks their contrast ratio.
Below WCAG's 4.5:1 for normal text it draws those labels in the default
foreground instead. That is still an ANSI resting colour. Without the RGB
values it keeps bright black. The check applies only to a state left at its
default colour.

## Animation without RGB values

With animations on but RGB values unknown, a toast's border still draws and
erases, because that uses no colour. Its fade is a single step from its colour
to nothing. The TUI never uses dim, which can make text unreadable.

## Monochrome

With `tui.color` set to `"never"`, or the `NO_COLOR` environment variable set
to a nonempty value, the TUI uses no colour, no fill, no brightened fill and
no backdrop. Each state's `bold` and `inverted` still apply, so of the labels
only `Needs attention` stands out, inverted and bold; the machine chip and the
highlight stay reversed. Colour transitions are not attempted.

## Settings

The settings live in a top-level `tui` section of `config.toml`, shared by the
monitor and, later, the relay's TUI. Config keys spell it `color`; prose spells
it colour.

```toml
[tui]
animations = true   # false: nothing moves
color = "auto"      # "auto" | "never"

[tui.theme.status]
needs_attention    = { color = "yellow", bold = true, inverted = true }
acknowledged       = { color = "cyan" }
running            = { color = "green", fill = true }
idle               = { color = "white" }
failed             = { color = "red" }
succeeded          = { color = "green" }
starting           = { color = "bright-black" }
awaiting_resources = { color = "bright-black" }
unavailable        = { color = "red" }
disconnected       = { color = "white" }
link_lost          = { color = "red" }
on_hold            = { color = "bright-black" }
upgrade            = { color = "magenta" }
link_disconnected  = { color = "white" }
dialling           = { color = "white" }
terminating        = { color = "red" }
removing           = { color = "bright-black" }
relay_full         = { color = "bright-black" }
pair_again         = { color = "white" }
no_transport       = { color = "white" }
```

Each state takes `color`, `bold`, `inverted`, `italic` and `fill`; a missing
one takes the default above.

### Other elements

Every other themed element takes the same shape, `{ "color", "bold",
"inverted", "italic", "fill", "brighten" }`, with anything missing taking its
default. There is no separate background colour: `inverted` keeps the
background following the theme, where a fixed background would break
switching between light and dark, and `fill` and `brighten` derive theirs
from the theme's own colours.

```toml
[tui.theme.drawer]
highlight  = { brighten = true, inverted = true } # the browsing cursor
selected   = { color = "bright-black", bold = true } # frame colour when the session has none; bold title
title      = { bold = true }                    # the sessions list's title
separator  = { color = "bright-black" }         # the small drawer's rules
background = "auto"                             # chrome off only: the tint, or a colour

[tui.theme.palette]
match       = { color = "yellow", bold = true } # the typed letters within each name
highlight   = { brighten = true, inverted = true }
keys        = { color = "default" }             # the key column
unavailable = { italic = true }                 # with its reason

[tui.theme.machine]                             # the machine chip
inverted = true

[tui.theme.bar]                                 # the header, on the band or the status bar
control = { color = "default" }
mode    = { color = "cyan" }                    # bold too while the prefix waits
error   = { color = "red" }                     # the session's own error, never a notice
```

Before the 2026-12-18 amendment `drawer.highlight` and `palette.highlight`
were `{ inverted = true }`, and `drawer.selected` was magenta, the colour of
the `▌` marker the selected row's frame replaced.

Where the `color` of `palette.match`, `palette.keys`, `palette.unavailable` or
a `bar` element is `default`, the text keeps its row's colour. An inverted
`palette` element on a reversed highlight is drawn the other way about, so it
still stands apart. The rules inside dialogs are part of the dialog's line, so
`drawer.separator` does not style them.

Toast borders are under `theme.toast` ([toasts](toasts.md#border-colour)).
The session frame and the selected row's frame have no colour setting of
their own: they follow the selected session's colour, and
`drawer.selected` without one. The selected row's title takes only the
`bold` and `italic` of `drawer.selected`, so that it never looks like a
machine chip. Dialog lines never follow it: they are the
gray of [resting colours](#resting-colours-and-moving-colours).

### Fill and brighten

Two boolean style keys, both `false` unless an element's default sets them:

- `fill` draws the text in its colour on that colour mixed 30% into the
  terminal's background: a quiet fill. `inverted` wins over `fill`.
- `brighten` draws the cells on the terminal's background moved 22% toward
  its foreground, every character keeping its own colour. While it is drawn,
  `inverted` is ignored; where it cannot be drawn, `inverted` is used.

Neither is drawn without the colour replies or 24-bit colour, or in
[monochrome](#monochrome). Under the brightened highlight, a
`Needs attention` label and a filled label brighten with the row. A file
without the keys keeps working. The 22% and 30% are the prototype's values.

`drawer.separator` gets the same contrast check as the
[bright black labels](#bright-black-is-for-lines): below 4.5:1 against the
background, it uses the default foreground instead.

A session's own [colour](annotations.md#colour), chosen in the annotations
editor, paints its name and, while it is selected, its label in the band or
status bar, the session frame and the selected row's frame; it never changes
a status label or a dialog's line. A black session's text is bright black,
its lines black.

A colour is one of:

- `default`;
- an ANSI name: `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`,
  `white`, or `bright-` followed by one of those;
- a 256-colour index, `"color(<0-255>)"`;
- an RGB value, `"#rrggbb"`. It does not follow the theme, but it animates
  without a query.

The rules of the rest of the file apply: it is read once before the terminal
changes, a missing field takes its default, and an unknown colour or a wrong
type stops start-up with an error naming the key. There is no live reload.
