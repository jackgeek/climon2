# Layers

The order in which the TUI's elements stack, as a z value: a higher value is
drawn over a lower one. Decided with the owner on 2026-11-29, and amended by
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455)
(2026-12-18): the status drawer became the one-row band,
the annotations editor resizes the session, the large sessions drawer is a
dialog, dialogs darken what is below them, and a click outside a dialog
closes it.

## Z values

| z | Elements |
|---|---|
| 0 | The session canvas, with the take control screen, the no-content text, `Older history is not shown` and a text selection's fill |
| 1000 | The chrome round the session: the band, the session frame with its read-only history tab and drawer focus cue, the small or collapsed sessions [drawer](drawers.md), and the annotations editor |
| 1500 | Full panels: the sessions list (the large sessions drawer), the [key bindings screen](keyboard.md#key-bindings-screen) and the links dialog with its forms |
| 2000 | The [command palette](keyboard.md#command-palette) |
| 2500 | Confirmations: Delete, replacing a binding, Reset all, Forget the relay |
| 3000 | Toasts |
| 10000 | Screens that replace everything: the exit screen and the too-small screen |

Values are whole numbers, spaced so a future element can take a free value
between two others. They are design constants, not settings; adding an element
updates this table in the same change.

Elements with the same value never overlap. The chrome shares 1000 because
none of it covers the session or another part: the band sits above, the small
or collapsed drawer beside, and the annotations editor under the session
frame, beside the drawer, each shrinking the session instead. The read-only
history tab and the drawer focus cue sit in the frame's edges, so they cover
no output. (Before the amendment the top drawer was the three-row status
drawer, and the annotations editor was that drawer grown downward over the
session, as the
[owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)
set.) Notices such as `No sessions need attention` are drawn in the header's
error slot, so they are part of the band and have no layer of their own.

Everything from 1500 to 2500 is a dialog: modal, and drawn over a
**backdrop** that darkens every cell below it 50% toward black, 40% behind a
confirmation, where the host reported its colours and takes 24-bit colour. A
dialog over a dialog darkens the first again. Toasts, above, are not
darkened. [Snapshot mode](../for-humans/behaviour/monitor/text-selection.md#snapshot-mode)
freezes the picture of every layer as it was; toasts raised meanwhile wait
until it ends. Wherever the control slot does not show `Snapshot` whole, its
marker is drawn over that picture last, above every layer.

The palette sits above the panels so it can always be opened over them. A
confirmation sits above whatever opened it, the palette included. Nothing is
drawn over the screens at 10000, not even toasts.

## Toasts over dialogs

A toast is never placed over the buttons of an element below it, so a click
meant for a button cannot land on the toast and dismiss it instead. See
[toasts](toasts.md#keeping-clear).

## Mouse

- A click or wheel event goes to the topmost element under the pointer.
- While a dialog is open, a click outside the topmost one closes it and does
  nothing else: for a confirmation it is Cancel, and a form (a links form, or
  a key being captured) stays open. Toasts can still be clicked away.
- The wheel over the backdrop does nothing and does not close the dialog.
- The annotations editor is modal only while it holds the keys: a click in
  the session or on a drawer row saves the focused field and gives the keys
  back, and the editor stays open. Not built yet ([#1495](https://github.com/jackgeek/climon2/issues/1495)): today it is
  modal until it closes.

## Animation

An element keeps its z while it slides or fades. A drawer's fade of the cells
it covers applies only to cells of lower layers. When several elements animate
at once, each is drawn at its own z in every frame.
