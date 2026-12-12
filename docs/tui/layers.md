# Layers

The order in which the TUI's elements stack, as a z value: a higher value is
drawn over a lower one. Decided with the owner on 2026-11-29.

## Z values

| z | Elements |
|---|---|
| 0 | The session canvas, with the placeholder, the no-content text and the recovery banner (`Reconnecting...`, `Not reconnecting: <reason>`, `Session no longer exists`) |
| 1000 | [Drawers](drawers.md): top, left and bottom |
| 1500 | Full panels: the [key bindings screen](keyboard.md#key-bindings-screen) and the links dialog with its forms |
| 2000 | The [command palette](keyboard.md#command-palette) |
| 2500 | Confirmations: Delete, replacing a binding, Reset all, Forget the relay |
| 3000 | Toasts |
| 10000 | Screens that replace everything: the exit screen and the too-small screen |

Values are whole numbers, spaced so a future element can take a free value
between two others. They are design constants, not settings; adding an element
updates this table in the same change.

Elements with the same value never overlap. The drawers share 1000 because the
sessions drawer never covers the status drawer, nor the annotations editor,
which is the status drawer or bar grown downward; an open sessions drawer
starts below the editor ([owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)). Notices such as
`No sessions need attention` are drawn in the status drawer's error slot, so they
are part of it and have no layer of their own.

The palette sits above the panels so it can always be opened over them. A
confirmation sits above whatever opened it, the palette included. Nothing is
drawn over the screens at 10000, not even toasts.

## Toasts over dialogs

A toast is never placed over the buttons of an element below it, so a click
meant for a button cannot land on the toast and dismiss it instead. See
[toasts](toasts.md#keeping-clear).

## Mouse

- A click or wheel event goes to the topmost element under the pointer.
- While a modal element is open (the large sessions drawer, the annotations editor,
  a panel, the palette or a confirmation), clicks on elements below it are
  ignored, except that toasts can still be clicked away.
- Clicking outside a modal element does not close it; Escape does.

## Animation

An element keeps its z while it slides or fades. A drawer's fade of the cells
it covers applies only to cells of lower layers. When several elements animate
at once, each is drawn at its own z in every frame.
