# Monitor

Agreed specifications of the monitor: what it shows, how it starts, stops and
fails, the resources it may use, and the evidence a release needs before it
ships.

**Audience:** Contributors.

## Shared terms

The monitor's [selector](../../../../GLOSSARY.md#attachment-and-control) is
an overlaid list of the sessions it tracks, which the user opens to pick one. Showing a session's terminal to the
user is [viewing](../../../../GLOSSARY.md#status-and-attention) it; typing into
it requires holding [control](../../../../GLOSSARY.md#attachment-and-control)
of that session.

## Contents

| Document | Purpose |
|---|---|
| [selector.md](selector.md) | The selector, its keys and help, and how attention is presented. |
| [sessions-drawer.md](sessions-drawer.md) | Planned: the sessions drawer that replaces the selector in the redesigned interface. |
| [keys.md](keys.md) | Planned: commands, key modes, moving between areas with Tab, the command palette and the key bindings screen in the redesigned interface. |
| [toasts.md](toasts.md) | Planned: where toasts appear, how they look, and the bell toggle in the redesigned interface. |
| [annotations.md](annotations.md) | Planned: the annotations editor, under the session's frame beside the sessions drawer, to edit a session's name, colour and note in the redesigned interface. |
| [saved-files.md](saved-files.md) | Planned: the preferences and saved key bindings files the redesigned monitor writes. |
| [chrome.md](chrome.md) | Planned: the band, the status bar, the session frame, dialogs, read-only history, the host's title and hiding drawers in the redesigned interface. |
| [text-selection.md](text-selection.md) | Planned: selecting a session's text with the mouse, copying it to the host's clipboard, and Snapshot mode in the redesigned interface. |
| [links-dialog.md](links-dialog.md) | The links dialog, where the user pairs and manages relays; its redesigned look and relay commands are planned. |
| [lifecycle.md](lifecycle.md) | How the monitor starts, exits and handles failure. |
| [operational-limits.md](operational-limits.md) | The `monitor.limits` settings: memory, history, queues and admission. |
| [acceptance.md](acceptance.md) | The scenarios and evidence a release must pass before it is qualified. |
