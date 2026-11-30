# Colours

How the TUI uses colour. Decided with the owner on 2026-11-29.

## Palette

The TUI uses the terminal's own colours, so it follows the user's theme:

- the default foreground and background;
- the eight normal ANSI colours, indexes 1 to 7, and bright black, index 8,
  the theme's muted colour.

It never uses index 0 as "the background colour": only some themes (Omarchy's,
for one) map index 0 to the background. Defaults use no other bright variant
(9 to 15), no 256-colour index and no RGB value. A user may choose any of them
in the [settings](#settings).

## Resting colours and moving colours

Every cell at rest uses an ANSI colour or a default, so a theme change in the
terminal recolours it at once. RGB values are used only while something moves,
the toast fade-in and fade-out and later transitions, and for one resting
exception: the [drawer tint](#the-drawer-tint) with chrome off.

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

The TUI does not query colours when nothing needs RGB values: in
[monochrome](#monochrome), or with animations off (`tui.animations` false) and
`theme.drawer.background` set to a colour rather than `"auto"`. The
[drawer tint](#the-drawer-tint) needs them whenever chrome may be turned off,
which can happen at any time.

## The drawer tint

With chrome off, drawers have no borders, so each one, the status bar included,
sits on a background that sets it apart from the session. By default
(`theme.drawer.background` `"auto"`) it is the queried default background
blended 8% toward the queried default foreground, per channel: lighter on a
dark theme, darker on a light one. Any other colour in that setting is used as
given. This is the one resting use of an RGB value; it goes stale when the
terminal's theme changes, until the monitor restarts.

When `"auto"` cannot be made (the terminal did not answer OSC 10 or 11, or in
monochrome), side drawers draw a one-cell `│` edge in bright black against the
session instead, and the status bar is drawn in reverse video.

## Session state colours

Each state's label has a colour, and may be bold or **inverted**. Inverted
means the state's colour is the background and the terminal's background
colour is the text. The TUI draws it as the colour as foreground plus reverse
video (SGR 7), so it needs neither index 0 nor a queried background.

Live daemon statuses are plain text in their colour. Every other state is
inverted: the final outcomes, the not-connected labels, the link-down labels
and the Delete labels.

| ID | Label | Setting key | Colour | Style |
|---|---|---|---|---|
| ST-01 | `Needs attention` | `needs_attention` | yellow | bold |
| ST-02 | `Acknowledged` | `acknowledged` | cyan | |
| ST-03 | `Running` | `running` | blue | |
| ST-04 | `Idle` | `idle` | default | |
| ST-05 | `Failed (exit <code>)` | `failed` | red | inverted |
| ST-06 | `Failed (signal <number>)` | `failed` | red | inverted |
| ST-07 | `Succeeded` | `succeeded` | green | inverted |
| ST-08 | `Starting` | `starting` | bright-black | inverted |
| ST-09 | `Awaiting resources` | `awaiting_resources` | bright-black | inverted |
| ST-10 | `Unavailable` | `unavailable` | red | inverted |
| ST-11 | `Disconnected` | `disconnected` | bright-black | inverted |
| ST-12 | `Link lost` | `link_lost` | red | inverted |
| ST-13 | `On hold` | `on_hold` | bright-black | inverted |
| ST-14 | `Upgrade` | `upgrade` | magenta | inverted |
| ST-15 | `Disconnected` (link) | `link_disconnected` | bright-black | inverted |
| ST-16 | `Dialling` | `dialling` | cyan | inverted |
| ST-17 | `Terminating` | `terminating` | red | inverted |
| ST-18 | `Removing` | `removing` | bright-black | inverted |

Green is kept for success, so `Running` cannot be mistaken for `Succeeded`.
ST-05 and ST-06 share one setting; their text tells them apart. ST-11 and
ST-15 have one text but separate settings, because they mean different things.

Only the label's own cells take the colour, wherever the label appears: the
sessions drawer, the status drawer or bar, and the Delete confirmation. The
session's title and other columns keep the default colours.

### Muted inverted labels on light themes

Inverted bright black can be unreadable on a light theme, where index 8 is a
pale grey. When the TUI knows the RGB values of bright black and the
background, it checks their contrast ratio. Below WCAG's 4.5:1 for normal
text it draws those labels as inverted default foreground instead. That is
still an ANSI resting colour. Without the RGB values it keeps bright black.
The check applies only to a state left at its default colour.

## Animation without RGB values

With animations on but RGB values unknown, a toast's border still draws and
erases, because that uses no colour. Its fade is a single step from its colour
to nothing. The TUI never uses dim, which can make text unreadable.

## Monochrome

With `tui.color` set to `"never"`, or the `NO_COLOR` environment variable set
to a nonempty value, the TUI uses no colour. Each state's `bold` and
`inverted` still apply, so final outcomes stay inverted and `Needs attention`
stays bold. Colour transitions are not attempted.

## Settings

The settings live in a top-level `tui` section of `config.jsonc`, shared by the
monitor and, later, the relay's TUI. Config keys spell it `color`; prose spells
it colour.

```jsonc
"tui": {
  "animations": true,          // false: nothing moves, and the terminal is not queried
  "color": "auto",             // "auto" | "never"
  "theme": {
    "status": {
      "needs_attention":    { "color": "yellow", "bold": true },
      "acknowledged":       { "color": "cyan" },
      "running":            { "color": "blue" },
      "idle":               { "color": "default" },
      "failed":             { "color": "red",          "inverted": true },
      "succeeded":          { "color": "green",        "inverted": true },
      "starting":           { "color": "bright-black", "inverted": true },
      "awaiting_resources": { "color": "bright-black", "inverted": true },
      "unavailable":        { "color": "red",          "inverted": true },
      "disconnected":       { "color": "bright-black", "inverted": true },
      "link_lost":          { "color": "red",          "inverted": true },
      "on_hold":            { "color": "bright-black", "inverted": true },
      "upgrade":            { "color": "magenta",      "inverted": true },
      "link_disconnected":  { "color": "bright-black", "inverted": true },
      "dialling":           { "color": "cyan",         "inverted": true },
      "terminating":        { "color": "red",          "inverted": true },
      "removing":           { "color": "bright-black", "inverted": true }
    }
  }
}
```

Each state takes `color`, `bold` and `inverted`; a missing one takes the
default above.

### Other elements

Every other themed element takes the same shape, `{ "color", "bold",
"inverted" }`, with anything missing taking its default. There is no separate
background colour: `inverted` keeps the background following the theme, where
a fixed background would break switching between light and dark.

```jsonc
"theme": {
  "drawer": {
    "highlight": { "inverted": true },                 // the browsing cursor
    "selected":  { "color": "magenta", "bold": true }, // marker colour when the session has none; bold title
    "title":     { "bold": true },                     // border titles; their colour follows the border
    "separator": { "color": "bright-black" },
    "background": "auto"                               // chrome off only: the tint, or a colour
  },
  "palette": {
    "match":       { "color": "yellow", "bold": true }, // the typed letters within each name
    "highlight":   { "inverted": true },
    "keys":        { "color": "bright-black" },          // the key column
    "unavailable": { "color": "bright-black" }
  },
  "bar": {                                              // status drawer and chrome-off status bar
    "control": { "color": "default" },
    "mode":    { "color": "cyan" },
    "error":   { "color": "red" }
  }
}
```

Toast borders are under `theme.toast` ([toasts](toasts.md#border-colour)).
Drawer borders and titles have no colour setting: they follow the selected
session's colour, bright black without one. The session's own colour also wins
over `drawer.selected.color` for the `▌` marker.

The muted elements (`drawer.separator`, `palette.keys`,
`palette.unavailable`) get the same contrast check as the
[muted inverted labels](#muted-inverted-labels-on-light-themes): below 4.5:1
against the background, they use the default foreground instead.

A session's own [colour](annotations.md#colour), chosen in the annotations
drawer, paints the drawer borders while it is selected and its name and title;
it never changes a status label.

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
