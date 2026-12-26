# Which monitor paths can run in the browser?

Findings for [#2500](https://github.com/jackgeek/climon2/issues/2500), part of
the [phone-first demo map](https://github.com/jackgeek/climon2/issues/2497).
**2026-12-26: build probes and source inspection, not a demo or a browser run.**

**The web view already runs in a browser. The monitor behind it does not
build for browser Wasm.** The strongest case for Wasm is to share the
decisions about control and attention, not to port a terminal host. Keep the
browser UI in TypeScript either way. A demo that uses recorded pictures can
still have real decisions; a recording that merely advances to the next
picture on a click cannot decide who controls a session.

## Which source?

Relative links below are to the [main checkout at ae13fde](https://github.com/jackgeek/climon2/tree/ae13fdeffd7c5661c3929b1cd3bc31148c5c5f53).
Its [workspace](../../Cargo.toml) has no `climon2-web` and `git ls-files '*.ts'`
returns nothing. The [web acceptance criteria](../for-humans/behaviour/web-monitor/acceptance-interface.md)
are not the code. Even [feature/web-monitor at 7220f59](https://github.com/jackgeek/climon2/blob/7220f59c200a8ac81a78cf7dfb9b9e30ccee776d/crates/climon2-web/page/src/keys.ts)
has only three direct commands there. For actual web behavior I inspected
**`origin/web-monitor/bundle-5` at [2ce0d35][bundle]**, not yet on main.
Links to that bundle below are pinned. Its [monitor][holders] also differs
from [main's](../../crates/climon2-monitor/src/monitor/showing.rs) on taking
a connected session from another holder. Reuse needs a matched revision
of page, data and behavior; don't assume the site's main build can import it.

## What built

On Linux x86-64, Rust 1.96.0, after `rustup target add wasm32-unknown-unknown`,
I ran `cargo build --locked --target wasm32-unknown-unknown -p NAME` separately
on unmodified main with default features. Selected diagnostics, not an
exhaustive list of blockers:

| Package | Result |
| --- | --- |
| `climon2-core` | Passed as a Rust library, **not** a JS-callable module. No runtime behavior verified. |
| `climon2-vt` | Failed: `home` 0.5.12, `home_dir_inner` missing (E0425). |
| `climon2-daemon` | Failed: `errno`, `socket2`, `polling`, `home`, `getrandom` and `uuid` target/randomness errors. |
| `climon2-monitor` | Failed: unsupported target in `socket2`, `errno` and `polling`; `home` also failed. |
| `climon2-monitor-tui` | Failed on those dependencies and `getrandom` 0.4.3. |

`cargo tree --locked --target wasm32-unknown-unknown -p climon2-vt -e normal --depth 2`
shows `home` **and** `polling` under `alacritty_terminal` 0.26.0 even with
[defaults disabled](../../crates/climon2-vt/Cargo.toml). The [engine](../../crates/climon2-vt/src/engine.rs)
really uses its grid, parser and terminal. Removing PTY calls at the demo
entry point would not remove that dependency. Nor does `core` passing alone
cover [the daemon's UUID v4 feature](../../crates/climon2-daemon/Cargo.toml).
I did not build the web branch, isolated modules or alternate targets.

The [Rust target guide](https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-unknown.html)
allows `core`, `alloc` and parts of `std`, but files fail and spawning
threads panics. [WASIp1](https://doc.rust-lang.org/rustc/platform-support/wasm32-wasip1.html)
assumes host imports; the browser would need an implementation. Neither
supplies climon2's [PTY and daemon](../../crates/climon2-daemon/src/lib.rs),
[discovery thread](../../crates/climon2-monitor/src/discovery.rs),
[loaded client libraries and owner threads](../../crates/climon2-embed/src/lib.rs)
or [terminal host](../../crates/climon2-monitor-tui/src/host.rs).
The [monitor manifest](../../crates/climon2-monitor/Cargo.toml) pulls those
layers in even for a caller interested only in attention.

## What can carry over

“Unchanged” below means an existing algorithm or browser component with
its expected inputs, **not** a verified standalone build. “Adapt” means
new boundaries or dependencies. “Simulate” means no corresponding live
service or command would run.

### Control and restoration

* **Extract:** The daemon's [control machine](../../crates/climon2-daemon/src/control.rs)
  takes events and returns ordered effects without I/O. It owns grants,
  control periods, applied size, restoration IDs, readiness and authorization.
  [Yield and retake](../../crates/climon2-daemon/src/control/yielding.rs)
  are decisions, not timers: yielding hands back to a remaining attachment
  but promotes no successor; retake succeeds only without intervening
  control. The machine depends on core types; it isn't a crate by itself.
* **Adapt:** A [web holder][stepped] is not a daemon attachment. A user
  choice can take a session from another [holder][holders]; automatic
  return cannot steal it. [ADR 0019](../adr/0019-control-follows-showing.md)
  and [monitor yielding](../../crates/climon2-monitor/src/terminal/yielding.rs)
  distinguish deliberate selection from retake. Changing phone to wide
  is a layout change, not a new controller. For a TUI representing a
  separate monitor, use a distinct simulated attachment to the *same*
  session machine; only its controller drives size and input. If instead
  all three are skins of one holder, switching skins is not a demonstration
  of hand-back. Neither model should reset the session or acknowledge
  attention merely because the skin changed.
* **Reuse the receiving end:** [Monitor restoration](../../crates/climon2-monitor/src/monitor/presenting.rs)
  gives a bounded picture then ordered presentation events until superseded.
  The web side [filters bytes][filter]; [Showing][showing] begins the
  numbered picture, draws bytes in order and reports progress from
  [xterm.js callbacks][emulator]. A paint acknowledgement is **not**
  attention acknowledgement. The [native viewer rules][viewers] require
  the whole initial restoration before viewing. Old input must never leak
  to another session or control period. Same-period resize can retain keys
  from the previous complete picture, not mouse coordinates; falling behind
  can pass keys but not mouse or paste. Don't reduce this to “drop all keys
  while redrawing.”
* **Simulate the source unless the VT is separately ported:** scripted
  session state can supply prefiltered restoration and live bytes for
  supported sizes, or regenerate a bounded picture from that state.
  Label the limits: this is not arbitrary command execution, terminal
  reflow or the real VT serializer. Keep state outside the disposable
  renderer, not in xterm's buffer ([ADR 0012](../adr/0012-browser-as-disposable-renderer.md)).

### Attention and toasts

* **Extract or match:** [Detector](../../crates/climon2-daemon/src/status.rs)
  takes time and randomness as inputs. Pending requests coalesce; explicit
  acknowledgement changes pending to acknowledged; accepted user input
  clears either. A new request after acknowledgement can start another
  episode without waiting. Its [clock](../../crates/climon2-daemon/src/status/clock.rs)
  imports the platform and [signals](../../crates/climon2-daemon/src/status/signals.rs)
  import the VT. A scripted request can bypass detection of real program
  output, not the episode transitions.
* **Adapt:** The [web jump][jump] asks the monitor, not a toast, for the
  [newest connected pending session at action time](../../crates/climon2-monitor/src/registry.rs#L1018-L1038)
  (ascending full ID breaks ties). With none, leave selection alone.
  [Selection/jump](../../crates/climon2-monitor/src/monitor/attending.rs)
  or [return from browsing][viewing] can defer acknowledgement. Wait for
  a live, ready, drawn, focused, unobscured view at the bottom; cancel on
  moving away, a covering modal or loss/change of control period, not a
  resize alone ([Deferred](../../crates/climon2-monitor/src/attention.rs)).
  Thus the jump may remove “needs attention” **before** the response.
  Simply displaying or dismissing a toast is not that action.
* **Split policy from pixels:** The [library queue](../../crates/climon2-monitor/src/toast.rs)
  deduplicates by episode, suppresses events for a viewed session and holds
  three including the visible one, then one overflow notice. [Timing](../../crates/climon2-monitor/src/toast/timing.rs)
  uses durations; the queue needs a clock and reports of full display.
  [Web toast handling][toasts] and [placement][box] can draw from local
  events. The [TUI toast](../../crates/climon2-monitor-tui/src/toast.rs)
  computes placement, coverage, hits and animated borders in cells.
  It needs monitor data, theme and a Ratatui buffer. [Screen](../../crates/climon2-monitor-tui/src/screen/mod.rs)
  and [paint](../../crates/climon2-monitor-tui/src/paint.rs) suggest a
  buffer-to-ANSI seam, not a working browser backend: the [TUI crate](../../crates/climon2-monitor-tui/Cargo.toml)
  selects Crossterm and the native monitor. Pre-rendered native frames
  or a port of cell drawing are alternatives, not the live TUI.

### Phone, wide and input

* **Reuse:** One [Layout][layout] and [View][view] handle both. Width
  selects the layout; touch capability independently adds the [key row][row].
  The [sheet][sheet], strip, sidebar, list and CSS belong to the same
  [page source][page]. Keep the DOM structure and [pinned xterm dependencies][packages].
  A narrow decorative div alone won't change `matchMedia` or [window
  measurements][window]. A sized browsing context or adapted viewport
  inputs could show phone on desktop; a mouse still isn't touch. Neither
  approach has been tested here.
* **Reuse with local inputs:** [Router][router] and [routing][routing]
  resolve commands synchronously against supplied bindings; key-row
  presses follow the same path. [Input][input] and [typing][typing]
  handle terminal input and composition. The [TUI router](../../crates/climon2-monitor-tui/src/router/mod.rs)
  expects raw host sequences, not DOM keys. Its [command rules](../../crates/climon2-monitor/src/command/routing.rs)
  are separable; using web commands for a TUI facsimile doesn't test
  terminal escape decoding.
* **Adapt, don't launch:** [Page callbacks][around] and their [wiring][wiring]
  expose choose, jump, take and acknowledge. Substitute local state,
  preferences, bindings, result events and picture delivery. The [normal
  entry point][main] performs origin cleanup, pairing and sign-in; it is
  not a static demo entry point. Exclude the [native serving loop][serve],
  credentials and push sender. A labelled preview is not Web Push.
  Keep the demo separate from production [serving](../adr/0017-web-monitor-serves-plain-http-on-loopback.md),
  [push](../adr/0020-notifications-use-web-push.md) and [code restrictions](../adr/0021-web-view-runs-only-its-own-code-and-xterm-js.md).

## Feasible choices, not measured outcomes

1. **Single-threaded Rust/Wasm plus the real web UI:** a narrow event/effects
   boundary around extracted control and attention decisions, receiving a
   movable clock and scripted events from JS. [wasm-bindgen's web target](https://wasm-bindgen.github.io/wasm-bindgen/examples/without-a-bundler.html)
   supports static module loading. This retains the most decision code
   without requiring the VT or TUI to build. Extraction, glue, size and
   browser responsiveness are unverified. A real Rust TUI renderer would
   be an additional independent portability question.
2. **TypeScript only at runtime:** keep those same page components and a
   finite local simulation, with native-generated pictures and decision
   traces as reference data. Lower build dependency cost, but control,
   deferred acknowledgement and queue logic are then simulations. Compare
   identical event sequences to native results, especially a newer episode
   before jump, leaving before paint, resize during input and intervening
   control. [Shared key-routing cases][routing] are a precedent, not proof
   of parity. A fixed replay alone cannot cover free exploration.

For a requirement of *actual Rust control decisions*, only the first of
these candidates meets it, conditional on extraction. Neither proves a
whole-monitor port. No browser package size, latency, mobile keyboard
behavior or fidelity of simulated pictures was measured.

[bundle]: https://github.com/jackgeek/climon2/tree/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web
[holders]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-monitor/src/monitor/showing.rs
[stepped]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/src/library/stepped.rs
[viewers]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/src/library/viewers.rs
[jump]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/src/library/jumping.rs
[filter]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/src/filter.rs
[serve]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/src/showing.rs
[packages]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/package.json
[page]: https://github.com/jackgeek/climon2/tree/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src
[layout]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/layout.ts
[view]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/view.ts
[sheet]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/sheet.ts
[row]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/key-row.ts
[window]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/window.ts
[main]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/main.ts
[around]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/around.ts
[wiring]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/web-view.ts#L502-L541
[router]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/router.ts
[routing]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/routing.ts
[input]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/input.ts
[typing]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/typing.ts
[showing]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/showing.ts
[emulator]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/emulator.ts
[viewing]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/viewing.ts
[toasts]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/toasts.ts
[box]: https://github.com/jackgeek/climon2/blob/2ce0d35793b2f953fee4713664f09726af69fe64/crates/climon2-web/page/src/toast-box.ts
