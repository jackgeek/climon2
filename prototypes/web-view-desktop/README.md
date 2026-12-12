# PROTOTYPE: the web view on a wide screen

Throwaway. It answers one question for
[Shape the web view's layout in a desktop browser](https://github.com/jackgeek/climon2/issues/916):
how the web view is laid out and driven on a wide screen with a hardware
keyboard and a mouse. Behaviour is the redesigned TUI's; nothing here is
production code.

Three variants of one page, switched with `?variant=A`, `B` or `C`, or the
yellow pill on the right edge. In the pill, `⌨ keyboard` / `☝ touch` pretends
the device is touch-primary (a tablet): the key row appears and the key
bindings screen becomes view-only. `⚡` raises a toast; `ⓘ` shows the page's
state and what this device reports for the layout tests.

| Variant | Layout |
|---|---|
| A | The TUI's shape: status drawer on top (status bar with chrome off), a small sessions drawer that narrows the session, a large one that covers it, the palette under the drawer, annotations as the drawer grown downward, toasts bottom right |
| B | The phone layout, widened: status strip at the bottom, every panel a bottom sheet with its search at the bottom, one covering sessions list, toasts at the top, no chrome to toggle |
| C | A desktop app: a permanent sessions sidebar that collapses to a rail of dots, a header with a toolbar, the palette as a centred dialog, annotations as a drawer under the session (not modal, shortens the session; the note fills the drawer and cannot be resized), toasts top right |

Real: xterm.js 6.0.0 (from `../web-view-mobile/vendor`), key routing in Direct
and Prefixed mode from the hardware keyboard, capturing a key on the key
bindings screen, mouse selection with a Copy button. Fake: the sessions,
events, and the "shell", which echoes the bytes a session would receive.

Try: `Ctrl+P`, `Ctrl+S` (then arrows, Enter, Esc), `Ctrl+G`, `Alt+Down`,
`Ctrl+]` then `D`, `H`, `K` or `?`; in the palette, `Toggle chrome`. On the key
bindings screen press Enter on a row, then `Ctrl+R`, then try `Ctrl+T`.

## Run

```sh
python3 -m http.server -d prototypes 8916 --bind 127.0.0.1
```

Then open `http://127.0.0.1:8916/web-view-desktop/?variant=A`.

`?do=` runs commands and keys after load, for screenshots:
`?variant=A&do=sessions.focus,key:Ctrl%2Bg`.
