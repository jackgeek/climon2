# Monitor library seams for the redesign

Decided 2026-12-10 on [#618](https://github.com/jackgeek/climon2/issues/618)
(map [#604](https://github.com/jackgeek/climon2/issues/604)). Presence is
built (#847); the other seams are not yet.
The redesigned TUI needs the monitor library to offer more, and keeps some
work for itself. The decisions are published in three places:

- **The library's contract**, seam by seam: presence (`Covered`, `Glanced`,
  `Viewed`), status state values, toast kinds, notices and requeue, the bell,
  the command registry and key resolver, the scored matcher and the drawer
  search string, and annotations. In
  [`crates/climon2-monitor/README.md`](../../crates/climon2-monitor/README.md#seams-for-the-redesigned-tui-618-decided-not-yet-built).
- **The moves across the seam**: notices, the bell, key bindings, consumer
  commands, the key resolver and availability, each with its reason. In
  [ADR 0011, "Amended 2026-12-10"](../adr/0011-monitor-library-and-client-embedding.md#amended-2026-12-10).
- **The TUI's side**: which surface sets which presence, consumer commands
  handled exhaustively, what the TUI owns (preferences, animation, layers,
  when to resize, the canvas origin offset, the `tui` settings and the
  palette's recent list), and the web-only gaps raised but undecided. In
  [Integrating a new design](monitor-ui.md#seams-decided-for-the-redesign).

The annotations ADR was renumbered from 0012 to
[0015](../adr/0015-session-annotations-live-in-the-session-daemon.md), so
that ADR 0012 is only
[the browser as a disposable renderer](../adr/0012-browser-as-disposable-renderer.md).
