# What runs in the tmux.app playground?

Research for [#2499](https://github.com/jackgeek/climon2/issues/2499) on the
[phone-first demo map](https://github.com/jackgeek/climon2/issues/2497).

**The playground simulates both tmux and the shell in JavaScript.** It
demonstrates how to guide someone through a local model, not how to port a
native terminal multiplexer to the browser.

## Observed in the published sources, 2026-12-26

The [homepage’s Try button](https://tmux.app/#playground) targets an inline
playground. The line numbers below refer to the [deferred playground
script](https://tmux.app/js/playground.js?v=20261205), SHA-256
`9fdde9e3fb30f236ce1f5c93cbdfc4666951aee3fa5206daccfd16f539fc2ae8`.
This is a source trace, not a traffic capture or a test on a physical phone.
The publisher can replace that URL’s contents.

- **Display and lifetime** (lines 7–34, 90–135, 183–198, 397–401). A closure holds
  sessions, windows, a pane tree, line buffers and focus. `render` builds
  HTML for the screen and status bar. Detaching changes what is drawn;
  reattaching finds the same in-memory session. Reset reloads the page.
  There is no persistent tmux server behind that continuity.
- **Input** (lines 278–396 and the homepage’s `data-k` buttons). A focusable
  terminal element handles `keydown`. Ctrl+B then `%` reaches `prefixAction`
  and splits a pane. The `%` button can invoke that action directly, even
  without the prefix. Clicking a pane selects it. Printable keys accumulate
  in a buffer; a separate text field also supplies a whole line on Enter.
  Both reach `enter`. The terminal suppresses normal Tab navigation in its
  ordinary key handler; do not infer keyboard accessibility from the buttons.
- **Execution** (lines 219–276, 319–332, 399). `runShell` splits on whitespace
  and dispatches a small vocabulary. `whoami` returns a fixed name, `date`
  reads browser time, `top` sets a flag for periodic redraw, `ssh` explains
  the simulation and unknown commands fail locally. `tmuxCmd` changes the
  model; even `tmux -V` prints a constant. No shell, host files, PTY, Wasm
  module or remote command service is involved in this path.
- **Guide and network** (lines 137–148). `mark` counts distinct actions and
  highlights the next unfinished step. Completion calls `gtag` if present
  with a completion event, not the entered command, and dispatches an event
  handled by the [opt-in script](https://tmux.app/js/optin.js?v=20261205).
  The [page](https://tmux.app/) also references third-party consent, ads,
  analytics and video resources. The command path needs no network round
  trip after loading, but the page is not evidence of offline startup,
  zero telemetry or isolation from other scripts.

Contrast [upstream tmux 3.8’s manual](https://github.com/tmux/tmux/blob/3.8/tmux.1#L56-L95):
clients and server are separate processes communicating over a socket.
[Pane spawning](https://github.com/tmux/tmux/blob/3.8/spawn.c#L478-L574)
uses a pseudo-terminal and executes a program or shell. These are the host
dependencies the playground **omits**, not ones it implements in JavaScript.

## What to borrow for climon2 (recommendations, not decisions)

- Serve the assets locally from Pages. Label the simulated sessions and
  commands; accept a bounded set of responses, explain unsupported input
  and offer help. Keep one in-page session model across phone, wide and TUI
  views. Replace host I/O, not the real rules for
  [control](../adr/0019-control-follows-showing.md) and
  [viewing and deferred acknowledgement](../../GLOSSARY.md#status-and-attention).
  Observe the actual attention transition for guide progress: a jump may
  acknowledge on viewing **before** a reply. Do not clear attention just
  because someone pressed a guide button.
- Start in the phone layout even on desktop. Route taps and keyboard actions
  through the same handlers; keep a keyboard route out of the terminal.
  Follow [WUI-04 and WKEY-05](../for-humans/behaviour/web-monitor/acceptance-interface.md),
  not the playground’s prefix shortcut. Retrigger the episode in place
  rather than reloading and losing other sessions. Show a labelled local
  notification preview, not a claim of [Web Push](../adr/0020-notifications-use-web-push.md).
- Verify the distinction: after loading static assets, deny further requests
  and sockets and run the episode by touch and keyboard across views. Check
  control, acknowledgement and preserved output, then replay. This example
  does **not** establish whether climon2’s real rendering and state logic
  can run unchanged in Wasm. Keep production [presentation](../adr/0012-browser-as-disposable-renderer.md),
  [transport](../adr/0017-web-monitor-serves-plain-http-on-loopback.md) and
  [trusted code](../adr/0021-web-view-runs-only-its-own-code-and-xterm-js.md)
  decisions intact.

## Reuse boundary

[tmux.app’s terms](https://tmux.app/terms/) grant ISC terms for specified
published materials, exclude third-party material and request a backlink
for substantial guide republication. They do not unambiguously name the
playground application bundle. [Upstream tmux’s ISC notice](https://github.com/tmux/tmux/blob/3.8/COPYING)
requires retaining copyright and permission notices in copies; it does not
license an independent site. Borrow the interaction ideas only. No site
code, text, branding or assets are needed.
