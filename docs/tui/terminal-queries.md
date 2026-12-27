# Host queries and the keyboard protocol

What the TUI asks its host terminal at start-up, how it tells the replies from
typed keys, and how it uses the kitty keyboard protocol. Decided with the owner
on 2026-11-30 in
[Amend the host-query and keyboard-protocol rules](https://github.com/jackgeek/climon2/issues/608),
from the
[terminal findings](https://github.com/jackgeek/climon2/blob/research/monitor-ui-terminals/docs/research/monitor-ui-terminals.md).
The amended rules are published in acceptance scenarios TRM-02 and INP-02 and
in `docs/for-humans/protocol/terminal-integration.md`.

A **host query** is a query the TUI sends its host for itself. It never sends
one on a session's behalf, and no session byte causes one.

## The queries

In one write, the same one that enters the alternate screen, the TUI sends:

1. OSC 4 for indexes 0 to 15, OSC 10 and OSC 11, for the
   [colours](colours.md#querying-the-terminals-colours);
2. `CSI ? u`, the kitty keyboard protocol query;
3. `CSI ? 1036 $ p`, which asks whether Alt sends Escape (see
   [Alt sends Escape](#alt-sends-escape));
4. `CSI c`, primary device attributes, last.

The colour queries are sent whenever colour is on, and left out only with
`tui.color` `"never"` or `NO_COLOR` set. Until
[#1455](https://github.com/jackgeek/climon2/issues/1455) they were also left
out with `tui.animations` false and `tui.theme.drawer.background` set to a
colour; the [contrast check](colours.md#querying-the-terminals-colours) and
the look #1455 adds need them at rest too. The kitty, Alt and
primary device attributes queries are always sent; no setting turns them off.
The queries go once per run.

## Waiting

Nothing waits for the replies. The first frame paints at once in resting ANSI
colours. What needs a reply starts when it arrives, if it arrives before the
wait ends: colour transitions, the
[contrast check](colours.md#bright-black-is-for-lines) and the
kitty flag. If the contrast check changes a muted colour, the screen repaints
once.

The primary device attributes reply means every other reply has arrived. With
no such reply, waiting ends after 1 second, which is not configurable. Anything
unanswered by then is unsupported for the whole run.

The wait does hold back one thing: handing the host back. A TUI that exits
during the wait, as one that fails at start-up does, first reads and drops
host input until the wait ends. A reply arriving after the host was handed
back would reach the shell as typed input, which the terminal echoes
([#1044](https://github.com/jackgeek/climon2/issues/1044)).

## Replies and typed keys

Each reply has a shape no key produces: an OSC 4, 10 or 11 string,
`CSI ? <flags> u` or `CSI ? … c`. The input router recognises them at any time
and drops them, so a late reply is swallowed rather than reaching a session or
a shortcut. Keys typed while the TUI waits are routed at once, never held back.

## The kitty flag

When `CSI ? u` is answered, the TUI pushes `CSI > 1 u` (disambiguate only)
right after entering the alternate screen, and pops it with `CSI < u` before
leaving it, in every release path: normal exit, the panic and signal release,
and every screen that hands the terminal back. It never asks for all keys as
escape codes or for key-release events.

A session gets exactly the bytes the host would have sent without the flag,
honouring the session's cursor and keypad modes: `Ctrl+Shift+S` becomes `0x13`
and Escape becomes `ESC`. Sessions never get the kitty protocol; a session that
asks for it gets the daemon's answer, and its request never reaches the host.

On a kitty host the TUI can tell Escape from Alt and uses the distinction
(INP-02); on a legacy host the accepted ambiguity stays.

## Alt sends Escape

xterm in a UTF-8 locale drops Alt by default, so `Alt+T` arrives as `T` and
`Alt` key bindings never fire. When the reply to `CSI ? 1036 $ p` says the
mode is reset (`CSI ? 1036 ; 2 $ y`), the TUI sends `CSI ? 1036 h` with the
kitty push and `CSI ? 1036 l` with the kitty pop, in every release path. Any
other reply, or none, leaves the mode alone. With the mode set, a session
receives `Alt` keys as Escape and the key, as most terminals send them, rather
than without the Alt the host would have dropped.

## Hosts that answer less

What the TUI draws and which keys it takes depend only on the replies that
arrive, never on `TERM`, `TERM_PROGRAM` or which multiplexer it runs in. It
reads `TERM_PROGRAM` and the multiplexers' variables for one thing: whether to
share the [tip about VS Code's terminal](../for-humans/behaviour/monitor/toasts.md#tips)
([#2082](https://github.com/jackgeek/climon2/issues/2082)).

- **No RGB values:** no colour transitions and no contrast check; a toast's
  fade is a single step.
- **No kitty protocol:** legacy keys. The key bindings screen says
  `Legacy keys`, and remapping `Ctrl+Shift+S` shows "Your terminal sends this
  as Ctrl+S".
- **tmux:** answers the colour queries itself and ignores `CSI ? u`, so the TUI
  gets legacy keys there.

The colours are a snapshot taken at start-up. A host theme change is not
followed (see the map's Not yet specified).

## Ordinary attach

`c2 attach` sends no host queries and never switches the flag on. Its
take-control key, `t`, works with legacy keys.
