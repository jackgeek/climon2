# Handoff: building the redesigned TUI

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
3. **Rebase this folder's facts onto `main`.** [monitor-ui.md](monitor-ui.md)
   was written against `main` at `83d662f8` and the links branch at `b21a9a99`.
   Re-check its "Status" values and source paths against current `main`,
   especially the items marked `links` and `planned #N`, and correct it first.
   Its last part, "Integrating a new design", is your map of the crates, seams,
   rules, tests and pitfalls.

## What to read

The design files are the single source of truth. Read them all before
planning; this handoff does not restate them.

| File | Decides |
|---|---|
| [colours.md](colours.md) | Palette, state colours, colour queries, monochrome |
| [drawers.md](drawers.md) | Top, sessions and bottom drawers; chrome on and off; animation |
| [keyboard.md](keyboard.md) | Key modes, commands, kitty protocol, palette, remapping |
| [session-details.md](session-details.md) | Session name, colour and note, and `annotations-v1` |
| [layers.md](layers.md) | Z order, mouse routing, animation layering |
| [toasts.md](toasts.md) | Toast position, margin, border colours |
| [monitor-ui.md](monitor-ui.md) | Today's interface, item by item, and how to integrate |

The session states are listed with stable `ST-` IDs in
[session status](../for-humans/behaviour/session-status.md#states-as-the-monitor-shows-them).
The planned settings are in the user guide's
[configuration](../for-humans/guide/configuration.md#planned-settings-for-the-redesigned-interface)
page.

## Specifications to amend first

The design overrides agreed rules. Amend each in a docs change, agreed with
the owner, before the code that depends on it:

- **TRM-02** in `docs/for-humans/behaviour/monitor/acceptance.md`: the host may
  receive the TUI's own OSC 4/10/11 colour queries and the kitty keyboard
  protocol query (`CSI ? u`); it is still never queried on a session's behalf.
  The same rule is repeated in the `paint.rs` header and the monitor README.
- **`docs/for-humans/protocol/terminal-integration.md`**: "Supported legacy
  semantics do not imply new keyboard protocols" changes to allow the kitty
  disambiguate flag on the host, re-encoded to legacy for sessions.
- **The daemon wire**: the `annotations-v1` capability (Set request, Changed
  event, native record). Invoke the `protocol-docs` skill.
- **Session naming**: `session-status.md` ("Titles and notifications") calls
  user-assigned names deferred, pending a revisit of
  [ADR 0005](../adr/0005-frozen-session-metadata-core.md). The design keeps the
  metadata write-once and puts names in the daemon; record that in an ADR.
- **The monitor-links spec**: relay streams carry `annotations-v1` (#488's
  successor tickets, or a new one).
- **`selector.md`, the key introduction (MON HLP-01), the toast lane
  (owner decision on #115) and MON INP-01** ("d/h/r add no monitor action":
  prefix `h` now hides the drawers): rewrite for the sessions drawer, the key
  bindings screen, toast placement and the new commands.
- **`docs/for-humans/guide/`**: move the planned `tui` settings into the live
  configuration page as each ships, and update `monitor.md`.

## Known conflicts to settle with the owner

These are gaps or clashes the design did not resolve. Put each to the owner
(the `grilling` skill fits) and record the answer in the design file it
belongs to:

- **Clipboard key.** The design binds `clipboard.copy` to `Ctrl+Y`; #476 (PR
  #590) ships prefix `c`. Decide whether prefix `c` stays as a second key.
- **What `sessions.focus` does when the drawer is hidden**: open small and
  focus it, or open the last state used.
- **Theme keys not yet named**: drawer borders, titles, the highlight and the
  active marker (`theme.drawer.highlight`, `theme.drawer.active` are named but
  not their fields), and the palette.
- **Mouse beyond what is decided**: clicking rows in the drawers, palette
  entries and bottom-drawer fields.
- **The right drawer**: reserved, with no contents.
- **The relay's TUI**: it adopts the palette, settings and `keybindings.json`
  later; nothing about its layout is decided.
- **Hints that copy a letter** (see "Stable prefix keys" in monitor-ui.md):
  the design keeps only the palette hint; confirm every other hint goes.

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
4. The top drawer and the chrome-off bar. The command registry, both key
   modes, bindings and the command palette.
5. The small sessions drawer (shrink, focus and viewing). Toast placement and
   colours.
6. The large sessions drawer with search, replacing the selector. The key
   bindings screen, remapping and `keybindings.json`.
7. `annotations-v1` in the daemon, client library and native record. Then the
   bottom drawer. Then relay support.
8. Hide all drawers, the first-run toast and the saved mode and width.

## How you know you are done

- Every item ID in [monitor-ui.md](monitor-ui.md) is accounted for: kept, or
  replaced by a decision in this folder, with the replacement named. Keep that
  mapping in the pull requests or a tracking issue.
- Every decision in the design files has an automated test, as `AGENTS.md`
  requires, including the end-to-end tests through the terminal oracle and the
  Windows monitor tests that monitor-ui.md lists.
- The quality bars in monitor-ui.md ("Quality bars") pass on every change.
- The configuration guide has no "Planned" section left for the shipped
  settings.
