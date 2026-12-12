# climon2 TUI design

Decisions for the redesigned terminal interface (TUI). The monitor adopts it
first; the relay's TUI later takes the same style, palette and settings.

These files record what the owner has decided. They are a design, not a
description of shipped behaviour: the current interface is inventoried in
[`monitor-ui.md`](monitor-ui.md), and the session states the design
colours are listed, with their `ST-` IDs, in
[session status](../for-humans/behaviour/session-status.md#states-as-the-monitor-shows-them).

| File | Decides |
|---|---|
| [HANDOFF.md](HANDOFF.md) | For the agent who builds the design: when to start, what to amend first, open conflicts, order of work, and when it is done. |
| [monitor-ui.md](monitor-ui.md) | Inventory of today's monitor interface and how to wire a new design into the code. |
| [drawers.md](drawers.md) | The status and sessions drawers, chrome on and off, their states, layout, focus, animation and settings. |
| [keyboard.md](keyboard.md) | The two key modes, commands and default keys, the kitty keyboard protocol, the command palette, the key bindings screen and remapping. |
| [annotations.md](annotations.md) | The annotations editor: a session's name, colour and note, where they are kept, and where they show. |
| [terminal-queries.md](terminal-queries.md) | The host queries, their timing and replies, the kitty keyboard flag and re-encoding keys for sessions. |
| [layers.md](layers.md) | The z order of every element, and how the mouse and animation follow it. |
| [toasts.md](toasts.md) | Where toasts appear, their margin, border colours and settings. |
| [glossary-changes.md](glossary-changes.md) | The terms the redesign adds to, changes in and removes from the glossary. |
| [library-seams.md](library-seams.md) | What the monitor library adds for the redesign and what the TUI keeps, pointing at where each is published. |
| [colours.md](colours.md) | The palette, the colour and style of every session state, colour queries, animation colour rules, monochrome, and the `tui` theme settings. |
