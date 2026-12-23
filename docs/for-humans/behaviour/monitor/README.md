# Monitor

Agreed specifications of the monitor: what it shows, how it starts, stops and
fails, the resources it may use, and the evidence a release needs before it
ships.

**Audience:** Contributors.

## Shared terms

The monitor lists the sessions it tracks in the
[sessions drawer](sessions-drawer.md) on the left of the screen, which the user
opens to pick one. The drawer replaced the
[selector](../../../../GLOSSARY.md#attachment-and-control), an overlaid list
that several of these pages still take rules from. Showing a session's terminal to the
user is [viewing](../../../../GLOSSARY.md#status-and-attention) it; typing into
it requires holding [control](../../../../GLOSSARY.md#attachment-and-control)
of that session.

## Contents

| Document | Purpose |
|---|---|
| [selector.md](selector.md) | The selector that the sessions drawer replaced: the rules other pages still take from it, and how attention is presented. |
| [sessions-drawer.md](sessions-drawer.md) | The sessions drawer: small, collapsed, and large as the sessions list. |
| [keys.md](keys.md) | Commands, key modes, moving between areas with Tab, the command palette and the key bindings screen. |
| [toasts.md](toasts.md) | Where toasts appear, how they look, and the bell toggle. |
| [annotations.md](annotations.md) | The annotations editor, under the session's frame beside the sessions drawer, to edit a session's name, colour and note. |
| [saved-files.md](saved-files.md) | The preferences and saved key bindings files the monitor writes. |
| [chrome.md](chrome.md) | The band, the status bar, the session frame, dialogs, read-only history, the host's title and hiding drawers. |
| [text-selection.md](text-selection.md) | Selecting a session's text with the mouse, copying it to the host's clipboard, and Snapshot mode. |
| [links-dialog.md](links-dialog.md) | The links dialog, where the user pairs and manages relays, and its relay commands. |
| [lifecycle.md](lifecycle.md) | How the monitor starts, exits and handles failure. |
| [operational-limits.md](operational-limits.md) | The `monitor.limits` settings: memory, history, queues and admission. |
| [acceptance.md](acceptance.md) | The scenarios and evidence a release must pass before it is qualified. |
