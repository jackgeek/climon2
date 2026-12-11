# Toasts

Where toasts appear and how they look. Decided with the owner on 2026-11-29.
What raises a toast, its deduplication, the queue and dismissal are unchanged
from today's monitor (`toast-01` to `toast-10` in
[monitor-ui.md](monitor-ui.md)); this file changes only what follows.

## Position

`tui.toast.position` places the toast at one of nine spots: `top-left`,
`top-middle`, `top-right`, `center-left`, `center-middle`, `center-right`,
`bottom-left`, `bottom-middle` or `bottom-right` (the default, as today).

The spot is measured in the session's **viewport**: the host minus the top
drawer and minus a small sessions drawer, which shrinks the session. Drawers
that cover the session (the large sessions drawer, and the annotations editor
grown from the status drawer, per the [owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)), the
palette and panels do not move it: the toast is drawn over them at z 3000
([layers](layers.md)), so a position always means the same spot over the
session.

For `middle` and `center`, an odd cell left over goes to the right or the
bottom. The toast is the widest line plus 4 wide, at most 40% of the
viewport's width.

## Margin

A toast keeps a gap from the viewport's edges, set by
`tui.toast.margin: { "rows": 1, "columns": 2 }`; two columns look about as wide
as one row is tall. When the viewport cannot fit the toast with its margin,
the margin shrinks first; only when the toast still does not fit does it wait,
as today.

## Keeping clear

There is no reserved toast lane any more. A toast never covers a confirmation
box, the palette's query line, the capture prompt or the focused annotations
field; it moves one row at a time away from its edge until clear, or waits.
The full rules, including layout changes under a shown toast, toasts that are
not about a session and the bell, are in the
[toasts specification](../for-humans/behaviour/monitor/toasts.md).

## One at a time

One toast shows at a time, with today's queue of three and the overflow toast
`More events occurred. Check sessions list`.

## Border colour

| Raised by | Border | Setting |
|---|---|---|
| Attention | ST-01's colour, yellow | `theme.status.needs_attention` |
| A failed outcome | ST-05's colour, red | `theme.status.failed` |
| A succeeded outcome | ST-07's colour, green | `theme.status.succeeded` |
| A clipboard copy | cyan | `theme.toast.copy` |
| The overflow toast | bright black | `theme.toast.overflow` |
| A notice shown while drawers are hidden | bright black | `theme.toast.notice` |
| The first-run hint | magenta | `theme.toast.hint` |

A border uses only the colour, never the state's bold or inverted style. A
session with its own [colour](annotations.md#colour) has its name drawn in
that colour in the toast's text; the border keeps the colour above.

## Animation

The border still draws clockwise from the top-left, wherever the toast is. The
fade goes from the border colour to the background colour when their RGB
values are known, and otherwise follows the one-step rule in
[colours](colours.md#animation-without-rgb-values). The timings are the
`toast_*` values in `tui.animation_ms` ([drawers](drawers.md#settings)).

## Bell

"Toggle bell" (palette only) turns the bell on or off and saves it in
`monitor-preferences.toml`; `monitor.bell` is removed. Only attention and
final-outcome toasts ring.

## Unchanged

Dismissal is still a click on the toast, Enter, or the attention jump on its
session. A toast covering the session's cells still stops the session counting
as viewed, which the centre positions make more likely.

## Settings

```toml
[tui.toast]
position = "bottom-right"
margin = { rows = 1, columns = 2 }

[tui.theme.toast]
copy     = { color = "cyan" }
overflow = { color = "bright-black" }
notice   = { color = "bright-black" }
hint     = { color = "magenta" }
```

Each margin value is 0 to 10.
