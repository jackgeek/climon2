# Handoff: building the redesigned TUI

**A record.** The redesign shipped with
[#845](https://github.com/jackgeek/climon2/issues/845), and
[#1455](https://github.com/jackgeek/climon2/issues/1455) amended it since.
[README.md](README.md) says what is left. The instructions below are for the
agent who built it, as they were then.

You are building the monitor's redesigned terminal interface (TUI) from the
decisions in this folder. The owner designed it on 2026-11-29, before the
monitor-links feature (spec [#488](https://github.com/jackgeek/climon2/issues/488))
reached `main`. Its layout is the one this design builds on.

## Before you start

1. **Confirm monitor links have landed.** `feature/monitor-links` must be
   merged into `main` and #488 closed (`gh issue view 488`). If it has not,
   stop and tell the owner: the TUI's crate split, links dialog and link-down
   labels only exist on that branch.
2. **Ask the owner where the work lands.** `AGENTS.md` allows a feature branch
   for a large feature with the owner's permission; this is one. Propose
   `feature/monitor-ui-redo` and wait for the answer.
3. **Rebase this folder's facts onto `main`.** Done on 2026-12-10
   ([#617](https://github.com/jackgeek/climon2/issues/617)):
   [monitor-ui.md](monitor-ui.md) was re-checked against `main` at `6520459e`,
   and its "What changed in the 2026-12-10 refresh" section lists what moved.
   If `main` has moved much since, check the items it names again. Its last
   part, "Integrating a new design", is your map of the crates, seams, rules,
   tests and pitfalls.

## What to read

The design files are the single source of truth. Read them all before
planning; this handoff does not restate them.

| File | Decides |
|---|---|
| [colours.md](colours.md) | Palette, state colours, colour queries, monochrome |
| [drawers.md](drawers.md) | Status and sessions drawers, and the annotations editor (grown from the status drawer, until #1455 moved it under the session); chrome on and off; animation |
| [keyboard.md](keyboard.md) | Key modes, commands, kitty protocol, palette, remapping |
| [annotations.md](annotations.md) | Session name, colour and note, and `annotations-v1` |
| [terminal-queries.md](terminal-queries.md) | Host queries, replies, the kitty flag and key re-encoding |
| [layers.md](layers.md) | Z order, mouse routing, animation layering |
| [toasts.md](toasts.md) | Toast position, margin, border colours |
| [glossary-changes.md](glossary-changes.md) | The terms to apply to `GLOSSARY.md` |
| [monitor-ui.md](monitor-ui.md) | Today's interface, item by item, and how to integrate |

The session states are listed with stable `ST-` IDs in
[session status](../for-humans/behaviour/session-status.md#states-as-the-monitor-shows-them).
The planned settings are in the user guide's
[configuration](../for-humans/guide/configuration.md#the-terminal-interface-tui)
page.

## Specifications to amend first

The design overrides agreed rules. Amend each in a docs change, agreed with
the owner, before the code that depends on it:

- **Done:** the [chrome specification](../for-humans/behaviour/monitor/chrome.md)
  with CHR-01 to CHR-07 and the TRM-03 area rule.
- **Done:** TRM-02 and INP-02 in `acceptance.md` and the host-query and
  keyboard rules in `terminal-integration.md` are amended
  ([host queries](terminal-queries.md)). With the code, update the same rule
  where the code repeats it: the `paint.rs` header, the monitor README's
  line "the host is never queried" and its TRM-02 test row.
- **Done:** the [sessions drawer specification](../for-humans/behaviour/monitor/sessions-drawer.md)
  with DRW-01 to DRW-10 (SEL-01 to SEL-03 retire when it
  ships), the chrome toggle, the drawer tint and CHR-08, and saved drawer
  state and hidden state. `selector.md` carries a banner; retire it when the
  redesign ships.
- **Done:** the daemon wire's `annotations-v1` family (Set annotations `0x3b`,
  Annotations changed `0x4f`, the native `CM1_ANNOTATIONS` record and
  `CM1_SET_ANNOTATIONS` request), its limits, and
  [ADR 0015](../adr/0015-session-annotations-live-in-the-session-daemon.md)
  for session naming. Built in the daemon, the client library and
  `client-v1.h` by #850.
- **Done:** the monitor-links spec carries `annotations-v1` (#616): Set
  annotations `0x4c` and Annotations `0x90` in the
  [link protocol](../for-humans/protocol/monitor-link/README.md), with
  STR-08 to STR-10, LOSS-10 and HOS-06 in the
  [links acceptance](../for-humans/behaviour/monitor-link/acceptance.md).
- **#476's prefix `C`**: the copy key is `Ctrl+Y` only; drop prefix `C` from
  the clipboard work and its hints.
- **Done:** the [keys specification](../for-humans/behaviour/monitor/keys.md)
  with KEY-01 to KEY-10, replacing HLP-01 and HLP-02 and amending INP-01 when
  the redesign ships.
- **Done:** the [toasts specification](../for-humans/behaviour/monitor/toasts.md)
  with TST-01 to TST-08, replacing #115's toast lane and amending NOT-02 and
  CFG-01 when the redesign ships; `monitor.bell` is removed for the saved
  "Toggle bell".
- **Done:** the `tui` settings in the
  [configuration guide](../for-humans/guide/configuration.md#the-terminal-interface-tui)
  and [the files the monitor saves](../for-humans/behaviour/monitor/saved-files.md),
  with SET-01 to SET-08: types, ranges and messages, case-insensitive keys
  with `Shift`, `Alt` and `Alt+Shift`, `tui.show_key_hints`, and
  `monitor-preferences.toml` and `keybindings.toml` replacing the JSON files.
  The config file itself becomes `config.toml`
  ([its own issue](https://github.com/jackgeek/climon2/issues/644)).
- **Done:** the [annotations editor specification](../for-humans/behaviour/monitor/annotations.md)
  with ANN-01 to ANN-10. The [owner decision on #861](https://github.com/jackgeek/climon2/issues/861#issuecomment-7622684574)
  moved it from a bottom drawer into the status drawer, which grows downward
  to hold it; there is no bottom drawer. [#1455](https://github.com/jackgeek/climon2/issues/1455)
  then moved it under the session's frame, where it resizes the session.
- **Done:** [#1455](https://github.com/jackgeek/climon2/issues/1455) gives
  the TUI the web view's look. It amends the chrome, sessions drawer,
  annotations, keys, toasts, links dialog, lifecycle and saved-files
  specifications and adds [text selection](../for-humans/behaviour/monitor/text-selection.md).
  Where it overturns a design file here (the drawer rows, the `▌` marker, the
  annotations editor's place, the dialogs' frames, the default keys), the
  specification pages win.
- **The remaining key hints (MON TRM-03 and CFG-01)**: rewrite for the single
  palette hint.
- **The take-control key** (cfg-02, err-06, key-18, MON INP-05 and CTL-02):
  `client.take_control_key` defaults to `t` and accepts a plain character,
  which acts only on the take control screen, in the monitor and in `c2 attach`
  (the attach behaviour spec changes too).
- **The prefix's name**: hints and messages spell `Ctrl+]` as `Ctrl+5`, and
  settings accept both (see keyboard.md, "Showing the prefix").
- **`GLOSSARY.md`**: apply [glossary-changes.md](glossary-changes.md).
- **`docs/for-humans/guide/`**: move the planned `tui` settings into the live
  configuration page as each ships, and update `monitor.md`.

## Open questions for the owner

The owner settled every open design question on 2026-11-29. When building
turns up a gap the design files do not answer, put it to the owner (the
`grilling` skill fits) and record the answer in the design file it belongs to.

The relay's TUI is out of scope for now.

## Suggested order

Slice the work into tickets in this dependency order; items on one line can
run in parallel. Publish them following `docs/agents/issue-tracker.md`.

1. Specification amendments above.
2. `tui` settings in the core config (parsing, validation, `NO_COLOR`).
   Host start-up queries: OSC colours and the kitty protocol, read through the
   input parser, with key re-encoding to legacy.
3. A layer compositor and animation clock (z values, slides, fades, frame
   skipping). State colours on today's selector and top row, as an early
   visible win.
4. The status drawer and the chrome-off bar. The command registry, both key
   modes, bindings and the command palette.
5. The small sessions drawer (shrink, focus and viewing). Toast placement and
   colours.
6. The large sessions drawer with search, replacing the selector. The key
   bindings screen, remapping and `keybindings.toml`.
7. `annotations-v1` in the daemon, client library and native record. Then the
   annotations editor. Then relay support.
8. Hide all drawers, the chrome toggle and drawer tint, the first-run toast,
   and the saved mode, width, drawer state, chrome and hidden state, in the
   TOML files the monitor saves. Today's `monitor-preferences.json` is no
   longer read or written.

## How you know you are done

- Every item ID in [monitor-ui.md](monitor-ui.md) is accounted for: kept, or
  replaced by a decision in this folder, with the replacement named. Keep that
  mapping in the pull requests or a tracking issue.
- Every decision in the design files has an automated test, as `AGENTS.md`
  requires, including the end-to-end tests through the terminal oracle and the
  Windows monitor tests that monitor-ui.md lists.
- A test checks every default Ctrl key against the browser-safe list in
  keyboard.md ("The same keys in a browser").
- A test checks the key routing against the command registry: a key that
  works everywhere without a registered command, or a command missing from the
  palette, fails it.
- The quality bars in monitor-ui.md ("Quality bars") pass on every change.
- The configuration guide has no "Planned" section left for the shipped
  settings.
