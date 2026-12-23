# climon2 TUI design

Decisions for the terminal interface (TUI). The monitor has adopted it; the relay's TUI later takes the same style, palette and settings.

These files record what the owner has decided. The monitor has all of it but
the annotations editor holding the keys only while focused ([#1495](https://github.com/jackgeek/climon2/issues/1495)), its
Revert cue, colour preview and silent limits ([#1496](https://github.com/jackgeek/climon2/issues/1496)), and moving between
areas inside the interface ([#1500](https://github.com/jackgeek/climon2/issues/1500)). The
[monitor specifications](../for-humans/behaviour/monitor/README.md) say what
ships, and hold where a file here differs. The interface before the redesign is
inventoried in [`monitor-ui.md`](monitor-ui.md), and the session states the design
colours are listed, with their `ST-` IDs, in
[session status](../for-humans/behaviour/session-status.md#states-as-the-monitor-shows-them).

| File | Decides |
|---|---|
| [HANDOFF.md](HANDOFF.md) | How the design was handed over to be built. Kept as a record. |
| [monitor-ui.md](monitor-ui.md) | Inventory of the interface before the redesign, and how to wire a new design into the code. |
| [drawers.md](drawers.md) | The band and the sessions drawer, chrome on and off, their states, layout, focus, animation and settings. |
| [keyboard.md](keyboard.md) | The two key modes, commands and default keys, the kitty keyboard protocol, the command palette, the key bindings screen and remapping. |
| [annotations.md](annotations.md) | The annotations editor: a session's name, colour and note, where they are kept, and where they show. |
| [terminal-queries.md](terminal-queries.md) | The host queries, their timing and replies, the kitty keyboard flag and re-encoding keys for sessions. |
| [layers.md](layers.md) | The z order of every element, and how the mouse and animation follow it. |
| [toasts.md](toasts.md) | Where toasts appear, their margin, border colours and settings. |
| [glossary-changes.md](glossary-changes.md) | The terms the redesign adds to, changes in and removes from the glossary. |
| [library-seams.md](library-seams.md) | What the monitor library adds for the redesign and what the TUI keeps, pointing at where each is published. |
| [colours.md](colours.md) | The palette, the colour and style of every session state, colour queries, animation colour rules, monochrome, and the `tui` theme settings. |
