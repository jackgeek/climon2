# climon2-monitor

The [monitor](../../GLOSSARY.md#sessions) executable, `climon2-monitor`, ships in
every version folder beside the CLI, client and daemon, on macOS, x86-64
GNU/Linux and x86-64 Windows (#327). Users reach it as `c2 monitor` or `c2 m`: the launcher runs the current version's CLI, which execs its own
version's monitor with no arguments or envelope. That handoff between
executables of one release is not frozen. The executable is built from the
monitor's terminal interface,
[`climon2-monitor-tui`](../climon2-monitor-tui/README.md), whose library
boundary is `run() -> Result<u32, Error>`; the thin main prints
`climon2: error: …` for an `Error` and exits 125.

This crate is the [monitor library](../../GLOSSARY.md#sessions) (#490,
[ADR 0011](../../docs/adr/0011-monitor-library-and-client-embedding.md)): a
whole monitor with no interface of its own. This document describes the
monitor as its user meets it, so it covers both crates; each module named
below lives in the crate [Two crates](#two-crates) assigns it.

This is the #74 walking skeleton of spec #73, with its key introduction and
help (#105), session discovery, passive clients and the basic session list
(#106, the large sessions drawer since #858), row statuses, final outcomes and status order (#107), selection,
control and painting of the selected session (#108), the input router that
sends typed keys to it (#109), and switching, revocation, taking control back
and Enter on Starting and Unavailable rows (#110), initial selection
(#266), paste, mouse and focus (#111), history scrolling, faithful painting
and static truncation (#112), the session list's search and navigation (#113), viewing, acknowledgement, the Ctrl+F attention jump and the host attention reports (#114), toasts and the bell (#115), disconnection, read-only history
and passive recovery (#116), Delete in the sessions drawer (#117), coordinated shutdown with a truthful exit
status (#118), memory accounting, bounded history and the
render and work cadence (#119), and admission, library loading and fair
scheduling (#120). Every string the monitor shows is in [On-screen strings](#on-screen-strings).

## Two crates

One consumer thread owns a `Monitor` and steps it. `Monitor::start` takes
everything it reads as `Inputs`: the climon2 home, the client library loader,
the configuration snapshot, the monitor's own session and where its threads
log. `step` takes a `Clock` and returns the `Event`s since the last step:
host attention, a toast's bell, a selection, a removed row. `act` takes one
`Action` and the time. The actions are one closed set, grouped by what they
act on: `Choice` (select, an automatic return, the attention jump, Delete), `Drive` (take control,
input, a paste, a resize) and `Look` (scroll, dismiss the toast,
acknowledge). A `Consumer` reports only what the library cannot know: its
presence for the selected session (Presence below: covered by a modal of its
own, glanced at, or viewed), whether the user's window has focus, the size it can show, and whether a toast fits and where it would
cover the canvas. The selection and what is under way for it (a paste, a
deferred acknowledgement, the session taken back after a reconnect) are kept
in one record of the view that shows it, its holder, looked up by the
holder's identity (`monitor/holder.rs`, #1313); the terminal interface is one
holder, `HolderId::SOLE`, which every monitor starts with. A consumer with
several views has a holder for each (Several holders below). The record asks the consumer for its reports each time they matter
and keeps none. The consumer reads rows, toasts, the selected `Session` and
its read-only views straight from the monitor. The library never reads or
writes the process's terminal; its tests in `tests/monitor.rs` drive a whole
monitor on a home of their own with no terminal.

| Crate | Modules |
| --- | --- |
| `climon2-monitor` (this crate) | `monitor` (the stepped monitor and its shutdown rounds), `action`, `consumer`, `session` (what the top row and canvas show of the selected session), `registry`, `discovery`, `initial`, `supervisor`, `terminal`, `pressure`, `cadence` (the work quanta), `attention` (deferred acknowledgement, the jump's notice, which attention state the host last heard), `toast` (the queue, its ledger and timing), `search`, `delete` (where a Delete leaves the selection), `shutdown`, `startup` (the home, the install layout and the configuration), `links` (the hub monitor's side of monitor links: pairing, #501), `remembered` (edit, disconnect and reconnect a remembered relay, #513), `listing` (what `c2 monitor list` shows: the store and each running monitor's status file, #513, #793), `status` (this monitor's status file and its lock, #792), `remote` (its links to the relays it remembers, #502),  `machine` (a session by its machine and session ID, #502), `relayed` (a remote session's client: a session stream of its relay's link, #503), `subject` (what a client is started for, local or remote, #503), `redial` (when a relay is dialled again, #504), `down` (what a down relay's rows and the status strip say, #511) |
| [`climon2-monitor-tui`](../climon2-monitor-tui/README.md) | `lib` (the host loop, which steps the monitor and delivers its events), `host`, `router`, `keys`, `mouse`, `drawer` (the small and large sessions drawers, their search and drawing), `introduction`, `preference`, `screen`, `paint`, `frames` (the render cadence), `toast` (placement, hit-testing and drawing), `delete` (the confirmation), `attention` (the host attention reports' bytes), `failstop` |

## Startup, before the host terminal changes

1. stdin and stdout must be TTYs (`c2 monitor needs a terminal`).
2. The climon2 home is resolved, created and canonicalized exactly as the CLI
   does. The monitor then opens its own general log,
   `logs/general/monitor-<stamp>-<pid>.log` with header `role=monitor`, named
   apart from the CLI's general log that the same pid wrote before exec.
3. The executable home and version folder come from the monitor's canonical
   path through `ExecutableLayout::from_binary_path`, exactly as the CLI finds
   its own; outside an install layout this fails.
4. One configuration snapshot is read, `ConfigSource::monitor()`: the
   `client` bindings with their defaults, the `monitor` section
   (`monitor.limits` with the ranges and rules the
   [configuration guide](../../docs/for-humans/guide/configuration.md) lists)
   and the `tui` section (`climon2_core::config::tui`), of which the library
   reads only `tui.show_key_hints`. Nothing
   reads the file again, so editing it changes nothing until the next start.
   Its limits must then hold one session's mandatory allocation at the
   largest geometry a session can have, `climon2-vt`'s `Geometry::LARGEST`
   (500x200), by the parts its `Model::mandatory` charges a blank model
   keeping `history.max_rows` (#167): `memory.total_bytes` the monitor's one
   shared parser (`Parser::BYTES`, #166), the current model, the history
   chunk holding its recent page and the client library's share (#119)
   together, then `client_bytes` the model, chunk and library share, and
   `history_bytes_total`, then `history_bytes_per_session`, that chunk
   (`Limits::hold`). That admits the largest session but not a restoration
   staged beside it, at least 33,932,174 bytes in the model's share of a
   client's budget (36,029,326 in the total, with the parser) at 500x200,
   which follows every monitor-mode geometry change (#89).
5. The preferences are read from `<climon2 home>/monitor-preferences.toml`
   (`HomeLayout::monitor_preferences`, `climon2-monitor-tui`'s
   `preferences.rs`). A missing file means every default; one without a
   valid `version` counts as missing, and a bad field takes its default. One
   that cannot be read means every default too, and no save of the run
   replaces it (#1259). Each of these keeps the problem
   (`Monitor preferences: <problem>; using defaults`) for the screen. It never
   refuses the monitor.

Every failure prints one escaped line, with the general-log suffix once that log
exists, and exits 125 before raw mode, the alternate screen or any OSC output.

On Windows the monitor has no host rules of its own. Its host input is the
platform terminal seam's `Input`, which there is the client's bridged
console: raw mode, UTF-8 key-down input, window-size records as resizes, and
close, logoff or shutdown as a hang-up that ends it with 129. Its
notification waits watch each instance's event, 64 at a time, and every live
instance is still drained each tick; startup paths cross the native
interface as UTF-16LE (`CM1_NATIVE_WINDOWS`); the preference file gets the
private descriptor; and the descriptor limit admission counts against is
the 2^24-entry handle table. `cargo test -p climon2-monitor` passes on
Windows; the CLI's `tests/monitor_windows.rs` drives the packaged monitor.

## Host terminal and screen

- Signals (HUP, TERM, INT, WINCH) are caught first. Raw mode comes from the
  platform terminal seam's `RawModeGuard`, then the monitor enters its own
  alternate screen and enables bracketed paste, button-event mouse tracking
  with SGR encoding, and focus reporting. It never writes an OSC, so the host
  title is untouched.
- Ratatui 0.30 renders each frame into a buffer, and the monitor's own
  writer (`paint.rs`) paints every cell of it over the monitor-owned stdout,
  each with its full SGR: the 16 ANSI colours keep their own SGR 30-37 and
  90-97 (and backgrounds), which Ratatui's crossterm backend would rewrite as
  palette entries, and SGR 58 underline colours are kept. Nothing is erased
  first, the cursor is hidden while cells are written and shown only for a
  selected session (below), and a frame asks the host nothing: the monitor's
  only queries are its own start-up ones (#854, below). With nothing
  selected, the permanent top row reads `No session selected`; below it the centred empty state reads
  `No sessions to show.` and names no key (#2053); while
  the initial collection lasts, the startup progress takes the empty
  state's place (below, #266). SIGWINCH repaints the whole frame at the new size over the old one,
  so no blank screen or cursor flashes between them.
- The key introduction (`introduction.rs`) opens at startup only when
  `tui.show_key_hints` is true and **Don't show again** is not saved, and
  on Ctrl+B whatever either says (a no-op while open). It is a box titled
  `Keys`, one column of space inside its border, centred in the rows below the
  top row (an odd spare row falls above it, an odd spare column to its left):
  each command the interface offers with a key that works everywhere, in the
  registry's order, its keys spelled for the key mode (`Ctrl+Y  Copy session
  clipboard`, `Ctrl+5 then X  Exit the monitor`, #851), the take-control
  key (`T  Take control`), a blank line, the large sessions drawer's
  keys under `In the session list:` (owner decision on #113: the footer names
  only select, cancel and help, and help lists the rest; see
  [On-screen strings](#on-screen-strings)), a blank line, `[ ] Don't show
  again (Space)` (`[x]` once saved), any problem with the saved choice, a
  blank line and `Continue (Enter)`. With key hints off, the empty state shows
  the same problem, until a save succeeds. The screen repaints only when its
  frame changes, and a resize always repaints it.
- Keys run commands from the library's [command registry](#command-registry)
  (#851): the router decodes each key (`keys.rs`) and asks the registry's
  resolver what it does in the key mode, Direct or Prefixed, which the top
  row shows and prefix+1 and prefix+2 switch and save. `Ctrl+G`
  opens the large sessions drawer (below); a command whose element a later
  ticket of spec #845 builds does nothing yet.
- Host input is read as raw bytes and classified by the pure input router
  (`router.rs`), never as lossy key events, and never depending on how the
  host splits its reads, save for a lone Escape's 20 ms (below): a
  sequence waits for its next byte whatever read brings it, and so does a
  lone Escape, which begins every sequence: the byte after it decides (`[`
  or `O` begins a key sequence; `]`, `P`, `_` or `^` a host reply's string;
  anything else makes it Escape then that key, as Alt and that key are). In
  a drawer, a dialog or the palette, a lone Escape is the Escape key once
  20 ms pass with nothing after it (`Router::lone`, owner decision on #2385).
  A lone Escape that ends a read bound for the selected
  session is released to it at once instead (`Router::release`), since
  applications time Escape themselves; if a sequence follows, only its rest
  is sent, still encoded for the application's modes. Known limits of that
  release: a reply, report or paste marker split right after its Escape
  leaves that Escape with the application, and a keypad key split so cannot
  become a numeric-mode key. Bracketed pastes (data until their end
  marker, which discards a pending prefix and leaves none), SGR mouse
  reports, focus reports and host replies bypass shortcuts; pastes, mouse
  and focus are routed as [below](#paste-mouse-and-focus-111), and host
  replies reach no application. The monitor's rule for host replies (confirmed
  by the owner on #109): OSC, DCS, APC and PM strings; CSI sequences with a
  `?`, `>` or `=` marker, an intermediate byte, or a `c`, `n`, `t` or `y`
  final; and any control sequence longer than 64 bytes. CSI `R` stays a key
  (modified F3 sends it, and the monitor never asks the host for its cursor
  position). `Ctrl+G`, prefix+x, `Ctrl+F` and `Ctrl+B` are global
  actions from every screen, the large sessions drawer and the too-small host; Ctrl+F
  is recognised and never forwarded, and jumps as [below](#viewing-acknowledgement-and-attention-114). A
  doubled prefix is one literal prefix, a prefix and any other key (`d`,
  `h`, `r`, `J`, the take-control key, a whole cursor key) are both sent
  literally, and a lone prefix waits indefinitely. With `Ctrl+[` as the
  prefix a bare Escape is the prefix, so it waits and never cancels, and the
  legacy Alt+s, Alt+x, Alt+j and Alt+? encodings are the actions.
- Only the selected session, controlling with its restoration applied,
  Ready accepted and painted, with no modal open and room on the host,
  receives application input; otherwise input is discarded, never kept for
  later. Keys typed around a resize are the exception (#1919,
  `src/terminal/kept.rs`), and around the restoration of a monitor that fell
  behind (ADR 0027). Either restores the session again within its
  control period, and after a resize the daemon refuses input until that
  restoration is ready, so keys refused on their way there and keys typed meanwhile are kept
  and sent in order once it is. Keys typed before the period's first
  restoration takes input are still discarded, and so are kept keys once the
  period ends, and keys past 64 KiB, which the error slot says. Ctrl+C is ordinary input. Each read's keys for the session are
  submitted together, before anything after them acts. Nothing read after
  prefix+x is routed; keys read before it in the same read reach the session
  before shutdown (below). Unmodified cursor keys (`A`-`D`, `H`, `F`, as CSI or SS3) are
  sent as the application's cursor mode (DECCKM) expects, and application
  keypad keys (SS3) as its keypad mode (DECKPAM) expects; the host keypad is
  put in application mode while the selected, uncovered session asks for it,
  so its keypad keys are distinct. The supervisor submits input in chunks of
  at most `transfer.chunk_bytes`, or less where a chunk would not fit
  `queues.request_bytes` with the request's cost or the relay of a remote
  session accepts less (#1281), in order, and stops at the first refusal;
  the top row then shows `Input not sent (N bytes; earlier input was
  accepted): <why>`, N counting the refused chunk and every byte after it.
  How long that shows is under "Top row" below.
- Every other key goes to the key introduction while it is open, otherwise
  to the open large sessions drawer, and a prefix with a key that completes no action
  reaches neither. When a key closes the last modal in the middle of a read,
  a frame is painted before the rest of that read is routed (owner decision
  on #109), so a key typed straight after Escape reaches the uncovered
  session; input still reaches only a painted, visible session, and nothing
  is kept beyond the read. A doubled prefix is one literal prefix there too, so with
  `Ctrl+M` as the prefix Enter Enter continues. The key introduction acts
  only on Enter (close), a bare Escape (close; never the prefix's) and Space
  (reverse the saved choice).
- Space saves the reversed choice (`preferences.rs`), as
  `first_run_hint_shown`. First it tries to remove
  the temporary files that saves interrupted before their rename left in the
  climon2 home: each `monitor-preferences.toml.<pid>.tmp` whose pid no process
  runs as (`climon2_platform::process::start_time` finds none; a failed check
  keeps the file), and the one with its own pid, which only an earlier process
  with that pid can have left. Those of running processes stay: they may still
  be saving. The file, with the one field changed, its `version` raised only if
  it is lower than this release's and every other byte kept (a missing file
  gets every current value), then goes to its own
  `monitor-preferences.toml.<pid>.tmp`, created afresh (`create_new`, mode
  0600, so private under any umask) and synced, then renamed over the file. A
  file that counts as missing but is there is first kept beside it as
  `monitor-preferences.toml.<n>.bak`, and is not replaced when that fails
  (`saved.rs`, #974). One that cannot be read, now or at start-up, is never
  replaced: the save fails (#1259).
  The preference file itself is therefore always whole, and a save interrupted
  before its rename leaves its temporary file only until a later save in the
  same climon2 home, once its process has ended. A failed save removes what it
  wrote and shows `Could not save preferences: <error>` under the box; the
  new choice holds for the rest of the run. Nothing else writes the file.
- A failed wait for host input, other than one a signal interrupts, and the
  end of host input (a hung-up host terminal) end the monitor through the exit
  path below with status 125: `cannot wait for host input: …` or
  `the host terminal closed`. A read failing with EIO is the end of host input
  too: Linux fails reads with it while it is still hanging a terminal up.

## Sessions (#106)

- **Discovery** (`discovery.rs`) runs on its own thread through
  `climon2_discovery::Continuation`: the first pass at once, each later one a
  second after the previous one ended, so passes never overlap, bounded by
  `scheduling.probes` and `monitor.limits.discovery` (`pass_ms`,
  `batch_records`, `batch_bytes`, `metadata_file_bytes`, `metadata_depth`).
  The pass deadline runs from the pass's start once it has reached an entry or started a probe. Opening the
  large sessions drawer requests nothing of discovery, so it can neither start a pass
  early nor overlap one. Each batch reaches the UI thread as it is probed. It never deletes metadata.
  Invalid metadata is logged and adds no row; an incomplete pass shows
  `Discovery incomplete: <why>` under the body until a pass completes. A
  pass cannot be interrupted, and it changes nothing; only shutdown joins
  the thread, once its current pass ends (#118).
- **The registry** (`registry.rs`) is pure and the single owner of row state,
  keyed by machine and full session ID ([remote sessions](#remote-sessions-in-the-large-sessions-drawer-502)): the discovery outcome and metadata, the connection
  status with the time the monitor entered it, the latest nonempty daemon
  title, and from its client the latest daemon status (`status-v1`: state
  and the daemon's stored change time) and the final outcome (exit code or
  signal), with the time it sorts by: the daemon's terminal status change
  time when it reported one, otherwise when the monitor learned it. A final
  outcome survives disconnection and is never replaced; a daemon status
  outlives its connection only as stale detail, which neither labels nor
  sorts the row. The monitor's own enclosing session (the one whose terminal
  it runs in: `climon2-platform`'s `enclosing::current`, #681)
  never gets a row or a client (owner decision on #110): it is not listed at
  all. A live session with no client gets exactly one client request.
  Discovery never changes a client's connection. A session proven gone
  (stale) drops its row unless a client was ever connected to it, and a
  stale session nobody knew adds no row; a row that was connected stays,
  with its history (owner decision on #106).
  The status column is the effective status, Needs attention,
  Acknowledged, Running or Idle; Succeeded for exit zero; Failed with the
  exact code or signal, `Failed (exit 143)` or `Failed (signal 15)`; or, for
  a row with no current status and no final outcome, Starting (also a
  client opened with `status-v1` until its Initial metadata), Unavailable
  (uncertain, failed, or connected without `status-v1`) or Disconnected (its
  connection ended). The library rejects
  a final status without its result (`invalid_record`, owner decision on
  #95), so no row shows a failure whose result is unavailable. The label is
  the latest nonempty title, otherwise the command and arguments joined by
  spaces, with control characters escaped, never a session ID. Rows list by
  group (needs attention, acknowledged, running, idle, failed, completed,
  then every not-connected row), within a group newest time first (the
  daemon's change time; for a final row its time above; for a
  not-connected row when the monitor recorded it entering its condition),
  then ascending full session ID. Only the daemon's effective change time
  moves a row, never when the monitor heard it.
- **The client supervisor** (`supervisor.rs`) has its own thread. It decides
  when each instance starts, stops and is retried; running one instance is
  [client embedding](../../GLOSSARY.md#sessions)'s part, the
  [`climon2-embed`](../climon2-embed/README.md) crate: the shared loader, the
  owner thread, the native calls behind requests and deliveries, the input
  stream, the backlog and stall accounting and admission's arithmetic. It loads
  each release once through `climon2_platform::library::Loader` on a worker
  thread (at most `scheduling.loads` at once; a session waiting on its release
  holds no start slot) and starts clients fairly, at most `scheduling.starts`
  at once until each opens or fails, each once admission reserves it
  ([below](#admission-and-fair-scheduling-120)). Each instance has an owner
  thread, with the stack admission reserved, that creates it with the
  effective `monitor.limits` (`client_bytes` is the library's share of
  `memory.client_bytes`, #119), both client keys and the log
  `logs/<session ID>/library-<stamp>-<pid>-<generation>.log`, submits monitor Open (request
  1, geometry 0x0; `daemon-wire-v1` and `monitor-v1` required, `title-v1`,
  `status-v1`, `notification-v1`, `progress-v1`, `focus-v1` and
  `clipboard-v1` optional),
  publishes its handles, runs it, and destroys it once the supervisor has
  released them. The supervisor waits up to a 20 ms tick on the borrowed
  notification descriptors, then drains every live instance until it is
  empty (so one whose descriptor lookup failed still ends), releases every
  delivery at once (`climon2-embed`'s `instance.rs`, read by `supervisor/client.rs`), and reports Open's outcome
  (with whether `status-v1` was selected), titles from Initial metadata and
  `CM1_TITLE`, the status or final outcome from Initial metadata,
  `CM1_STATUS` and `CM1_FINAL`, and the end. A refused release, a failed
  create, Open, notification lookup or drain, a run that returns without
  terminal evidence, or a client that ends before opening makes the row
  Unavailable; one that ends after opening, Disconnected. A failed instance
  is asked to stop and drained until its stream is over; its handles are
  then released, its start slot is free (only instances still creating or
  opening hold one), and its owner destroys it. Whether it is retried is
  [#116's recovery](#disconnection-read-only-history-and-passive-recovery-116).
  The general log records `client
  library loaded`, `client library loading slowly`, `client library
  resource-blocked` or `client library refused`, `client starting
  session=<id>`, `client published`, `client failed`, `client stopped`,
  `client ended`, `client retry scheduled session=<id> delay_ms=<n>` and
  client diagnostics, content-free.
- **The large sessions drawer** (the terminal interface's
  `drawer/large.rs`, `search.rs`; #858, replacing #106 and #113's
  selector; docs/for-humans/behaviour/monitor/sessions-drawer.md):
  `Ctrl+G` or `/` in the focused small drawer opens it over the
  hidden or small drawer, unless the modal key introduction is open. From
  hidden it narrows the selected session to the small drawer's width
  first, one resize; it then covers the session at
  `tui.chrome_dimensions.session_drawer.large` (80% by default, never less
  than the small width) and is modal. Its first line is the search,
  always focused, with the host cursor at its insertion point; a bright
  black line under it; then the rows the search matches, in row order:
  the selected row marked `▌`, each its status label (an inverted label
  padded a space each side), its machine for a remote row and its title,
  ending in `…` without splitting a wide character when it does not fit
  (owner decision on #112); the highlighted row is reversed across the
  list. With 60 cells inside, the highlighted row's annotations show right
  of a `│`: its name in its colour and bold, or `Unnamed`, then its note
  wrapped and cut with `…`, or `No note` (#861). A hub
  monitor's status strip, or a refused search, takes its last line. It
  opens with an empty search on the selected session, scrolled into view,
  or else on the first row; `Ctrl+G` while open does nothing. Closing it
  returns to the drawer state it was opened from; the saved state is never
  large.
  - **Search** matches a row when the search is an ordered subsequence of
    its drawer search string, `search::text`: the displayed status, a
    space, `machine: ` for a remote row, and the title, ignoring case, as
    `fuzzy-matcher`'s `SkimMatcherV2` finds it; scores are never used.
    Typed characters insert at the cursor once their UTF-8 is complete
    (control characters, Tab included, and invalid bytes insert nothing);
    Backspace (DEL or BS) deletes before it; Left, Right, Home and End
    move it. A bracketed paste is inserted as one line: CR, LF, CRLF and
    tab each one space, other control characters and invalid UTF-8
    discarded; it never acts as keys. The search holds at most
    `ui.search_bytes` UTF-8 bytes: a typed character or paste that would
    exceed them is refused whole, and the drawer's last line says `Search
    is limited to <N> bytes` until the next key or paste.
  - **Highlight.** A search edit keeps a highlight that still matches,
    otherwise highlights the first match (or nothing). Up and Down move it
    a row, PageUp and PageDown a list's height, Home and End to the ends,
    never wrapping, scrolling to keep it in view; while nothing is
    highlighted, each highlights the first match. Rows that reorder keep
    the highlight on the same row; when an update removes the highlighted
    row or it stops matching, the highlight is gone for good, and Enter
    does nothing until the user navigates or clicks.
  - **Mouse** (SGR reports, `mouse.rs`): a left click on a listed row
    switches to it and closes the drawer; one elsewhere does nothing. Each
    wheel notch scrolls the list one row, as far as it goes, without
    moving the highlight.
  - **Keys** come from the input router (#109). Escape closes it (a bare
    Escape after 20 ms, or at once on a kitty host); with
    Ctrl+[ as the prefix a bare Escape waits as the prefix and cannot
    close it. Closing changes neither the selection nor control. Enter
    switches to the highlighted row (below, #108 and #110) and closes it;
    forward Delete (`ESC [ 3 ~`) asks to terminate or remove the
    highlighted row ([below](#delete-in-the-sessions-drawer-117)), the
    drawer staying open behind the confirmation. Ctrl+F closes it and
    jumps (#114). While rows exist and nothing is selected, the body
    reads `No session selected.`
- **Exit** is the coordinated shutdown [below](#exit-and-coordinated-shutdown-118).

## Selection, control and painting (#108)

- **Selection.** Initial selection selects a row at startup (below, #266);
  Enter selects explicitly. Once a session is selected, no arrival moves
  the selection. Selecting submits
  Acquire through the session's client (`supervisor.rs` numbers each request
  from 2, after Open, and matches each answer to its request). A request
  enters the client's pending ledger, and takes its ID, only once the
  library accepts it; a refused one is answered at once and consumes no ID.
  The ledger holds at most `queues.request_records` + `queues.operations`
  requests (every request the library may have accepted), and one more is
  refused at once. A session selected earlier is yielded when another
  is selected (Switching, below). Enter on other rows is #110's
  (below), and on disconnected and final rows
  [#116's](#disconnection-read-only-history-and-passive-recovery-116).
- **Terminals** (`terminal.rs` and `terminal/`, pure): each session has one `climon2-vt`
  model, kept by session ID for the whole run and bounded by
  `memory.client_bytes` and `history.max_rows`: the model holds what the
  library's share leaves of that budget, never a second allowance (#119,
  closing the gap recorded on
  [#120](https://github.com/jackgeek/climon2/issues/120)). Its client's
  records drive it: a grant
  starts a control period; each Restoration begin stages a separate model
  (a newer one supersedes it, and it never becomes current); its Display
  bytes build it; Restoration complete replaces the model and its history
  whole, and only then is Ready submitted, also for a background controller.
  Live Display bytes update the current model, but a Display at a geometry
  the model does not have (after a Geometry with no restoration yet) marks
  it stale: it is never reflowed and takes no more bytes until the next
  restoration replaces it. The model never answers queries and nothing of
  the session reaches the host. A revocation, or the end of the client,
  ends control and abandons a staged restoration; the model is then a cache
  and is never shown, nor while a later grant's restoration is staged. A
  Command final (from the Initial metadata or its own record) freezes the
  view: the last output and the release that follow change nothing, and the
  frozen view stays shown, but only if the control period held then had
  applied a restoration; otherwise (after a revocation, or during the
  period's first restoration) no view is shown, never an earlier period's
  cache or a blank model. The daemon sends Command final only after the
  output drains (#88), so no Display is held or guessed. A finished session
  is sent no Resize. Applied, Ready accepted and painted are distinct; input
  may use the period's authority only with all three and a current model
  (`Terminal::input`, which the input router checks). Painted is decided before each
  frame: true only for the selected session's terminal while nothing covers
  its canvas and the host has room, so selecting another session, opening
  the large sessions drawer or key introduction, or a too-small host closes input until a
  frame shows the restoration again. The control label ignores visibility
  (owner decision, 2026-11-14): `Controlling` once the restoration is applied
  and Ready accepted, even while the canvas is covered.
- **A restoration on demand** (`terminal/presenting.rs`,
  `monitor/presenting.rs`, #1317, ADR 0012): `Monitor::restoration(id,
  budget)` serializes a restoration of the terminal content a session's
  canvas shows (the live model, the view frozen at the command's end, or
  the history kept once it is not connected), at the model's columns and
  rows and within the budget (`Unrestored::TooLarge` when the screen alone
  does not fit; `older_omitted` when history was left out). From then on
  each Display the current model takes comes as `Event::Presentation`, in
  order with every other event, so a fresh terminal fed the restoration
  and then these bytes holds what the model holds, but for the
  [state no restoration carries](../climon2-vt/README.md#monitor-models),
  such as hyperlinks. A Display can end
  inside an escape sequence or a character: the restoration then ends with
  its beginning and the next bytes finish it. Bytes a staged restoration
  takes never come. When the model changes other than by
  taking bytes (a restoration from the daemon is applied, or output is
  refused part-way) `Event::Superseded` comes once and the bytes stop until
  a consumer asks again. Shortening history for memory relief does not
  supersede: a copy may keep older history than the model. Nothing is kept
  once delivered, and with no restoration asked for no event comes.
- **Canvas.** The selected session's active screen is painted directly below
  the top row at the model's geometry, clipped to the host, with blank
  margins: each cell's character and combining marks, a wide character over
  two columns (blank if the right edge would cut it; the engine's width, never
  a re-measured symbol, decides what a cell covers, and the next cell is
  placed with CUP wherever the host may measure it otherwise), colours and
  rendition (each underline style with its own SGR 4 subparameter, `4:2`
  double, `4:3` curly, `4:4` dotted, `4:5` dashed and plain `4` single,
  carried beside the Ratatui frame, whose cells hold only whether they are
  underlined; SGR 58
  only on an underlined cell with a colour of its own, in the T.416 colon
  form, since SGR 0 resets it and a host that does not know it skips the
  colon form whole). Its cursor is shown with its
  DECSCUSR shape and blink where the application left it, unless hidden, off
  the host, scrolled out of view or covered by the large sessions drawer or key
  introduction; never in the top row. While its restoration is staged the
  last applied frame stays; before any, the canvas is blank. While the
  application's synchronized update (`CSI ? 2026 h`) is open, the canvas
  painted before it stays, cursor included, for the same session at the
  same host size, while the top row and overlays are drawn as ever; the
  update shows whole once it ends, which the session daemon makes happen
  within vte's 150 ms timeout.
- **History** (#112). A vertical wheel notch over the selected
  application taking input, when it does not report the mouse, scrolls
  its normal screen's view one row into the model's history (up goes
  back; one row a notch, owner decision 2026-11-16), as far as the oldest
  row kept, or one row further once older rows were discarded: there the
  glossary's truncation notice, `[climon2: older session scrollback was
  discarded]`, sits above the oldest kept row (owner decision
  2026-11-16). The canvas then shows that many history rows above the
  screen's top rows, and the cursor moves down with them, hidden once
  scrolled out of view. Output keeps the view anchored on the rows it
  shows, counted per engine step
  ([climon2-vt](../climon2-vt/README.md#read-only-views)); when they are
  evicted it moves to the notice above the oldest row kept, never to
  live. While scrolled back the top row's control slot says `History`
  (owner decision 2026-11-16). Any application input (typed keys, mouse
  reports, a paste) returns the view live and reaches the application;
  scrolling alone changes neither application focus nor input. On the
  alternate screen, which never shows normal history, the wheel is a
  cursor key (up or down, in the application's cursor mode) only while
  the application has alternate scroll (1007) on, and does nothing
  otherwise; the normal view keeps its place until the application
  returns. An applied restoration replaces the model whole, so its view
  is live. The monitor draws only on its own alternate screen, so nothing
  reaches the host's native scrollback.
- **Top row** (owner decision, 2026-11-14). With a session selected,
  fixed-width slots at the right edge, each after ` | `, never move whatever
  their values: its status as the large sessions drawer shows it (Unavailable until
  status reaches the monitor, #95, #107) in 18 cells, its control
  (`Acquiring`, `Restoring`, `Controlling` once its restoration is applied and ready, `Not
  controlling`, or `Ended` once frozen) in 15, the key mode (`Direct` or
  `Prefixed`, #851) in 8, and, unless `tui.show_key_hints` is false,
  `Ctrl+G: sessions` (`Ctrl+5 then Ctrl+G: sessions` in Prefixed mode). The label
  fills the cells they leave from the left; the latest error (a refused
  request, or the model's limit) follows
  it after ` | ` in what the label leaves, so the error is clipped first and
  never squeezes out the label. A host narrower than the slots shows them
  from its left edge, clipped. A label that overflows its cells is
  truncated statically to end with `…` within them, never splitting a
  wide character, and so is a sessions drawer row: nothing marquees (owner
  decision on #112, 2026-11-16). A request
  refused under a restoration since superseded is not an error; a Resize
  refused so is sent again under the current one. Input refused so for want
  of room is lost, and is shown.
- **How long an error shows** (`terminal/failure.rs`; owner decision on
  #2244, 2026-12-25). Until the next applied restoration, a newer error, or
  the next time control is asked for, as selecting the session again does.
  One that says input was lost (`Input not sent`, also for keys past 64 KiB
  typed during a restoration, and `Paste truncated`) stays through every
  restoration of the control period it was lost in, and goes when that
  period ends.
- **Geometry.** The selected controller is asked for the host width by its
  height less the top row: after every grant, on selection and on each real
  host resize, once per control period and size. Background controllers get
  none. A host under four rows or five columns (owner decision, 2026-11-14)
  shows only `Terminal too small` in its top row and sends no resize; clients,
  control and models carry on, global keys still act, and a larger host
  resizes and paints the session again.

## Initial selection (#266)

- **Collection** (`initial.rs`, pure). The monitor collects statuses until
  the first discovery pass has ended and every client started for it has
  left Starting (its Initial metadata reported, it failed, or it is
  connected without `status-v1`) or is `deadlines.start_ms` past the moment
  the monitor started it, measured on the monotonic clock. Clients started
  after the first pass are not waited for. While it collects, the body
  reads `Connecting to N sessions (M ready)` (`1 session` for one, owner
  decision on #266): N clients started for the first pass, M of them no
  longer starting. A resource-blocked row, Awaiting resources (#120), is
  settled: collection never waits for it, and while it awaits resources it
  is never eligible.
- **Selection.** When collection ends, the monitor selects and acquires the
  first eligible row in row order: connected, its status known and not
  final. Not-connected rows, a connected row without `status-v1`, final and
  disconnected rows are never eligible, and the own session has no row. An
  open large sessions drawer or key introduction stays open over it, its highlight
  unmoved. With nothing eligible then, nothing is selected, and the first
  row to become eligible later, a new arrival or a row that was still
  Starting, is selected and acquired once (owner decision, 2026-11-16).
  Any selection, automatic or explicit (Enter on any row, even read-only),
  ends initial selection: nothing is ever chosen automatically again, and
  the choice stays pinned while it starts.
- **Uncertainty.** When collection ends with a client still starting,
  `Discovery incomplete: some sessions are still starting` shows for as
  long as one of them still is: in the body, below any incomplete discovery
  pass, while nothing is selected, and in the top row's error slot while a
  row is selected, unless that session shows its own error (owner decision
  on #266, 2026-11-16).

## Switching, revocation and taking control back (#110)

- **Enter by row condition** (`registry.rs`, one `Kind` per row): a
  connected row not known to be final, a connected Unavailable row
  included, is selected and acquired; a Starting row, or an Unavailable row
  with no connected client (uncertain or failed), is selected without
  acquiring, and acquired as its client opens (#1963, below); disconnected and final rows are selected read-only (#116,
  below). The monitor's own session has no row to press Enter on. An
  Awaiting resources row is selected read-only like a Starting one, with its
  condition, any retained cache and its overlay, and acquired once
  admitted and connected (#120, #1963).
- **Switching** yields the session switched away from (ADR 0019, #1310),
  where it is a session of this machine whose daemon offers `yield-v1`
  and the monitor's connection is an attachment. Its client stays
  connected and its row keeps its title, status and toasts. From that
  moment its terminal holds no control: nothing more is asked under the
  old authority, no view of it is kept, and a grant that arrives before
  the Yield's answer is not held. A Yield refused for want of room goes
  once an answer frees some. Each terminal remembers, in memory only,
  the Yield it owes and the control wanted meanwhile
  (`src/terminal/yielding.rs`). Control that is wanted again before the
  Yield is answered is asked for only once it is, and the session shows as
  Acquiring until then: the session daemon counts the monitor as the
  controller until the Yield takes effect, and an Acquire from the
  controller brings neither a grant nor a restoration. A Yield refused for
  good gives up the control wanted and shows why; a new Yield goes first
  when control is asked for next.

  Whenever the monitor comes to show a session it acquires it afresh,
  whoever controls it (owner decisions, 2026-12-22): Enter or a click on
  its row, the switch keys, the attention jump, a selection that falls
  to it because the row selected went away (`Monitor::fall`), initial
  selection, and the reconnect below. A monitor that loses control to
  another client takes nothing back by itself. The terminal interface
  sends no Retake. That is its choice: a consumer whose user did not
  choose the session asks for an automatic return instead (Several holders
  below), and `src/supervisor/client.rs` reads the library's declined
  Retake, a success with its own result tag, as a refusal, so nothing can
  take it for a grant.

  With a daemon that lacks `yield-v1`, and for a remote session whose
  link does not carry Yield (#1312), switching keeps control in the background as before: the client
  stays, its model stays live, it gets no input or resize, and Enter on it
  again acquires it, which the daemon answers without a new restoration.
  A session that ends while yielded shows its outcome and its last
  screen (#1913): the monitor receives none of its output while it runs,
  and its session daemon sends the final screen and history once as it
  ends, if nobody controlled it since the yield. The terminal stages it
  without control, applies it at its completion with no Ready, and shows
  it only once the end is known, as the frozen view of any ended session
  (`src/terminal/last.rs`). One that is cut short, or over the model's
  limit, is dropped without an error, and the session then shows its
  outcome alone.
- **What the canvas shows.** A selected session with a live or frozen view
  shows it. Otherwise a connected session the monitor neither controls nor
  is acquiring (revoked by another client, failed acquisition, or a row
  selected without a client whose client connected) shows only the take control screen,
  centred: `This session is being viewed elsewhere.` once another client
  revoked the monitor's control on this connection, otherwise
  `This session is not controlled here.` (#400); it names no key (#2053)
  and never shows cached output. A row selected
  without a connected client shows `No terminal content is available.` and its condition
  (`Starting` or `Unavailable`), unless it has retained history (#116,
  below). A connected session the monitor is acquiring, or before its first
  restoration, shows a blank canvas.
- **The take-control key** (`client.take_control_key`), unprefixed, acquires
  the selected session while it shows the take control screen, and is consumed
  either way when nothing takes input, also on a host too small to show
  the take control screen (owner decision on #110); inside the large sessions drawer or key
  introduction it does nothing, and for the ready controller it is
  ordinary input. Prefixed it is two literal bytes (#109).
- **Automatic only once.** The monitor acquires on Enter, the take-control
  key and the attention jump (Ctrl+F) to a session it does not control.
  The one automatic Acquire is initial selection's, at most once (#266).
  A grant the daemon makes by itself (promotion or hand-back) is applied
  and Ready is sent, in the background without selection, input or resize; the selection is kept through revocation,
  completion, loss and failed acquisition, and input never goes to another
  session.

## Disconnection, read-only history and passive recovery (#116)

- **Classifying an end** (`supervisor.rs`, `supervisor/client.rs`). Each
  instance that is over is retried as its terminal evidence's retry says
  (none, passive or permanent), or passively when the monitor stopped it
  itself (a failed notification lookup or drain, a run that returned
  without terminal evidence). Open's refusal ends the stream by itself, so
  its evidence decides. A refused release is retried when a later load may
  succeed (the library missing, missing a dependency or of another
  architecture, a contained bootstrap failure, or no load thread), and is
  otherwise permanent; create's refusal is permanent for invalid arguments,
  an unsupported revision or limit or another release, otherwise passive.
  Nothing is retried once the client delivered the command's final outcome
  (the library also says none then), or once destroy failed, when worker
  cleanup cannot be confirmed: that row says `cannot confirm the client's
  cleanup: <error>` and is never replaced; its unconfirmed cleanup makes
  the monitor's exit a fail-stop (#118, below).
- **Passive retry.** A retry waits until the old instance's deliveries and
  handles are released, its run has returned and its owner has destroyed it
  and been joined, then a backoff (`supervisor/backoff.rs`): from
  `retry.initial_ms`, doubling with saturation to `retry.cap_ms`, each delay
  with fresh uniform jitter of up to `retry.jitter_percent` either way,
  clamped to the cap, with no attempt-count cutoff; an open client starts
  the next backoff afresh. The new instance has the session's next
  connection generation (the first is 1) and its own library log; it is
  created with the same startup, never replays a request (input, Acquire,
  Ready, a paste, Kill) and never acquires: the row shows the
  take control screen once it opens, until the user acquires. A recoverably refused
  release is loaded again, once, when a waiting session's retry is due. A
  session discovery proves gone (its daemon not running) is never retried
  again (owner decision, 2026-11-16). Shutdown starts no retry. A retry
  that is due waits for its start like a first start, in its own lane, and
  through admission (#120); #119 reuses this path for a
  session dropped at its memory limit.
- **Rows** (`registry.rs`). A row learns its recovery with its end: retrying
  with its diagnostic, or rejected for good with why. A retry's new
  instance makes it Starting, then Unavailable if it fails before opening
  or Disconnected if it ends after; it is never a first start, so it never
  holds initial selection. A new connection ends recovery and drops the old
  connection's stale status, so only the new client's reports label the
  row (#107's review). A known final outcome survives every loss, and a
  loss alone is never shown as completion. Discovery proving the session
  gone marks a not-connected, not-final row so for good: `Session no
  longer exists`, the state #117's Delete reads to offer Remove alone.
- **Enter** on a disconnected or final row selects it read-only without
  acquiring, as on Starting and Unavailable rows with no connected client.
- **What a not-connected row shows** (`lib.rs`, `screen.rs`). A row neither
  connected nor known final shows its terminal's retained history
  read-only: the model as its last applied restoration and the output
  after it left it, from any generation, without a cursor, with no input,
  resize, acquisition or acknowledgement; the wheel scrolls it a row a
  notch. The control slot reads `Read-only`, and the read-only history tab
  (#1483), in the session frame's top edge, or on the history's top row
  without a frame, reads `<status> · Reconnecting... · read-only history`
  while a retry is scheduled or running (`<status>` is `Disconnected` while
  the retry's client is Starting),
  `<status> · Not reconnecting: <why> · read-only history` once rejected for
  good, or `Session no longer exists`. Without one (no restoration was
  ever applied) it shows `No terminal content is available.` and its
  condition, and under it exactly `Reconnecting...`,
  `Not reconnecting: <why>` or `Session no longer exists`, with the control
  slot blank. Either way the top row's error slot carries the row's
  diagnostic (owner decision on #116), unless its terminal has its own
  error. `Session no longer exists` shows there even then: the terminal's
  error may only be a request the lost connection cancelled. A final row
  shows only the view frozen at its end (#108), under the tab
  `<status> · read-only history`, never an earlier period's cache, otherwise
  no content and its outcome. A
  connected row, revoked or reconnected, still shows only the take control screen,
  never its cache. Global actions work from every one of these screens.
- **Rejected updates** (#119; owner decision 2026-11-16). An update a
  session's model refuses, live output or a restoration, shows `terminal
  model over its limit: <needed> bytes needed, <limit> allowed` in the top
  row's error slot and drops its client: the supervisor fails it, the row
  is Unavailable with that diagnostic, its model keeps the page its
  accepted output produced, read-only like any retained cache, and the
  client is retried passively through this path. Other sessions go on.

## Admission and fair scheduling (#120)

- **Admission** (`climon2-embed`'s `admission.rs`, pure). Every reservation is
  admitted whole or not at all against aggregate accounting: memory within
  `memory.total_bytes` less the monitor's parser, and descriptors within the
  process's soft descriptor limit (read afresh each time, so a raised limit
  admits more) less `resources.descriptor_headroom`. This library never
  changes that limit: `descriptors_needed` says what the limits need, and the
  `climon2-monitor` program raises its own to it at the start on macOS and
  Linux (#1256). The monitor starts no other program, so none inherits it.
  Each holder holds one
  reservation, so a release counts once however many clients use it.
  - Before the dynamic loader opens a release: its configured
    `resources.release_bytes` and `resources.descriptors_per_load`, and the
    load thread's stack (`resources.stack_bytes`, which that thread gets),
    held until the load returns. A refused release whose handle the loader
    never opened (missing, missing a dependency, of another architecture, or
    no load thread) is freed; any other handle and its reservation stay
    until exit.
  - Relaxed pre-load qualification (confirmed 2026-11-08): once loaded, the
    release's qualified requirements come from its bootstrap. Qualified
    workers above `resources.max_workers_per_client`, or a qualified instance
    allocation the library's share of `memory.client_bytes` cannot hold
    beside its queues and one frame, reject the release explicitly and for
    good, before any create. Otherwise its reservation is raised to the
    greater of configured and qualified before any create; a raise that does
    not fit leaves it resource-blocked with its handle loaded.
  - Before each create: the library's share of `memory.client_bytes`, the
    owner's stack and each qualified worker's stack (each the greater of
    `resources.stack_bytes` and the qualified stack) and the greater of
    `resources.descriptors_per_client` and the qualified instance
    descriptors, held until the instance is destroyed and its owner joined,
    so partially started instances stay counted.
  - The bytes admission holds are counted beside the parser, unapplied
    reports and every model when history is kept within
    `memory.total_bytes` (#119's pressure policy).
- **Resource-blocked rows.** A session admission refuses, or whose release
  it refuses, shows `Awaiting resources` in the not-connected group, sorted
  by when it entered that condition (a changed reason keeps that time), with
  what is short in the top row's error slot. It is reconsidered at most once
  per `retry.admission_ms`, never in a busy loop; freed capacity admits it at
  its next reconsideration.
- **Fair starts** (`supervisor/queue.rs`, pure). First starts run newest
  created first, then ascending session ID; after
  `scheduling.newer_start_burst` newer starts the oldest waiting eligible one
  has its turn. Passive retries wait in their own lane in arrival order, and
  the lanes take turns when both have a session ready (owner decision on
  #120). A session whose release is still loading, or that waits out its
  admission interval, is passed over and keeps its place, so a stalled
  release holds up no other release's sessions. A Kill-only instance
  (#117's Delete) is admitted ahead of the queue (owner decision on #120).
- **Slow loads.** A load running past `deadlines.load_ms` is logged once as
  `client library loading slowly` and its waiting rows, still Starting, show
  `library loading slowly` in the top row's error slot; it is never aborted
  (owner decision on #120). On glibc a stalled load also holds up every new
  thread (the loader's TLS lock), so meanwhile no new client or discovery
  probe starts, even of a loaded release; running clients, the large sessions drawer and
  exit carry on. Whether to keep threads ready for that is an open owner
  question on #120.
- **Not yet:** mandatory identity exhaustion has no coordinated failure
  (#118's fail-stop does not cover it); model growth, renderer, search, toast and identity state are not reserved at
  admission; and the operating system's thread limit is met only as a
  failed thread start (Unavailable, retried passively).

## Delete in the sessions drawer (#117)

- **The confirmation** (`delete.rs`). Forward Delete (`ESC [ 3 ~`) alone,
  never Backspace (owner decision on #117), opens it over the sessions
  drawer on the highlighted row, unless a Delete of that row is already under way:
  then it opens nothing, so a repeated Delete never sends a second Kill.
  It keeps that session's ID whatever the rows do. Its box, titled
  `Delete session`, centred below the top row, shows the row's label and
  status as they are now, then `[ Cancel ]`, focused first, and in red
  `[ Terminate and remove ]`, or `[ Remove ]` once the session is final
  or discovery proved its daemon gone (owner decision on #116). The focused
  button is bold on the highlight's fill (#1486). Tab, Shift+Tab, Left
  and Right move the focus, Enter or Space presses it, a click presses
  either button and Escape cancels (owner
  decision on #117); other keys and pastes do nothing, so
  nothing reaches a session, and the host cursor is hidden. Should
  discovery drop the row meanwhile (a session never connected, proven
  gone), the dialog closes. Inside it prefix+x exits the monitor, Ctrl+F
  cancels it and jumps (#114), and `Ctrl+G` and Ctrl+B do nothing
  (owner decision on #117). Either decision returns to the drawer.
  Cancelling sends nothing and never acknowledges attention (Confirmed
  2026-11-08). The key introduction lists `Del  Delete the highlighted
  session`, `Del (fn+⌫)` on macOS (owner decision on #117). The monitor's
  own enclosing session has no row, so it is never deleted (owner decision
  on #117, amending spec #73).
- **Confirming** takes the offer as it stands then, so a session that
  became final while asked is only removed, and the row shows
  `Terminating` or `Removing` in its status column until it goes. It keeps
  the ordering group and place it had, whatever its session, connection or
  relay's link does meanwhile (#2078). The attention jump, the host attention
  count and initial selection go by the session's status now, not by that
  place. Other sessions stay usable throughout.
- **Kill** (`supervisor.rs`). Terminate and remove submits one Kill,
  requiring no family as `c2 kill`'s does, through the session's open
  client, or, when it has none (a client that failed, is starting, is
  waiting for a retry or never started), through a Kill-only instance: no
  Open, its Kill as request 2, never retried, and its row learns nothing
  of it but the Kill's outcome. Kill-only instances start ahead of every
  waiting client in the start lane: admission (#120) reserves each before
  any queued session, and one it refuses is reconsidered at most once per
  `retry.admission_ms`. While a Kill is wanted or pending, the session's
  waiting start or retry is held. A Kill's termination result, or a
  known-final refusal's, is the row's final outcome.
- **Removal.** The session is removed only once its end is known (from
  the Kill, or the client's own Initial metadata or Command final) or it
  needed no Kill, and no instance of it is left: each is asked to stop,
  its deliveries and handles released, destroyed and its owner joined.
  Then the row is dismissed for the run (the registry's run-local
  dismissal: discovery never lists the session again, whatever it finds,
  and nothing is persisted), and its terminal model and retained history
  are discarded; nothing else is deleted, its logs included. A selected
  row's selection falls to the row now at its place, else the one before
  it, else none, and the open large sessions drawer's highlight likewise among the
  rows it lists. The monitor takes control of the row its selection falls to (`Monitor::fall`; owner decision, 2026-12-22) and routes no input by itself.
- **Short of removal.** A refused Kill ends the Delete: the row is back to
  its status, and that status's place, with `Termination refused: <why>`, a retry it held is
  started again, and Delete may ask again. A failed or lost one (or a
  client ending before its Kill was answered) keeps the row Terminating
  with `Termination not confirmed: <why>`; the Kill is never sent again,
  and only a passive client (the open one, or a retry after a backoff)
  learns the outcome. A Delete whose instance's cleanup cannot be
  confirmed stops there with `Termination not confirmed: cannot confirm
  the client's cleanup: <error>` (the fail-stop is #118's). The top row's
  error slot shows these first, before the terminal's own error and the
  recovery diagnostic.

## Paste, mouse and focus (#111)

- **Paste** (`router.rs`, `climon2-embed`'s `stream.rs`). The router passes a
  bracketed paste on as data, read by read, holding back only bytes that
  may begin its end marker until the next byte decides, so a paste is
  exact however the host splits it. It goes to the target that took
  application input when it began (the selected, controlling, ready,
  painted session with no modal and room on the host), with the
  application's own markers (`ESC [ 200 ~`, `ESC [ 201 ~`) only if the
  application had bracketed paste on then, and otherwise as the payload
  alone. A prefix pending when a paste begins reaches that target as one
  literal prefix first; with no target taking input the prefix and the
  paste are discarded. An open modal owns a paste and discards the prefix:
  the large sessions drawer's search takes the paste as one line (#113), the key
  introduction discards it. A paste a modal covers part-way is cut (below),
  and the search ignores the rest of it, which it never saw begin. The supervisor submits a paste's parts as input in
  chunks of the same size as typing, its markers in chunks of their
  own; once the library refuses one (owner decision
  on #111), the top row's error slot says `Paste truncated`, the rest of
  that paste is discarded, and an application that received any of its
  start marker is owed the rest of it and the end marker: submitted after
  every answer, when the library may have room again, and before any later
  input to that session, until the library accepts it.
- **Target changes.** A change of the selection, of whether a modal covers
  the canvas, or of the selected session's control period (a grant,
  revocation, the end of its client), seen between two reads, discards a
  pending prefix. A new restoration in the same period does not: a
  resize (#1919) or falling behind (ADR 0027) brings one. A paste or a mouse gesture
  belongs to the target, and the authority, that took input when it began;
  once that target stops taking input for any reason (those changes, a
  too-small host), the rest of it is discarded through its end marker or
  release, even if the target takes input again, and never goes to another
  session, period or restoration. A bracketed paste cut short so leaves
  its application inside the paste, so (owner decision on #111) while the
  control period that received it lasts, its terminal owes the end marker
  and submits it, before anything else, under the session's current
  authority as soon as that restoration is ready: at once for a
  too-small host, after a new restoration once its Ready is accepted.
- **Input that may not have arrived** (#2114, `src/unconfirmed.rs`).
  `Event::Unconfirmed` names a session whose typed input is in doubt: its
  client ended with keys or a paste unanswered, kept or still queued in the
  client library (`cancelled`), one of them failed without a refusal, or a new restoration or the client's end cut a paste.
  It comes once a step, not at all once the command has ended, and nothing
  is sent again. A mouse report counts for nothing.
  When control changes hands nothing is owed: the daemon itself ends a
  bracketed paste it saw begin. A paste cut short after the input queue
  truncated it owes no second end marker: what the truncation still owes
  goes under the current authority instead.
- **Mouse** (`mouse.rs`). SGR reports are hit-tested: a press inside the
  selected session's canvas below the top row, within its geometry and the
  host, begins a gesture the application owns; one anywhere else (the top
  row, a margin, any report while a modal is open or nothing takes input)
  begins a gesture the monitor keeps; while the large sessions drawer is open, its
  reports go to the large sessions drawer (#113), and otherwise nowhere. Every later report of a gesture, until its release, goes to
  its owner, at the nearest application cell when it strays, or is
  discarded, with the rest of the gesture, once its owner stops taking
  input. Motion and the wheel outside a gesture go where they land. An
  application receives an event translated one row up, only as its
  reporting mode asks (1000 presses, releases and the wheel; 1002 also
  motion with a button held; 1003 any motion) and in its encoding (SGR;
  UTF-8, coordinates up to 2015; or single bytes, values up to 223, where a
  release is button 3), and nothing it cannot encode. The host mirrors the
  tracking level of the application whose canvas is shown uncovered (owner
  decision on #111): click-only (1000), button-event (1002) or any-event
  (1003), switched in `screen.rs` beside the keypad mode by resetting the
  old mode and setting the new one. While that application reports nothing,
  a modal covers it, another session or no session is shown, or the host is
  too small, the host is in the monitor's own button-event tracking (1002),
  as it entered; leaving resets every mode. The wheel over an application
  that does not report the mouse scrolls its history or sends cursor keys
  (History above, #112).
- **Host focus.** The host's focus reports bypass keys and set whether the
  host has focus, assumed until it reports otherwise. A host that never
  reports focus cannot be detected: its focus is always assumed, and nothing
  on screen says so (owner decision on #111). Viewing, which host focus
  ends without dropping control, arrives with #114.
- **Application focus.** A session is keyboard-focused while it is selected,
  its consumer reports it `Viewed` (no modal covers it and the user's focus
  is on its canvas) and the host has focus; every other session is not.
  Before each frame, each ready controller (Ready accepted) whose client
  opened with `focus-v1` is sent Focus for a desire it was not yet sent
  under its current restoration: so opening the large sessions drawer or the key
  introduction, switching away and the host's focus out send focus out to
  the session that had focus, closing them or the host's focus in send
  focus in, and a newly ready restoration (a grant, a hand-back, a new
  restoration) sends the current desire once, never an earlier one. The
  daemon forwards a changed focus only while the application has focus
  reporting on, and the current one once when it turns it on. A session
  whose client or daemon lacks `focus-v1` is sent no Focus and stays usable.
  Like a host that never reports focus, this limitation is documented here
  only; nothing on screen says so (owner decision on #111).

## Viewing, acknowledgement and attention (#114)

- **Viewing.** The monitor views the selected session only while it
  controls it with its restoration applied and Ready accepted, the frame
  just painted shows it uncovered by any modal on a host with room, its
  view is live (not scrolled back into history), the host has focus
  (assumed until the host reports otherwise) and no toast covers any cell of
  its canvas (#115). After each painted frame, each
  session whose client opened with `status-v1` is sent Set viewing under
  its current authority when that changes; a control period starts not
  viewing, as the daemon's does. Viewing never acknowledges by itself.
- **Coalesced reports.** Focus and Set viewing are coalesced per session
  (owner decision on #114): while one of a kind is unanswered no other of
  that kind is sent, and once it is answered, accepted or refused, the
  latest desire goes if it differs from the one last sent. Toggling the
  large sessions drawer on a slow daemon so puts at most one Focus and one Set viewing
  per session in the library's operation queue (`queues.operations`), not
  one per change, which had filled it and got typed keys refused with
  `queue_full`. The
  end of the client forgets an unanswered one; a revocation does not, as
  its answer still comes. Acknowledge is not coalesced: one per explicit
  action, and a deferred one waits until Set viewing true was sent in the
  current control period, so the daemon never refuses it as not viewing
  while a coalesced viewing report is still held back.
- **Waiting for room** (`terminal.rs`, `terminal/report.rs`; owner decision
  on [#1266](https://github.com/jackgeek/climon2/issues/1266)). A Ready,
  Resize, Focus or Set viewing refused for want of room (`CM1_FULL`) had no
  effect: the terminal forgets it was sent, shows no error, and sends none of
  the four until its session answers a request. Then a Ready goes again if its
  restoration is still applied and unready, and the other three are decided
  afresh, as after any change, so the latest value goes under the authority
  held then, or nothing. The supervisor says whether a refusal may wait
  (`Declined::full`): only while another request of the instance is
  unanswered, so each wait has an answer to end it. A relay's Request refused
  and the full pending ledger are the same refusal. Everything else keeps its
  refusal: Input, Acquire and Acknowledge are shown, and a paste is cut.
- **Acknowledgement.** Enter on a connected row, Ctrl+F, and closing or
  cancelling the large sessions drawer back to the selected session (Escape or a click
  outside) each defer one Acknowledge for that session. It is submitted,
  after the viewing report, once the session is viewed: an action made
  while the host is unfocused, the view scrolled back, the host too small
  or the session not yet ready acknowledges once that clears (owner
  decision on #114). It is cancelled when the target context changes
  first: another selection, a modal opening, control lost or another
  control period. An Acknowledge a newer restoration of its period
  superseded (a resize) is deferred again. Closing help, host focus-in and
  visibility never acknowledge.
- **Ctrl+F.** From any screen, the connected row needing attention with
  the newest daemon change at the keypress (the lower full session ID on a
  tie); acknowledged, final, disconnected and not-connected rows never
  qualify. It closes the large sessions drawer and the key introduction, selects the
  session, acquires it only when the monitor neither controls nor is
  acquiring it, returns its view live and defers its acknowledgement. With
  none, the selection stays and `No sessions need attention` shows in the
  top row's error slot, or the body when nothing is selected, for 3 seconds
  (owner decision on #114). The prefix then uppercase J and a pasted `Ctrl+F` are input.
- **Host attention.** After each painted frame the host hears, through a
  root OSC 7501 report ending in `ESC \`, whether any connected row needs
  attention: `state=blocked:kind=question:app=climon2-monitor` while one
  does, otherwise `state=working:app=climon2-monitor`, the first state and
  then changes only, with no heartbeat or query, and never a session's own
  report. Once a started monitor has released the host on exit, it writes
  the root `state=clear`, before main prints any diagnostic.
- **The host's title (#1504).** The library reports how many connected rows,
  local and remote, need attention (`Event::AttentionCount`), counted as that
  report decides whether any does: the first count and then changes only.
  The terminal interface sets the host's title to `🔗 climon2 (n)`, or
  `🔗 climon2` with none (`../climon2-monitor-tui/src/title.rs`). It pushes
  the host's own title on the title stack in the write that enters the
  alternate screen, and after the root `clear` writes `🔗 climon2` and pops
  it. Nothing a session or relay sends is ever in it.
- **A host that takes no output (#1905).** The terminal interface hands the
  host the attention state and the title as it hands it frames: only once
  the host has taken everything handed to it before, then the newest state
  alone, the report before the title, and nothing that the host last heard
  (`../climon2-monitor-tui/src/attention.rs`, `src/interface/reports.rs`).
  As the monitor ends, a state not yet handed on follows what waits, before
  the root `clear`. Bells, clipboard writes and what the answers to the
  monitor's own queries turn on are bounded where each is queued.

## Clipboard copies (#476, ADR 0023, #1273)

`clipboard.rs` and `clipboard/pull.rs` are pure. A session's daemon holds
its last copy; the monitor keeps only the number and size of the copy it
knows for each session, local or remote, and no copy.

- **Notices.** The supervisor reads each `CM1_CLIPBOARD` record into a
  `ClientEvent::Copy(Heard)`, and `monitor/copying.rs` hands a notice to
  `Clipboard::noticed` with the session's label. A toast queues through
  `Toasts::copied`, a remote session's with its relay's name apart from the
  label, which the TUI draws as the machine chip (#1474), outside the attention ledger, when the notice names a
  copy number newer than the one known: `CM1_COPIED` always, `CM1_COPY_HELD`
  only on a later connection to the session, so the copy already there when
  the monitor first connects raises none and one made while disconnected
  raises one. A copy larger than `payload.clipboard_kib` toasts as too
  large for this monitor, and a `CM1_COPY_TOO_LARGE` as too large to offer,
  with the session's limit. A record that names nothing (a zero, an empty
  chunk, an unknown kind) is ignored.
- **The pull.** The copy command (`Ctrl+Y`, #851) asks the library for
  `Choice::Copy`. `Clipboard::run` starts a run for the active session (the
  session list's highlighted row while it is open, `Consumer::highlighted`,
  else the selected session), unless it already knows how the run ends: no
  copy known, a copy over the monitor's limit, or a session that has ended
  or cannot be reached. Otherwise the supervisor submits
  `CM1_PULL_CLIPBOARD`. The run checks the result's size and every chunk
  against the monitor's limit and the size stated, and hands over the copy
  only when its end arrives with exactly that many bytes. There is room for
  one pull: a run for another session abandons the one in flight, whose
  bytes are discarded as they arrive, and a second run for the same session
  is served by the pull in flight. A session's connection carries one pull
  at a time, so a new run for it waits for the abandoned one to end.
  Nothing is pulled ahead of the command, and nothing is kept after it.
- **The ending.** A whole copy goes out as `Event::Clipboard`, which the
  terminal interface (`../climon2-monitor-tui/src/clipboard.rs`) writes to
  the host as one OSC 52 write, ended by BEL, whatever its size, and then
  says so. Every other ending is a notice and writes nothing. After a
  second unfinished, the notice reads `Fetching the copy…`.
- **Memory.** `memory.total_bytes` always keeps room for one pulled copy and
  its write to the host (`config::ClipboardLimit::pull_bytes`), counted as
  fixed when histories give way, so a pull never asks for room. A session's
  client budget counts no copy. A pulled chunk waiting to be applied is
  charged to its client like any report.
- **Secrecy.** A removed session's known copy is forgotten. Announced and
  too-large copies are logged with the session and size, and a pull's
  ending with the session, never the bytes; the bytes are never drawn or
  kept in history.

## Plain-text snapshots (#1318)

`Monitor::snapshot(id, limit)` gives a consumer's copy panel a session's
screen and history as plain text (spec #1300, "A bounded plain-text
snapshot"), from what its canvas paints: the live or frozen view, or its
retained history read-only. A session with no row, or whose canvas shows
the non-controller placeholder, nothing yet or no content, is refused
(`Refused::NoContent`): a snapshot never shows what the canvas would not.
Each `Line` is a row's text (`Row::text`) and whether it wraps
(`Row::wraps`). The screen comes whole, then history from newest to
oldest while the next whole row fits `limit`; the lines read top first.
`Snapshot::left_out` says older history was left out, cut at the limit or
already discarded by the model. On the alternate screen a snapshot is its
rows alone. A line takes its text's bytes and the `Line` itself, and
`limit` bounds their sum (`Snapshot::bytes`): a screen over it alone is
refused (`Refused::TooLarge`), as a web view's `show` is. While a consumer
holds a snapshot, its bytes count in `memory.total_bytes` beside the
models, the parser, unapplied reports, admitted reservations and the room
for one pulled copy, so the pressure policy counts them too; one over what is left of the total is
refused whole (`Refused::NoRoom`), never cut to fit. `snapshot.rs` is
pure; `monitor/snapshotting.rs` finds the view and the room. How many a
consumer takes at once is the consumer's to bound.

## Toasts and bell (#115)

`toast.rs` and `src/toast/` are pure; the monitor feeds them what the registry
announces. For a consumer with several views, see
[Toasts in several views](#toasts-in-several-views).

- **Eligibility.** Each status needing attention announces its episode ID;
  a final outcome is announced once, and only when the session's Initial
  metadata knew no final outcome, so a final already known at startup or
  first connection never toasts (owner decision on #115). Each episode and
  the final outcome toast at most once per session for the whole run,
  whatever repeats or menus bring. An announcement toasts at once unless
  this monitor viewed the session when it arrived: an episode first seen
  while viewed toasts once a menu (the large sessions drawer or the key introduction)
  opens, while it still needs attention, and every frame with a menu open
  makes such episodes eligible; a final outcome learned while viewed never
  toasts. Another client's or monitor's viewing suppresses nothing.
- **Queue.** The queue holds three toasts, the one shown among them, in
  order; a fourth is replaced by one `More events occurred. Check sessions
  list` toast after them, which every later one joins until it shows
  (owner decision on #115). Nothing fails a connection.
- **Appearance.** One toast shows at a time, flush with the host's
  bottom-right corner inside the four bottom rows the large sessions drawer leaves free:
  a yellow single-line border around the session's label, as the row showed
  it when the toast was queued, after one blank cell, and, on a
  needs-attention toast while `tui.show_key_hints` is on, a row
  `<prefix> then j: jump to attention`; each line ends in `…` when it does
  not fit. It is as wide as its widest line plus four cells, at most 40% of
  the host's width; a toast that has no room for one cell of text and its
  rows waits until it has. Over everything else, menus included, the border
  draws clockwise from the top-left corner in 400 ms over a blank inside,
  the text then shows, held for 2,000 ms from when the frame first showing
  it has finished writing to the host (owner decision on #115, 2026-11-17),
  dims for 300 ms, and the border erases clockwise in 400 ms with the
  inside showing through. A host that takes output late so still sees the
  whole hold. Each frame is drawn for the time it is painted, so no
  obsolete frame waits; a resize redraws the toast at once for the new
  host. A wide character the toast's left
  edge would cut is blanked.
- **Dismissal.** A left click on a toast, or Ctrl+F or Enter on a session
  whose canvas it covers (owner decision on #114), dismisses it: before its
  title has been shown, what was drawn erases at once, as fast as it drew;
  later, its text dims at once and the border then erases. Dismissal never
  selects, acquires or acknowledges.
- **Input.** A toast is nonmodal. While it covers any cell of the selected
  session's canvas, the session is not viewed, so a deferred acknowledgement
  waits until it has gone, yet keys still reach the session. A mouse report
  outside any gesture that lands on a toast is the toast's; a gesture begun
  before a toast appeared keeps its target over it through its release.
- **Bell.** With the saved `bell` preference on (the default), one BEL
  follows the frame that first shows each toast's full title, once written,
  the overflow toast included; never per frame, redraw, resize or coalesced
  announcement, and never for a toast dismissed before its title showed. With
  it off only the BEL is skipped: the library emits `Event::Bell` regardless
  and the terminal interface does not ring it.

## Memory accounting, bounded history and cadence (#119)

- **The client budget split.** `memory.client_bytes` is one budget per
  session: the client library's `client_bytes` is its request and event
  queues, one wire frame and its 1048576-byte instance allocation, and the
  session's terminal model may hold the rest (owner decision on #119; the
  split rule is an open owner question). The startup check counts the
  library's share beside the largest session's model and page.
- **Rejected updates.** See the recovery section above: a session whose
  model refuses an update is Unavailable, its last safe cache read-only,
  and its client is retried passively; a connection is dropped once, and
  what it still delivers drops nothing more.
- **Reports in flight** (`supervisor/backlog.rs`; `climon2-embed`'s `backlog.rs` and `stall.rs`). The supervisor copies
  each delivery into reports and releases it at once; each report is then
  charged to its client, by the allocation it holds (capacity, not
  length), until the UI has applied it. A reporting client whose
  unapplied reports fill `queues.event_bytes` is not drained: its records
  wait in the library and nothing is dropped. Once that congestion lasts
  `deadlines.delivery_stall_ms` the client is failed explicitly with
  `delivery congestion lasted past <N> ms` and retried passively. Exit
  drains every client regardless.
- **Work quanta** (`cadence.rs`). The UI applies client reports in fair
  turns: each client for at most `ui.client_quantum_ms`, all of them for at
  most `ui.background_quantum_ms` a turn, the next turn starting after the
  client served last. A report is one bounded step (a display chunk is at
  most `transfer.chunk_bytes`); what is left waits, still charged.
- **Render cadence** (`cadence.rs`). Output alone paints at most `ui.fps`
  frames a second: a frame not due is skipped, never queued, and a later
  step paints the scene as it is then, so obsolete animation frames are
  dropped. A host read paints at once, as do a revealed canvas and a
  resize, so input, the large sessions drawer and exit never wait for the cadence; every
  frame counts toward it.
- **Bounded history** (`pressure.rs`, `lib.rs`). After each turn, each
  session's history (what its model holds beyond its current model) is
  kept within `memory.history_bytes_per_session` by shortening its own,
  oldest chunk first; then, while all histories exceed
  `memory.history_bytes_total` or what the monitor tracks (its parser,
  every model with its staging, every unapplied report) exceeds
  `memory.total_bytes`, caches of sessions not connected yield a chunk at a
  time, unselected ones least recently inspected first and the selected
  ones, held or read, last. A connected session's history is bounded only by its own
  budgets. No cache gives up the chunk holding its newest page, and a
  shortened history shows the truncation notice above its oldest row.
- **Identifiers.** Connection generations start at 1 and strictly increase
  per session; once a session's are exhausted it is never attempted again
  (`connection generations are exhausted`, rejected for good). Request IDs
  start after Open's and are refused, consuming nothing, once exhausted.
  Neither wraps. With `test-hooks` only, `CLIMON2_MONITOR_FIRST_GENERATION`
  and `CLIMON2_MONITOR_FIRST_REQUEST` start them near exhaustion.
- **Not yet:** the aggregate pressure order is proven over real terminal
  models in unit tests, not yet in the packaged monitor; live models are not refused growth for aggregate
  pressure before allocation (only their own limit and the per-session
  history budget bound them); renderer, search, toast and identity state
  are not yet charged to `memory.total_bytes`; and library `snapshot`
  measurements and total process memory are not yet reported.

## Exit and coordinated shutdown (#118)

Prefix+x and the catchable SIGINT, SIGTERM and SIGHUP take one path
(`lib.rs`, `supervisor.rs`, `shutdown.rs`, `failstop.rs`):

1. Application input, acquisition, discovery and retries stop at once:
   nothing read after prefix+x is routed (keys read before it in the same
   read reach the session first), discovery starts no pass after the
   current one, and the supervisor schedules no start or retry. The
   supervisor learns of the exit once its current round ends: a round's
   drains end a 20 ms tick after its wait, each instance drained at least
   once and each round starting one instance further on, so instances
   whose deliveries never end neither starve the others nor keep it from
   reading the exit (#462).
2. One deadline, `deadlines.shutdown_ms` from the exit request, bounds the
   rest. The supervisor first waits until every input chunk an open client
   accepted is answered, at most `deadlines.operation_ms` and inside the
   same deadline (owner decisions on #109 and #118), then asks every
   instance to shut down at once, again each round, passive, controlling,
   partially started and failing alike, so a slow one holds up no other.
   It keeps draining and releasing deliveries, releases each instance's
   handles once it is over, lets its owner destroy it and joins that owner,
   and joins every release load thread; the UI thread stops discovery and
   joins its thread once its pass ends. The supervisor's waits and drains
   stop at the deadline, as far as the platform timer allows (Windows wakes
   a wait at its scheduler tick, about 15.6 ms), and the UI thread waits a further 200 ms
   handover grace for its report, since a loaded host can schedule its
   thread late (owner decision on #455). A supervisor that has not
   reported by then is `client supervisor unfinished`, and nothing is
   claimed of the sessions it waited for. The deadline runs on
   `Inputs::shutdown_clock` (the terminal interface gives `Shutdown`,
   which reads `shutdown_now`), and the supervisor's scheduling, its
   admission intervals, backoffs and start deadlines, on
   `Inputs::schedule_clock` (the system's), so a test moves both. Each
   reading at which the deadline still holds is told to the clock
   (`Clock::kept`, `shutdown deadline`), as is each at which a
   resource-blocked session still waits out its interval
   (`admission interval`).
3. Meanwhile the host is still read: input, repeated prefix+x and further
   signals are discarded and never restart the deadline or change the
   status. The screen reads `Exiting: waiting for N sessions` (`1 session`
   for one; owner decision on #118), the sessions shutdown still waits for.
4. The host is restored: the documented normal-shell baseline (from
   `climon2-vt`) on the monitor's alternate screen, which it then leaves,
   so the shell's cursor returns, then termios, then, once the monitor
   has started, the root OSC 7501 `clear` (`ESC ] 7501;state=clear ESC \`;
   #114) and the title `🔗 climon2`, then the title stack's pop (#1504).
   Only then is any
   diagnostic printed; nothing is printed on a clean exit (owner decision
   on #118). A watchdog bounds this final phase by
   `deadlines.final_host_ms`: a host that cannot be restored by then ends
   the whole process with the climon2 error code, logged as `final host
   restoration unfinished`, never described as restored.

Each kind of evidence is kept on its own and logged per instance, content
free (`client shutdown evidence session=<id> leave=… detached=… closed=…
failed=… ended_by_relay=… workers=… released=… destroyed=… joined=…`): the
daemon's answer to Leave and whether it detached an attachment, connection
closure and the client outcome from the library's terminal evidence,
whether the relay ended a relay session's link on purpose, worker cleanup
from run's report, handle release, destroy and the owner thread's join.
None stands in for another.

**Exit statuses.** The monitor never returns a session's own exit status.

- **0** after prefix+x, and **128 + signal** (130, 143, 129) after a
  catchable signal, only when every current Leave is confirmed or not
  required, every instance is cleaned up and joined, and the host is
  restored. A relay session whose link the relay ended on purpose (a cut,
  a forget, or a new pairing that replaces this hub monitor) needs no
  Leave confirmation, even when the monitor hears of it only after
  shutdown has begun: it knows why the session is over (owner decision on
  #947, 2026-12-12; "Driving remote sessions", below). A relay that is
  forgotten, here, by `c2 monitor forget` or by another monitor of the
  home, is no longer this monitor's: the exit reads the store once before
  it asks any session to leave, gives up the sessions of every relay the
  store no longer holds, as this monitor's own forget gives them up, and
  judges none of them (owner decision on #1113, 2026-12-14, amending
  story 98 and EXT-01 of spec #488: https://github.com/jackgeek/climon2/issues/488#issuecomment-7692828818). A session's
  command failing, a client error resolved on its row and an earlier loss
  whose instance is already cleaned up do not fail it.
- **125**, the climon2 error code, with one diagnostic after the host is
  restored: a render, host input or host output failure (which also takes
  this path), and a client whose connection may have been active when
  shutdown began but whose Leave was rejected, failed or lost, whose client
  failed, or that ended with no terminal evidence: `monitor shutdown
  unconfirmed: session <id>: <what>`. A link that times out, is lost or
  ends any other way still leaves its sessions' Leave unconfirmed. A client
  whose session daemon had ended the connection before any Leave was sent is
  an earlier loss, even when the monitor hears of it only after shutdown has
  begun (#2143): its connection was not active, so it does not fail the exit,
  unless a Kill of that session is unanswered or its answer was lost. A Leave
  that was sent, or that the ended connection refused, stays unconfirmed.
- **125 by fail-stop** when cleanup cannot be confirmed: an instance not
  cleaned up and joined by the deadline, one whose worker cleanup or
  destroy failed (now or earlier in the run), a release load or discovery
  pass still running. The monitor restores the host, sends the root clear
  and prints the same one-line diagnostic, naming each session and what
  is unconfirmed, then ends the whole process with `_exit`: it never kills
  a thread, unloads a library, runs library destructors under running
  client code, or claims a join, release or detach that did not happen.

A native crash or abort in a client library ends the whole monitor and
every client it hosts, with no cleanup promise, and so do uncatchable
signals. Ordinary sessions then keep their own leave policy: the daemon
treats the lost clients as it treats any client that disappears, and
nothing promises an ordinary session survives; kept sessions allow zero
clients.

The general log records `monitor started version=<folder>`, then
`monitor configuration effective=<JSON>` with every effective setting in the
file's shape, then `monitor preference unusable problem=<reason>` if the
preference file could not be used, `monitor preference saved
suppressed=<bool>` or `monitor preference not saved problem=<reason>` for each
save, `unusable saved file kept as a backup backup=<name>` for each file that
counted as missing and was kept, the shutdown evidence above,
`shutdown work unfinished work=<what>`, and `monitor stopped status=<n>` or `monitor failed error=<diagnostic>`,
never terminal content or input.

With `test-hooks` only, `CLIMON2_MONITOR_FAULT=draw` makes drawing fail,
`CLIMON2_MONITOR_FAULT=poll` fails the wait for host input with EFAULT, as
the kernel fails a wait given no descriptor table,
`CLIMON2_MONITOR_FAULT=discovery` stalls discovery before its first pass for
good, and `CLIMON2_MONITOR_FAULT=release`
stalls the host's release for good. `CLIMON2_MONITOR_HOST_READ` is the most
bytes one read of host input takes (#2316). `CLIMON2_MONITOR_SHUTDOWN_CLOCK` names
the file that moves the clock `deadlines.shutdown_ms` runs on
(`shutdown_now`), in the forms the links' clock takes (below). On a clock
that stands still the log says `test hook: shutdown kept at N ms` once the
deadline was compared with that reading and had not passed, so a scenario
repeats an exit just before the deadline however slow the machine is
(#1224). `cargo xtask test` first runs
`cargo test -p climon2-monitor --test build` alone, which builds the plain
binary; the workspace tests that follow unify `test-hooks` through
`climon2-test-term` into the same sibling path.

## Key and search cases (#1321)

`key-and-search-cases.json` holds cases of the routing, search and ranking
rules, generated from this library by `tests/cases.rs`; never edit it by
hand. The web view's page and the terminal interface's router
(`climon2-monitor-tui`, `router/tests/cases.rs`) are tested against the same
file, so all three agree. A change to the default keys, the routing rules,
the search or the palette's ranking makes the file stale, and a test fails
until it is written again:

```text
CLIMON2_KEY_CASES=write cargo test -p climon2-monitor --test cases
```

[`command::Routing`](src/command/routing.rs) holds the routing rules one key
after another: the key mode, a pending prefix, which a change of the
target, what covers it or control drops, a paste, and Send next key to
session.

## On-screen strings

Owner decision on #73 (2026-11-16): every user-visible monitor string lives
in this one table, for the owner to review once. Tickets add their strings
here as they implement them; `<…>` marks a value filled in at run time.

| Where | String | Source |
|---|---|---|
| Top row, nothing selected | `No session selected` | `screen.rs` |
| Body, no rows | `No sessions to show.` | `screen.rs` |
| Body, rows but nothing selected | `No session selected.` | `screen.rs` |
| Body, startup progress while the initial collection lasts (#266, owner wording 2026-11-16) | `Connecting to <N> sessions (<M> ready)`; for one, `Connecting to 1 session (<M> ready)` | `initial.rs` |
| Body, incomplete discovery pass | `Discovery incomplete: the pass deadline passed`, `Discovery incomplete: cannot list sessions: <error>` | `lib.rs`, `screen.rs` |
| Body, or the top row's error slot with a row selected: initial collection ended with sessions still starting (#266) | `Discovery incomplete: some sessions are still starting` | `screen.rs` |
| Host too small | `Terminal too small` | `screen.rs` |
| Annotations editor, a command opening it on a host under 5 rows (#861) | `Host too small`, as the palette's reason and as the notice toast when the host shrinks under it | `command.rs`, `../climon2-monitor-tui/src/interface/annotations.rs` |
| Copy selection, while its consumer holds no text selection (#1507) | `No text selected`, as the palette's reason | `command.rs` |
| Annotations editor messages (#861) | `Not saved. Esc again discards it`, `<Name, Colour or Note> not saved: <why>`, `Not connected: changes not saved` | `../climon2-monitor-tui/src/annotations/mod.rs` |
| Annotations editor read-only reasons (#861) | `This session's daemon cannot store a name, colour or note.`, `The session has ended`, `Not connected` | `annotations.rs` |
| Large sessions drawer annotations pane (#861) | `Unnamed`, `No note` | `../climon2-monitor-tui/src/drawer/large/draw.rs` |
| Take control screen | `This session is being viewed elsewhere.` (taken over) or `This session is not controlled here.` (#400) | `screen.rs` |
| Selected without a connected client | `No terminal content is available.`, then the row status | `screen.rs` |
| Large sessions drawer machine column, while the monitor remembers a relay (#502; #199, item 1) | Blank for a local session; otherwise the relay's name as the monitor remembers it, as a chip: reversed, a space each side, at most 16 cells (#1474) | `registry.rs`; `../climon2-monitor-tui/src/theme.rs` (`chip`) |
| Row and top-row statuses (#107; `Awaiting resources` #120) | `Needs attention`, `Acknowledged`, `Running`, `Idle`, `Succeeded`, `Failed (exit <code>)`, `Failed (signal <number>)`, `Starting`, `Awaiting resources`, `Unavailable`, `Disconnected` | `registry.rs` |
| Row and top-row statuses of a relay whose link is down, unless the row's outcome is final (#511; #199, item 2), or being dialled at its user's word (owner decision on #512) | `Link lost`, `On hold`, `Relay full` (#708), `Upgrade`, `Disconnected`, `Dialling` | `down.rs` |
| Large sessions drawer status strip, above the footer, while the monitor remembers a relay, with no down row highlighted (#511; #199, item 3) | `● <relay>` for each linked relay and `○ <relay>` for each other, two spaces apart | `down.rs` |
| Large sessions drawer status strip over a row whose relay's link is down (#511; #199, item 3) | `○ <relay>: dialling` while a dial its user asked for is under way; otherwise `○ <relay>: <why>; <next>`, `<next>` among `redialling, next attempt in <N>s`, `retrying every minute, next attempt in <N>s`, with ` (see c2 monitor list)` after `<why>` for `Relay full` (#793), `upgrade climon2 on <relay or this machine>, next attempt in <N>s` (`now` in place of `in <N>s` once it is due), `not dialling until you reconnect it`, `not dialling until you pair again`, `not dialling`, and `checking again every minute` after `needs transport <name>: <why it is not loaded>` (#2403) | `down.rs`, `transport_line.rs` |
| Top row's error slot and `Not reconnecting: <why>` for a row whose relay's link is down (#511; #199, item 4) | `<relay>: <why>`, `<why>` among `link lost`, `relay stopping`, `relay restarting for an upgrade`, `protocol violation`, `cut`, `on hold`, `busy`, `replaced`, `relay full`, `incompatible`, `disconnected`, `the relay no longer remembers this monitor`, `forgotten`, `the monitor stopped`, `needs transport <name>: <why it is not loaded>` (#2403) | `redial.rs`, `transport_line.rs`, `monitor.rs` |
| Top-row control (#108) | `Acquiring`, `Restoring`, `Controlling`, `Not controlling`, `Ended` | `terminal.rs` |
| Top-row control slot while the canvas is scrolled back into history (#112, owner decision 2026-11-16) | `History` | `screen.rs` |
| Canvas, above the oldest history row kept once older rows were discarded (#112; the glossary's truncation notice, owner decision 2026-11-16) | `[climon2: older session scrollback was discarded]` | `screen.rs` |
| Top-row label or sessions drawer row that overflows its cells (#112, owner decision 2026-11-16) | `<text, truncated>…` | `registry.rs` |
| Top row's error slot: a paste the input queue refused partway (#111, owner decision 2026-11-16) | `Paste truncated` | `terminal.rs` |
| Key introduction (#105; listed from the command registry since #851) | `<keys>  <command name>` for each command offered with a key that works everywhere, its keys spelled for the key mode and joined by `, ` (`Alt+Down, Ctrl+5 then Down  Next session`), then `<key>  Take control`, `[ ] Don't show again (Space)` (`[x]` once saved), `Continue (Enter)`, titled `Keys` | `introduction.rs` |
| The large sessions drawer's last line, search refused for its length (#113, #858) | `Search is limited to <N> bytes` | `drawer/large/draw.rs` |
| Sessions drawer rows too long for the drawer (#113, owner decision on #112) | the text that fits, then `…` | `drawer/draw.rs`, `drawer/large/draw.rs` |
| Top row's error slot, or the body with nothing selected, for 3 seconds after Ctrl+F finds no session (#114, owner decision 2026-11-16) | `No sessions need attention` | `attention.rs` |
| Toast standing for those a full queue left out (#115, owner wording 2026-11-16) | `More events occurred. Check sessions list` | `toast.rs` |
| Toast for a clipboard copy (#476, owner wording 2026-11-29; no key hint since #851; ADR 0023) | `<label>: copied <size>`; `<label>: copy too large to offer (over <session's limit>)` over `the previous copy is still available` when a copy is known; `<label>: copy too large for this monitor (<size>, limit <limit>)` | `clipboard.rs` |
| Top row's error slot, or the body with nothing selected, for 3 seconds after the copy command, `Ctrl+Y`, sent a copy (#476, #851); the second when its OSC 52 write is over 600,000 bytes (ADR 0023) | `Sent to your terminal's clipboard`; `Sent to your terminal's clipboard. Check it: some terminals cut or drop a copy this large` | `../climon2-monitor-tui/src/clipboard.rs` |
| The same place, for 3 seconds after a right-click on a text selection (#1505) or the Copy selection command (#1507): the first when its copy was written, the second when it is over 65,536 bytes and nothing was | `Sent to your terminal's clipboard`; `Selection too large to copy (over 64 KiB)` | `../climon2-monitor-tui/src/clipboard.rs`, `../climon2-monitor-tui/src/selection.rs`, `../climon2-monitor-tui/src/interface/selecting.rs` |
| The control slot in Snapshot mode, where the band shows with the session frame; with the status bar instead, the error slot for 3 seconds as the mode turns on (#1508) | `Snapshot`; `Snapshot: select and right-click to copy, type to return` | `../climon2-monitor-tui/src/screen/frozen.rs`, `../climon2-monitor-tui/src/snapshot.rs` |
| The same slot after a run of the copy command that handed over no copy (ADR 0023) | `This session has no copy`; `The copy went with the session`; `Cannot reach the session`; `The copy did not arrive`; `Copy too large for this monitor (<size>, limit <limit>)`; `Copy too large: more arrived than its size` | `clipboard/pull.rs` |
| The same slot while a run has been unfinished for a second (ADR 0023) | `Fetching the copy…` | `clipboard/pull.rs` |
| Under a not-connected row's no-content state, and in the tab over its retained history, while a passive retry is scheduled or running (#116, #1483) | `Reconnecting...`; the tab: `<status> · Reconnecting... · read-only history` | `../climon2-monitor-tui/src/screen/mod.rs`, `../climon2-monitor-tui/src/screen/history.rs` |
| The same once recovery is permanently rejected (#116, #1483) | `Not reconnecting: <diagnostic>`; the tab: `<status> · Not reconnecting: <diagnostic> · read-only history` | the same |
| The tab over a final session's retained history (#1483) | `<status> · read-only history` | `../climon2-monitor-tui/src/screen/history.rs` |
| The control slot over any retained history (#1483) | `Read-only` | `../climon2-monitor-tui/src/screen/mod.rs` |
| Under the no-content state, as the whole tab, and in the top row's error slot, once discovery proved the session's daemon gone (#116, owner decision 2026-11-16) | `Session no longer exists` | `screen.rs` |
| The whole host while shutdown waits (#118, owner decision 2026-11-16) | `Exiting: waiting for <N> sessions`; for one, `Exiting: waiting for 1 session` | `screen.rs` |
| After exit, on the shell, with the climon2 error code (#118; only on failure, owner decision 2026-11-16) | `climon2: error: monitor shutdown unconfirmed: <part>; <part>… (logs: <path>)`, each part `session <id>: <what>, …` or `<work> unfinished`; `<what>` among `Leave rejected`, `Leave failed`, `Leave unconfirmed`, `client failed: <error>`, `connection closure unconfirmed`, `no terminal evidence`, `handles not released`, `run not returned`, `worker cleanup unconfirmed: <why>`, `not destroyed`, `not destroyed: <error>`, `thread not joined`; `<work>` among `release <version> load`, `discovery pass`, `client supervisor` | `shutdown.rs`, `failstop.rs` |
| Top row's error slot: a lost or failed client's diagnostic (#116, owner decision 2026-11-16) | the library's or loader's own message, or the monitor's: `cannot poll the client: <error>`, `cannot drain the client: <error>`, `the client stopped without terminal evidence`, `the client stopped before it opened`, `cannot confirm the client's cleanup: <error>` | `supervisor.rs` |
| Top row's error slot: a client failed after its delivery congestion outlasted `deadlines.delivery_stall_ms` (#119) | `delivery congestion lasted past <N> ms` | `supervisor.rs` |
| Top row's error slot: an update the session's model refused, its client dropped and retried (#119) | `terminal model over its limit: <needed> bytes needed, <limit> allowed` | `terminal.rs` |
| Top row's error slot, and `Not reconnecting: <why>` over the retained cache: a session whose connection generations are exhausted (#119) | `connection generations are exhausted` | `supervisor.rs` |
| Top row's error slot: a resource-blocked row, what admission found short (#120) | `not enough memory: <needed> bytes needed, <available> bytes available`, `not enough file descriptors: <needed> needed, <available> available` | `climon2-embed`'s `admission.rs` |
| Top row's error slot, and `Not reconnecting: <why>`: a release whose qualified requirements the limits never admit (#120) | `the release needs <n> worker threads for each client; monitor.limits.resources.max_workers_per_client allows <m>`, `the release needs <n> bytes for each client library; its share of monitor.limits.memory.client_bytes is <m>` | `climon2-embed`'s `admission.rs` |
| Top row's error slot: a row whose release has loaded past `deadlines.load_ms` (#120, owner wording 2026-11-16) | `library loading slowly` | `registry.rs` |
| Top row's error slot: a request after the client's last request ID (#119) | `the client's request IDs are exhausted` (after `Input not sent (<N> bytes; earlier input was accepted): ` for input) | `supervisor.rs`, `terminal.rs` |
| Delete confirmation (#117, owner decision: Cancel first and focused) | titled `Delete session`; the row's label and status; `[ Cancel ]`, `[ Terminate and remove ]`, or `[ Remove ]` for a final or gone session | `delete.rs` |
| Status column and top row while a confirmed Delete is under way (#117) | `Terminating`, `Removing` | `registry.rs` |
| Top row's error slot after a Kill fell short (#117) | `Termination refused: <why>`, `Termination not confirmed: <why>`; why may be the library's or daemon's message, `the client ended before the Kill was answered` or `cannot confirm the client's cleanup: <error>` | `registry.rs`, `supervisor.rs` |
| Links dialog (#512; #474, items 2 to 5), titled `Links` | headings `NAME`, `STATE`, `VERSION`, `ADDRESS`, `LAST LINKED`; states `Linked`, `Link lost`, `On hold`, `Relay full`, `Upgrade`, `Disconnected`, `Pair again`, `No transport` (#2403), and `Dialling` until a dial says how it went; `-` for a release not yet named this run; a day as `2026-11-28`, or `never` | `relays.rs` |
| Links dialog's transport line (#2404; #938) | `Transport <name>`, then ` · <state>` (`Starting`, `Sign-in needed`, `Up`, `Retrying`, `Failed`, `Not loaded`, `Restarting`), `: <why>`, and ` · linked through <host:port>`, ` · linked through the stored address` or ` · dialling the stored address`, each where it applies | `transport_line.rs`, `climon2_core::plugin::Condition` |
| Links dialog's detail strip (#474, item 3) | `Key fingerprint <fingerprint>  Paired <day>`, then while the link is down `<why>; <next>` as the status strip says them | `relays.rs`, `down.rs` |
| Links dialog's buttons (#474, item 4; #1487) | `[ P Pair ]` (`[ P Pair again ]` for a relay that forgot this monitor), `[ E Edit ]`, `[ D Disconnect ]`, `[ R Reconnect ]`, `[ Del Forget ]` (on macOS too, #1489), `[ Esc Close ]` (`<prefix> then <prefix>` with Ctrl+[ as the prefix), each command's only while it applies, and the keys only while key hints are on | the terminal interface's `links/bar.rs` and `links/draw.rs` |
| Links dialog with no relays (#474, item 5; #1489) | `A relay is a program on another machine that offers that machine's sessions to this monitor. Run c2 relay on the other machine and press p there to get a PIN.`, wrapped to the dialog | the terminal interface's `links/draw.rs` |
| Links dialog's pair form (#474, items 6, 7 and 10), titled `Pair with a relay`, or `Pair again` | `Address    <typed>`, `Transport  ‹ <name> ›`, `PIN        <one • per character typed>`, `Pair again with <relay> at <address>`, `Pairing with the relay at <address>...`, `[ Cancel ]`, `[ Pair ]`; refusals `type the address that reaches the relay`, `transport <name> not loaded: <why>`, `a PIN is 8 digits; hyphens and spaces are ignored`, `a pairing is already under way`, and the pairing's own: `cannot reach the relay at <address>: <error>`, `the relay at <address> has no link invitation open`, `pairing with the relay at <address> failed: <why>` | `links/forms.rs`, `links.rs`, `remote/pairing.rs` |
| Links dialog's naming form (#474, items 8 and 9), titled `Name the relay` | `Paired. Suggested name: <name>.`, `Its key fingerprint is <fingerprint>:`, `compare it with the relay's screen.`, `Name  <typed>`, `[ Keep name ]` | `links/draw.rs` |
| Links dialog's edit form (#474, item 11), titled `Edit the relay` | `Name     <typed>`, `Address  <typed>`, `[ Cancel ]`, `[ Save ]` | `links/draw.rs` |
| Links dialog's forget confirmation (#474, item 13), titled `Forget the relay`, Cancel focused | `Forget <relay>?`, `Its link closes now if one is up, its sessions leave the list,`, `and linking with it again needs a new PIN.`, `[ Cancel ]`, `[ Forget ]` | `links/draw.rs` |
| Links dialog, a change refused (#474, items 9 and 11) | `another relay is already named <name>`, `a relay needs a name`, `a relay cannot be named local: that name is this machine's`, `a relay needs an address`, `this relay is no longer remembered`, or the store's own error | `links.rs` |
| Links dialog, a relay paired with again, and `c2 monitor pair` on success (CM15) | `paired with <relay> (key fingerprint <fingerprint>)` | `relays.rs` |

## Pairing with a relay (#501)

`links::pair(home, relay, name, pin, greeting, clock)` is the hub monitor's side
of pairing, which `c2 monitor pair` runs ([ADR 0011](../../docs/adr/0011-monitor-library-and-client-embedding.md)
puts the hub monitor's side of monitor links here, on `climon2-link`).
`greeting` is what the pairer's Hello states
([below](#the-monitor-instance-id-707)), and `clock`'s date dates the
record: the command gives the system's, a test one it sets. Unix only, like the seams it uses.
In order:

1. It reads `links/relays.json`; a damaged store fails before any dial.
   When `relay` names a remembered relay (see [Forgetting](#forgetting-and-pairing-again-507)),
   it pairs again at that relay's remembered address; one that names
   several fails, listing them, before any dial. Otherwise `relay` is an
   address.
2. It makes a fresh keypair for this pairing (P15), dials the address as
   typed (a host name is resolved now, CM9) within 10 seconds, and runs the
   pairing connection, suggesting the host name as its name.
3. Once paired, it dials the first pinned-key link, and closes it with
   "hub monitor disconnected" as soon as it is established (ST15).
4. Only then does it record the relay, connected, under the name the relay
   suggested, made [usable](#link-commands-and-more-than-one-process-513),
   and report its name and key fingerprint. An earlier record of the same
   relay is replaced, keeping the user's name for it (P14, P16, P20, CM14).

Each failure is an `Unpaired` that names the address: unreachable, no link
invitation open, pairing failed (wrong PIN or interference), no shared link
revision, a first link that did not succeed (P25), or a relay that
remembers as many hub monitors as it can, `the relay at <address>
remembers too many hub monitors: forget one there` (#513, owner decision on
PAIR-09). Nothing is recorded of
a relay that was not paired with. `tests/pair.rs` drives it against a relay
built from the link code on loopback.

## Forgetting and pairing again (#507)

Either side can forget the other (the storage resolution of #407, items 8
and 9).

- **Naming a relay** (CM8). A remembered relay is named by its exact name,
  or, when no relay has that name, by the start of its key fingerprint,
  with case, colons, hyphens and spaces ignored. An argument that names
  several fails with all of them listed.
- **The relay forgot this monitor.** A relay that answers "not paired", on
  a dial or on a live link, has forgotten it. Its link thread marks the
  record `forgotten_by_relay`, unless a new pairing has replaced the record
  since, and never dials it again. A mark the store refuses is logged
  (`relay's forgetting not recorded`) and costs nothing else: the thread
  dials again a minute later, is refused again and tries the mark again
  (#789; resolution #778, item 7). The link state is over, as "the relay
  no longer remembers this monitor", and a monitor started later starts it
  there and does not dial it. The thread waits on the record, so `pair
  <relay>` with a new PIN, which replaces the record without the mark and
  with a fresh keypair, is dialled at once.
- **Every monitor of the home follows** (#710, #762; spec #705, M3 to M6).
  A pairing belongs to the home, so each relay's link thread reads its
  record in the watcher's snapshot while it dials, is linked or waits
  (`remote/withdrawn.rs`). Once the record carries the mark, every other
  monitor abandons a dial under way or ends its wait, and dials no more.
  A linked monitor keeps its link, since only the relay ends a link for a
  forget, by its reason-4 Close: it shows `Pair again` meanwhile, logs one
  warning (`relay link kept, though the record says the relay forgot this
  home`), and once the link ends for any reason it does not dial again
  (#789; resolution #782). A record with another keypair is a new pairing: a monitor
  waiting out the relay's "replaced" dials at once with the new key, and a
  dial under way with the old key is abandoned. A forget and a disconnect
  abandon a dial under way too; an edited address waits for that dial to
  end. The connect runs on a thread of its own, which an abandoned dial
  leaves to end by itself: nothing is sent on what it reaches. When the
  home last linked (`last_linked_at`) is written by a pairing, and by a
  link-up only when the value in the watcher's snapshot is more than a
  minute old (`LINKED_WITHIN`), or absent, so it is the home's to within
  a minute; it never moves backwards (#786). `tests/forget.rs` proves each
  on a clock that stands still, so only the store ends a wait or a dial;
  `tests/last_linked.rs` proves the minute on a clock whose date the test
  moves.
- **Forgetting a relay.** `links::forget(home, relay)`, which `c2 monitor
  forget` runs, deletes the record and the keypair for that pairing, and
  dials nothing. A running monitor notices at its next look: a live link
  closes with "forgotten by the hub monitor", the relay's rows go, and
  its link thread is told to end. An exit asked for before that look
  reads the store itself and gives the relay's sessions up first, so it
  judges none of them (#1113). A store that cannot be read forgets
  nothing.
- **One writer.** Every change this process makes to `relays.json` goes
  through one lock, so two of its threads never lose each other's change.

`tests/forget.rs` and `tests/pair.rs` drive these against relays built from
the link code; the Pair layer is in `climon2-e2e/tests/forget.rs`.

## Remote sessions in the large sessions drawer (#502)

A hub monitor lists the sessions each relay advertises beside its local
ones ([ADR 0011](../../docs/adr/0011-monitor-library-and-client-embedding.md);
the advertisement resolution of #195; the selector resolution of #199).
Unix only, like the link seams.

- **Identity** (`machine.rs`). A row is a `SessionAt`: `Machine::Local` and
  the session ID, or `Machine::Relay(key)`, the relay's pinned public key,
  and the session ID on that relay. The two are never compared, so one
  session ID on three machines is three rows. Rows, the selection,
  terminals and toasts are keyed by it, and so are `View::id`,
  `Choice::Select`, `Choice::Delete` and `Event::Removed`.
- **Links** (`remote.rs`). At start the monitor reads `links/relays.json`,
  if `links/` exists; a damaged store fails the start. Each relay that is
  not disconnected gets a thread that dials it within 10 seconds, holds
  the link and hands the monitor `Linked` and each advertisement. A link
  that ends is dialled again as [below](#link-loss-and-redial-504) says.
  Each dial reads the relay's record afresh, so a changed address is
  dialled and a relay forgotten or disconnected meanwhile is not.
  Shutdown closes every link with "hub monitor stopped", once the client
  supervisor has reported, so remote clients leave through their streams.
- **Rows** (`registry.rs`). A Session record adds a remote row or replaces
  what it lists; Withdrawn applies the local rule (a row never connected is
  dropped, one that was stays Disconnected); a new link connection discards
  what the relay held before its fresh snapshot. Every advertised field is
  shown literally. A row it advertises gets a client through a session
  stream ([below](#driving-remote-sessions-503)), and so does one it
  advertises again after a new link connection; a dismissed one never comes
  back. A remote row offers Delete as a local one does. While its relay is
  incompatible, every row of it that has no final outcome says `Upgrade`,
  since the monitor first heard the refusal, until a link is established
  again.
- **Machine column.** While the monitor remembers at least one relay, each
  row's `View::machine` is `local` or the relay's name, the large sessions drawer draws it
  between status and title, as wide as the widest, and search matches the
  status, the machine, then the title. A monitor that remembers no relay
  has no column, so its drawer is unchanged.

`tests/remote.rs` drives the library against relays made from the link code
on loopback; the Pair layer is in `climon2-e2e/tests/remote.rs`, and
incompatible relays and relays of other releases in
`climon2-e2e/tests/revisions.rs`.

## Driving remote sessions (#503)

A hub monitor drives a remote session through the same client supervisor,
registry, terminal and control logic as a local one
([ADR 0011](../../docs/adr/0011-monitor-library-and-client-embedding.md); the
advertisement resolution of #195; the limits resolution of #412). The remote
client is the client-instance interface's other adapter.

- **What a client is for** (`subject.rs`). The supervisor schedules, admits
  and retries a `Subject`: a local session's metadata, or a relay's key and
  what it advertised. A remote session needs no release of this machine's
  and reserves its stream's request and event queues and one wire frame
  (`admission::stream`), with no library instance, thread or descriptor, in
  the one ledger every client shares, so remote and local sessions fill
  `monitor.limits` together. Each link held to a relay holds two
  descriptors, its socket and its streams' notifier, and its buffers, one
  read and its largest record (`admission::link`), beside them. Instances,
  retries and reports are keyed by `SessionAt`.
- **The remote client** (`relayed.rs`). Each remembered relay that is dialled
  has one `Relayed`, shared by its link thread and the supervisor, with one
  notifier raised while any of its streams has something to drain. The
  supervisor opens a stream with Open stream, credited the session's whole
  event queue (`queues.event_bytes`). Stream opened publishes the client and
  sends monitor Open, or a Kill-only client's Kill, as request 1 or 2, with
  the families a local monitor asks for, `clipboard-v1` included (#517);
  Stream refused is a create that
  failed, retried passively unless the revision is unsupported; Stream ended
  is the run report, read as a local client's terminal evidence is. `Remote`
  implements `Instance`: requests and Kills go out as Requests, shutdown as
  one Close stream, and each drain reads one Event as the native record it
  carries (`relayed/record.rs`), with the supervisor's own reader, and grants
  its length back as credit. Request refused answers its request as refused,
  for want of room when its code is `CM1_FULL` (#1266), and monitor Open's makes the client unavailable.
  Yield, Retake, their answers and a last screen cross a link with the
  `yield-v1` link capability in use (#1312, ADR 0019): the Hello lists it
  (`greeting.rs`), monitor Open then asks for the `yield-v1` family, and a
  last screen is taken once, on a stream whose Open selected it
  (`relayed/checked.rs`). On any other link Open does not ask, and both
  requests are declined at `submit`, with nothing sent.
- **Starts.** A start for a session that already has an instance waits until
  that instance is joined; one waiting out a retry's backoff starts at once.
  A stream the relay has not answered within `deadlines.start_ms` is closed
  and retried passively, and every unanswered one is given up at shutdown,
  so a slow or silent relay holds no start slot and not the exit.
- **Exit.** Shutdown sends each remote stream one Close stream, and the
  relay's Stream ended is its run report. A stream the relay has not ended
  by `deadlines.shutdown_ms` is given up then (owner decision on #516): it
  ends with its connection closed by the hub monitor and its Leave
  unconfirmed, and its handles are released at once, for the monitor holds
  nothing of the session's. The exit fails with the climon2 error code,
  naming `Leave unconfirmed` for that session and no unreleased handle,
  unreturned run or unjoined thread, so a relay that withholds its answer
  delays the exit by the deadline at most and never makes it a fail-stop.
- **Link loss.** When a link connection ends, every stream of it ends as a
  lost connection that proves nothing of its Leave, and is not retried.
  When the relay ended it on purpose, with a Close for a cut, a forget
  (`not paired`) or a replacing pairing, the hub monitor knows why: each
  stream's connection is closed, its client stopped rather than failed,
  and its Leave, though unknown, needs no confirmation at exit (owner
  decision on #947, 2026-12-12). Any other end, a Close or none, is a
  loss that fails an exit already under way. A
  new link connection stops the supervisor retrying that relay's sessions;
  each one its fresh snapshot advertises starts again in the next
  generation, on stream 1 of the new connection.

- **Hostile input** (#516; threat model #192, T9). Everything a relay sends
  is hostile. The link code closes a link that breaks the protocol with
  "protocol violation", and that link alone ends. Every error text a relay
  sends on a session stream (a refusal, a run report, a refused request, a
  response or a diagnostic) is made inert where it enters
  (`relayed/inert.rs`): each control character is escaped, as a row shows
  a title, so no log line, row or exit message carries a sequence a
  terminal would act on or a line break that forges a log line. An Event
  still uses the credit of the record as it was sent. A title and display
  bytes are the session's content and pass unchanged, to the registry and
  the terminal model. A relay's sessions are named by its key, so nothing
  it sends reaches a session of another machine.

`tests/streams.rs` drives the library against relays that play a client of
each stream; `tests/common` holds the relays both contract files use. The
Pair layer is in `climon2-e2e/tests/streams.rs`, and the Monitor and Fault
layers of HOS-01, HOS-02 and HOS-04, against a hostile relay, in
`climon2-e2e/tests/hostile.rs`, with the exit a relay that never ends a
stream leads to.

## Link loss and redial (#504)

The hub monitor notices a dead link through the link code's keepalive and
silence threshold, both fixed by link revision 1, and redials by itself
(the keepalive resolution of #477; the link loss resolution of #198).

- **The links' clock.** `Inputs::link_clock` is the clock every relay's
  link runs on: the link code's time, and every wait before a redial. The
  terminal interface gives the system's; in a test build,
  `hooks::link_clock` moves it on by the milliseconds the file named by
  `CLIMON2_MONITOR_LINK_CLOCK` holds, so a packaged scenario can wait out a
  duration over 15 seconds. When the file holds `=` and a number, the clock
  stands still instead: it reads that many milliseconds past its origin,
  which is what it read when the monitor first found that form, and moves
  only when the file names another number. `=0` written before the monitor
  starts stops the clock from its first reading. Once it stands still it
  never runs again, and a file that is missing or holds neither form
  changes nothing. A scenario uses this form to hold a time bound that a
  slow machine must not break. On such a clock the log says `test hook:
  link kept at N ms, last heard at H ms` after a link's step at that
  reading left the link established, H being when the link last heard a
  unit (#807), once for each reading and H, and `test hook: redial wait
  kept at N ms` when the redial timer was compared with that reading and
  had not run out, once for each reading; a scenario reads them to see
  that a timer was evaluated before its bound, and counts the silence from
  H. The file's forms are `climon2-platform`'s
  `hook_clock.rs`. A contract test gives a clock it moves by hand.
  A dial's TCP connect and its opening each wait on the same clock, for
  at most 10 seconds (LOSS-07), so a scenario moves it only while no dial
  is under way: moved a minute during a connect or an opening, it ends
  that dial as lost, on the backoff; a connect given up so fails with
  `not connected within 10 seconds`. On a clock that stands still the log
  says `test hook: connect wait kept at N ms` once for each reading at
  which a connect under way had not run out; the operating system's own
  10-second connect timeout stays behind it.
- **The pass** (`redial.rs`, `remote/hold/pass.rs`; #2398, resolution
  #901). One redial attempt for one relay is a pass over an ordered list of
  candidates, the addresses the relay may be reached at: the stored
  address alone, unless the relay's record names a transport plugin
  ([below](#candidates-from-a-transport-plugin-2399)). They are dialled one
  at a time, never raced, each with the connect bound and the opening and
  handshake deadlines to itself. A candidate that does not connect, or
  whose link fails before it is established, moves the pass to the next. A
  link that was established ends the pass at once, and so does what the
  relay itself says once the handshake has proven it is the paired relay,
  such as busy or on hold, the store withdrawing the dial, and the monitor
  stopping. A reply that the two share no link revision comes before the
  handshake, so it proves nothing about who sent it: the pass goes on to
  the candidates left, and ends as incompatible only when none of them
  links. With one candidate that is what it always did. A pass that runs
  out of candidates is one failed dial, so the backoff below counts
  passes. The log's count of dials counts candidates.
- **When to dial again** (`redial.rs`, pure). After link lost, relay
  stopping, relay restarting for an upgrade, superseded or any failed dial,
  the `monitor.limits.retry` backoff: the delay doubles from `initial_ms`
  to `cap_ms` with `jitter_percent`, kept per relay, with no end, and
  starts again from the first only once a link has stayed up 15 seconds.
  After on hold, cut, busy, replaced, relay full, incompatible and protocol
  violation, 60 seconds with the same jitter, with no growth. After "not paired" (the
  relay forgot this monitor) and the monitor's own disconnect, never.
- **Dialling sooner.** A starting monitor dials every relay that is not
  disconnected at once. A reconnect, by `c2 monitor reconnect` or
  `Linking::Relay(relay, Change::Reconnect)`, raises the record's
  `reconnects` counter in the store, and nothing else (#790; resolution
  #776). A link thread takes the counter at its first read; one waiting to
  dial again that reads another value dials at once, and one dialling or
  linked takes the value as it stands once that dial or link ends, which
  uses the reconnect up. An edit of the address dials at once too, and
  abandons a dial under way to the old address, but leaves an established
  link alone. The snapshot is read every quarter second while the thread
  waits or dials; neither a reconnect nor an edit resets the backoff.
  Nothing treats sleep specially: a pending redial keeps the wait it had
  left on the links' clock.
- **What is shown.** `Monitor::link_state` gives each dialled relay's
  `LinkState`: dialling, linked, redialling at a moment for a reason, or
  over for a reason. While a relay is redialled each of its rows recovers
  as `Recovery::Retrying`, so a selected one keeps its history read-only
  under the tab `Link lost · Reconnecting... · read-only history`; once its
  ending is final, as `Recovery::Rejected` with why, which the tab says. Input typed and a Kill sent during the gap
  are never replayed. Every row without a final outcome says why its
  relay is down, `Upgrade` for one sharing no link revision (#508), until a
  link is established again ([below](#link-state-in-the-large-sessions-drawer-511)).
  The monitor log records changes of link state, not every dial (#515;
  resolution #479, R14-15): a link established, with its link revision,
  the release the relay stated and how many dials it took; a link ended
  with why, and its line of counters (time up, streams opened, refused for
  resources and fallen behind, bytes each way, violations); each session
  stream the relay broke a rule of; and a relay not dialled again. The
  first failed dial after a loss, or after the start, is INFO with its
  error, later ones DEBUG only. A refusal is logged when its reason
  changes, an incompatible one with both link revision lists and the
  machine to upgrade. A link whose thread sent nothing for 6 seconds, or
  heard nothing for 7.5, leaves one DEBUG record when that silence ends, with
  `relay`, `gap_ms`, and `doing` and `took_ms`, the slowest thing that thread
  did meanwhile (#740). `links::pair` logs its result, with the relay's
  name and fingerprint, and never the PIN; `c2 monitor pair` writes it to
  the CLI's general log (`Startup::read_command`). The terminal interface makes its
  log every thread's default, process-wide (`logging.rs`), so a record
  whose callsite is first met on a thread that set no log of its own is
  still written.

### Candidates from a transport plugin (#2399)

A [transport plugin](../../GLOSSARY.md#protocol-and-plugin-concepts) is an
optional program that knows how to reach a machine over one provider's
network. A relay's record in the link store may name one, in its optional
field `transport`, which `c2 monitor pair --transport` writes
([below](#pairing-through-a-transport-plugin-2402)). For such a relay the monitor asks the plugin, at the start of every pass, where the
relay can be dialled, and dials there itself (`transports.rs`,
`remote/hold/pass.rs`; resolution #901).

- **What is dialled.** With candidates from the plugin the pass dials
  those alone, in the plugin's order. With none, because the plugin gave
  none, answered with an error, did not answer within 30 seconds, is not
  loaded or has crashed, the pass dials the stored address if that is a
  host and a port. A stored address that only the plugin understands is
  never dialled: such a pass has no candidate and is one failed dial.
  `link_socket::dialable`, the dialler's own rule, says which address is
  which (#2538), so a name any resolver may know is dialled. An address of
  neither form is not handed to the plugin, and the dialler refuses it.
- **A relay that needs its plugin (#2403).** When only the plugin can use
  the address and the plugin is not loaded, the pass ends as
  `redial::NO_TRANSPORT`: the relay is `No transport`, waits the 60-second
  pace, and has the plugin's files looked at again at each pass and at a
  Reconnect. A Reconnect does that for every relay that names a plugin; one
  that can be dialled without its plugin does so at no other time. How a
  plugin stands is left for the monitor before a question about it is
  answered, so the reason is there when the state is.
- **Nothing is kept.** The plugin is asked afresh at every pass. No
  candidate is reused, and none is written to the link store: the stored
  address stays what the user gave.
- **What the plugin is told.** The stored address, the user's name for
  the relay and a handle drawn at random, with its own options file at its
  start. It is never given a key, a PIN, an invitation or anything a link
  carries, and it decides only where the monitor dials. Who the link is
  with is decided by the handshake against the key pinned at pairing,
  whatever address was dialled: a candidate that leads to another machine
  links nothing.
- **Nothing waits on a plugin.** One thread owns the monitor's plugins
  and runs the host code of `climon2-plugin-host`, which never blocks on a
  plugin's pipes. A relay's link thread asks it over a channel and waits
  for the answer, as it waits for a connect: it leaves the wait when the
  monitor stops or the store withdraws the relay. The consumer's thread
  and the other relays' passes never wait. Every deadline of a plugin runs
  on the links' clock, and on a clock that stands still the log says
  `test hook: resolve wait kept at N ms` while a question is open.
- **When it is dialled stays the monitor's (#2400).** A pass counts once
  on the relay's backoff, however many candidates failed (`redial.rs`). The
  relay's own answer, which the handshake proves is its own, ends the pass at
  once, and a refusal sets the 60-second pace. A plugin has one say in it, its
  [`ready`](../../docs/for-humans/protocol/transport-plugin/ready.md): it
  skips the wait that each relay which uses the plugin is in, if that is a
  wait of the ordinary backoff. One said after a pass asked its question is
  kept, and skips the wait after that pass if it fails, so a sign-in that
  completes during a dial is not missed. It never starts the backoff again and
  does nothing while a relay is linked or on the 60-second pace. A wait
  that was skipped still runs as far as `ready` is concerned: until it would
  have ended, no `ready` skips another (`redial::Skips`). So a plugin that
  says `ready` without end adds at most one pass for each delay of the
  backoff. The plugins' thread leaves `ready` as one flag for each relay, so
  a flood of them queues nothing for a link thread. A skipped wait is logged as
  `relay dialled early: its transport plugin is ready`.
- **Which plugins run (#2401).** Each monitor owns the processes it starts:
  one for each plugin name, however many of its relays name it. Another
  monitor of the same home has its own, and neither knows of the other's.
  A plugin is started when the first pass of a relay that names it begins,
  and is stopped once no relay of the monitor uses it: each was
  disconnected, forgotten or moved to another transport. If a relay comes
  to want it while it still stops, the new process starts only after the
  old one has ended. A plugin that no relay's record names is never
  started.
- **A plugin that fails.** One whose files fail the check is not started,
  which the log says as a warning, `transport plugin not loaded` with the
  plugin's name and the reason, once for each reason until it loads. It is
  checked again when another relay comes to want it, and for a relay that
  needs it as above. A crash is logged as `transport plugin crashed`, and
  the host code starts that plugin again after a delay that doubles from 1
  to 60 seconds. Other plugins are not touched.
- **Prompts** (#2406, `transports/`, `monitor/prompting.rs`). A consumer that
  can show a plugin's prompts starts its transports with
  `Transports::prompting()`; without it every prompt is answered
  `unsupported`. `Monitor::prompt` gives what the plugin of a relay asks,
  `Offers.answer` says that it asks something, and `Monitor::answer_prompt`
  hands back the reply. A prompt has a number: a reply to one that is gone
  reaches nothing, and `Monitor::prompt_waits` says whether one still waits.
  Neither a prompt nor a reply is logged or kept in a file, and their debug
  prints hold none of their words. `PromptBox`, of `climon2-plugin-host`, is the box that the
  terminal interface and the relay both draw.
- **When the monitor ends.** It ends its links first and waits up to 2
  seconds on the links' clock for them, so that a relay reached through a
  plugin still hears the link's Close. Only then does it tell every plugin
  to stop. It waits up to 5 seconds for each to exit, and kills one that has
  not, with everything it started. So a plugin that ignores its stop holds
  up the monitor's exit for those 5 seconds, and any other for as long as it
  takes to exit. When the program the library runs in is killed, nothing is
  sent, and what then ends a plugin is the platform's
  ([starting a plugin](../climon2-platform/README.md#starting-a-plugin)).
- **When its thread wakes.** It waits until the soonest moment one of its
  plugins needs a turn (`Plugin::next_turn`): every 10 milliseconds while a
  plugin's process runs, since nothing wakes it when a plugin writes, the
  end of the delay while a restart waits, and only for a link thread's
  request when none runs. On a clock that stands still the log says `test
  hook: plugin wait kept at N ms` while a plugin needs a turn and no
  question is open.
- **The path is released** when the user disconnects or forgets the
  relay, when its record comes to name another plugin or none, and when
  the link thread ends. It is held through the waits between passes and
  while linked. An edited address begins a new path at the same process. An established link is never ended for a plugin:
  not when it crashes, reports a failure or breaks the contract, and not
  when the record's transport is edited, which takes effect at the next
  pass.

- **What is shown of it (#2404).** `RelayView::transport` is what every
  surface shows of the plugin a relay's record names (`transport_line.rs`):
  its name, its state as one of the seven words
  (`climon2_core::plugin::Condition`), the sentence for the reason, and
  while the relay is linked what the link goes through, the candidate's host
  and port or the stored address. `TransportView` is displayed as the whole
  line, and `TransportView::within` cuts it to a row in the reason, so a
  plugin's own words never push the ending off. The state comes from
  the host code (`Standing::condition`, `Standing::why`): the plugins' thread
  leaves how each plugin stands at every turn, replacing the last
  (`transports/standings.rs`), and one that no relay uses has no state. What
  a link goes through is kept with the link thread's report and goes with
  it, never in the link store; it is not said of another plugin the record
  has come to name since. The status file carries both, for `c2 monitor
  list`. A change of a plugin's state alone is written no sooner than a
  second after the last write, on the links' clock, since a plugin may change
  it as often as it likes.

`Inputs::transports` says which plugins a monitor may run:
`Transports::installed` for the plugins of a version folder and a climon2
home, as the terminal interface passes. `tests/transport.rs` proves the
above at the library's interface with plugins in memory and no process, and
the e2e suite `tests/transport_candidates.rs` with the packaged monitor, a
packaged relay and the plugin stand-in as a real program. What is shown
(TLK-07, TLK-14 for the list and WIRE-09, at the Monitor layer) is in
`tests/transport/shown.rs`, `tests/listing.rs` and the e2e suite's
`tests/transport_candidates/shown.rs`. Prompts (PRM-02, PRM-06, and HST-05, at the Monitor layer) are in `tests/transport/prompts.rs`,
in `src/links/answering.rs` and `src/interface/relays.unix.tests.rs` of
`../climon2-monitor-tui`, and in the e2e suite's
`tests/transport_candidates/asked.rs`, which also signs in to Tailscale from
the packaged monitor, with the provider stand-in as `tailscale`, and has the
relay dialled by the plugin's `ready` while the links' clock stands still.

### Pairing through a transport plugin (#2402)

`links::plan` reads what a pairing needs before anything is dialled: the
address, the relay's record if it has one, and the plugin to use. That is the
one the caller chose, else the record's. `Planned::pair` dials the address
itself. `Planned::pair_through` starts the plugin, asks it for candidates,
pairs at one of them and stops the plugin before it returns, however the
pairing went. `links/plan.rs` decides and `links/errand.rs` runs the plugin.

- **Its prompts** go to the caller's `Console`: what was typed, what to draw,
  and what stops the command. `PlainPrompt` of `climon2-plugin-host` draws a
  prompt as plain lines under climon2's own heading, and holds no terminal;
  `c2 plugin check --live` draws its own with it (#2436). Input that was waiting when a prompt opens is dropped. A caller
  that cannot prompt has every prompt answered `unsupported`.
- **How long it waits.** A plugin that is not ready is asked again when it
  says it is ready or up, or when a prompt ends, for 30 seconds from the
  first question or the last prompt's end. An open prompt has no deadline.
  A prompt the user cancelled ends the waiting.
- **What it dials.** The candidates in the plugin's order and nothing else.
  Without one it writes a warning and dials the address the user gave, if
  that is a host and a port. Once a pairing run began with a relay, its
  failure ends the pairing, so that a PIN is tried on one relay only.
- **What it keeps.** The address as given and the plugin's name, also when
  the plugin could not be loaded. A candidate is never stored.
- **A stop**, such as Ctrl+C, stops the plugin, stores nothing and returns
  `Unpaired::Stopped` with the exit status.

| Scenario | Test |
| --- | --- |
| TLK-11 (Contract): a plugin started for one dial prompts, is dialled through and is stopped, a deaf one killed | the `tlk_11_` tests of `tests/pair/through.rs` |
| PRM-04, PRM-06 for `c2 monitor pair` (Contract): Enter, Escape, a stop, a withdrawn prompt, typing ahead, no terminal; a hidden answer only to the plugin | the `prm_04_` and `prm_06_` tests of `tests/pair/through.rs` |
| PLG-05 (Contract): a plugin that cannot load or crashes is a warning, and nothing replaces it | the `plg_05_` tests of `tests/pair/through.rs` |
| TLK-11, PRM-04, PLG-05 (Pair): the same with packaged programs, for each reason a file or program can give without a deadline | `climon2-e2e/tests/pair_transport.rs` |

### Choosing a transport in the links dialog (#2405)

- **The plugins to choose from.** `Monitor::find_plugins` has a thread of its
  own list them, as `c2 plugin list` does, and returns at once.
  `Monitor::installed` is what the last look found, `None` before the first:
  the names to list and climon2's reason why one cannot be chosen
  (`Installed`). No plugin is started for it.
- **A pairing** (`Linking::Pair`) names the plugin to use, or none, and asks
  the monitor's own process of it, under a relay number of its own, which it
  releases at the end (`remote/pairing.rs`). It says what `c2 monitor pair`
  says of a plugin that gives nothing (`links/warned.rs`) and dials what that
  command dials. A plugin that is not ready is asked again once it says that
  it is, for 30 seconds on the links' clock.
- **A prompt of that plugin** puts the 30 seconds off for as long as it is
  open, for a consumer that shows prompts. `Monitor::pairing_prompt` is the
  one the pairing waits on, and `Monitor::give_up_pairing` ends a pairing that
  waits so, before anything is dialled. A cancelled prompt ends the waiting.
  Any other consumer gets the sentence `c2 monitor pair` has for a command
  without a terminal.
- **An edit** (`Change::Edit`) names only what changes: `Edits::transport` is
  absent to leave the plugin as it is.

| Scenario | Test |
| --- | --- |
| TLK-14 for the forms (Monitor): the choices, their order and reasons, keys and clicks, what is asked for | the `tlk_14_` tests of `../climon2-monitor-tui/src/links/chooser.rs` |
| TLK-14 (Monitor): the plugins are found with none started; a pairing is dialled through the chosen one, an edit changes the record | the `tlk_14_` tests of `tests/pair/dialog.rs`; `tlk_14_the_edit_form_chooses_among_the_homes_plugins` (`../climon2-monitor-tui/src/interface/relays.unix.tests.rs`) |
| PRM-02 for a dialog pairing (Monitor): it waits on its plugin's prompt with no deadline, goes on once that is answered, ends on Escape in the box and is given up by Escape in the form | the `prm_02_` tests and `a_pairing_that_waits_on_a_question_can_be_given_up` of `tests/pair/dialog.rs`; `prm_02_a_pairing_form_says_that_its_plugin_asks`, `prm_02_the_box_opens_over_the_pairing_form` (`../climon2-monitor-tui/src/links/answering.rs`), `prm_02_a_pairing_forms_question_opens_by_its_key_and_escape_gives_up` (`../climon2-monitor-tui/src/interface/relays.unix.tests.rs`) |
| TLK-08 for a dialog pairing (Monitor): a plugin that gives nothing leaves the typed address, or the form says why | `tlk_08_a_plugin_that_offers_nothing_leaves_the_typed_address_or_says_why` (`tests/pair/dialog.rs`) |

`tests/redial.rs` proves every wait exactly on a hand-moved clock, and
`tests/streams.rs` a dropped link's rows; the Pair layer is in
`climon2-e2e/tests/loss.rs`.

### Tests of a relay that needs its plugin (#2403)

| Scenario | Test |
| --- | --- |
| TLK-02 (Library): every stored address the dialler takes is dialled as it is, one no DNS name can be among them | `tlk_02_a_plugin_that_gives_nothing_leaves_every_stored_address_the_dialler_takes` (`src/remote/hold/pass.rs`) |
| TLK-08 (Host): nothing dialled, the state and its wording, a look each minute and at a Reconnect | `tests/transport/unloaded.rs`, `tlk_08_only_a_plugin_not_loaded_ends_a_pass_with_no_transport` (`src/remote/hold/pass.rs`) |
| TLK-08 (Monitor): the same in the packaged monitor's dialog, strip and list | the `tlk_08_` tests of `climon2-e2e/tests/transport_candidates/unloaded.rs` |
| TLK-13 (Pair, the hub end): the candidates move and the address is edited with no new pairing | `tlk_13_a_link_returns_with_no_new_pairing_when_its_address_or_candidates_move` (the same file) |

### Toasts that a transport needs its user (#2407)

`src/links/needs.rs` of `../climon2-monitor-tui` decides which toast a look at
the relays raises, by the rules of
[Transport toasts](../../docs/for-humans/behaviour/monitor/toasts.md#transport-toasts).
It keeps when it last raised one for each relay and for each plugin, reads the
interface's clock, and passes nothing on that a plugin said.

| Scenario | Test |
| --- | --- |
| TLK-15 (Monitor): every state of a plugin while a session is shown, with the whole list of toasts and the links slot in every frame | `tlk_15_only_what_needs_the_user_raises_a_toast` (`climon2-e2e/tests/transport_candidates/told.rs`) |
| PLG-05 (Monitor): a plugin not installed, and one others may write, is a notice toast; the stored address is dialled | `plg_05_a_plugin_not_loaded_is_a_notice_and_the_stored_address_is_dialled` (the same file) |
| PRM-02 (Monitor): the toast as a prompt starts waiting | `prm_02_a_prompt_takes_no_key_from_the_session_its_user_types_into` (`climon2-e2e/tests/transport_candidates/asked.rs`), `prm_02_a_prompt_raises_one_notice_as_it_starts_waiting` (`src/interface/relays.unix.tests.rs` of `../climon2-monitor-tui`) |
| #2407 (pure supplement): one toast for one cause, and what bounds a plugin that asks or fails without end | the tests of `src/links/needs.rs` of `../climon2-monitor-tui` |

## The monitor instance ID (#707)

A `Greeting` (`greeting.rs`) is what one monitor process states of itself in
every [Hello](../../docs/for-humans/protocol/monitor-link/hello.md): the
longest record it accepts and its
[monitor instance ID](../../GLOSSARY.md#monitor-links) (spec #705;
resolution #687, R2 and R8). `Greeting::starting(largest_record)` draws the
ID, 16 bytes from the operating system's generator, and nothing draws it
again.

- `Monitor::start` makes one `Greeting`. Every dial to every relay states
  it, a redial included, and so does the check connection of a pairing
  made from the links dialog. A relay can so tell a monitor's redial from
  another monitor of the same climon2 home.
- `c2 monitor pair` is a process of its own and makes its own.
- `Monitor::start` writes one INFO record, `monitor instance`, whose
  `monitor` field is the ID's first 8 hexadecimal digits (resolution #689,
  G5). A relay's log is to name the monitor by the same digits. No dial
  writes it again.

HOME-03 at the Contract layer is `tests/instance.rs`, with relays made from
the link code that say which instance each Hello stated, and the two
`home_03_` tests of `tests/pair/instance.rs` for a pairer.

## Taking control as a client opens (#505, #1963)

The one exception to passive recovery (owner decision of 2026-12-22 on
#1310). As the client of a session opens, the holder that has it selected
says what follows (`Holder::opened`), by its `Returning`:

- **`TakeControl`**, the terminal interface's rule. Control is owed, and goes
  as one Acquire, unless it is withheld. `terminal/opening.rs`, pure, keeps
  that for each session: `Withheld` from a takeover's revocation or a refused
  update's drop (#119) until control is asked for or granted, or the session
  is shown afresh, across any number of connections. `Monitor::resize` sends
  the Acquire owed while the view has room, so on a host too small it waits
  for room. A session left, lost or ended meanwhile is owed nothing.
- **`Retake`**, for a view of another consumer. `reacquire.rs`, pure, holds
  at most one session: the one selected when its connection ended, if the
  monitor still controlled it when its client ended (`Terminal::takes_back`).
  A local session is retaken as its next client opens. For a remote one the
  monitor hears the link's end and the client's end in either order, and the
  client's even after the next link (#1163). The first one heard settles the
  selection, so a selection moved away and back between them is a change
  (#737): `Monitor::unlinked` says the link has ended once its rows leave the
  linked state, or at the next link if that is heard first. Its relay's next
  link, then a new client's Stream opened (`ClientEvent::Controlled`, drained
  first, `relayed.rs`; what it says no longer decides anything), settles it.
  A holder that retakes asks for a remote session by its period as that
  client opens, where the link carries Retake (#1312). It does the same
  with no new link after a stream that fell behind (#2139): the relay's
  reason in Stream ended is drained as `ClientEvent::FellBehind`, the last
  thing before the client's end (`relayed.rs`), and `Reacquire::behind`
  has that end wait for the new client alone. No other end is ever taken
  for it.

`tests/streams.rs` proves LOSS-06 through the library, `src/monitor/heard.rs`
each order of those ends and `src/monitor/choosing.rs` the rest; the Pair
layer is in `climon2-e2e/tests/loss.rs`.

## Link state in the large sessions drawer (#511)

A down relay's rows say why, a status strip says what happens next, and a
selected down row opens read-only with the reason (the selector resolution
of #199, items 2 to 6).

- **Labels** (`down.rs`, `redial.rs`). Each way a link ends carries the
  label its relay's rows say while it is down, in place of their status,
  unless their outcome is final; they sort where Disconnected rows sort,
  since the monitor first heard that label. Link lost: a lost link or
  failed dial, relay stopping, relay restarting for an upgrade, superseded
  and protocol violation, all redialled by themselves. On hold: cut, on
  hold, busy and replaced, a relay refusing this monitor for now. Relay
  full: the relay already links 8 monitors of this home (#708). Upgrade:
  no shared link revision. Disconnected: this monitor's user disconnected
  it, the relay no longer remembers this monitor, forgotten, and the
  monitor stopped, none of them dialled again. A link established again
  ends the label.
- **The status strip** (`Monitor::strip`). While a monitor remembers a
  relay its consumer shows a strip for the highlighted row. Over a row of a
  relay whose link is down it names the relay, the reason and what happens
  next, the next attempt counted in whole seconds rounded up on the links'
  clock; otherwise it marks each remembered relay, filled while linked.
  The terminal interface draws it on the large sessions drawer's last
  line, which a refused search's message takes until the next key (#858). A monitor that holds no relay's link has no
  strip, unless another monitor holds the home's links (#513).
- **Selecting a down row.** It opens read-only as a disconnected row does
  (#116): its tab, or its no-content state, says `Reconnecting...` while its
  relay is redialled, otherwise `Not reconnecting: <relay>: <why>`. Its status slot says the label
  and its error slot `<relay>: <why>`.
- **Names** (SEL-08). A relay's name defaults to the host name it suggests
  inside the encrypted pairing; the name the user gives it lives in
  `relays.json` and never crosses the link. The large sessions drawer gains no link
  action (SEL-09).
- **Dialling** (owner decision on #512, 2026-11-29). From the start, for
  each relay the monitor dials then (not a disconnected one, nor one that
  forgot this monitor), and after a Reconnect or a pairing again, until
  that dial links or fails, the links dialog says `Dialling`; after a
  Reconnect or a pairing again, the relay's rows say
  `Dialling` and recover as retried, under `Reconnecting...`, the error
  slot saying `<relay>: dialling`, and the strip over them
  `○ <relay>: dialling`: nothing says Disconnected while a dial is under
  way. A relay has no rows at the start until it links. Redials on the
  backoff after a loss keep saying `Link lost`.

`tests/link_state.rs` drives each reason, the strip's countdown on a
hand-moved clock and a selected down row through the library;
`src/down.rs`, `src/redial.rs` and `src/registry.rs` hold their pure
supplements, and the terminal interface's `drawer/large/draw.rs` the strip's row.
The Monitor and Fault layers of SEL-05 to SEL-09 are in
`climon2-e2e/tests/link_state.rs`, and SEL-08's Link layer in
`climon2-link`'s `tests/pairing.rs` and `tests/handshake.rs`.
## Link commands and more than one process (#513)

Every link command is a verb of `c2 monitor` with a one-letter shortcut
(the command surface resolution of #478, items 6-23), and only one monitor
per home holds its links (the storage resolution of #407, items 13-15).

- **Naming and editing** (`remembered.rs` over `links.rs`). `edit`,
  `disconnect` and `reconnect` name a relay as `forget` does, then make the
  links dialog's change by key (`links::edit`, `links::disconnect`): only
  its record changes, nothing is dialled, and each returns once
  `relays.json` is written. `edit` changes the name, the address or both.
  `links/name.rs` alone decides what a usable name is, for every path that
  names a relay (#1199): a display name without surrounding spaces that is
  neither empty nor `local`, this machine's name in the machine column, in
  any letter case. It judges the name as it shows, ignoring characters that
  take no cell. An edit is refused a name that is not usable, or that is
  another relay's. An address is taken without
  surrounding spaces, refused when empty, and resolved at each dial.
  `reconnect` refuses a relay that forgot this monitor and says to pair
  again. A change to the stored values changes nothing and succeeds.
- **Pairing by command** (`links.rs`). `pair --name` names the relay, taken
  as an edit takes it; a `--name` an edit would refuse, and a store already
  holding 64 relays, unless pairing again with one of them, fail before
  anything is dialled. With no `--name`, a suggested name that is not usable
  becomes `relay`, and one another relay has gets the first free suffix
  (`-2`, `-3`, shortened to stay within 64 bytes). So does a `--name` that
  another relay took while the pairing went on. `Paired::taken` is the name
  it could not have.
- **One writer.** Every change to `relays.json`, from any thread of any
  process of the home, holds the lock on `links/relays.lock`
  (`home_lock::wait`), so none loses another's change. A change that
  finds the lock held logs `the pairing store is busy: waiting for its
  lock` at DEBUG, then waits.
- **No monitor holds the links** (`remote.rs`, `remote/watch.rs`; #709,
  spec #705, M6 to M8). Every monitor of a home holds every remembered
  relay's link itself, dialled with the home's pairing, and none knows of
  another. `links/monitor.lock` is retired: nothing makes, takes or reads
  it, and one left behind is ignored. Every monitor has the ordinary
  status strip and the full links dialog, with the live state of its own
  links.
- **One store reader** (`remote/watch.rs`; #788, resolutions #775 items
  3 to 5 and #778 items 3 to 5). The store is all that tells a monitor of
  a change, whoever made it: another monitor's dialog, this one's, or a
  command. The watcher is the monitor's only reader of it. It looks every
  quarter second (`LOOK`) on a clock of its own (`Inputs::look_clock`,
  the system's in the terminal interface, so a test can move it), and at
  once when this monitor writes the store
  (`Remote::look`), and publishes each good look as a whole snapshot in a
  latest-value cell (`Snapshots`). The roster (`remote/roster.rs`) follows
  each new snapshot on the monitor's thread: a relay paired elsewhere is
  held and dialled at once, one renamed is named anew, and one forgotten
  loses its rows. The
  dialog's own changes reach the rows the same way, by the look they ask
  for. Each relay's link thread reads its record in the snapshot, never
  in the store: a disconnect or a forget closes its link, a reconnect
  dials, and a new address is dialled at once where the link is down. A
  waiting thread has no pace of its own: it wakes for each new look. So
  each monitor follows a change within a rest of the watcher, well inside
  the second M8 gives, which
  `sto_05_a_reconnect_starts_a_waiting_monitors_dial_within_one_second`
  (`tests/reconnects.rs`) holds on clocks the test moves.
- **The link thread is the only writer of live link state**
  (`remote/shown.rs`; #789, resolution #775, items 1, 2 and 6). The
  roster keeps the last thing each relay's link thread reported, and never
  sets a state itself. A thread reports not dialling (for a record that is
  disconnected or marked as forgotten by the relay), Dialling (leaving such
  a wait, or woken by a reconnect), Linked, or Down with why and when
  next; a link the store withdrew reports no ending. The status strip, the
  links dialog, the rows and whether a relay pairs again are one pure
  function of the record as last read and that report: Disconnected for a
  disconnected record, `Pair again` for a marked one or after a "not
  paired" refusal, `No transport` after a pass that only a plugin that is not
  loaded could have made (#2403), Dialling before the thread reports or while it does not
  dial, and otherwise as reported. So a disconnect and a reconnect stored
  between two looks are seen by nobody: the link stays up and the relay
  stays Linked (HOME-12's first half). `tests/shown.rs` drives the strip
  and the dialog through the table on a hand-moved clock.
- **A store that can't be read is told** (#789; resolution #778, item 6).
  While looks fail, the status strip and the links dialog say `relay
  changes not followed:` and the error, which names the file: at once for
  a damaged store, and once looks have failed for five seconds on the
  links' clock for an unreadable one. The first good look clears it. It is
  no link state, and changes no relay's row.
- **A write a link thread makes costs no link** (STO-09, the hub's half;
  #789, resolution #778, item 7). A refused write of the last-linked time
  is logged (`relay's link not recorded`) and the link is kept; a refused
  mark is logged and the thread carries on, as above.
- **A store that can't be read costs no link** (STO-08). A failed look,
  damaged or unreadable alike, publishes nothing, so the last good
  snapshot stays: linked relays stay linked and waiting ones keep
  dialling on their last-known record. A monitor started on such a store
  holds no relay and picks them up at the first good look. A store or
  `links/` folder that vanishes once the watcher has seen relays counts
  only when the next look confirms it; a whole, valid file that lacks a
  relay counts at once. The log has one `relay store unreadable` warning
  when looks start failing and one `relay store read again` line when
  they recover.
- **Link threads** (`remote/roster.rs`, `remote/hold.rs`; #785). The
  roster alone starts and ends them: a relay gets a thread from the
  snapshot it appears in, and the thread is told to end, for good, by the
  snapshot it is absent from. A thread that sees its record gone closes
  its link and waits for that word; what a thread told to end still
  reports is dropped, by the number each report carries. A relay that
  reappears gets a new thread at once, while the old one may still send
  its Close. One forgotten and paired again within one look keeps its
  thread, which takes the new keypair as pairing again: it dials at once
  and starts its backoff afresh. A stopping monitor waits up to two
  seconds on the links' clock for the watcher and every thread, those
  ending for a forget included, and never for a dial, which is left to
  end by itself within 10 seconds.
- **The store decides** (`links.rs`, `remote/roster.rs`; M1). Every
  change is a read-modify-write of the record as it stands in the store,
  under `links/relays.lock`, in the order the changes arrive. An edit, a
  disconnect or a reconnect of a relay another monitor forgot meanwhile
  is refused with `this relay is no longer remembered`; forgetting it
  again succeeds and says nothing.
- **Each running monitor writes a status file** (`status.rs`,
  `remote/published.rs`; #792, spec #705 as amended on 2026-12-08,
  resolution #780). It writes its process ID, its monitor instance ID and
  each relay's link thread's last report, typed (`climon2_core::monitor_status`;
  the cause is the `Ending`'s), to an owner-only file of its own,
  `links/status/<name>.json`, and holds the lock on
  `links/status/<name>.lock` (`home_lock`) for as long as it runs; `<name>`
  is its monitor instance ID (`Greeting`), all 32 hexadecimal digits. The
  folder is owner-only too (`KeyStore`). Beside the relays it gives each
  transport plugin it needs ([above](#candidates-from-a-transport-plugin-2399)).
  It rewrites the file on every change of a relay's report, within a second
  of a change of a plugin's alone, and otherwise every 5 seconds on the links' clock (`BEAT`),
  through the same write. A file whose lock is free is stale: a starting
  monitor deletes the stale files it finds, and only while it holds their
  lock itself (`home_lock::Held::remove`). A starting monitor that a sweep
  came between making its lock file and locking it finds, on Unix, that
  its path no longer names the file it locked (`Held::names`) and, on
  Windows, that the file is gone, and makes and locks it again. A monitor
  that ends cleanly removes its file, then its lock. One that can't start
  or write its file runs and links as usual, logs one warning (`status
  file not written`), tries again at every beat and logs `status file
  written again` once it does. A home with no `links/` folder gets none.
- **`c2 monitor list`** (#793; resolutions #779, #780 and #781;
  `listing.rs`, `listing/running.rs`, `remote/derived.rs`). `list` reads
  the store, then each status file whose lock a monitor holds, testing the
  lock with `home_lock::shared` so it never takes it and two runs never
  take each other for a monitor; a file whose lock is free, or that is
  gone, is ignored. Each relay gets one `Monitored` per running monitor, by
  process ID: the link thread's last report put through the display
  function of `remote/shown.rs` (`remote::derived`), `Dialling` with no
  report yet. A relay the store marks Disconnected or Pair again, as the
  same function shows it (`remote::marked`), and every relay while no
  monitor runs, gets none. A file of this version last written more
  than `ANSWERS_WITHIN` (15 seconds) before `list_at`'s time shows
  `NOT_RESPONDING`; a file of another version shows no state, however
  old, with its header's process ID; a damaged or unreadable one, a lock
  that can't be tried, or a status folder that can't be read, shows
  neither, with one warning (`a running monitor's status
  file is not used`, naming the file) in the CLI's general log. A relay's `transport`
  comes from its record, and each `Monitored` has the state and why that
  monitor's file gives for that plugin and what the link goes through
  (#2404); `list` starts no plugin, so with no monitor running it knows the
  name alone. `list`
  deletes nothing, and reads neither a `links/links-status.json` nor a
  `links/monitor.lock` an earlier build left.
- **Records** (R1, R14). `edit`, `disconnect` and `reconnect` log to the
  CLI's general log (`Startup::read_command`): the store's own record of
  what it changed, as the links dialog's changes have, or the relay named
  and why no single one was. `tests/records.rs` reads them back.

`tests/commands.rs`, `tests/listing.rs`, `tests/holding.rs`, `tests/status.rs` and the PAIR-09
tests in `tests/pair.rs` drive these through the library. In
`tests/holding.rs`, the `sto_05_` tests run two monitors of one home
against one relay made from the link code, and
`home_01_each_monitor_of_a_home_drives_a_remote_session_over_its_own_link`
is HOME-01 at the Monitor layer: each monitor's stream, input and Kill
cross its own link, told apart by its monitor instance. Which monitor's
takeover wins is the session daemon's to decide, and is proven at the
Pair layer. The watcher's `sto_05_` unit tests in `remote/watch.rs` show
that one look applies every kind of change, and its `sto_08_` unit tests
what a failed or missing look does. `tests/store.rs` is STO-08 (Monitor,
Fault: `sto_08_a_store_that_cannot_be_read_costs_no_link`,
`sto_08_a_monitor_started_on_an_unreadable_store_picks_up_its_relays_later`,
`sto_08_a_store_missing_for_two_looks_ends_its_links`), `tests/reconnects.rs`
is STO-05's reconnect and address edit (Monitor:
`sto_05_a_reconnect_has_every_waiting_monitor_dial_at_once`,
`sto_05_a_monitor_started_after_a_reconnect_does_not_dial_because_of_it`,
`sto_05_an_address_edit_abandons_a_dial_under_way_and_keeps_a_link`), and HOME-12's
second half (Monitor:
`home_12_a_relay_forgotten_and_paired_again_within_one_look_is_dialled_at_once`,
`home_12_a_relay_paired_again_after_a_forget_is_dialled_by_a_new_thread`),
each store failure made by the test on a links' clock it moves.
`tests/status.rs` is the status file at the Monitor layer (#792:
`a_running_monitors_file_holds_what_each_link_thread_last_reported`,
`a_starting_monitor_deletes_a_killed_monitors_files_and_no_running_ones`,
`a_monitor_whose_status_folder_cannot_be_written_runs_on_and_writes_it_later`),
its beat proven on a links' clock the test moves; the unit tests of
`status.rs` show the sweep sparing a monitor that is starting. The terminal
interface's executable tests run each verb, and the Pair layer is in
`climon2-e2e/tests/commands.rs` and, for STO-05's reconnect and address
edit, `climon2-e2e/tests/shared_home/reconnects.rs`.

## The links dialog (#512)

What the terminal interface's links dialog asks of the library (the links
dialog resolution of #474). Unix only, like the link seams; elsewhere each
change is refused.

- **Listing** (`relays.rs`, pure). `Monitor::relays` gives every
  remembered relay as a `RelayView`, in the store's order: its name, its
  link's state, the release its relay's Hello named on its last link this
  run, its address, the day it last linked and was paired, in UTC, its key
  fingerprint, why its link is down and what happens next, and which of
  disconnect, reconnect and pair again apply. Every text is shown
  literally. Each change is recorded in the monitor's log with the relay's
  name, address and fingerprint, or why it was refused (R14): `relay
  edited`, `relay disconnected`, `relay reconnected`, `relay forgotten`,
  `relay paired`, and `relay not …` with the reason; never a key or a
  PIN. A relay its user disconnected, or that forgot this monitor,
  says so at once, however its record came to; one being dialled says
  `Dialling` until the dial says how it went. The day it last linked is
  the store's, never a later time of the monitor's own (#786).
- **Changes** (`Action::Link(Linking::Relay(relay, change))`). `Change::Edit`
  changes a relay's name,
  address or both with no PIN, a name another relay has refused (D9), and
  the machine column takes the new name at once. `Disconnect` closes the
  link and is kept across restarts; `Reconnect` reconnects a disconnected
  relay in the store and dials it, or a waiting one, at once. `Forget`
  deletes the record and its keypair: the link closes, its rows go with an
  `Event::Removed` each, and nothing its link still hears reaches the
  monitor (story 98). Each answers at once with an `Event::Link`:
  `LinkNews::Changed`, or `Refused` with why.
- **Pairing** (`remote/pairing.rs`). `Linking::Pair` pairs with the relay
  at an address by a PIN off the consumer's thread, one at a time, as
  `c2 monitor pair` does; a later step's `LinkNews::Paired` or `Unpaired`
  says how it went. A new relay is remembered under the name it suggests,
  with the first free suffix (`buildbox-2`) when another relay has that
  name (CM12), held at once, and named in the machine column; one paired
  with again keeps its name and is dialled at once.
- **The hold of links.** The client supervisor counts one link's hold for
  every relay remembered now, so a relay paired with or forgotten while
  the monitor runs changes it (resolution #412, item 2).

`tests/dialog.rs` drives listing, editing, disconnecting, reconnecting,
forgetting and a failed pairing against relays built from the link code,
and an exit right after a forget made by the dialog, by `links::forget` or
by another monitor of the home (#1101, #1113), and `tests/pair.rs` a dialog pairing; `src/relays.rs`, `src/links.rs` and
`src/remote/roster.rs` hold their pure supplements. The terminal
interface's `links/` module holds the dialog and its tests, and the
Monitor and Pair layers of DLG-01, DLG-02, the dialog's parts of PAIR-01,
PAIR-04 and PAIR-09, REV-05 and LOSS-08 are in
`climon2-e2e/tests/links_dialog.rs`, HOS-01's dialog part in
`climon2-e2e/tests/hostile.rs`.

## Seams for the redesigned TUI (#618)

The redesigned terminal interface ([`docs/tui/`](../../docs/tui/README.md))
needs more from this library than the interface above offers. The owner
decided each seam below on 2026-12-10 ([#618](https://github.com/jackgeek/climon2/issues/618));
each says under its heading whether it is built. Until one is, the sections
above describe the code, and its names are the contract's words, not final
Rust identifiers.
[ADR 0011's amendment](../../docs/adr/0011-monitor-library-and-client-embedding.md#amended-2026-12-10)
records which of them move work across the seam, and
[Integrating a new design](../../docs/tui/monitor-ui.md#integrating-a-new-design)
gives the terminal interface's side.

### Several holders

Status: built (#1314, #1315), but for two holders of one connected session
(#1368, #1369).

A consumer with several views calls `Monitor::join` for each, and
`Monitor::part` when one is gone: it lets go of its session at once. A
consumer with no use for `HolderId::SOLE`, for which alone initial selection
is made, parts it. Every action, and every question about "the selected
session", is asked for one holder (`act_for`, `selected_for`,
`authority_for`, `session_for`, `history_for`, `taking_for`, `typing_for`,
`command_for`); the shorter names ask for `SOLE`. `Consumer::view` gives the
view that answers for a holder, so presence, focus, size and the highlighted
row never cross from one session to another. Discovery, the
[toast queue](#toasts-in-several-views) and memory are the monitor's, once: a
session any holder shows or reads is relieved of memory as the selected one is.

A session is shown by one holder at most. `Monitor::show`
(`src/monitor/showing.rs`) decides it for every way of selecting: a choice,
an automatic return, a selection that falls after a Delete, and initial
selection. A connected one that another holder shows is refused with
`Event::Refused`: nothing changes for either holder and the session is sent
nothing. A selection that fell to it is left with none. `Monitor::let_go`,
beside it, is the one place a holder stops showing a session. #1368 and
#1369 replace the refusal with what #239 and #1137 decided.

**Reading (#1315).** A finished, disconnected or link-lost session needs no
control, so a view that selects one another view holds is not refused: it
reads it (`src/monitor/reading.rs`). No choice of its own asks for that; every
way of selecting comes to it through `Monitor::show`.

- A reader yields, acquires, resizes, focuses and acknowledges nothing, its
  keys go nowhere, and `authority_for` and `taking_for` give it none. It is
  never refused because others read. Leaving yields nothing.
- Each reader has a position of its own, kept in its holder record as how many
  rows back from the newest it is; `Look::Scroll` moves it, and `session_for`
  and `history_for` give the view at it. The holder's position stays in the
  model, because output anchors it there. A view that joined starts at the
  newest row of whatever it comes to show; `SOLE` finds a session as it left it.
- A reader's size is its own to paint in. The library sends it nowhere and
  crops nothing: the view has the session's geometry.
- When memory relief gives up the rows a reader is at, it is at the truncation
  notice above the oldest row left. A Delete, or its relay forgotten, takes
  the row from every view, and each selection falls, the holder's first.
- As the session's next client opens, the history goes from every reader. The
  holder has the session back as `Returning` says; a reader keeps it selected,
  shown as the take control screen with `Not controlling`, and choosing it or taking
  control is refused while another view holds it. Once nobody does, either makes
  the reader its holder. Lost or finished again, it is read again, from its
  newest row.
- `snapshot` and `restoration` are asked for by session, so any reader may ask.

How a holder takes control (ADR 0019) is the consumer's to choose:

| The holder comes to show a session | `Returning::TakeControl` (the terminal interface) | `Returning::Retake` |
|---|---|---|
| Its user chose it (`Choice::Select`, `Choice::Jump`) | Take control | Take control |
| An automatic return (`Choice::Return`) | Retake | Retake |
| Its connection is back, and the monitor controlled it when that was lost | Take control | Retake |
| The row it had selected went away | Take control | Nothing: selected only (#1137) |

A Retake names the control period under which the session was last shown,
which its terminal remembers in memory until a request for control goes. Like
every such request it goes only once an unanswered Yield is answered
(Switching above), because the session daemon declines a Retake while the
monitor still counts as the controller. Declined, or with no period remembered, the holder shows
the take control screen with no error. None is asked on a connection without `yield-v1`, which includes every
remote session whose link does not carry Retake (#1312).

### Toasts in several views

Status: built (#1319) in `src/toast/views.rs` and `src/monitor/toasting.rs`.

One queue serves every view that joined (`Monitor::join`), whether or not it
has selected a session. Each toast is for a set of them, fixed when it is
raised, so a view that joins later, a returning one too, is shown nothing old.
With `HolderId::SOLE` alone all of this is the terminal interface's behaviour.

| Toast | The views it is for |
|---|---|
| Attention, a final outcome | Every view but one that viewed the session as it happened. Holding or reading it is not viewing it |
| A clipboard copy | Every view |
| `Toasting::Notice`, `Toasting::Unconfirmed` | The view that raised it |
| `Toasting::Announce` | The views it names |

An episode is still a toast once per run, in whichever views. One that no view
was there to be shown, or that the only view viewed, stays eligible.

What a consumer does for each view:

- **Each frame.** `Monitor::frame` once for all views; it asks each view's
  `Consumer::fits`. Then `toast_for(holder)` is what that view shows, and when
  it began, which tells it from every other toast.
- **Shown in full.** `titled_for(holder, began, now)` once the view has shown
  its full title, for every view that does. The first starts the hold in all
  views and brings the one `Event::Bell`.
- **Dismissed.** `act_for(holder, …Toasting::Dismiss…)`. It is about whichever
  toast shows now, so a consumer that hears of a dismissal late first compares
  `toast_for`.
- **No room any more.** `act_for(holder, …Toasting::Requeue…)`, for a view that
  is hidden or no longer answers too. The toast goes back to the queue once no
  view it is for has room. Until some view shows its title a toast has no end,
  so a view that says nothing holds the queue up.

The next toast to show is the first in the queue that is the next one of some
view with room for it. A view with no room so delays only its own. The queue
is full for a toast once each view it is for has three, or an overflow toast,
ahead of it.

An announcement, of the kind `announcement`, comes before every other toast, takes no place among the three
and is never left to the overflow toast. The toast it interrupts shows again for
its full time, with no second bell. When its time is over, or a view dismisses
it, it waits again for those of its views that have not shown it.

### Presence

Status: built (#847).

`Consumer::presence()` reports a `Presence` for the selected session, one of
three; it replaced `Consumer::covered()`:

| Presence | Means | Viewing | The application | Toasts | History |
|---|---|---|---|---|---|
| `Covered` | Something modal hides the canvas | Not viewed | Gets focus-out | Eligible, as under a menu today | Available |
| `Glanced` | The canvas is painted and input readiness is open, but the user's focus is elsewhere in the monitor | Not viewed | Gets focus-out | Eligible, as under a menu today | Available |
| `Viewed` | The canvas has the user's focus | Viewed when painted, as today | Focus follows the host | As today | Available |

`covered()` decided covering, focus, viewing, toast eligibility and history
at once and could not say "shown but not focused"; `Glanced` is that state.
A change of presence still drops a pending prefix. A toast over the canvas
keeps the session from being viewed whatever the presence. `Covered` keeps
what `covered()` did: the session takes no input, a paste it covers
part-way is cut, a deferred acknowledgement is cancelled, and
`Monitor::history` offers nothing, so a wheel notch under a modal scrolls
nothing. Its "Available" means the library keeps the history, not that it
is offered while covered. Under `Glanced` a deferred acknowledgement waits
for the session to be viewed instead of being cancelled. `tests/presence.rs`
drives the `Glanced` rules through a relay that plays the session's client.

### Status state values

Status: built (#848).

Each row (`View::state`) and the selected `Session` (`Session::state`) carry,
beside the status label, a closed state value, `SessionState`: one of the
states `ST-01` to `ST-21` of
[session status](../../docs/for-humans/behaviour/session-status.md#states-as-the-monitor-shows-them),
the link-down states and `Terminating` and `Removing` (Delete) included. A
relay's links dialog row (`RelayView::value`) carries one too, `Pair again`
and `No transport` included, and none while it is `Linked`. A row of a relay that is not
dialled is `LinkDisconnected` (ST-15), apart from a local session's
`Disconnected` (ST-11), though both read `Disconnected`. The library keeps
the label text, which it writes from the state, and decides the state; the
consumer's theme maps the state to a colour and style. A consumer never
parses a label.

### Toasts

Status: built (#859) in `src/toast.rs`: `Toast` carries a `Kind` and its
session, `Action::Toast` takes `Toasting::Notice`, `Toasting::Link` and
`Toasting::Requeue`, and `Inputs::toasts` gives the timings. A toast that
names a relay, a remote session's copy or a link toast, carries its name in
`Toast::machine`, apart from its label (#1474): the consumer draws it, and
no label holds a machine. A link toast's kind, `Kind::Link`, carries the
state its relay's link is now in; the toast's label is that state's, and the
consumer draws the border in that state's colour (#1492).
`Toasting::Unconfirmed` raises the toast a consumer shows when it hears that
input typed into a session may not have arrived (#2114): its label is the
session's, and `toast::unconfirmed` gives the words around the session's name,
the same in every interface.

- **Kind and session.** Each toast carries a kind, one of `attention`,
  `failed`, `succeeded`, `copy`, `overflow`, `notice`, `link` and `hint`, and the
  session it is about, if any. The consumer reads that session's name, colour
  and machine from its row, and picks the border colour from the kind.
- **Notices.** A new action raises a toast that is about no session, with a
  kind and its text: the first-run toast, `Drawers hidden`, `Bell on` and the
  rest of
  [Toasts not about a session](../../docs/for-humans/behaviour/monitor/toasts.md#toasts-not-about-a-session).
  They share the one queue and count towards the overflow toast. A notice
  with the same kind and text as one already queued or showing is dropped.
- **Tips.** `Monitor::tip(text, hold)` gives the toasts a tip (#2082), a hint
  that holds for `hold` whatever `Inputs::toasts` says. It has a slot of its
  own behind the queue, so it counts towards no overflow toast, and it shows
  only while no other toast shows or waits. The next one takes it off the
  screen, and it does not come back. A new tip replaces one not yet shown. The
  consumer chooses the tip and counts its showings.
- **Layout requeue.** A new action reports a layout change that erased the
  showing toast because it no longer fits or has no clear spot. The library
  puts that toast back at the front of the queue, to show again in full later,
  and does not ring the bell for it a second time (TST-04).
- **Timings.** The draw, hold, fade and erase durations come in `Inputs`, from
  the consumer; the terminal interface passes its `tui.animation_ms` values.
  The library keeps the schedule, the hold from the first frame showing the
  full title, and dismissal.
- **No key hints.** Built (#851): the library builds no hint text that
  names a key, such as `{prefix} then j: jump to attention` and the
  clipboard toast's `then c`; hints, where a design shows them, are the
  consumer's.

### The bell

Status: built (#849).

The library emits `Event::Bell` for every toast that rings, under the rules
of [The bell](../../docs/for-humans/behaviour/monitor/toasts.md#the-bell),
whatever the user's choice. The consumer rings it or not, by its saved
"Toggle bell" choice. The library no longer reads `monitor.bell`, and the
setting leaves the configuration file with no compatibility path, since no
release has shipped it.

### Command registry

Status: built (#851) in `src/command.rs` and `src/command/keymap.rs`;
`keybindings.toml` is loaded, checked and saved by `Bindings` in
`src/command/bindings.rs` (#853), which also checks a key the key
bindings screen captures and names the keys it marks. A web view's checks
are the same calls (#1320): `Bindings::check_named` checks a key named in
the file's text, and `Monitor::available_on` and `Monitor::availability`
answer for the session a consumer keeps.

The library owns the table of
[commands](../../docs/for-humans/behaviour/monitor/keys.md#terms) that both
the terminal interface and the planned web monitor use.

- **Key value.** A device-neutral key: a key plus any of Ctrl, Alt and Shift,
  with the text form `keybindings.toml` uses, parsed and written here. Each
  consumer decodes its own device into it:
  the terminal interface from crossterm, the web monitor from
  `KeyboardEvent`.
- **Two closed command sets.** Every command has a stable ID, listed in
  `climon2_core::commands` with the retired ones (#975), a name and
  one default key, the same in both
  [key modes](../../docs/for-humans/behaviour/monitor/keys.md#key-modes). *Library commands* map to an `Action` through `act()`.
  *Consumer commands* are the palette, the drawer toggles, chrome, hide all,
  the bell and the key bindings screen; a consumer handles every one of them
  in an exhaustive match, so a new consumer command fails each consumer's
  build until it is handled. A consumer that cannot offer one shows it as
  unavailable.
- **Bindings.** The library loads `<climon2 home>/keybindings.toml` over the
  defaults, and reports each key's source: `default`, `saved`, or `settings`
  for a take-control key that `client.take_control_key` sets. No other
  setting gives a command a key. It saves a change through
  `saved::SavedFile`, as the preferences file is saved: every byte but the
  changed entry stays, `version` never goes down, a file that counts as
  missing is kept as a backup (#975), and one that cannot be read is never
  replaced (#1259).
- **Pure resolver.** Given the key mode, whether a prefix is pending, and a
  key, the resolver answers one of: run a command, send to the session, or
  await the next key. It keeps no state; the consumer keeps the router's
  state, Escape classification and its own timeouts.
- **Availability.** From its own state and a context the consumer gives (the
  open modal element, if any, whether the sessions drawer has focus, and the
  highlighted row), the library says whether each command can run and, if
  not, why (`No session selected`). It applies "only exit and the attention
  jump under a modal element"
  ([Commands while a modal element is open](../../docs/for-humans/behaviour/monitor/keys.md#commands-while-a-modal-element-is-open)).
  A consumer that keeps its own session, as a web view does, or as a
  palette keeps the target it opened on, names it: the library answers for
  that session, counting one it no longer lists as none, and lists every
  command in the palette's order with its answer (#1320).
- **Copy selection.** A
  [text selection](../../GLOSSARY.md#restoration-and-presentation) is its
  consumer's: the library holds none, and the consumer does the copy. So
  Copy selection (`selection.copy`, #1507) is a consumer command, and the
  context's `text_selected` says whether the consumer holds a text
  selection now. Without one the command is unavailable with
  `No text selected` (`Unavailable::NoTextSelected`).
- **Snapshot mode.** The frozen screen is its consumer's too: Toggle
  snapshot mode (`session.snapshot`, #1508) is a consumer command, always
  available and covered under a modal element like any other. The context's
  `snapshot` says whether the consumer is in the mode now, and Copy selection
  is then available with nothing selected, when it copies the whole screen
  (`copyable` in `src/command.rs`). The terminal interface holds toasts in
  the mode by answering `Consumer::fits` with no room, and counts the session
  as not viewed by answering `Consumer::presence` as covered; the library has
  no rule of its own for the mode.
- **Key checks.** A key a user binds passes the same checks whichever
  consumer captured it: inside the shared vocabulary, not the prefix, not
  kept by the terminal or the shell, and not take control's. Each refusal
  has the TUI's reason, and a key another command has names that command
  and asks first. A web view names the key in the file's text; the TUI
  passes the key it decoded.
- **KEY-05 target.** A session command acts on the highlighted row while the
  sessions drawer has focus and on the selected session otherwise; the
  library resolves that target from the same context.

### Matching and the drawer search string

Status: the matcher is built (#852) as `search::matched`, which the
session search and the command palette's `command::ranked` use; the drawer
search string is built (#858) as `search::text`, with the name since #861.

`Search::matches` (a yes or no over `status machine label`) becomes a scored,
ordered-subsequence matcher over any string, ignoring case, that both the
command palette and the sessions drawer use. The library also builds each
row's drawer search string: `status name • title` for a local session and
`status machine: name • title` for a remote one, matching its label from
#838 (DRW-06). Scores never reorder the drawer's rows; the palette sorts by
them.

### Annotations

Status: built for local sessions (#861) and for remote sessions over links
([#862](https://github.com/jackgeek/climon2/issues/862)).

[Annotations](../../GLOSSARY.md#annotations), a session's name, colour and
note, are on `View` and `Session`. `Action::Annotate` sets some or all of
them (a partial set): `annotations::Store` (`src/annotations.rs`) keeps each
session's values from its `annotations-v1` records and the saves under way,
and `monitor/annotating.rs` sends a save as `Request::Annotate` or refuses it
at once. `Event::Annotations` reports the result of a save
(`Annotated::Saved`) and a change made on another monitor
(`Annotated::Elsewhere`, naming the fields): a record that matches a save
under way is the monitor's own and raises nothing. When annotations cannot
be set, `Monitor::annotatable` gives the read-only reason
(`annotations::ReadOnly`): the session's daemon lacks `annotations-v1`, the
session has ended, or it is not connected. A local client asks for
`annotations-v1` when it opens (`climon2_embed::owner::OPTIONAL`), and so does the
hub monitor's Open for a remote session, whose saves cross the link as Set
annotations.

The terminal interface's editor (`../climon2-monitor-tui/src/annotations/`)
keeps one draft, of the focused name or note, and the values at focus time for
Revert field; it sends only that field, only when it differs from the value
stored, when the focus leaves it or the editor closes. Text goes in as far as
it fits (`annotations/typing.rs`). Another monitor's change replaces the
draft and those values, and shows over a save not yet answered
(`annotations/revert.rs`, #1496). A failed save brings
the focus back to its field with its draft; Escape then warns once before it
discards. The colour has no draft (#1203): `annotations/picker.rs` sends each
choice at once, holds the latest while an earlier one is unanswered, and
goes back to the stored colour when a save fails; `Interface::previewed`
puts the choice on the session's row for each frame while the picker has the
keys. It relies on every save
being answered, so `annotations::Store::lost` answers those that a lost
connection leaves. `annotations/layout.rs` places it under the session
for the host's size and what it shows, and `screen/editing.rs` takes its rows
from the session (#1493). `interface/annotations.rs` runs its commands, keys,
clicks and saves, has the session resized once for each change of those rows,
and closes the editor when the host shrinks under 5 rows.

### What stays out of the library

Status: decided.

Preferences (`monitor-preferences.toml`, the palette's recent list),
animation, layers and the compositor, frame pacing, when to send `Resize`, and
the canvas origin offset a drawer causes all stay in the terminal interface.
`climon2-core` parses the `tui` section, `tui.theme` included, into a typed
value that only the terminal interface reads.

## Specification mapping

Monitor-layer tests drive the installed product from `climon2-e2e`'s
`tests/monitor.rs`. The terminal interface keeps the build proof; both crates
keep their pure unit tests, and this crate's `tests/monitor.rs` drives the
library through its own interface.

| Scenario | Named test |
|---|---|
| ENT-01 (Monitor): `c2 monitor` and `c2 m` open the same installed monitor; top row, empty state, exact host modes; prefix+x exits 0 with the host released, the prefix read alone | `installed_monitor_and_m_open_the_same_monitor` (e2e) |
| INP-01 (Monitor): configured prefix exits; null take-control key accepted; once read, Ctrl+C and the default prefix+x are not exits | `installed_monitor_exits_with_the_configured_prefix` (e2e) |
| INP-01 (Monitor): an escape prefix turned off and invalid keys refused before terminal changes | `installed_monitor_refuses_a_prefix_turned_off_and_invalid_keys` (e2e) |
| INP-01 (Monitor: takeover, #187): on the take control screen the configured take-control key takes control back | `the_configured_take_control_key_takes_control_back` (e2e) |
| INP-02, CLP-04, TRM-05 (Monitor, #2316): with every read of host input ending after one byte, a drag, the wheel and a cursor key whose rest waits send the session no Escape, so the text selection and history stay and the key arrives once, whole; an Escape with nothing behind it reaches the session alone | `inp_02_a_read_cut_after_a_sequences_escape_sends_none` (e2e) |
| INP-02, CLP-04, TRM-05 (Monitor, #2316): 2,000 wheel reports in one write, more than a host's terminal holds, scroll history and back with no Escape for the session, and the text selection stays | `inp_02_more_reports_than_a_terminal_holds_send_no_escape` (e2e) |
| INP-06, INP-01 (unknown suffix), TRM-04 (typing while too small), SET-01 (`key_dropped`'s default, animations off) (Monitor): a key, a paste and the take-control key where it cannot act flash `Terminal too small`, the take control screen's text and the read-only history tab for one beat, moving nothing and ringing no bell, and a key during it does not lengthen it; the prefix then an unbound key goes silently to a session that takes input, and is otherwise one notice without a flash, over the palette too | `inp_06_a_dropped_key_flashes_the_reason_on_screen_for_one_beat` (e2e) |
| INP-06 (Monitor): a key before a session connects flashes `No terminal content is available.` alone | `inp_06_a_dropped_key_flashes_that_a_session_has_no_content_yet` (e2e) |
| CFG-01 and SET-01 (Monitor): unreadable and malformed TOML, wrong type, repeated key, overflow, out-of-range and inconsistent settings and bad `tui` settings each refused with one diagnostic and 125 before terminal changes | `installed_monitor_refuses_every_invalid_configuration_before_the_terminal_changes` (e2e) |
| CFG-01 (Monitor): limits one byte short of the monitor's parser and one 500x200 session's current model and recent page (total), of the model and page (client budget) or of its recent page (history total, then per-session history budget) each refused with one diagnostic naming that limit and 125 before terminal changes; at those limits the monitor opens and prefix+x exits 0 (#167) | `installed_monitor_refuses_limits_that_cannot_hold_the_largest_session_model` (e2e) |
| CFG-01 (Monitor): `show_key_hints` false shows no key hint, prefix+x still exits; unknown and unrelated settings ignored | `installed_monitor_without_key_hints_shows_none_and_still_exits` (e2e) |
| CFG-01 (Monitor): no live reload: after an edit, a repaint keeps the started settings and the edited prefix does not act | `editing_the_configuration_while_the_monitor_runs_changes_nothing` (e2e) |
| CFG-01 (Monitor): every effective setting reported in the general log | `installed_monitor_logs_its_effective_configuration` (e2e) |
| INP-03 (Monitor, empty monitor): pastes never exit, never complete a pending prefix and leave none pending | `pastes_never_exit_or_leave_a_pending_prefix` (e2e) |
| Derived scenario: monitor argument refusal (2, usage) | `installed_monitor_arguments_are_a_usage_error` (e2e); core `issue74_monitor_and_m_start_the_monitor_and_mon_is_gone` |
| Derived scenario: monitor non-TTY stdin or stdout refusal | `installed_monitor_refuses_a_non_terminal_stdin_or_stdout` (e2e) |
| Spec #73 entry: a missing monitor names the version | `missing_installed_monitor_fails_naming_its_version` (e2e) |
| Spec #73 startup: the executable home is resolved as the CLI does | `a_monitor_outside_a_version_folder_refuses_to_start` (e2e); core `issue74_monitor_resolves_the_same_layout_as_the_cli` |
| EXT-03 (Monitor, empty monitor): SIGINT, SIGTERM and SIGHUP exit 130, 143 and 129 with baseline and exact termios | `signals_release_the_host_with_signal_style_status` (e2e) |
| EXT-03 (Monitor, empty monitor): hung-up host input, read as its end or as EIO, releases the host before its one diagnostic, logged, 125 | `a_hung_up_host_input_releases_the_host_before_its_diagnostic`, `host_input_failing_with_eio_releases_the_host_before_its_diagnostic` (e2e); unit `only_eio_is_a_hang_up` (`../climon2-platform/src/terminal.unix.rs`) |
| EXT-03 (Fault, empty monitor): a render failure, or a failed wait for host input, releases the host before its one diagnostic, 125 | `debug_hook_render_failure_restores_the_host_before_its_diagnostic`, `debug_hook_input_wait_failure_restores_the_host_before_its_diagnostic` (e2e) |
| Spec #73 host terminal; TRM-04 (Monitor, empty monitor): SIGWINCH repaints without leftovers, erasing or showing the cursor | `resizing_the_host_redraws_the_monitor_at_the_new_size` (e2e) |
| Spec #73 exit: content-free general log | `installed_monitor_logs_content_free_records_to_its_general_log` (e2e) |
| DSC-03 (Monitor, including its selection case), empty start (confirmed 2026-11-08), CTL-01 (Monitor), COM-01 (Monitor), LIB-01 (Monitor, Linux maps), HDL-01 (Monitor rows): sessions created after an empty start appear unasked, one passive client and library log each, reused across passes; the first eligible arrival is the one-time initial selection, acquired, and a later arrival neither moves it nor is acquired; the daemon's Idle status, never a fabricated one; titles and command fallback; exactly the version's `libclimon2_client.so` | `sessions_appear_as_they_are_created_each_with_one_passive_client` (e2e) |
| DSC-04 (Monitor, Fault): malformed and oversized metadata, mismatched hello, silent probe, inaccessible discovery, uncertain disappearance; no metadata deleted, no client torn down; a stale session nobody knew adds no row and gets no client (owner decision on #106); DSC-01 confirmed exclusion: with only not-connected rows and a connected row without `status-v1`, nothing is selected (#266) | `uncertain_discovery_is_explicit_and_never_deletes_metadata_or_clients` (e2e) |
| DSC-01 (Monitor, start order): bounded starts newest created first, ascending ID ties, each after the previous one failed, as the fake daemons heard them | `clients_start_one_at_a_time_newest_first_with_ascending_id_ties` (e2e) |
| DSC-03 (Monitor, cadence): immediate first pass, each later pass a second after the previous one ended, no overlap, the large sessions drawer opened during a pass | `discovery_passes_start_a_second_after_the_previous_one_ends_without_overlap` (e2e) |
| Client supervisor (Fault), LIB-05 (Monitor, Fault): a failed notification lookup, a run failing without terminal evidence, or a failed drain ends that instance cleanly (deliveries and handles released, destroyed) and frees its start slot | `a_failed_notification_lookup_ends_its_client_cleanly_and_frees_its_start_slot`, `a_failed_run_without_terminal_evidence_ends_its_client_cleanly_and_frees_its_start_slot`, `a_failed_drain_ends_its_client_cleanly_and_frees_its_start_slot` (`src/supervisor.rs`) |
| Client supervisor (Fault), EXT-02 (Fault, #118): exit lasts until `deadlines.shutdown_ms` and no longer, apart from the 200 ms handover grace while the supervisor's report is late (#455), says whom it waits for, logs any client it could not confirm, and never destroys or claims an instance with unreleased handles; a refused release is loaded once and its sessions are Unavailable | `exit_is_bounded_and_never_destroys_an_instance_with_unreleased_handles`, `a_round_waits_no_further_than_the_shutdown_deadline`, `draining_stops_at_the_shutdown_deadline`, `a_flood_does_not_starve_the_shutdown_command`, `many_floods_still_let_the_exit_be_read_within_about_a_tick`, `a_flood_does_not_starve_a_busy_instance_after_it`, `an_idle_instance_is_drained_once_a_round`, `a_refused_release_is_loaded_once_and_its_sessions_are_unavailable` (`src/supervisor.rs`), `only_a_missing_report_is_waited_for_past_a_tick` (`src/monitor.rs`) |
| EXT-01 (Monitor, Fault; #118): one shutdown asks passive, partially started, failing, stalled and unreleasable instances at once; each kind of evidence (Leave, client outcome, closure, worker cleanup, release, destroy, join) proven alone; a lost Leave fails the exit, unconfirmed cleanup fail-stops it, naming exactly what; an instance published only once shutdown has begun is asked before that round's poll, and a flooding instance starves no other (#462) | `shutdown_asks_every_instance_at_once_and_proves_each_kind_of_evidence_alone`, `an_instance_published_during_shutdown_is_asked_before_the_poll`, `a_flood_in_shutdown_does_not_starve_another_instance` (`src/supervisor.rs`) |
| EXT-02 and LIB-06 (Fault, #118): a release load still running at the deadline is reported unfinished, never joined | `a_load_unfinished_at_the_deadline_is_reported_and_never_joined` (`src/supervisor.rs`) |
| EXT-01, EXT-02, EXT-04 and LIB-06 (pure supplements, #118): the verdict over separate evidence (clean, failed, fail-stop) and its diagnostic; Leave codes; terminal evidence and run reports read each kind alone; an earlier failure leads the diagnostic; the exit screen's count | `confirmed_or_unneeded_leaves_with_complete_cleanup_are_clean`, `an_unconfirmed_current_leave_fails_the_exit_naming_it`, `unconfirmed_cleanup_or_unfinished_work_is_a_fail_stop_naming_each_piece`, `a_link_the_relay_ended_excuses_only_its_unknown_leave`, `the_evidence_log_says_each_kind_alone_and_whether_the_relay_ended_the_link` (`src/shutdown.rs`), `a_link_the_relay_ends_on_purpose_just_after_shutdown_begins_leaves_cleanly` (`src/relayed.rs`), `leave_codes_read_as_their_leave`, `terminal_evidence_proves_each_kind_of_departure_evidence_alone`, `only_a_successful_run_or_a_complete_report_confirms_worker_cleanup` (`../climon2-embed/src/instance.rs`), `a_shutdown_failure_follows_any_earlier_failure` (`../climon2-monitor-tui/src/lib.rs`), `the_exit_screen_counts_the_sessions_it_waits_for` (`../climon2-monitor-tui/src/screen/mod.rs`) |
| EXT-01, EXT-03 (orderly exit) and EXT-04 (Monitor, #118): prefix+x leaves a passive and a controlling client on one path, each kind of evidence logged alone, the controlling Leave detaching; exit 0 with the host restored and cleared, nothing printed, though the command never exits 0 | `exit_leaves_every_client_and_records_each_kind_of_evidence_alone` (e2e) |
| EXT-02 and LIB-06 (Monitor, Fault; #118): a Leave never answered stalls past the deadline; the exit screen counts the session; repeated prefix+x and signals neither restart the deadline nor reach the shell; the host is restored and cleared, then a fail-stop with 125 names what is unconfirmed, claiming no join | `a_stalled_leave_fail_stops_at_the_deadline_however_often_exit_is_repeated` (e2e) |
| EXT-02 and LIB-06 (Fault; #118; hooked): worker cleanup past `cleanup_ms` and a busy destroy fail-stop without claiming them; a discovery pass that never ends fail-stops at the deadline; a host release that never ends exits 125 after `final_host_ms`, never described as restored | `unconfirmed_worker_cleanup_fail_stops_without_claiming_it`, `debug_hook_stalled_discovery_fail_stops_at_the_deadline`, `debug_hook_unfinished_host_restoration_fails_after_the_final_host_allowance` (e2e, hooked only) |
| LIB-06 (Monitor, Fault; #118; hooked library): a native abort in a client library, in this disposable monitor process, ends the whole monitor (134) | `a_native_abort_in_a_client_library_ends_the_whole_monitor` (e2e, hooked only) |
| EXT-04 (Monitor, #118): an earlier transport loss, cleaned up and reconnected, does not fail the later clean exit | `a_lost_connection_keeps_its_history_read_only_until_the_reconnect_takes_control` (e2e) |
| EXT-04 (Monitor, Fault; #2143): a connection the daemon ended before any Leave was sent, heard of only after shutdown began, does not fail the exit; a lost Leave, an unanswered Kill and a client that gave up by itself do | `a_client_dropped_before_the_monitor_quits_does_not_fail_the_exit` (e2e, hooked only), `a_connection_dropped_before_its_leave_is_an_earlier_loss_unless_a_kill_is_in_doubt` (`src/supervisor.rs`), `only_a_transport_that_ended_before_any_leave_was_dropped` (`src/shutdown.rs`) |
| Client supervisor: `scheduling.starts` at its bound starts that many clients and holds the next session (no client, no log directory) until one opens | `client_starts_never_exceed_the_start_lane` (`src/supervisor.rs`) |
| Client supervisor: terminal evidence before Open's response makes the row Unavailable with its message, or a stated reason when it is empty | `terminal_evidence_before_open_says_why_the_session_is_unavailable` (`src/supervisor.rs`) |
| Own-session scenario (confirmed 2026-11-08; hidden, owner decision on #110), DSC-06 (Monitor), HDL-01 (Monitor rows), CTL-01 (controlled elsewhere), TRM-06 (wide labels), DRW-02 (cell-safe clipping): the own session is never listed and gets no client, while nested and controlled sessions appear | `the_own_session_is_hidden_while_nested_and_controlled_sessions_appear` (e2e) |
| DRW-01, DRW-03 (Monitor, basic cases; #858): Ctrl+G opens the large sessions drawer with its rows and the selected row highlighted; Up/Down without wrap, Ctrl+G while open changes nothing, Escape closes it; the drawer covers the selected session at its full width without resizing it (owner decision of 2026-12-12 on #858), and nothing is acquired or resized (only the initial selection is acquired and resized, #266); many frames, so only the title itself is checked afterwards | `drw_01_the_large_drawer_lists_rows_and_covers_the_session_without_resizing` (e2e) |
| DRW-06 (Contract and Monitor, #858): exact, subsequence, short, spaced, status-crossing, Unicode and wide queries in row order, never by score; empty matches; edit keys and the search's cursor; paste as one line, its prefix+x and CR inert; Enter switches | `drw_06_the_search_filters_by_status_and_title_in_row_order` (e2e) |
| DRW-02 (Monitor: narrow 40x9 and large 200x60 hosts, scrolling, `…` clipping of long and wide titles), DRW-03 (Monitor: Tab, Up, Down, PageUp, PageDown without wrapping), DRW-04 (Monitor: clicks on rows, the search line, the edge and outside, the right button; the wheel over the list, moving the highlight, and over the backdrop, doing nothing, #1488; #858), TRM-03 (Monitor, overlay case) | `drw_04_navigation_clicks_and_the_wheel_on_narrow_and_large_hosts` (e2e) |
| DRW-06 (Monitor: asynchronous title and status updates clear the highlight for good), DRW-07 (Monitor and Fault: Enter switches to the highlighted session through a reorder and another client's takeover; #858) | `drw_06_async_updates_clear_the_highlight_and_enter_pins_the_highlighted_session` (e2e) |
| DRW-07 (Monitor and Fault: loss; #858): a highlighted session lost (its daemon killed) turns Disconnected and moves with the highlight; Enter there acquires neither it nor the row that took its place; Up then Enter acquires exactly that row | `drw_07_enter_pins_the_highlighted_session_while_it_is_lost` (e2e) |
| DRW-03, DRW-04 (Monitor: Escape closes the large drawer keeping selection and control, a click outside it closes it too, reaching no session; with Ctrl+[ as the prefix Escape cannot close it, prefix+x exits; #858) | `drw_03_escape_closes_and_an_escape_prefix_cannot` (e2e) |
| KEY-04 (Monitor, over the large sessions drawer, #851, #858): Ctrl+B does nothing under the large drawer, which keeps its search, highlight and cursor; the session keeps its output and control | `key_04_the_key_bindings_command_does_nothing_over_the_large_drawer` (e2e) |
| Operational limits `ui.search_bytes` (Monitor): typed and pasted text at the limit taken, one byte past (single- and multi-byte) refused visibly on the large drawer's last line, nothing reaching the session | `search_text_past_its_byte_limit_is_refused_visibly` (e2e) |
| DRW-06 (Contract, pure supplement; #858): the drawer search string is the status, a space, `machine: ` for a remote row, and the title; `SkimMatcherV2` ordered-subsequence matching over it, ignoring case beyond ASCII; editing, control characters and invalid UTF-8; paste as one line; `ui.search_bytes` at 4096 and 4097 bytes, single- and multi-byte, typed and pasted; the search line keeps its cursor in view | `drw_06_the_search_string_is_status_machine_and_title`, `search_matches_ordered_subsequences_of_status_and_label`, `search_ignores_unicode_case_and_matches_wide_text`, `typing_backspace_and_cursor_keys_edit_at_the_cursor`, `control_characters_and_invalid_bytes_insert_nothing`, `typing_past_the_search_limit_is_refused`, `a_paste_is_inserted_as_one_line`, `a_paste_past_the_search_limit_is_refused_whole`, `the_search_line_keeps_the_cursor_in_view` (`src/search.rs`) |
| DRW-01 to DRW-04, DRW-06, DRW-07, DRW-08, DRW-10, KEY-05, LIM-01 (pure and Monitor supplement; #858): the sessions list's search, rules, rows, strip and refusal line, with chrome on and off, and what a short dialog keeps (#1490); keys move the highlight without wrapping, Enter and a click switch, Escape closes; the search filters in row order; updates keep the highlight until its row goes or stops matching; a wheel notch moves the highlight one row, never wrapping or switching (#1488); `Ctrl+G` opens it over the hidden or small drawer, never resizing the session (owner decision of 2026-12-12 on #858), and closing returns to where it was, the saved state never large; Delete asks about its highlighted row; Enter asks to enter its row | `keys_move_the_highlight_and_enter_switches_and_escape_closes`, `the_search_filters_the_rows_in_order` (`../climon2-monitor-tui/src/drawer/large/keys.rs`), `updates_keep_the_highlight_until_its_row_goes_or_stops_matching` (`../climon2-monitor-tui/src/drawer/large.rs`), `a_click_on_a_row_switches_to_it`, `the_wheel_moves_the_highlight_and_never_switches` (`../climon2-monitor-tui/src/drawer/large/mouse.rs`), `drw_02_the_search_comes_first_and_the_strip_last_between_rules`, `drw_02_a_short_drawer_drops_the_pane_then_the_rule_then_the_list`, `drw_02_with_chrome_off_the_parts_stand_under_the_heading` (`../climon2-monitor-tui/src/drawer/large.rs`), `ctrl_g_opens_large_over_hidden_or_small_and_closes_back`, `the_large_drawer_opened_from_hidden_never_resizes_the_session` (`../climon2-monitor-tui/src/interface/drawer.rs`), `the_large_drawer_never_takes_the_session_s_columns`, `the_large_drawer_asks_for_delete_enter_and_its_return` (`../climon2-monitor-tui/src/drawer.rs`) |
| INP-05 (pure supplement): SGR mouse reports parsed; clicks and wheel notches whatever the modifiers | `sgr_reports_parse_and_malformed_ones_do_not`, `left_presses_click_and_wheel_notches_scroll_with_any_modifiers` (`../climon2-monitor-tui/src/mouse.rs`) |
| DSC-03 (pure registry supplement): one client request per live session; rows tied on their entry time in ascending full session ID | `live_sessions_need_one_client_each` (`src/registry.rs`) |
| DSC-01 (Monitor, status order), COM-06 (Monitor labels), STA-07 (Monitor, hidden change), DSC-05 (Monitor, reorder case): real sessions at known daemon clock times show Needs attention, Running, Idle, Failed (signal 15), Failed (exit 143) and Succeeded in group and daemon-time order, finals kept after their sessions end; working under pending attention moves nothing, even with its daemon clock moved past a newer attention row's time; a reorder keeps the highlighted row | `real_sessions_show_their_effective_status_and_final_outcomes_in_order` (e2e) |
| STA-01, STA-02, FOC-01 (Monitor, initial selection; #1231): the session the monitor takes by itself keeps the attention it asked for, and asks ten quiet seconds later when it was working; output printed between the same two samples as the resize that comes with being taken asks for nothing | `a_session_the_monitor_takes_asks_for_attention_unless_the_resize_hid_its_output` (e2e) |
| DSC-01 (Monitor, status order: every status group, a tied change time broken by ascending full session ID, never creation order, delayed Initial metadata Starting until it arrives; initial-selection case, #266: the startup progress `Connecting to 9 sessions (8 ready)` until the delayed Initial metadata, then the first eligible row, neither the newest created nor the first started, selected and acquired under the open large sessions drawer), DSC-05 (Monitor, reorder case: a row moving in above the highlight, and the highlighted row's own status change) | `rows_order_by_status_group_daemon_change_time_and_full_session_id` (e2e, Fault peers) |
| Not-connected rows (confirmed 2026-11-08), final rows without a status time (derived), STA-07 (Monitor, disconnection case): the own session never listed; Unavailable (no `status-v1`, uncertain) and Disconnected after every status and final row, newest condition first; a lost connection never shows its stale status or a fabricated outcome; untimed finals from Initial metadata and Command final sort by when learned, between newer and older daemon times | `not_connected_rows_and_untimed_finals_sort_by_when_the_monitor_recorded_them` (e2e, Fault peers) |
| DSC-01 status order, STA-07 (pure supplement): group, newest daemon change time, ascending full session ID; only a new change time moves a row; stale status of a disconnected row | `rows_order_by_group_then_newest_daemon_change_then_session_id` (`src/registry.rs`) |
| COM-06 labels, final rows (pure supplement): exact exit and signal labels, daemon time or learned time, finals surviving disconnection, later statuses and repeats | `final_outcomes_are_labelled_exactly_and_sort_by_their_time` (`src/registry.rs`) |
| Not-connected rows (pure supplement): every not-connected label in the disconnected group by entry time | `not_connected_rows_sort_by_when_they_entered_their_condition` (`src/registry.rs`) |
| STA-07, COM-06 (pure supplement over native records): Initial metadata status or final outcome, `CM1_STATUS` states and exact times, `CM1_FINAL` exit apart from signal; nothing for final, unknown or unreadable values | `the_initial_metadata_reports_its_status_or_final_outcome`, `status_records_keep_their_state_and_exact_change_time`, `command_final_reports_its_exact_result` (`src/supervisor/client.rs`) |
| Own-session scenario (pure supplement): no row and no client for the own session | `the_own_session_is_hidden_and_never_needs_a_client` (`src/registry.rs`) |
| DSC-01 (initial-selection case, pure supplement), confirmed exclusion: only a connected row with a known nonfinal status is eligible, the first in row order; Starting until a client opened with `status-v1` reports its status | `only_a_connected_row_with_a_known_nonfinal_status_is_eligible` (`src/registry.rs`) |
| DSC-01 (initial-selection case, bounded collection, pure supplement), empty start and the owner decisions of 2026-11-16: collection waits for the first pass and each of its clients until ready or `deadlines.start_ms` (at the limit and one nanosecond before), then takes the first eligible row once; with none, the first row to become eligible later, once; an explicit selection ends it; late clients reported while still starting | `collection_waits_for_the_first_pass_and_its_clients_then_takes_the_first_eligible_row`, `with_nothing_eligible_the_first_row_to_become_eligible_is_taken_once`, `an_explicit_selection_ends_initial_selection`, `a_client_past_its_start_deadline_no_longer_holds_collection_and_is_reported_late` (`src/initial.rs`) |
| Startup progress and incompleteness (pure supplement): the body reads the progress while collecting, otherwise the empty or unselected state, then any incomplete pass and late collection; with a row selected, late collection fills the top row's error slot unless the session has its own error; one session in the singular (1 and 2) | `the_body_says_the_startup_progress_or_the_state_and_any_incompleteness` (`../climon2-monitor-tui/src/screen/frame.rs`), `a_late_collection_shows_in_the_error_slot_unless_the_session_has_its_own` (`../climon2-monitor-tui/src/screen/top.rs`), `the_progress_says_one_session_in_the_singular` (`src/initial.rs`) |
| DSC-04 (pure supplement): uncertainty never removes rows or tears down clients | `uncertainty_never_removes_rows_or_tears_down_clients` (`src/registry.rs`) |
| Stale rows (owner decision on #106): a session proven gone drops its row unless it was ever connected | `a_session_proven_gone_drops_its_row_unless_it_was_ever_connected` (`src/registry.rs`) |
| COM-01 and not-connected labels (pure supplement) | `connection_statuses_are_labelled_as_specified` (`src/registry.rs`) |
| TRM-06 label cases (pure supplement): latest nonempty title, command fallback, literal, never IDs; static, cell-safe truncation with `…` at the limit and one past it, in the band and the status bar (cut from its end, #855) and the large sessions drawer (owner decision on #112) | `labels_are_the_latest_nonempty_title_or_command_and_arguments_literally`, `overflowing_text_is_truncated_display_cell_safe_with_an_ellipsis` (`src/registry.rs`), `too_narrow_a_row_drops_its_last_items_then_cuts_the_first` (`../climon2-monitor-tui/src/screen/status/row.rs`), `drw_02_the_list_has_four_columns` (`../climon2-monitor-tui/src/drawer/large/draw.rs`) |
| CTL-05 (Monitor), TRM-01 (Monitor, basic cases), initial selection (#266): the one Idle session selected and acquired once collection ends; plain, ANSI-coloured, bold-on-blue, wide and combining text and the cursor painted as written, live; a later arrival never moves the selection; the open large sessions drawer covers the canvas and the control still reads Controlling | `the_initial_selection_is_acquired_and_painted_live` (e2e) |
| TRM-02 (Monitor): only the daemon answers session queries; no session byte or title, nor a push or pop of the title stack, reaches the host, whose title is only the monitor's own (#1504); the host is asked only the monitor's own start-up queries, once (#854) | `only_the_daemon_answers_session_queries_and_no_session_byte_reaches_the_host`, `not_04_a_host_without_a_title_stack_keeps_the_title_without_a_count` (e2e) |
| TRM-07 (Monitor, #854): on a host answering fully, partly, late and not at all, the first frame paints and typed keys reach the session at once; primary device attributes end the wait, otherwise 1 second does (on a hook clock moved 1 s on in a test build); an answer after the wait turns nothing on and reaches no session and no shortcut, a pending prefix included; the colour queries go with animations off and the drawer tint set to a colour, and not with `tui.color` `"never"` (#1469) | `trm_07_answers_after_the_wait_turn_nothing_on`, `trm_07_without_primary_device_attributes_the_wait_ends_after_one_second`, `trm_07_the_colour_queries_go_whenever_colour_is_on` (e2e, `tests/host_queries.rs`), `trm_07_the_colours_are_asked_for_with_animations_and_the_tint_off` (e2e, `tests/colours.rs`, Running's fill, #1473) |
| TRM-08 (Monitor, Fault, #854): on a kitty host reporting mode 1036 reset the flag is pushed and the mode set once, and prefix exit, SIGTERM, SIGINT, SIGHUP, a shared render failure and a panic (the faults in a test build) pop it and reset the mode before the alternate screen is left; on a legacy host nothing is pushed or set | `trm_08_every_exit_path_undoes_what_the_answers_turned_on` (e2e, `tests/host_queries.rs`) |
| TRM-09, INP-02 (Monitor, #854): on a kitty host Escape, Alt+x, Ctrl+Shift+S, a cursor key and keypad keys reach the session as legacy bytes in its normal and application cursor and keypad modes; the session's kitty query and push never reach the host | `trm_09_a_kitty_hosts_keys_reach_a_session_as_legacy_bytes` (e2e, `tests/host_queries.rs`) |
| TRM-10 (Monitor, #854): ordinary attach on a kitty host reporting mode 1036 reset and on a legacy host asks nothing, pushes no flag and sets no mode; the take-control key works on each | `ordinary_attach_sends_no_host_query_on_a_kitty_or_a_legacy_host` (e2e, `tests/continuity.rs`) |
| KEY-03 (Monitor, #854): with `Ctrl+[` as the prefix, on a legacy host Escape is the prefix and cannot close the session list; on a kitty host Escape closes the session list and the links dialog and `Ctrl+[` is the prefix | `key_03_escape_closes_on_a_kitty_host_and_is_the_prefix_on_a_legacy_one` (e2e, `tests/host_queries.rs`) |
| TRM-02, TRM-07 to TRM-09, INP-02, KEY-03 (pure supplement, #854): the queries, colours whenever colour is on (#1469); the answers recognised however split and whenever they come; the wait's end; what is pushed, set, popped and reset; kitty keys as legacy bytes, the lock keys dropped, in each cursor and keypad mode and however split; the keys commands resolve; Escape apart from `Ctrl+[`; no kitty reading without the flag | `the_queries_end_with_primary_device_attributes`, `colours_are_queried_whenever_colour_is_on`, `answers_during_the_wait_turn_on_what_they_report`, `the_wait_ends_with_primary_device_attributes_or_after_one_second` (`../climon2-monitor-tui/src/queries.rs`), `the_answers_to_the_monitors_queries_are_answers` (`../climon2-monitor-tui/src/router/scan.rs`), `trm_09_kitty_keys_reach_a_session_as_legacy_bytes`, `trm_09_kitty_cursor_and_keypad_keys_follow_the_sessions_modes`, `commands_resolve_the_keys_a_kitty_host_tells_apart`, `key_03_on_a_kitty_host_escape_is_not_the_ctrl_bracket_prefix`, `a_split_kitty_key_reaches_a_session_whole`, `without_the_flag_kitty_forms_are_the_hosts_bytes` (`../climon2-monitor-tui/src/router/kitty.rs`) |
| TRM-03 (Monitor) at 80x24, 200x60, 500x200 and a larger host: one top row; the desired area is the host less one row; canonical bytes at the effective geometry with blank margins | `the_selected_session_fills_the_host_below_one_top_row_at_its_effective_geometry` (e2e) |
| CTL-05 (Monitor, resize), TRM-03 (real host resizes): Resize only to the selected controller; a session switched away from is yielded and gets none, and is sized to the host as it then is once chosen again | `host_resizes_reach_only_the_selected_controller` (e2e) |
| TRM-04 (Monitor, too-small cases): 3 rows and 4 columns too small, 4 rows and 5 columns enough; the session reads its size while too small and was never resized; recovery; prefix+x still exits | `a_host_too_small_for_a_session_says_so_sends_no_resize_and_recovers` (e2e) |
| Top-row key hints (#108): none with `tui.show_key_hints` false | `without_key_hints_the_top_row_shows_no_hint` (e2e) |
| Spec #73 Enter, never exposing cached output; CTL-05 (revoked): a revoked session shows only the take control screen, never its cache; its screen changes while revoked, and Enter takes control again and paints only the new restoration | `a_revoked_session_shows_no_cached_output_until_enter_takes_control_again` (e2e) |
| #94 rule for #108 and COM-06 (Monitor labels, #107): a finished session's view freezes at Command final, its top row showing `Failed (exit 3)` after its connection closes; Enter does not acquire a final row | `a_finished_session_keeps_its_last_screen_and_cannot_be_acquired` (e2e) |
| CTL-02 (Monitor), CTL-03 (Monitor), CTL-05 (Monitor: background and revoked), DSC-05 (Monitor: revocation), INP-01 (Monitor: takeover and the take control screen) (#110), titles: switching yields the session left, which its daemon reports with no attachment, and switching back takes control of it again (ADR 0019, #1310); input reaches only the selection; titles update while yielded, under the large sessions drawer and after revocation; another client's takeover wins and the selection shows only the take control screen, no input or resize reaches any session, the take-control key does nothing in modals and the monitor never takes control back; the key acquires and is consumed, then is ordinary input; Ctrl+G and Ctrl+B act from the take control screen | `a_revoked_selection_shows_only_the_take_control_screen_until_the_take_control_key` (e2e) |
| CTL-03 (Monitor, status-value case, moved from #107 to #266): effective status keeps updating for a background controller, a selected row covered by the open large sessions drawer (and its top row once uncovered) and a row revoked by another client's takeover | `status_keeps_updating_for_background_covered_and_revoked_rows` (e2e) |
| DSC-01 (Monitor, bounded collection; uncertainty explicit), owner decisions of 2026-11-16, spec #73 initial selection: progress while two first-pass clients start; at `deadlines.start_ms` collection ends selecting nothing, and `Discovery incomplete: some sessions are still starting` shows while one still starts, in the top row's error slot once a row is selected; the late row, once eligible, is selected and acquired once; an explicit read-only selection made meanwhile prevents it, and the row it chose is acquired as its client opens (#1963) | `a_late_session_ends_collection_at_its_deadline_and_is_selected_once_eligible` (e2e, Fault peers) |
| Spec #73 Enter on Starting and Unavailable rows without a connected client (derived scenarios), CTL-05 (Monitor: unavailable) (#110): selected without acquiring, with no terminal content and the condition, keys reach no session; once the client connects, the monitor takes control with no key pressed (#1963) | `enter_selects_starting_and_unavailable_rows_read_only_until_their_client_opens` (e2e) |
| CTL-10 (Monitor, Fault; test build only; CTL-04 as it stood before ADR 0019, #110): with a session daemon that withholds `yield-v1`, promotion keeps a background model live without selection, resize or input; Enter then shows it at once and only then resizes | `promotion_keeps_a_background_model_without_selection_resize_or_input` (e2e) |
| CTL-02, CTL-04, CTL-08, CTL-09 and CTL-10 (Monitor; ADR 0019, #1310): yielding on a switch, taking control of a session chosen again or that the selection falls to, also from another client, two monitors on one session that settle, a promotion yielded at once, a session left with no attachment, a switch away and back before the Yield is answered, also with no room for it, a session that ends while yielded and shows its last screen (#1913), and a daemon without `yield-v1` | `climon2-e2e/tests/yielding_monitor.rs`, listed in the [e2e README](../climon2-e2e/README.md) |
| CTL-02 and CTL-04 (Contract; #1310), the stepped monitor told each report in a chosen order: a switch yields the session left and acquires the one chosen, whether or not it was yielded; a selection that falls to a session acquires it; the selected session controlled when its connection ended is acquired again on the next, and not one another client had taken; a grant for a session not shown is yielded at once; a selection that falls away yields, and a remote session is never yielded | `ctl_02_switching_away_yields_and_choosing_again_takes_control_afresh`, `a_selection_that_falls_to_a_session_takes_control_of_it`, `a_selected_session_controlled_when_its_connection_ended_is_taken_again`, `ctl_04_a_promotion_for_a_session_not_shown_is_yielded_at_once`, `a_selection_that_falls_away_yields_the_session_it_leaves`, `a_remote_session_is_never_yielded` (`src/monitor/choosing.rs`) |
| Several holders (Contract; #1314), the stepped monitor told each report in a chosen order: each holder's control, size, focus, viewing, input, paste and acknowledgement reach its own session only; an explicit choice against an automatic return; the refusal of a session another holder shows, by a choice, the jump, a return, a fall and initial selection; memory relief; the holder a monitor starts with is never refused. With real session daemons: `climon2-e2e/tests/holders_library.rs` | `src/monitor/showing.rs`, `src/monitor/holder.rs` |
| Several readers of retained history (Contract; #1315): three views of different sizes at positions of their own on a lost and on a finished session, which is asked nothing; rows given up under a reader; an unread session relieved first; a reconnect, a Delete, and readers that come and go. With a real session daemon, whose session keeps the one size its holder gave it: `three_views_read_a_lost_and_then_finished_session_and_ask_nothing_of_it` in `climon2-e2e/tests/holders_library.rs` | `src/monitor/reading.rs`, `src/monitor/holder.rs` |
| Toasts in several views (Contract; #1319), two and three views that answer for themselves, on a clock the test moves: who is shown each toast; its time from the first full display in any view, and its one bell; a dismissal in one view is one in all and acknowledges nothing; a view with no room delays nobody; an announcement interrupts, the interrupted toast returns for its full time without a second bell, and no view misses the announcement; nothing is replayed to a view that joins | `toast/views.rs` and `monitor/toasting.rs` unit tests |
| CTL-02, CTL-04, CTL-09 and CTL-10 (pure supplement; #1310), one terminal: nothing is held from the moment a session is left; a grant before a Yield's answer is not held; control granted while not shown, or taken by another client, is yielded; a Yield waits for room and is otherwise given up; control wanted again goes only once the Yield is answered, whichever way that comes to it, and a waiting Ready, the Yield and that request never displace each other; the end of a connection ends its Yield; a session that ended is not yielded, and one that ends while yielded has no view unless its last screen came; without the family nothing changes | `src/terminal/yielding.rs` |
| CTL-09 (pure supplement; #1913), one terminal: a last screen is shown once the end is known and brings no control or Ready; none, or one not complete, shows no content; it is taken only without control and before the end; one cut short or over the model's limit is dropped; it supersedes a consumer's copy | `src/terminal/last.rs` |
| CTL-09 (pure supplement; #1310): the library's declined Retake, a success with its own result tag, is read as a refusal and never as accepted; an Open that selected `yield-v1` says so before it says it opened | `answers_say_how_they_ended_and_carry_a_kills_command_result`, `opening_says_whether_focus_and_status_were_selected` (`src/supervisor/client.rs`) |
| INP-01 (Monitor: takeover on a too-small host; owner decision on #110): the take-control key acquires with no take control screen showing, nothing is resized until the host has room; prefix+x exits from the take control screen | `the_take_control_key_acquires_on_a_too_small_host` (e2e) |
| CTL-05 (Monitor: restoring) (#110): while a restoration is applied but its Ready not yet accepted, keys and a host resize reach no session, the background controller included; once ready, the session is sized to the host and keys reach it | `keys_and_resizes_during_a_restoration_reach_no_session` (e2e) |
| CTL-05, INP-04 (Monitor, Contract; #1919): keys typed around a resize, whether before the monitor hears of its restoration, while that is on its way or once it takes input, reach the session in order, each once; a prefix pressed before a resize still waits for its key | `keys_and_a_prefix_typed_around_a_host_resize_reach_the_session` (e2e), `keys_typed_around_a_resize_reach_the_session_in_order_and_once` (`../climon2-e2e/tests/restoration_library.rs`), `keys_typed_around_a_resize_go_in_order_once_it_is_ready`, `only_keys_refused_without_effect_are_sent_again`, `kept_keys_end_with_their_control_period`, `keys_past_the_bound_are_not_kept_and_the_error_says_so` (`src/terminal/kept.rs`) |
| COM-03, INP-03 (Contract, Fault; owner decision on #2244): a key and a paste refused for want of room, before a restoration begins and after it has, and more than 64 KiB typed during one, are each said to be lost through every restoration of the control period, until a newer message, selecting the session again or the end of the period | `a_loss_said_before_a_restoration_stays_through_every_one_of_its_period`, `a_key_refused_once_a_restoration_has_begun_is_said_to_be_lost`, `a_paste_refused_once_a_restoration_has_begun_is_said_to_be_truncated`, `a_newer_message_takes_a_losss_place`, `a_loss_is_said_until_the_session_is_selected_again_or_its_period_ends` (`tests/refused.rs`), `input_without_room_is_lost_under_any_restoration_of_its_period`, `nothing_else_refused_under_an_earlier_restoration_is_said_to_be_lost`, `a_newer_failure_of_another_kind_ends_with_the_next_restoration`, `another_control_period_says_nothing_of_input_lost_before_it` (`src/terminal/failure.rs`) |
| #2114 (Contract): keys typed while a session is restored again at an unchanged size go once, in order, and nothing is said of them; a paste cut by a restoration, and keys unanswered or kept as the link is lost, are told once and never sent again; a client that ends with typed input unanswered tells its supervisor's consumer once | `keys_typed_while_the_session_is_restored_again_go_once_it_is_ready`, `a_paste_cut_by_a_restoration_is_told`, `keys_unconfirmed_as_the_link_is_lost_are_told_and_never_sent_again` (`tests/refused.rs`), `typed_input_a_client_leaves_unanswered_is_told` (`src/supervisor.rs`), `only_typed_input_that_failed_is_unsettled` (`src/unconfirmed.rs`) |
| DSC-05 (Monitor, Fault: failed acquisition and loss) (#110): a timed-out Acquire keeps the selection, shows the failure, and input reaches no session; the resumed daemon still serves that Acquire, so the other controller loses control and gets it back | `a_failed_acquisition_keeps_the_selection_and_redirects_no_input` (e2e) |
| DSC-05 (Monitor: completion) | `a_finished_session_keeps_its_last_screen_and_cannot_be_acquired` (e2e) |
| CTL-02, INP-01 takeover, spec #73 placeholders (pure supplement, #110): only an uncontrolled connected row shows the take control screen and takes the key; without a view, the take control screen, the condition or nothing; the take control screen and the empty screen name no key, with hints on or off, in either key mode (#2053) | `only_an_uncontrolled_connected_row_shows_the_take_control_screen`, `a_selected_row_without_a_view_shows_the_take_control_screen_its_history_or_no_content` (`src/session.rs`), `the_take_control_screen_and_the_no_content_state_say_why_nothing_is_painted`, `the_empty_and_take_control_screens_name_no_key` (`../climon2-monitor-tui/src/screen/frame.rs`) |
| CTL-02, SET-05 (Library, #1468): the take-control key acts only on the take control screen; elsewhere Take control is unavailable with `Only on the take control screen` | `an_elements_commands_need_it_open_and_take_control_its_screen` (`src/command.rs`) |
| CLP-04, KEY-11 (Library, #1507): Copy selection is `selection.copy`, after Copy session clipboard, which keeps its ID, name and key; it has no default key and takes one from the saved key bindings; it is available only while its consumer says it holds a text selection, and otherwise unavailable with `No text selected`; under a modal element it is covered; a text selection changes no other command | `clp_04_copy_selection_needs_a_text_selection` (`src/command.rs`); `clp_04_copy_selection_is_available_only_with_a_text_selection`, `key_11_a_command_has_one_default_key` (`tests/keys.rs`) |
| CLP-04 (Monitor supplement, #1507): the terminal interface offers Copy selection; with no text selection on the selected session its key writes nothing to the host and says nothing, and a text selection left on another session does not make it available | `clp_04_copy_selection_does_nothing_without_a_text_selection` (`../climon2-monitor-tui/src/interface/selecting.rs`) |
| ANN-01, CLP-04 (Monitor supplement, #1507): the terminal interface tells the library the host is too small for the annotations editor under 5 rows and not at 5, and of no relay or text selection while there is none | `ann_01_the_library_is_told_a_host_under_five_rows_is_too_small` (`../climon2-monitor-tui/src/interface/commands.rs`) |
| CLP-05, KEY-11 (Library, #1508): Toggle snapshot mode is `session.snapshot`, after Copy selection; it has no default key and takes one from the saved key bindings; it is always available and covered under a modal element; in Snapshot mode Copy selection is available with no text selection, and no other command's availability changes | `clp_05_toggle_snapshot_mode_is_always_available_and_the_mode_offers_copy_selection` (`tests/keys.rs`) |
| CLP-05 (pure supplement, #1508): the frozen picture copies whole with no text selection; a drag selects a run and with Alt a rectangle, a wide character whole; the wheel and other buttons do nothing; a copy is the characters shown, without styles or control characters, a concealed cell a space; over 64 KiB it is refused whole | `clp_05_with_no_text_selection_the_whole_screen_copies`, `clp_05_a_drag_selects_a_run_across_the_whole_screen`, `clp_05_alt_selects_a_rectangle_and_the_wheel_does_nothing`, `clp_05_a_wide_character_is_whole_and_reports_stay_on_the_picture`, `clp_05_a_copy_is_the_characters_shown_without_styles_or_controls`, `clp_05_a_copy_over_the_cap_is_refused_whole` (`../climon2-monitor-tui/src/snapshot.rs`) |
| CLP-05, CHR-01 (pure supplement, #1508): a frame of Snapshot mode is the frozen frame cell for cell, whatever the session printed since, with no cursor; the control slot reads `Snapshot`; a notice, the text selection and the palette show over it; the history scroll bar and the collapsed drawer stay as they were; the picture is of one session showing its live view | `clp_05_the_frozen_frame_shows_as_it_was_and_the_control_slot_says_snapshot`, `clp_05_a_notice_the_text_selection_and_the_palette_show_over_the_picture`, `clp_05_the_frozen_frame_keeps_its_scroll_bar_and_the_collapsed_drawer`, `clp_05_the_picture_is_of_one_session_showing_its_live_view` (`../climon2-monitor-tui/src/screen/frozen.rs`) |
| CLP-05, CHR-14 (pure and Monitor supplement, #2030): the marker shows from the frame the mode turns on wherever the control slot does not show `Snapshot` whole (chrome off, the drawers hidden, the items set without the slot or cutting it, a narrow header), on every host size, never beside the word, never in the frozen frame a copy reads; the header keeps clear of it | `clp_05_the_marker_shows_over_the_picture_where_no_band_does`, `clp_05_the_marker_shows_on_every_host_size_and_never_beside_the_band`, `clp_05_the_control_slot_or_the_marker_says_the_mode_on_every_width`, `clp_05_the_marker_shows_where_the_set_items_do_not_show_the_slots_word`, `clp_05_with_chrome_off_the_marker_shows_at_the_end_of_the_status_bar` (`../climon2-monitor-tui/src/screen/frozen.rs`); `clp_05_the_band_says_whether_its_header_shows_the_control_slots_word` (`../climon2-monitor-tui/src/screen/band.rs`); `clp_05_the_marker_shows_with_the_mode_where_no_control_slot_says_it` (`../climon2-monitor-tui/src/interface/snapshot.rs`) |
| CLP-05, KEY-14, DRW-12 (Monitor supplement, #1508): the focus and collapse commands end the mode; the key bindings screen covers the picture | `clp_05_the_focus_and_collapse_commands_end_the_mode_and_the_bindings_screen_covers_it` (`../climon2-monitor-tui/src/interface/snapshot.rs`) |
| CLP-05 (Monitor supplement, #1508): the toggle freezes the screen with the frame it draws at once, the session then counts as covered and toasts have no room; the toggle, a typed key, a paste, a resize and a change of what is selected end it; its notice shows only with the status bar; the mouse selects and copies from the picture by one clipboard write and reaches nothing else; the palette and Copy selection keep the mode and any other command ends it, then runs | `clp_05_the_toggle_freezes_the_screen_and_typing_or_a_resize_ends_it`, `clp_05_turning_the_mode_on_shows_its_notice_with_chrome_off`, `clp_05_what_changes_under_the_frozen_frame_is_not_drawn_until_it_ends`, `clp_05_the_mouse_selects_and_copies_from_the_picture_and_reaches_nothing_else`, `clp_05_the_palette_keeps_the_mode_and_any_other_command_ends_it` (`../climon2-monitor-tui/src/interface/snapshot.rs`) |
| CLP-05, CLP-04 (Monitor supplement, #2048): the paste between a right-click's press that copied and its release leaves Snapshot mode on and never reaches an open palette, also for a copy too large to write; a paste after the release, after Copy selection or in a click that copied nothing is the user's | `clp_05_the_paste_a_host_makes_of_a_right_click_that_copied_reaches_nothing` (`../climon2-monitor-tui/src/interface/snapshot.rs`) |
| TST-06, TST-07 (Monitor and pure supplement, #1508): a toast raised in Snapshot mode waits and shows once it ends; one that rings rings once, when it is first held, and not again when it shows; with the bell off, and for other kinds, nothing rings | `tst_07_a_toast_held_in_snapshot_mode_rings_once_and_shows_after_it`, `tst_07_a_toast_begun_before_the_mode_rings_once_when_it_is_held`, `tst_07_a_held_toast_is_silent_with_the_bell_off_and_outside_the_mode` (`../climon2-monitor-tui/src/interface/snapshot.rs`); `tst_07_a_held_toast_rings_once_and_not_again_when_it_shows`, `tst_07_a_toast_rung_for_never_rings_again_while_it_is_queued` (`../climon2-monitor-tui/src/bells.rs`) |
| CLP-04 (Monitor supplement, #1508): the open palette learns that the text selection ended, so Copy selection is unavailable there and runs nothing | `clp_04_the_open_palette_learns_that_the_text_selection_ended` (`../climon2-monitor-tui/src/command_palette.rs`), `clp_04_the_palette_never_offers_a_text_selection_that_ended` (`../climon2-monitor-tui/src/interface/selecting.rs`) |
| CLP-04 (pure supplement, #1505, #1507): a run and a rectangle; soft wraps joined, spaces trimmed only at line ends; concealed cells and characters that draw nothing; 64 KiB; a press owning its gesture; one copy a right-click; the text selection held to its session and screen; the fill and the reversed fallback; the cell under the history scroll bar copied | `clp_04_a_drag_copies_a_run_and_an_alt_drag_a_rectangle`, `clp_04_soft_wraps_are_joined_and_spaces_trimmed_only_at_line_ends`, `clp_04_the_copy_is_what_is_shown`, `clp_04_the_characters_a_display_ignores_draw_nothing`, `clp_04_a_copy_over_64_kib_is_refused_whole`, `clp_04_a_press_owns_its_gesture_until_release`, `clp_04_a_drag_selects_and_a_right_click_copies_once`, `clp_04_a_text_selection_stays_with_its_session_and_screen`, `clp_04_the_marks_follow_the_lines_the_canvas_shows` (`../climon2-monitor-tui/src/selection.rs`); `clp_04_selected_text_takes_the_fill_and_keeps_its_colours` (`../climon2-monitor-tui/src/highlight.rs`); `clp_04_the_left_button_selects_and_the_right_button_copies` (`../climon2-monitor-tui/src/mouse.rs`); `clp_04_a_frame_marks_the_selected_cells_of_the_canvas`, `clp_04_a_copy_holds_the_cell_under_the_history_scroll_bar` (`../climon2-monitor-tui/src/screen/selected.rs`) |
| CLP-04 (pure supplement, #2048): the paste between a right-click's press that copied and its release is dropped whole wherever the reads split it, also where its parts come after the release; one paste a click, none for a click that copied nothing; with no release reported, a press, motion with no button held, a key or the loss of the focus ends the wait | `clp_04_a_paste_before_the_release_is_dropped_however_it_is_split`, `clp_04_only_a_click_that_copied_drops_a_paste_and_only_one`, `clp_04_a_paste_begun_before_the_release_is_dropped_whole_after_it`, `clp_04_without_a_release_whatever_ends_the_click_ends_the_wait` (`../climon2-monitor-tui/src/click_paste.rs`) |
| CLP-04 (Monitor supplement, #2048): over a live view and read-only history a right-click's press that copies has the monitor await that paste and hold an Escape that ends a read, which may begin it, until the release; a press with no text selection does not; a report the text selection takes is acted on at once | `clp_04_a_right_click_that_copies_awaits_the_paste_a_host_makes_of_it`, `clp_04_a_report_the_text_selection_takes_is_acted_on_at_once` (`../climon2-monitor-tui/src/interface/selecting.rs`) |
| CLP-04 (pure supplement, #1506): words and logical lines by the click count on the given clock; output that only scrolls keeps the text selection on its lines, and a rewritten cell, a resize, a switch, any left press or a line that comes to wrap ends it; a copy never holds text that was not shown selected; the search for the lines is bounded | `clp_04_the_click_count_runs_on_the_given_clock`, `clp_04_output_that_only_scrolls_keeps_a_text_selection_on_its_lines`, `clp_04_a_rewritten_cell_a_resize_and_a_switch_end_a_text_selection`, `clp_04_a_copy_never_holds_text_that_was_not_shown_selected`, `clp_04_any_left_press_ends_a_text_selection_and_the_wheel_keeps_it`, `clp_04_a_drag_follows_its_press_through_scrolling_output` (`../climon2-monitor-tui/src/selection/selecting.rs`); `clp_04_a_search_for_a_text_selection_reads_a_bounded_number_of_lines`, `clp_04_a_line_that_comes_to_wrap_ends_a_text_selection` (`../climon2-monitor-tui/src/selection/tie.rs`); `clp_04_a_words_characters_are_letters_digits_and_the_joining_ones`, `clp_04_the_click_count_names_the_unit`, `clp_04_a_word_is_the_run_of_word_characters_round_a_cell`, `clp_04_a_logical_line_runs_between_two_hard_breaks` (`../climon2-monitor-tui/src/selection/units.rs`) |
| CLP-04, TRM-05 (pure and Monitor supplement, #1506, #2029): a drag held past an edge scrolls a row each 50 ms; where no session frame shows, the first and last rows are edges once the drag has left its own row | `clp_04_a_drag_held_past_an_edge_scrolls_a_row_each_50_ms`, `clp_04_a_row_that_is_an_edge_scrolls_once_the_drag_has_left_its_own` (`../climon2-monitor-tui/src/selection/selecting.rs`); `clp_04_a_report_is_past_an_edge_only_outside_the_areas_rows`, `clp_04_a_bare_areas_first_and_last_rows_are_its_edges` (`../climon2-monitor-tui/src/mouse.rs`); `clp_04_the_sessions_area_is_bare_wherever_no_session_frame_shows` (`../climon2-monitor-tui/src/screen/layout.rs`); `clp_04_a_drag_to_the_first_or_last_row_of_a_bare_area_scrolls` (`../climon2-monitor-tui/src/interface/selecting.rs`) |
| CLP-04, INP-05 (Monitor supplement, #1505, #1506): a report selects at its cell of what the session shows, read-only history included; with no session nothing is taken; a program that takes mouse reports keeps the press; a copy is one clipboard write and a notice | `clp_04_a_report_selects_at_its_cell_of_what_the_session_shows`, `clp_04_read_only_history_is_free_for_the_text_selection`, `clp_04_with_no_session_the_text_selection_takes_nothing`, `clp_04_a_copy_is_one_clipboard_write_and_a_notice`, `inp_05_a_press_reaches_only_a_program_that_takes_mouse_reports` (`../climon2-monitor-tui/src/interface/selecting.rs`) |
| CTL-05, COM-05 (pure supplement): Ready only after the apply; applied, Ready accepted and painted distinct, input needs all three; only Ready for the applied restoration counts | `ready_applied_and_painted_stay_distinct_and_input_needs_all_three`, `only_ready_accepted_for_the_applied_restoration_opens_input` (`src/terminal.rs`) |
| TRM-04, COM-05 (pure supplement): staged restorations replace the model whole once applied; superseded ones never become current; a cache is never shown | `a_restoration_replaces_the_model_whole_only_once_applied`, `a_cache_from_an_earlier_period_is_never_shown` (`src/terminal.rs`) |
| Carried from #76 (owner decision 2026-11-13): a Display at a geometry the model lacks marks it stale until the next restoration | `a_display_at_a_geometry_the_model_lacks_marks_it_stale_until_restored` (`src/terminal.rs`) |
| #94 rule (pure supplement): the view freezes at Command final, only if the period held then had applied a restoration; a finished session gets no Resize; painted is not sticky; the control label ignores visibility | `the_view_freezes_at_the_command_final`, `a_command_final_without_a_live_model_shows_no_view`, `a_finished_session_is_sent_no_resize`, `a_frame_that_stops_showing_the_restoration_closes_input`, `the_control_label_ignores_whether_the_canvas_shows` (`src/terminal.rs`) |
| CTL-05 (pure supplement): Resize once per grant and desire, never without control; superseded refusals are not errors and a refused Resize is resent; Acquiring and errors | `resize_follows_every_grant_and_each_new_desire_only_while_controlling`, `work_refused_under_a_superseded_restoration_is_not_an_error_and_resize_is_resent`, `acquiring_ends_at_the_grant_or_the_answer_and_errors_are_shown`, `each_control_has_its_label` (`src/terminal.rs`) |
| LIM-03 (pure supplement): a restoration over the model's limit is an error without Ready | `a_restoration_over_the_model_limit_is_an_error_without_ready` (`src/terminal.rs`) |
| LIM-03 (Monitor, Fault: rejected updates), LIM-01 (Monitor: the budget split), REC-01, REC-02 (#119): a session over its model's share is dropped Unavailable, its cache read-only, retried passively; others go on | `a_session_over_its_memory_limit_becomes_unavailable_read_only_and_is_retried` (e2e, Fault peers) |
| LIM-03 (pure supplement, #119): refused output or restoration drops the client once with the error shown, keeping the last safe cache; a dropped client is reported Unavailable and retried passively in a fresh generation once destroyed | `refused_output_drops_the_client_once_and_keeps_the_last_safe_cache`, `a_restoration_over_the_model_limit_is_an_error_without_ready` (`src/terminal.rs`), `a_client_dropped_at_its_memory_limit_is_retried_passively` (`src/supervisor.rs`) |
| LIM-03 (Monitor: history bounded by bytes, explicit truncation, the newest page; #119) | `history_past_its_byte_budget_is_discarded_oldest_first_with_its_notice` (e2e) |
| LIM-06 (Monitor: render cadence, input, large sessions drawer and exit respond; #119) | `rendering_keeps_to_its_frame_rate_while_input_the_large_drawer_and_exit_respond` (e2e) |
| LIM-06 (Monitor: notification work), NOT-02 (#119): a storm of 200 episodes from eight sessions stays within the toast bound while the large sessions drawer and exit respond | `a_notification_storm_stays_within_the_toast_bound_while_input_responds` (e2e, Fault peers) |
| LIM-06 (Monitor: a host that stops reading, #285): the backed-up host receives only the newest frame once it drains; keys, records and exit within its deadline go on while it reads nothing | `a_backed_up_host_receives_only_the_newest_frame_once_it_drains`, `a_host_that_stops_reading_stalls_only_its_own_output` (e2e) |
| INP-02 (pure supplement, #2316): a read that ends with an Escape goes on, a byte at a time, while more input waits; with nothing behind it, or a failed host, the Escape is given at once | `inp_02_a_read_ends_with_an_escape_only_when_nothing_waits_behind_it` (`climon2-monitor-tui`) |
| INP-02 (pure supplement, #2367): an Escape that ends a read of at least what a macOS terminal holds, 1,022 bytes, is given after one wait that brings nothing, and with what comes during it: a sequence's rest, a separate key or another Escape; behind a shorter read nothing is waited for | `inp_02_an_escape_that_empties_a_full_terminal_waits_once_for_its_rest` (`climon2-monitor-tui`) |
| LIM-06 (pure supplement, #285): queued host output is written in order as the host takes it, refusals wait and other failures are returned; only the newest frame waits for the host, one it was handed last cancels a waiting one, and a frame showing a toast's full title is told once it has been handed over and taken (#115) | `queued_bytes_are_written_in_order_as_the_host_takes_them`, `a_failed_host_write_is_returned` (`../climon2-monitor-tui/src/host.rs`), `only_the_newest_frame_waits_for_the_host`, `a_frame_showing_a_title_is_told_once_it_is_written` (`../climon2-monitor-tui/src/screen/mod.rs`) |
| LIM-02 (pure supplement over the fake library, #119): reports charged by capacity per client; a client is drained while its unapplied reports are under `queues.event_bytes` (at the allowance and one past) and failed after `deadlines.delivery_stall_ms` of congestion | `each_report_is_charged_by_the_capacity_it_holds` (`src/supervisor/backlog.rs`), `deliveries_are_held_per_session_until_processed` (`../climon2-embed/src/backlog.rs`), `congestion_stalls_at_the_deadline_and_not_before`, `a_drain_ends_congestion_and_each_client_is_timed_apart` (`../climon2-embed/src/stall.rs`), `a_client_whose_reports_stay_unprocessed_is_failed_after_its_delivery_stall`, `reports_the_ui_processes_leave_room_to_drain_the_client` (`src/supervisor.rs`) |
| LIM-06 (pure supplement, #119): frames at most once per interval at 1, 30 and 120 fps; fair turns within both quanta at their boundaries | `frames_are_due_at_most_once_per_frame_interval`, `an_earlier_instant_is_never_due` (`../climon2-monitor-tui/src/frames.rs`), `clients_take_fair_turns_within_both_quanta`, `a_lone_client_is_bounded_by_the_background_quantum` (`src/cadence.rs`) |
| LIM-03 (pure supplement over real terminal models, #119): the pressure order; the per-session, history-total and total budgets at the limit and one past, caches yielding in order down to their newest page and connected ones never; a history shortened a chunk at a time down to its newest page; a connection's end ends its errors | `unselected_retained_caches_yield_first_least_recently_inspected_first`, `a_budget_is_exceeded_only_past_it`, `caches_yield_in_order_until_the_budgets_hold` (`src/pressure.rs`), `history_is_shortened_a_chunk_at_a_time_down_to_its_newest_page`, `the_end_of_the_connection_ends_its_errors` (`src/terminal.rs`) |
| LIM-05 (Monitor, Fault: generation exhaustion; hooked only), REC-02 (#119): the protected cache survives and no attempt follows the last generation | `a_session_whose_generations_are_exhausted_keeps_its_cache_and_stops` (e2e, Fault peers) |
| LIM-05 (pure supplement over the fake library, #119): generations u64::MAX - 1 and u64::MAX, then rejected for good; request IDs u64::MAX - 1 and u64::MAX, then refused without submitting | `a_session_whose_generations_are_exhausted_is_never_attempted_again`, `requests_after_the_last_request_id_are_refused` (`src/supervisor.rs`) |
| TRM-01 (pure supplement): exact SGR for the 16 ANSI, palette, direct and default colours, underline colour (colon form, underlined cells only) and renditions; wide and combining text; each cell covers its given width; the cursor | `colours_and_renditions_are_painted_with_their_own_sgr`, `wide_and_combining_text_and_the_cursor_are_painted_in_place`, `each_cell_covers_the_width_it_was_given`, `each_row_starts_with_its_own_cursor_position` (`../climon2-monitor-tui/src/paint.rs`) |
| TRM-01 (pure supplement; #108's note on #112): each underline style with its own SGR 4 subparameter, single as plain 4, none on a cell not underlined; each style reaches its cell from the model | `each_underline_style_is_painted_with_its_own_sgr` (`../climon2-monitor-tui/src/paint.rs`), `each_underline_style_reaches_its_cell` (`../climon2-monitor-tui/src/screen/canvas.rs`) |
| TRM-01 (pure supplement, synchronized updates): while the session's update is open the canvas painted before it stays, cursor and underline styles included, never for another session or host size; the whole update shows once it ends | `an_open_synchronized_update_keeps_the_last_coherent_canvas` (`../climon2-monitor-tui/src/screen/frame.rs`) |
| TRM-05, TRM-01 (pure supplement, #112): a scrolled canvas shows history rows above the screen's top rows; the cursor moves down and hides once scrolled out of view (the canvas's last row and one past it); the alternate screen shows its own rows; an evicted view shows the truncation notice, clipped to the session, above the oldest kept row; `History` in the control slot while scrolled back | `a_scrolled_canvas_shows_history_and_hides_the_cursor_out_of_view`, `an_evicted_view_shows_the_notice_above_the_oldest_kept_row` (`../climon2-monitor-tui/src/screen/canvas.rs`), `while_scrolled_back_the_control_slot_says_history` (`../climon2-monitor-tui/src/screen/top.rs`) |
| TRM-05 (pure supplement, #112): a vertical notch scrolls history a row without mouse reporting, whatever its modifiers; on the alternate screen a cursor key with alternate scroll, nothing without; horizontal notches, presses, releases, motion and any report under mouse reporting are the application's; input returns the view live | `the_wheel_scrolls_history_or_sends_cursor_keys_only_without_mouse_reporting` (`../climon2-monitor-tui/src/mouse.rs`), `the_view_scrolls_into_history_and_input_returns_it_live` (`src/terminal.rs`) |
| DRW-01 and TRM-03 (pure supplement, #1211): the open small sessions drawer and the session's area fill the host's columns between them; on a narrow host the collapsed drawer's five columns do (#1480); shut, hidden or with no room for that either the drawer lies nowhere; on a host too small for a session even the large drawer lies nowhere | `drw_01_the_small_drawer_and_the_session_share_the_hosts_columns` (`../climon2-monitor-tui/src/screen/mod.rs`) |
| CHR-01, CHR-02, CHR-03, CHR-08 and SEL-06 (pure supplement, #1475): the band holds the small drawer's ` c2 … ⌕ ≪ ` heading over the drawer's width, then the header one cell in from each end, its label carrying no machine; a narrow heading shows ` c2` alone; the status bar is the same row on the tint or reversed, heading included; half blocks frame the session in its colour, bright black without one, with one cell of padding; the small drawer starts under its bright black `─` rule; the canvas and its cursor stay inside the frame | `chr_02_the_band_holds_the_drawers_heading_and_the_header`, `chr_08_the_status_bar_is_the_band_on_the_tint_or_reversed`, `a_narrow_heading_shows_c2_alone`, `chr_03_half_blocks_frame_the_session_with_one_cell_of_padding`, `the_canvas_starts_inside_the_session_frame_below_the_band`, `chr_02_the_session_frame_takes_the_sessions_colour`, `trm_01_the_canvas_and_its_cursor_stay_inside_the_frame` (`../climon2-monitor-tui/src/screen/band.rs`), `chr_02_the_small_drawer_starts_under_a_rule` (`../climon2-monitor-tui/src/drawer.rs`) |
| TRM-04 (pure supplement, #1211): a host too small for a session says so from the left of its top row, cut where the host ends, and that row alone is reversed | `trm_04_a_host_too_small_says_so_on_its_top_row_alone` (`../climon2-monitor-tui/src/screen/top.rs`) |
| TRM-03, TRM-04 and CHR-03 (pure supplement, #855, #1475): the desired area is the host less the band's row and the session frame's 4 rows and 4 columns, the status bar's 1 row (chrome off or under 8 rows) or nothing while hidden; 4 rows and 5 columns enough, one fewer of either too small | `the_sessions_area_is_the_host_less_the_band_and_frame_or_bar_unless_too_small` (`../climon2-monitor-tui/src/screen/mod.rs`) |
| CHR-01, CHR-02, CHR-03, CHR-06, CHR-08, CHR-13 and LNK-09 (pure supplement, #855): the row's label, status 18, control 15, key mode 8, error and links slots, and hint, three apart; the bar on the tint or reversed; items dropped from the end, the first cut with `…`; the control slot blank with no content, `Read-only` over retained history and `History` over a live session scrolled back (#1483); the canvas, cursor and mouse below the drawer or bar; where a click finds the label, links slot and hint; the tint's blend | `with_no_session_the_bar_shows_only_the_label_and_the_key_mode` (`../climon2-monitor-tui/src/screen/status.rs`), `too_narrow_a_row_drops_its_last_items_then_cuts_the_first` (`../climon2-monitor-tui/src/screen/status/row.rs`), `the_status_bar_shows_the_same_slots_on_one_row`, `the_status_bar_is_tinted_or_reversed`, `the_label_links_and_hint_are_where_they_were_drawn` (`../climon2-monitor-tui/src/screen/status.rs`), `chr_01_the_control_slot_says_who_controls_or_which_history_shows` (`../climon2-monitor-tui/src/screen/top.rs`), `the_palette_hint_follows_the_key_mode` (`../climon2-monitor-tui/src/screen/frame.rs`), `the_applications_cells_start_below_the_status_drawer` (`../climon2-monitor-tui/src/mouse.rs`), `the_tint_blends_the_background_toward_the_foreground` (`../climon2-monitor-tui/src/palette.rs`), `chr_08_the_tint_follows_the_setting_and_the_hosts_colours` (`../climon2-monitor-tui/src/theme.rs`) |
| CHR-03 and CHR-04 (Monitor supplement, #855): Toggle chrome and Hide all drawers switch and save at once; Toggle chrome while hidden saves and stays hidden; a second hide brings the drawers back, and the sessions list, opened by its key or from the palette, leaves them hidden, open and closed (#1455); hiding is unavailable under a modal, and gives the session the keys a drawer had (#2259) | `chr_04_toggle_chrome_and_hide_all_drawers_are_saved` (`../climon2-monitor-tui/src/interface/commands.rs`), `chr_04_hiding_the_drawer_with_the_keys_gives_them_to_the_session`, `chr_04_hiding_the_drawers_acknowledges_only_as_it_returns_the_keys` (`../climon2-e2e/tests/drawer_highlight.rs`), `drw_01_the_sessions_list_leaves_hidden_drawers_hidden` (`../climon2-monitor-tui/src/interface/drawer.rs`) |
| DRW-01, DRW-03, DRW-05 (Monitor, #857): `Ctrl+S` opens the small sessions drawer, the session resized once to the host less the drawer's 30 columns and given a focus-out, nothing typed or pasted reaching it; Escape gives the focus back with a focus-in; `Ctrl+S` focuses the open drawer, then collapses it with a focus-in, resizing once, and then widens it; the open drawer is saved and a restart starts with it open, the session narrowed from the start and focused | `drw_01_ctrl_s_opens_focuses_and_collapses_the_drawer_and_a_restart_keeps_it` (e2e, `tests/sessions_drawer.rs`) |
| DRW-05 (Fault, #2069): a real session comes to need attention under the large sessions drawer and a host resize there starts a restoration whose completion a stand-in between the daemon and the monitor holds back; the drawer closed, the session stays `Restoring` and `Needs attention` and no Acknowledge is sent, and once the restoration completes it is acknowledged, after its Ready | `drw_05_closing_the_large_drawer_acknowledges_only_once_a_delayed_restoration_is_ready` (e2e, `tests/monitor/under_fault.rs`) |
| DRW-03, DRW-04, DRW-09 (Monitor, #857): `+` and `-` change the width a cell, the session resized once each; a drag of the border resizes it once, at the release; the width is saved and kept; a click on the session while the drawer has the focus takes the focus back and never reaches the program | `drw_09_the_width_changes_with_plus_minus_and_a_drag_and_is_kept` (e2e, `tests/sessions_drawer.rs`) |
| DRW-02 (Monitor, the small drawer, #1476): beside a session every row is three lines and a rule; the name bold in its colour with the status at the right, a named session's title on the third line, an unnamed one's title bold on the first; the selected row framed in half blocks in its colour, or bright black, with `▶ ◀` inside and its title bold, up to the session frame with chrome on and the drawer's edge with chrome off | `drw_02_the_selected_small_row_is_framed_with_chrome_on_and_off` (e2e, `tests/sessions_drawer.rs`) |
| DRW-02 and SEL-04 (pure supplement, #1476): rows of one height, the machine cut first and then the title, cell-safe; a narrow row keeping its status; the selected row's frame over the rules it shares, cut off with its row; the highlight inside the margins, never on a rule or the frame; where rows go, are clicked and scroll; black drawn as bright black in the name and black in the frame | `drw_02_small_rows_are_three_lines_and_a_rule`, `drw_02_a_narrow_row_keeps_its_status`, `drw_02_the_selected_row_is_framed_like_a_tab`, `drw_02_a_selected_row_cut_off_keeps_the_frame_that_shows`, `drw_02_the_highlight_fills_a_row_inside_its_margins`, `chr_10_a_black_sessions_name_is_bright_black_and_its_frame_black` (`../climon2-monitor-tui/src/drawer.rs`), `drw_02_every_row_takes_three_lines_and_a_rule`, `drw_04_a_rows_lines_are_its_own_and_a_rule_is_none`, `drw_02_the_list_shows_whole_rows_and_at_least_one`, `drw_02_two_texts_share_a_line` (`../climon2-monitor-tui/src/drawer/rows.rs`) |
| DRW-02, DRW-05 and CHR-08 (Monitor, the highlight and the focus cue, #1477): with chrome on and off, on a host that answers its colours and one that does not: only while the small drawer has the keys, not under the palette nor after Escape, its highlighted row is brightened inside its margins, every character keeping its colour and `Running`'s fill and `Needs attention` brightening with it, or is reversed but for its label; and the cue is reversed in the session frame's bottom edge in the session's colour, or on the session's last line; highlighting acknowledges nothing, and attention asked for meanwhile waits until the keys return | `drw_02_the_highlight_brightens_and_the_cue_shows_in_the_frame`, `chr_08_the_highlight_brightens_on_the_tint_and_the_cue_is_on_the_last_line`, `drw_02_the_highlight_is_reversed_on_a_host_without_colour_replies`, `chr_08_the_highlight_is_reversed_without_a_tint_and_the_cue_is_on_the_last_line`, `drw_05_attention_waits_until_the_keys_return_to_the_session` (e2e, `tests/drawer_highlight.rs`) |
| SET-01, KEY-07 and DRW-02 (Monitor, `brighten`, #1477): a settings file without the key brightens the palette's and the sessions list's highlight where the host allows, one that sets `inverted` too; `brighten = false` reverses each by its own setting | `set_01_brighten_draws_each_highlight_and_inverted_where_it_is_off` (e2e, `tests/drawer_highlight.rs`) |
| SET-01, CHR-02, DRW-02, KEY-07 and CHR-11 (Monitor, #2054): `bar.control`, `drawer.separator`, `drawer.title`, `palette.match`, `palette.keys` and `palette.unavailable`, set in `config.toml`, style the elements they name | `set_01_the_theme_settings_style_the_elements_they_name` (e2e, `tests/drawer_highlight.rs`) |
| SET-01, CHR-02 and CHR-08 (Monitor, #2054): the status bar's key mode is cyan and a lost session's error red, or as `bar.mode` and `bar.error` say, on a bar in reverse video | `set_01_the_key_mode_is_cyan_and_an_error_red_unless_set` (e2e, `tests/colours.rs`) |
| CHR-02, CHR-08, CHR-10, CLP-05 and KEY-15 (pure supplement, #2054): the key mode, the pending-prefix cue and the session's error in their colours, by default and set, on a tinted and a reversed bar, with the items listed and in monochrome; a notice in the error slot is not drawn as an error, live or in Snapshot mode | `chr_02_the_key_mode_and_an_error_have_their_colours` (`../climon2-monitor-tui/src/screen/status.rs`), `chr_02_the_sessions_error_is_red_and_a_notice_is_not` (`../climon2-monitor-tui/src/screen/frozen.rs`), `chr_02_only_the_sessions_own_error_is_one` (`../climon2-monitor-tui/src/screen/top.rs`) |
| SET-01, CHR-02, CHR-08 to CHR-11, DRW-02, DRW-13, KEY-07 and KEY-08 (pure supplement, #2054): those six elements look as before with nothing set, and take their colour, styles, fill and `brighten` where the host allows; monochrome and the contrast check; an inverted one on a reversed row; the matched letters in the palette and on the key bindings screen; the frame and the cue over a styled rule; the sessions list's title with chrome on and off; the control slot on the band, a tinted bar and a reversed one | `set_01_the_elements_keep_their_look_with_nothing_set`, `set_01_each_element_takes_its_setting`, `set_01_an_inverted_style_stands_apart_from_its_row` (`../climon2-monitor-tui/src/theme/elements.rs`), `key_07_the_settings_style_the_letters_the_keys_and_what_cannot_run`, `key_08_the_matched_letters_take_their_setting`, `drw_02_the_separator_setting_styles_every_rule_and_not_the_frame`, `drw_13_the_cue_keeps_its_style_on_a_styled_rule`, `chr_11_the_title_setting_styles_the_sessions_lists_title`, `chr_02_the_control_setting_styles_the_control_slot` |
| DRW-04, DRW-02 and CHR-11 (Monitor, #1477, #1485, #1488): the wheel over the sessions list moves its brightened highlight; the Delete confirmation darkens the row with the rest of the list, and Escape brings it back | `drw_04_the_wheel_moves_a_brightened_highlight_that_a_confirmation_darkens` (e2e, `tests/drawer_highlight.rs`) |
| STA-10, DRW-02 and SET-01 (pure supplement, #1474, #1476, #1477): the machine on a brightened row is plain text in the small drawer and its chip stays reversed in the sessions list; no setting of `tui.theme.drawer.selected` reverses or fills the selected title | `sta_10_the_machine_on_a_brightened_row_is_plain_text`, `sta_10_the_chip_stays_reversed_on_a_brightened_row`, `sta_10_no_setting_draws_the_selected_title_as_a_run_apart` (`climon2-monitor-tui`, unit) |
| DRW-02, DRW-05, CHR-08, KEY-07, LNK-02 and SET-01 (pure supplement, #1477): the 22% mix; a row, its labels' fills and nothing else brightened, each character keeping its colour, on a tint too; reversed without 24-bit colour, without either default colour or in monochrome; `brighten` over `fill` and `inverted` on any style; the small drawer's, sessions list's, palette's and links dialog's highlighted row; the cue's place, colour and cut, over wide and styled text; neither shown without the keys | `the_brightened_fill_moves_22_percent_toward_the_foreground` (`../climon2-monitor-tui/src/palette.rs`), `drw_02_the_highlight_brightens_the_row_and_its_labels`, `drw_02_the_highlight_is_reversed_where_it_cannot_brighten` (`../climon2-monitor-tui/src/highlight.rs`), `set_01_the_highlights_brighten_where_the_host_allows_and_else_invert`, `set_01_a_label_set_to_brighten_is_not_inverted_while_it_is_drawn` (`../climon2-monitor-tui/src/theme.rs`), `drw_02_the_highlighted_row_brightens_inside_its_margins`, `drw_02_no_highlight_shows_without_the_keys` (`../climon2-monitor-tui/src/drawer/draw.rs`), `drw_02_the_highlighted_row_brightens_across_the_list` (`../climon2-monitor-tui/src/drawer/large/draw.rs`), `key_07_the_highlighted_entry_brightens` (`../climon2-monitor-tui/src/command_palette.rs`), `lnk_02_the_highlighted_relay_brightens_across_the_dialog` (`../climon2-monitor-tui/src/links/mod.rs`), `chr_08_the_cue_says_where_the_keys_go`, `drw_05_the_cue_and_the_highlight_show_only_while_the_drawer_has_the_keys` (`../climon2-monitor-tui/src/screen/cue.rs`) |
| TRM-05 and DRW-02 (Monitor, scroll bars, #1497): a session of 100 lines scrolled 38 rows into its history, then to its oldest row, reads `History` and shows its scroll bar's thumb at its place, its ends at eighths of a cell, in the padding inside the session frame's right side or with chrome off over the session's last column, and a key returns it live with no bar; the sessions list of 8 sessions on a 12-row host shows its bar in the last column inside the dialog, the thumb following the highlight down the list, and only the track once a search leaves one session; the track is the background moved 30% toward the foreground on a host that answers its colours and takes 24-bit colour, bright black on one that does not answer or takes none | `trm_05_the_history_bar_is_in_the_frames_padding_on_a_mixed_track`, `trm_05_the_history_bar_has_a_bright_black_track_without_colour_replies`, `trm_05_the_history_bar_covers_the_last_column_with_chrome_off`, `drw_02_the_sessions_lists_bar_follows_the_highlight_on_a_mixed_track`, `drw_02_the_sessions_lists_bar_has_a_bright_black_track_with_chrome_off` (e2e, `tests/scroll_bars.rs`) |
| TRM-05, DRW-02, ANN-02, KEY-07, KEY-08 and LNK-02 (pure supplement, scroll bars, #1497): the thumb as long as the share of the lines in view and as far down as the share of the hidden lines above, each end at an eighth of a cell, the top a block on the track and the bottom the track's block with the colours swapped; at least a cell long and never off the track with 100,000 lines, the most lines there can be, and a track of one cell or none; only the track with nothing to scroll; one cell wide over whatever its cells held, a wide character that would cover one gone; the 30% track, bright black without both default colours or 24-bit colour, no colour in monochrome; each bar at fractional positions and beside its rows alone: the note's in the editor's last column, the sessions list's, the palette's, the key bindings screen's and the links table's in the padding inside the dialog's right side, the history's in the session frame's padding or over the last column, of read-only history too, counting the truncation notice, and none live or on the alternate screen; the screen reader of the sessions list leaves the bar out of a row | `the_thumb_ends_at_eighths_of_a_cell`, `the_thumb_is_at_least_a_cell_and_stays_on_the_track`, `with_nothing_to_scroll_only_the_track_shows`, `the_bar_replaces_what_its_cells_held` (`../climon2-monitor-tui/src/scroll_bar.rs`), `a_scroll_bars_track_is_the_background_30_percent_into_the_foreground` (`../climon2-monitor-tui/src/theme.rs`), `ann_02_a_long_note_wraps_and_scrolls_in_its_four_rows`, `ann_02_other_hosts_show_a_row_a_field` (`../climon2-monitor-tui/src/annotations/draw.rs`), `drw_02_the_lists_scroll_bar_shows_which_rows_are_in_view` (`../climon2-monitor-tui/src/drawer/large/draw.rs`), `key_07_twelve_entries_show_and_the_list_scrolls_to_the_highlight`, `key_07_a_list_that_fits_shows_only_the_scroll_bars_track` (`../climon2-monitor-tui/src/command_palette.rs`), `key_08_the_lists_scroll_bar_shows_which_rows_are_in_view` (`../climon2-monitor-tui/src/bindings/draw.rs`), `lnk_02_the_table_scrolls_to_keep_the_highlight_in_view` (`../climon2-monitor-tui/src/links/table.rs`), `lnk_02_the_tables_scroll_bar_is_beside_the_relays_rows_alone` (`../climon2-monitor-tui/src/links/draw.rs`), `trm_05_a_scrolled_views_bar_counts_its_history_and_its_screen`, `trm_05_the_history_bar_is_in_the_session_frames_padding`, `trm_05_with_no_session_frame_the_history_bar_covers_the_last_column` (`../climon2-monitor-tui/src/screen/history.rs`), `the_large_drawer_is_read_once_it_is_centred` (`../climon2-test-term/src/drawer.rs`) |
| CHR-06, DRW-01 and SET-06 (Monitor, #1478): from a preferences file without the collapse, `≪` collapses the open small drawer to five columns and `≫` restores its width, each saved and resizing the session once; the large drawer over the collapsed one resizes nothing and closes back to it; `Ctrl+S` widens it with the keys in it, then collapses it with the keys back in the session; a restart starts so | `drw_01_the_marks_collapse_and_restore_the_drawer_and_a_restart_keeps_it` (e2e, `tests/collapsed_drawer.rs`) |
| DRW-03, DRW-04 and KEY-05 (Monitor, the collapsed drawer, #1478, #1498): `+`, `-` and typed characters do nothing; Down moves the highlight, Enter switches; the prefix twice, and the prefix then a command's key, reach the selected session, not the highlighted one; a click on either end of a block's line switches, one between two blocks does nothing; a click on the session takes the keys back; a wheel notch scrolls one session | `drw_03_keys_and_clicks_act_in_the_collapsed_drawer_as_in_the_small_one`, `drw_04_the_wheel_scrolls_the_collapsed_drawer_one_session` (e2e, `tests/collapsed_drawer.rs`) |
| STA-09, DRW-12 and CHR-10 (Monitor, the collapsed drawer, #1478): each block has its session's colour, or bright black, and its status letter in black or white by contrast with the colour the host reported; with `NO_COLOR` only `Needs attention` stands out | `sta_09_each_block_is_its_sessions_colour_with_a_letter_that_contrasts`, `sta_09_without_colour_only_needs_attention_stands_out` (e2e, `tests/collapsed_drawer.rs`) |
| DRW-12 and STA-09 (Library and pure supplement, #1478): each state's letter is its status's, `Pair again` having none; a block's line, blank line, marks, edge, tint, highlight, contrast and monochrome drawing | `drw_12_each_state_has_its_statuss_letter` (`src/state.rs`), `drw_12_each_session_is_a_block_with_its_status_letter`, `drw_12_the_focused_block_takes_the_highlights_fill`, `sta_09_in_monochrome_only_needs_attention_stands_out` (`../climon2-monitor-tui/src/drawer/blocks.rs`), `drw_12_every_block_takes_a_line_and_a_blank_one` (`../climon2-monitor-tui/src/drawer/rows.rs`), `drw_12_a_blocks_letter_is_black_or_white_by_contrast` (`../climon2-monitor-tui/src/theme.rs`) |
| CHR-02, CHR-06, DRW-01, DRW-03, DRW-04, DRW-11 and SET-06 (pure and Monitor supplement, #1478): the heading `≫` alone and its one cell; the collapse kept while hidden and under the large drawer, saved, with one resize after the read; keys, clicks and the wheel over blocks; collapsing jumps, and the collapsed drawer slides out whole | `chr_06_the_collapsed_drawers_heading_is_its_mark_alone` (`../climon2-monitor-tui/src/screen/band.rs`), `chr_06_the_headings_marks_collapse_and_restore_the_drawer` (`../climon2-monitor-tui/src/interface/drawer.rs`), `drw_01_the_collapse_is_kept_while_hidden_and_under_the_large_drawer`, `drw_03_the_keys_act_on_blocks_and_plus_and_minus_do_nothing`, `drw_04_a_click_on_a_block_switches_and_the_wheel_scrolls_one` (`../climon2-monitor-tui/src/drawer/blocks.rs`), `drw_01_the_collapsed_drawer_takes_five_cells` (`../climon2-monitor-tui/src/drawer/beside.rs`), `drw_01_the_collapsed_drawer_slides_out_whole` (`../climon2-monitor-tui/src/screen/slide.rs`) |
| DRW-12, DRW-01 and CHR-04 (Monitor, Toggle collapsed sessions drawer, #1479): from the palette and by a bound key, from hidden, small, collapsed, the sessions list over each of them, and every drawer hidden; at most one resize a change, and none from the list over the collapsed drawer or while hidden; the keys stay in the session or the drawer and go from the list into the drawer; the choice made while hidden shows after a restart | `drw_12_the_command_toggles_the_drawer_from_every_state` (e2e, `tests/collapsed_drawer.rs`) |
| DRW-12, KEY-04 and KEY-11 (supplement, #1479): the command's ID, name, group and lack of a default key; available everywhere but under a modal element, of which only the sessions list lets it act | `key_08_the_commands_fall_into_six_groups` (`tests/bindings.rs`), `key_11_a_command_has_one_default_key`, `key_13_the_keyboard_documentation_lists_every_command` (`tests/keys.rs`), `key_04_only_exit_the_jump_and_an_elements_own_commands_act_under_it`, `key_05_a_session_command_acts_on_the_highlighted_row_or_the_selected_session` (`src/command.rs`) |
| CHR-04, CHR-06, DRW-05, DRW-09, DRW-11 and DRW-12 (pure and Monitor supplement, #1479): each state's result, what is saved and where the keys and the highlight go; a drawer closed while every drawer is hidden stays closed; a narrow host's own form is not the user's choice; with animations on the session is resized once the drawer stops; `≪` and `≫` run the command | `drw_12_the_toggle_ends_collapsed_from_every_state_but_collapsed` (`../climon2-monitor-tui/src/drawer/blocks.rs`), `drw_12_the_command_toggles_the_drawer_from_every_state`, `drw_12_hidden_drawers_come_back_with_a_closed_one_closed`, `drw_09_on_a_narrow_host_the_command_flips_only_the_users_choice`, `drw_12_with_animations_the_session_is_resized_once_the_drawer_stops` (`../climon2-monitor-tui/src/interface/drawer.rs`), `each_spot_opens_its_own_element` (`../climon2-monitor-tui/src/screen/status.rs`) |
| DRW-01, DRW-09 and TRM-03 (Monitor, narrow hosts, #1480): the default small drawer takes 30 columns and shows at 90; at 89 it shows collapsed under `c2`, with `+` and `-` doing nothing, under 15 columns not at all, and on a wider host small again; the session resized once per change, nothing saved, and a narrow host starts so; the highlighted row stays in sight | `drw_09_a_narrow_host_shows_the_drawer_collapsed_and_a_wider_one_restores_it`, `drw_09_the_highlight_stays_in_sight_as_the_drawer_changes_form` (e2e, `tests/collapsed_drawer_hosts.rs`) |
| DRW-09 (Monitor, `small.min_width`, #1480): it floors a percentage, and neither a width in cells nor one set with `-` | `drw_09_min_width_floors_only_a_percentage` (e2e, `tests/collapsed_drawer_hosts.rs`) |
| DRW-09 (Monitor, the user's widest width, #1481): with chrome on and off, `+` and a drag stop where the session beside the drawer has 60 columns, `+` then saving and resizing nothing; a host a column narrower shows the drawer collapsed, the saved width as it was | `drw_09_plus_and_a_drag_stop_where_the_session_keeps_60_columns` (e2e, `tests/collapsed_drawer_hosts.rs`), `drw_09_plus_and_a_drag_leave_the_session_60_columns` (`../climon2-monitor-tui/src/interface/drawer.rs`), `drw_09_a_width_the_user_sets_never_collapses_the_drawer` (`../climon2-monitor-tui/src/drawer/beside.rs`) |
| CHR-02, DRW-01, DRW-09 and TRM-03 (pure and Monitor supplement, #1480): the floor raises only a percentage; each width has one host width where the form changes; the heading is `c2` alone; `+`, `-` and the host's width change no saved choice; a host that narrows during a drag gives the drag up | `drw_09_the_floor_raises_only_a_percentage`, `drw_09_a_narrow_host_collapses_the_small_drawer_at_one_width` (`../climon2-monitor-tui/src/drawer/beside.rs`), `drw_09_a_host_too_narrow_gives_a_drag_up` (`../climon2-monitor-tui/src/drawer/mouse.rs`), `drw_09_a_narrow_hosts_heading_is_the_name_alone` (`../climon2-monitor-tui/src/screen/band.rs`), `drw_09_a_narrow_host_shows_the_drawer_collapsed_and_saves_nothing` (`../climon2-monitor-tui/src/interface/drawer.rs`) |
| DRW-13, DRW-09 and TRM-03 (Monitor, short hosts and the out-of-sight cue, #1481): with 14 rows each small row takes three lines and with 13 one, the selected one framed without `▶ ◀`, nothing saved; `▼ 2 more` and `▲ 2 more` as the highlight moves, and the selected row back in sight once the keys leave the drawer; bright black, or red and bold once a session out of sight needs attention; the arrow alone in the collapsed drawer; the highlight in sight as the form changes | `drw_13_a_short_host_shows_one_line_rows_and_what_is_out_of_sight`, `drw_09_the_highlight_stays_in_sight_as_the_drawer_changes_form` (e2e, `tests/collapsed_drawer_hosts.rs`) |
| DRW-13 (pure and Monitor supplement, the cue, #1481): its place, its count or the arrow alone, its colours, in monochrome too; what is in sight in each form and list height, down to one line; no session's text like a cue; a click on the row it shares; the list going back to the highlighted or selected row only once that changes | `drw_13_one_line_rows_say_how_many_are_out_of_sight`, `drw_13_three_line_rows_give_the_cue_a_line_of_its_own`, `drw_13_the_arrow_is_alone_where_the_count_does_not_fit`, `drw_13_a_drawer_of_one_line_shows_one_cue_on_its_rule`, `drw_13_the_cue_is_red_and_bold_while_a_session_it_stands_for_needs_attention`, `drw_13_no_session_text_looks_like_the_cue` (`../climon2-monitor-tui/src/drawer/out_of_sight.rs`), `drw_13_rows_are_in_sight_down_to_the_cue` (`../climon2-monitor-tui/src/drawer/rows.rs`), `drw_13_a_click_on_the_cue_is_one_on_the_row_it_shares` (`../climon2-monitor-tui/src/drawer/mouse.rs`), `drw_13_the_list_keeps_the_highlighted_or_else_the_selected_row_in_sight`, `drw_13_the_list_goes_back_to_its_row_once_that_changes` (`../climon2-monitor-tui/src/drawer.rs`), `drw_13_the_drawer_scrolls_to_its_highlight_before_a_frame` (`../climon2-monitor-tui/src/interface/drawer.rs`) |
| DRW-09 (pure supplement, one-line rows, #1481): under 14 rows and only in the small form; a line and a rule each | `drw_09_a_short_host_gives_the_small_drawer_one_line_a_row` (`../climon2-monitor-tui/src/drawer/beside.rs`), `drw_09_a_one_line_row_takes_a_line_and_a_rule` (`../climon2-monitor-tui/src/drawer/rows.rs`) |
| DRW-10 (Monitor, #1476): Ctrl+F with the focus in the small drawer returns the focus, then jumps, and a typed key reaches the session jumped to | `drw_10_a_jump_from_the_small_drawer_returns_the_focus` (e2e, `tests/sessions_drawer.rs`) |
| INP-01 (Monitor, #929): a key or paste in the same read as a command that resizes the session (closing the focused drawer, Hide all drawers and back, Toggle chrome) reaches the session | `a_key_or_paste_read_with_a_command_that_resizes_the_session_reaches_it` (e2e, `tests/sessions_drawer.rs`) |
| DRW-10 (Fault, #1476): with relays' links down, each small row's label says so beside its machine, with no links strip | `sel_05_to_sel_07_each_down_relay_says_why_in_its_rows_strip_and_chrome` (e2e, `tests/link_state.rs`) |
| SEL-04 (Monitor, small rows, #1476): local sessions and two relays' in one order, a remote one's machine alone in bright black at the right of its third line, a local one's blank | `adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine` (e2e, `tests/remote.rs`) |
| DRW-02 (Monitor, the sessions list, #1490): on hosts of 120, 50 and 43 columns, a named session's name bold in its colour and an unnamed one's blank, the title and the status in columns two cells and one apart, then name and title in one column; `▶` in its frame's colour marks the selected session, whose title alone is bold | `drw_02_the_sessions_list_shows_columns_and_joins_them_on_a_narrow_host` (e2e, `tests/annotations_editor.rs`) |
| SEL-04 (Monitor, the sessions list, #1490): each row's title, machine and status in that order, a local session's machine blank; a relay's name finds its sessions | `adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine` (e2e, `tests/remote.rs`) |
| DRW-02, STA-09, STA-10, SEL-04 and LIM-13 (pure supplement, the sessions list, #1490): each column as wide as what it holds up to its cap, by display cells, the title the rest; the gaps at 80 cells inside and under; the machine column gone, then name and title joined, once the title would get under 10 cells; every text cut inside its column; the name bold in its colour, the selected title bold after `▶`; each label left-aligned in its state's style alone; the chip the one run apart from its row; a short title whole at 80 columns | `drw_02_each_column_is_as_wide_as_what_it_holds`, `drw_02_a_narrow_list_drops_the_machine_then_joins_name_and_title`, `drw_02_the_columns_lie_side_by_side_inside_the_line` (`../climon2-monitor-tui/src/drawer/large/columns.rs`), `drw_02_the_list_has_four_columns`, `drw_02_a_narrow_list_shows_name_and_title_in_one_column`, `drw_02_a_name_is_bold_in_its_sessions_colour`, `sta_09_a_status_label_is_its_own_pill`, `sta_10_only_a_remote_rows_machine_is_a_chip`, `lim_13_the_widest_status_and_chip_leave_a_short_title_whole_at_80_columns` (`../climon2-monitor-tui/src/drawer/large/draw.rs`) |
| DRW-02 and DRW-04 (Monitor, the annotations pane, #1491): under the list, the highlighted session's name bold in its colour, its colour's name and its note wrapped and cut with `…`, or `Unnamed` and `No note` in italic; Up, Down and a wheel notch over the pane move it, and the selected session stays; on a host of 17 rows it leaves the list 6 lines, on one of 16 it is gone | `drw_02_the_annotations_pane_follows_the_highlight` (e2e, `tests/annotations_editor.rs`) |
| DRW-02 (Monitor, Pair, the annotations pane, #1491): for a session whose daemon lacks `annotations-v1` the pane says so and nothing else | `str_10_a_remote_session_whose_daemon_lacks_annotations_is_read_only` (e2e, `tests/annotations_link.rs`) |
| DRW-02, DRW-03, DRW-04 and STA-10 (pure supplement, the annotations pane, #1491): 30% of the lines below the search and at least 5, each boundary at which the pane, the strip's rule, the list and the strip go; the name, colour and note, with chrome on and off; the note wrapped by display cells, wide characters, combining marks and emoji forms whole; a long name cut and the colour gone under 10 cells; whatever a name or a note holds, no other cell changed, none reversed, and no line of it where a rule or a caption starts; the pane blank with nothing highlighted, and a click on it doing nothing; only a daemon without `annotations-v1` said to be so | `drw_02_a_short_drawer_drops_the_pane_then_the_rule_then_the_list` (`../climon2-monitor-tui/src/drawer/large.rs`), `drw_02_the_pane_shows_the_name_the_colour_and_the_note`, `drw_02_the_note_wraps_to_the_pane_and_is_cut_with_an_ellipsis`, `drw_02_a_long_name_is_cut_and_the_colour_goes_on_a_narrow_pane`, `drw_02_the_pane_says_when_the_daemon_cannot_store_annotations`, `drw_02_a_name_and_a_note_stay_in_their_place_in_the_pane`, `drw_04_the_pane_follows_the_highlight` (`../climon2-monitor-tui/src/drawer/large/pane.rs`), `drw_02_only_a_daemon_without_annotations_cannot_store_them` (`../climon2-monitor-tui/src/interface/annotations.rs`), `ann_02_a_row_is_as_wide_as_its_text_shows` (`../climon2-monitor-tui/src/annotations/wrap.rs`) |
| DRW-02 and CHR-11 (pure supplement, #1489): a field's brackets, its placeholder in italic after the cursor's cell and cut to the room; the sessions list's placeholder, gone at the first character and back once that is deleted; `No sessions to show.`, and `No session matches` in italic; the small drawer blank with no sessions, collapsed too | `chr_11_a_placeholder_follows_the_cursors_cell`, `a_fields_brackets_show_its_focus` (`../climon2-monitor-tui/src/field.rs`); `drw_02_an_empty_search_and_an_empty_list_say_what_they_are` (`../climon2-monitor-tui/src/drawer/large.rs`); `drw_02_with_no_sessions_the_drawer_is_blank` (`../climon2-monitor-tui/src/drawer/draw.rs`) |
| DRW-02 (Monitor, #1489): with no sessions the small drawer and the collapsed one are blank, and the sessions list shows its placeholder and says there are none; with one, a search matching none says so, and the placeholder comes back once the search is empty | `drw_02_empty_drawers_and_lists_say_what_they_are` (e2e, `tests/collapsed_drawer.rs`) |
| DRW-03, DRW-04, DRW-10 (Monitor, #857): `Alt+Up` and `Alt+Down` switch sessions; with the focus in the drawer Down moves the highlight and Enter switches and returns the focus; a click on a row switches; Delete session with the focus in the drawer asks about the highlighted row, and Escape cancels it | `drw_04_enter_a_click_and_alt_arrows_switch_sessions` (e2e, `tests/sessions_drawer.rs`) |
| KEY-03 (Monitor, #857): with `Ctrl+[` as the prefix, on a legacy host Escape cannot take the focus from the small sessions drawer; on a kitty host it does | `key_03_escape_closes_on_a_kitty_host_and_is_the_prefix_on_a_legacy_one` (e2e, `tests/host_queries.rs`) |
| DRW-08 (Monitor, #858): Delete in the large sessions drawer asks about its highlighted row; Cancel or a confirmed Delete returns to the drawer, which lists the rows left | `delete_terminates_or_removes_only_the_confirmed_session` (e2e) |
| LNK-10 (Monitor and Fault, #858): with relays' links down, the small sessions drawer's rows beside the session say `Link lost`, `On hold`, `Upgrade` and `Disconnected` as the large drawer's do | `sel_05_to_sel_07_each_down_relay_says_why_in_its_rows_strip_and_chrome` (e2e, `tests/link_state.rs`) |
| LOSS-05, SEL-07 and REC-02 (Monitor, Pair and Fault, #1483): a controlled remote session whose link is lost keeps its history under the tab `Link lost · Reconnecting... · read-only history`, the control slot `Read-only`; once its user disconnects the relay, the tab reads `Disconnected · Not reconnecting: yak: disconnected · read-only history` and the error slot names the relay and the reason | `loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end`, `sel_07_a_disconnected_relays_history_says_it_is_not_reconnecting` (e2e, `tests/loss.rs`) |
| DRW-01 to DRW-05, DRW-09, DRW-10, KEY-05 (pure and Monitor supplement, #857): the open, focus and collapse cycle; keys move the highlight without wrapping or switching, typed keys do nothing, `/` and Delete ask for the large drawer and the confirmation; the width's limits; a row click switches, the wheel scrolls without moving the highlight; a drag asks once at the release; the border, tint and edge; the canvas, cursor and mouse right of the drawer; the session glanced at while the drawer has the focus; the state and width saved; the context tells the library the drawer has the focus and its highlight; the jump returns the focus | `drw_01_the_drawer_opens_focused_and_ctrl_s_in_it_collapses_it` (`../climon2-monitor-tui/src/drawer.rs`), `keys_move_the_highlight_without_wrapping_or_switching`, `the_width_stays_within_its_limits` (`../climon2-monitor-tui/src/drawer/keys.rs`), `a_click_switches_and_the_wheel_scrolls_without_moving_the_highlight`, `a_dragged_border_asks_for_its_width_once_at_the_release` (`../climon2-monitor-tui/src/drawer/mouse.rs`), `the_list_follows_the_highlight_and_a_delete_moves_it` (`../climon2-monitor-tui/src/drawer.rs`), `ctrl_s_opens_focuses_and_collapses_the_drawer_and_it_is_saved`, `a_click_returns_the_focus_and_a_drag_resizes_once_at_the_release`, `commands_know_the_drawer_has_the_focus` (`../climon2-monitor-tui/src/interface/drawer.rs`), `the_canvas_starts_right_of_the_small_sessions_drawer` (`../climon2-monitor-tui/src/screen/band.rs`), `the_applications_cells_start_right_of_the_sessions_drawer` (`../climon2-monitor-tui/src/mouse.rs`) |
| CHR-07, CHR-12 and DRW-11 (pure supplement, #860): drawer slides by an injected clock: in proportion to the time elapsed, at once with animations off; only appearing, leaving, collapsing and being restored slide, not the 8-row switch, a width change or a host resize; the small drawer slides in from the left, its right part first, the session's text sliding with it, the session resized once when it stops; closing and hiding resize first, then slide out; collapsing resizes first and narrows the drawer to its blocks, and restoring widens it back and then resizes, also under the large drawer (#1455); the band slides down on restore; start-up slides in without a resize; a slide turned back starts where it shows. The large drawer's fade is in the #911 rows | `opening_slides_in_and_resizes_once_when_it_stops`, `closing_resizes_first_then_slides_out`, `a_slide_turned_back_starts_where_it_shows`, `arriving_slides_in_without_a_resize`, `a_slide_of_no_time_is_immediate`, `only_appearing_and_leaving_slide`, `drw_11_the_drawer_narrows_to_its_blocks_and_widens_back`, `drw_11_with_animations_off_collapsing_is_immediate`, `the_small_drawer_slides_in_and_the_session_is_resized_when_it_stops`, `closing_the_small_drawer_resizes_first_then_slides_it_out`, `the_band_slides_down_on_restore_and_resizes_when_it_stops`, `hiding_resizes_first_then_both_drawers_slide_out`, `start_up_slides_without_a_resize_and_other_changes_never_slide` (`../climon2-monitor-tui/src/screen/slide.rs`) |
| CHR-12, DRW-11 and #860's Measure case (pure supplement, #911): by an injected clock, the large drawer opens in its place at once, its text fading in where `drawer_text_fade_in` is over 0, and closes with its text fading out where it was, over the small drawer and with the drawer hidden; it never moves, nothing beside or under it fades, the search has the cursor once it is whole, and the session is not resized; without the colour replies it is there or gone at once; a change during a fade and a host resize end it at once; a frame that overruns the frame interval during a fade skips it, and the monitor logs it once per change (#946), while one that overruns with no change under way skips nothing; with animations off every change is immediate; a cell fades its colours toward the background only once the host reported both default colours, and never in monochrome; the text fades follow `drawer_text_fade_out` and `drawer_text_fade_in` | `drw_11_a_fade_goes_with_the_time_elapsed_and_ends` (`../climon2-monitor-tui/src/screen/fade.rs`), `drw_11_the_large_drawer_fades_in_and_out_in_its_place`, `drw_11_without_colour_replies_the_large_drawer_comes_and_goes_at_once`, `drw_11_a_change_during_a_fade_is_immediate`, `a_host_resize_ends_a_change_at_once`, `an_overrun_skips_the_fades_and_animations_off_are_immediate`, `the_first_overrun_of_a_change_is_logged` (`../climon2-monitor-tui/src/screen/covering.rs`), `a_cell_fades_toward_the_background_only_with_rgb_values` (`../climon2-monitor-tui/src/theme.rs`), `frames_are_due_at_most_once_per_frame_interval` (`../climon2-monitor-tui/src/frames.rs`), `the_drawers_text_fades_for_the_settings_unless_animations_are_off` (`../climon2-monitor-tui/src/interface.rs`) |
| DRW-11 (Monitor, #911): with half-second text fades, on hosts with and without the colour replies, `/` moves the focused small drawer to large and keys typed as it fades in go to its search; Escape moves it back to small with the focus still in it; neither move resizes the session and no key reaches it | `drw_11_moving_between_small_and_large_never_resizes_with_colour_replies`, `drw_11_moving_between_small_and_large_never_resizes_without_colour_replies` (e2e, `tests/sessions_drawer.rs`) |
| CHR-12 (Monitor, #911, #1493): with one-second slides on a host that answers the colour queries, Ctrl+G opens the large drawer over the hidden drawer's session and keys typed while it slides go to its search, and Escape slides it out, the session's cells showing again and never resized; Ctrl+R opens the annotations editor with no slide and the name typed after it goes to its field, and Escape saves it and closes it, the session resized once for each; the session gets none of the keys | `chr_12_the_large_drawer_covers_the_session_and_uncovers_it` (e2e, `tests/sessions_drawer.rs`), `chr_12_the_editor_opens_and_closes_without_a_slide` (e2e, `tests/annotations_editor.rs`) |
| CHR-08, CHR-11, LNK-02, DRW-02 and KEY-08 (pure supplement, #1484): every dialog takes its cap, or the host less a cell on each side, or on a host under 42 columns or 10 rows the area under the band, centred and never over the band; one rounded line with the bold title in its top edge and the rules joined, everything it covers gone, on the tint; with chrome off a bold heading and no line; a title cut to its dialog; a confirmation as wide as it needs; the line the default foreground 35% into the background on a host that reported both and takes 24-bit colour, bright black otherwise, no colour in monochrome; the sessions list centred over a small drawer that still shows, on every host that shows a session, its rules joined to its line; the list sliding out over an annotations editor just opened; nothing drawn on a host too small | `chr_11_a_dialog_takes_its_cap_then_the_host_less_a_cell_each_side`, `chr_11_a_dialog_is_centred_on_the_host_and_never_over_the_band`, `chr_11_the_line_is_rounded_with_the_title_in_it_and_the_rules_joined`, `chr_08_without_chrome_a_bold_heading_replaces_the_line`, `chr_11_a_title_is_cut_to_its_dialog`, `chr_11_a_confirmation_is_as_wide_as_it_needs` (`../climon2-monitor-tui/src/dialog.rs`), `chr_11_a_dialogs_line_is_the_foreground_35_percent_into_the_background`, `sta_09_a_restyled_label_keeps_the_tint_behind_it` (`../climon2-monitor-tui/src/theme.rs`), `drw_02_the_search_comes_first_and_the_strip_last_between_rules` (`../climon2-monitor-tui/src/drawer/large.rs`), `key_08_the_screen_lists_every_command_by_group` (`../climon2-monitor-tui/src/bindings/draw.rs`), `drw_01_the_small_drawer_and_the_session_share_the_hosts_columns` (`../climon2-monitor-tui/src/screen/mod.rs`), `chr_12_the_sessions_list_leaves_over_the_editor` (`../climon2-monitor-tui/src/screen/editing.rs`) |
| CHR-11, KEY-07, KEY-08, LNK-02, DRW-02 and DEL-01 (Monitor, #1484): on a host with the colour replies and 24-bit colour and on one with neither, the palette, the key bindings, the links dialog, the sessions list and the Delete confirmation each show whole in one rounded line of the one gray, the bold title in its top edge, centred, at their caps, with the band unchanged; on a 60x12 host they leave one cell each side, on a 40x9 one the palette fills the area under the band, and below 4 rows the too-small screen replaces it | `chr_11_every_dialog_is_centred_in_one_gray_rounded_line`, `chr_11_a_dialog_gives_way_to_a_small_host_but_never_covers_the_band` (e2e, `tests/chrome.rs`) |
| CHR-10, CHR-11, INP-05, KEY-07, KEY-08, DRW-04, DRW-11, LNK-06 and TST-08 (pure and Monitor supplement, #1485): every cell behind a dialog moves 50% to black and behind a confirmation 40%, again for a dialog over a dialog, from the colours the host reported, xterm's own for the 256-colour cube and grays; none in monochrome, without the replies or without 24-bit colour, and none for a dialog with no room; behind the sessions list from the first frame of its opening until it starts to close; a toast takes nothing of the cells beneath it; a click on the backdrop, the band included, closes the topmost dialog alone, leaves a links form or a key being captured, and cancels a confirmation; a release, another button, the wheel and a click on the dialog's own line close nothing; a dialog the host is too small to show has no backdrop | `chr_11_the_backdrop_moves_every_cell_50_or_40_percent_to_black`, `chr_11_each_colour_darkens_from_what_the_host_draws`, `chr_11_nothing_darkens_until_the_host_reports_its_colours` (`../climon2-monitor-tui/src/backdrop.rs`), `chr_11_the_backdrop_needs_the_hosts_colours_and_24_bit_colour` (`../climon2-monitor-tui/src/theme.rs`), `chr_11_a_dialog_darkens_what_it_lies_over_but_not_itself` (`../climon2-monitor-tui/src/dialog.rs`), `chr_11_the_backdrop_shows_as_long_as_the_large_drawer_is_open` (`../climon2-monitor-tui/src/screen/covering.rs`), `tst_08_nothing_beneath_a_toast_shows_through` (`../climon2-monitor-tui/src/toast.rs`), `chr_11_a_click_on_the_backdrop_closes_the_topmost_dialog_alone`, `chr_11_a_click_on_the_backdrop_leaves_a_form_and_cancels_a_confirmation`, `chr_11_a_dialog_the_host_cannot_show_has_no_backdrop` (`../climon2-monitor-tui/src/interface/modals.rs`) |
| CHR-11, INP-05, DRW-04 and DRW-08 (Monitor, #1485): over a session that takes mouse reports, on a host with the colour replies and 24-bit colour every cell beside each dialog, the band's included, is half way to black, and 40% further behind the Delete confirmation over the sessions list, and on a host with neither none is; the wheel there does nothing, and a click on it or on the band's hint closes the dialog, or cancels the Delete back to the list, and does nothing else: the session receives only the click made once no dialog is open | `chr_11_a_click_on_the_dark_backdrop_closes_the_dialog_and_nothing_else` (e2e, `tests/chrome.rs`) |
| TST-08, CHR-11 and INP-05 (Monitor, #1485; hooked monitor only): a toast over the links dialog's backdrop keeps the host's background and its border's own colour while the cells round it are dark; a click on it dismisses it alone | `tst_08_a_toast_over_the_backdrop_is_not_darkened` (e2e, `tests/monitor.rs`) |
| LNK-05 and LNK-06 (Monitor, #1485): a click outside the links dialog leaves an open form and what it holds, cancels the Forget confirmation, forgetting nothing, and closes the dialog on its table | `lnk_06_a_click_outside_closes_the_dialog_but_not_a_form` (e2e, `tests/links_dialog.rs`) |
| INP-05, KEY-07, KEY-08 and LNK-06 (pure and Monitor supplement, #1488): a wheel notch over the palette, the key bindings list or the links table moves the highlight one row, stopping at the ends, scrolling only to keep it in view, changing, running and asking for nothing, with the links buttons following; it does nothing while a key is captured, over a confirmation, with a links form open, with nothing listed or on the backdrop | `key_07_the_wheel_moves_the_highlight_and_runs_nothing` (`../climon2-monitor-tui/src/command_palette/mouse.rs`), `key_08_the_wheel_moves_the_highlight_only_in_the_list` (`../climon2-monitor-tui/src/bindings.rs`), `lnk_06_the_wheel_moves_the_highlight_only_on_the_table` (`../climon2-monitor-tui/src/links/table.rs`), `inp_05_the_wheel_moves_a_dialogs_highlight_but_not_from_the_backdrop` (`../climon2-monitor-tui/src/interface/modals.rs`) |
| KEY-07 and KEY-08 (Monitor, #1488): the wheel over the palette moves the highlight Enter then runs, and over the key bindings screen the command Enter then captures for, stopping at the ends; outside either, while capturing and over Reset all's confirmation it does nothing, and the session receives none of it | `key_07_the_wheel_moves_the_highlight_and_never_acts` (e2e, `tests/keys.rs`) |
| LNK-06 (Monitor, #1488): the wheel over the links dialog moves the highlight one relay, stopping at the ends, the detail strip and commands following; over the Edit form, over the Forget confirmation and outside the dialog it does nothing | `lnk_06_the_wheel_moves_the_highlight_on_the_table_alone` (e2e, `tests/links_dialog.rs`) |
| LNK-04 to LNK-06, DRW-08 and CHR-11 (pure supplement, #1486): the focus starts on a dialog's first field, or on Cancel without one; Tab and Shift+Tab walk the fields, then the buttons, and round, Left and Right the buttons alone, stopping at the ends; Enter or Space presses the focused button and a click the one drawn under it, never a dropped one, one not drawn yet or one while a pairing runs, and no paste presses any; a row too wide drops its key letters, then buttons from its end, never the focused one; the focused button is bold on the highlight's fill or reversed, and the one that cannot be undone red but in monochrome; on a short host a confirmation keeps its buttons and a form what has the focus | `lnk_05_the_focus_walks_the_fields_then_the_buttons`, `lnk_05_a_row_too_wide_drops_its_key_letters_then_buttons`, `lnk_06_a_click_presses_the_button_under_it`, `lnk_05_the_focused_button_is_bold_on_the_highlight` (`../climon2-monitor-tui/src/buttons.rs`), `lnk_05_a_paste_is_text_and_never_a_press` (`../climon2-monitor-tui/src/press.rs`), `chr_11_a_short_confirmation_keeps_its_buttons` (`../climon2-monitor-tui/src/dialog.rs`), `drw_08_the_deleting_button_is_red_and_a_click_presses_either` (`../climon2-monitor-tui/src/delete.rs`), `lnk_04_tab_walks_a_forms_fields_then_its_buttons`, `lnk_06_a_click_presses_a_forms_button` (`../climon2-monitor-tui/src/links/forms.rs`), `lnk_04_a_short_form_keeps_the_focus_in_view` (`../climon2-monitor-tui/src/links/draw.rs`) |
| LNK-05 (Monitor, #1486): the Forget confirmation opens on Cancel; Tab, Shift+Tab, Left and Right move the focus; Space, Enter or a click on Cancel, and Escape with Forget focused, leave the relay, a pasted space presses nothing, and Space on Forget removes it | `lnk_05_the_forget_confirmations_buttons_take_the_focus` (e2e, `tests/links_dialog.rs`) |
| LNK-04 and LNK-06 (Monitor, #1486): the Edit form's buttons follow its fields in Tab's round; a click on Cancel changes nothing, on Save keeps the name typed, on Pair with no address is refused as Enter is, and on Forget forgets the relay | `lnk_06_a_click_presses_a_forms_buttons` (e2e, `tests/links_dialog.rs`) |
| LNK-02, LNK-03 and LNK-06 (pure supplement, #1487): the links dialog opens with the focus on its table; Tab and Shift+Tab walk the table, then the buttons, and round, Left and Right the buttons alone; Enter, Space or a click on one runs its command on the highlighted relay, Forget asking first on Cancel, and Close closes; the focus stays on its command as the relay changes and moves to Close when the button goes; a press or a click before a frame has shown a change of the relay or the focused button that the user did not make does nothing, nor does a click where a form covered a button; a narrow dialog drops the keys, then buttons, never the focused one, and a short one keeps the buttons | `lnk_02_the_focus_walks_the_table_then_the_buttons`, `lnk_03_each_button_runs_its_command_on_the_highlighted_relay`, `lnk_03_the_focus_stays_on_its_command_as_the_relay_changes`, `lnk_03_a_change_not_yet_shown_takes_no_press`, `lnk_06_a_click_never_finds_a_covered_button`, `lnk_02_a_narrow_dialog_drops_keys_then_buttons`, `lnk_02_a_short_dialog_keeps_its_buttons` (`../climon2-monitor-tui/src/links/bar.rs`) |
| LNK-02, LNK-03 and LNK-06 (Monitor, #1487): Tab, Shift+Tab, Left and Right move the focus among the links dialog's buttons, shown bold on the highlight; Space, Enter and clicks press them: Disconnect and Reconnect at once, the focus moving to Close as Disconnect's button goes, Forget asking of the relay Down moved to, and Close closing | `lnk_03_the_dialogs_buttons_run_the_relay_commands` (e2e, `tests/links_dialog.rs`) |
| LNK-02 and LNK-03 (Monitor, #1487): with key hints off the buttons have no keys, and on a narrow host the row drops the keys, then buttons, but shows the focused one; Edit's and Forget's keys work without their button's key or button | `lnk_03_a_relay_commands_key_works_without_its_button` (e2e, `tests/links_dialog.rs`) |
| LNK-02 and LNK-04 (pure supplement, #1489): with no relays the dialog says what a relay is and how to get a PIN, wrapped to its width; an empty address or PIN shows its placeholder, with key hints off too, gone at the first character, and a name's field has none | `lnk_02_the_table_the_detail_strip_and_the_buttons` (`../climon2-monitor-tui/src/links/mod.rs`); `lnk_04_an_empty_field_shows_its_placeholder`, `lnk_04_a_short_form_keeps_the_focus_in_view` (`../climon2-monitor-tui/src/links/draw.rs`) |
| LNK-02 and LNK-04 (Monitor, #1489): with no relays, and key hints on and off, the text and the Pair button, whose form shows both placeholders, gone once typed over | `lnk_04_the_pair_form_shows_its_placeholders` (e2e, `tests/links_dialog.rs`) |
| LNK-03 and LNK-06 (Monitor supplement, #1489): once another monitor forgets the highlighted relay, a relay command's key acts on none until a frame shows the next one highlighted | `lnk_03_a_relay_commands_key_waits_for_the_relay_to_be_seen` (`../climon2-monitor-tui/src/interface/relays.rs`), `lnk_03_relay_commands_act_on_the_highlighted_relay` (`../climon2-monitor-tui/src/links/mod.rs`) |
| DRW-08 (Monitor, #1486): on a host with the colour replies and one without, Delete over the sessions list ends `[ Cancel ] [ Terminate and remove ]`, the second red, the focused one bold on the highlight's fill or reversed; it opens on Cancel; Space on Cancel and a click on it go back to the list, and a click on the other removes the highlighted session alone | `drw_08_deletes_buttons_take_the_focus_on_a_host_with_colours`, `drw_08_deletes_buttons_take_the_focus_on_a_host_without` (e2e, `tests/drawer_highlight.rs`) |
| DRW-08 (Fault, #2069): from the small and the collapsed drawer, for this machine's sessions and a relay's, with the target selected and another: Escape and a click outside the confirmation are Cancel and send no Kill; a held Kill shows `Terminating` or `T`, a second Delete opens nothing, and once it is refused the row has its status back and may be asked about again; a lost Kill, never resent, stays `Terminating` until the daemon's outcome and its Leave's answer; Delete on a finished session shows `Removing` or `X` until its Leave is answered; the keys go back to the drawer after each answer | `drw_08_a_held_refused_or_lost_kill_shows_in_the_small_drawer`, `drw_08_a_held_refused_or_lost_kill_shows_in_the_collapsed_drawer`, `drw_08_a_remote_sessions_held_refused_or_lost_kill_shows_in_the_small_drawer`, `drw_08_a_remote_sessions_held_refused_or_lost_kill_shows_in_the_collapsed_drawer` (e2e, `tests/monitor/under_fault.rs`) |
| CHR-08 (Monitor, #1484): with chrome off no dialog has a line, only a bold heading on the tint, and the palette its field | `chr_08_without_chrome_dialogs_have_a_bold_heading_and_no_line` (e2e, `tests/chrome.rs`) |
| CHR-07 (Monitor, #860, #1475): with animations on and off, start-up, Hide all drawers and bringing them back end with the band and the session frame in place or gone, the session resized once per change and never at start-up | `chr_07_start_hide_and_restore_end_in_place_resizing_once_per_change` (e2e, `tests/chrome.rs`) |
| DRW-11 (Monitor, #860): with a two-second slide, keys pressed while the small drawer opens go to the drawer and never reach the session; the session is resized once when the drawer stops and once when every drawer is hidden. Moving between small and large is in the #911 rows | `drw_11_keys_during_a_slide_act_on_its_end_state_resizing_once_per_change` (e2e, `tests/sessions_drawer.rs`) |
| CHR-14 and CHR-15 (pure supplement, #856): with `tui.status_bar.items` the bar shows the items listed in list order three apart, left-out items hidden; a set width padded or cut with `…` to exactly its cells, a percentage of the row rounded down and at least 1; items dropped from the end of the list, the first cut; an empty list shows nothing | `the_bar_shows_the_items_listed_in_their_order` (`../climon2-monitor-tui/src/screen/status.rs`), `a_set_width_pads_or_cuts_its_item_to_exactly_its_cells`, `too_narrow_a_set_bar_drops_items_from_the_end`, `too_narrow_a_set_bar_keeps_the_hint_listed_first` (`../climon2-monitor-tui/src/screen/status/row.rs`) |
| CHR-14 (Monitor, #856, #1475): one `tui.status_bar.items` list drives the packaged monitor's band and, after Toggle chrome, its status bar | `chr_14_the_status_bar_items_drive_the_drawer_and_the_bar` (e2e, `tests/chrome.rs`) |
| CHR-15 (Monitor, #2071): with items set, a host narrowed one column at a time, with chrome on and off, drops them from the end of the list, each only once the rest do not fit, then cuts the first with `…`; a longer or shorter title and the other key mode move the items after them, dropping the last or bringing it back | `chr_15_items_go_from_the_end_of_the_list_as_the_host_narrows` (e2e, `tests/labels_keys_settings.rs`) |
| REC-02, CHR-01, CHR-03, CHR-07, LOSS-05 and SEL-07 (pure supplement, #1483): the read-only history tab's words for each final outcome, for a lost, link-lost, dialled, unavailable or retrying session, once recovery stopped and once gone, and none over a live session, the take control screen or no content; bold and reversed in the frame's colour, a space either side, cut with `…`; two cells into the frame's top edge beside the drawer, as it slides, or on the history's top row with chrome off, under 8 rows or with the editor open | `rec_02_the_tab_names_the_status_and_what_happens_next`, `chr_01_the_tab_is_bold_and_reversed_in_the_frames_colour`, `chr_01_the_tab_sits_in_the_frames_top_edge_or_on_the_historys_top_row` (`../climon2-monitor-tui/src/screen/history.rs`), `rec_02_retained_history_shows_its_tab_and_reads_read_only` (`../climon2-monitor-tui/src/screen/frame.rs`) |
| INP-06, INP-01, TRM-04 and SET-01 (pure and Monitor supplements, #1503): one flash at a time, for `key_dropped` milliseconds with animations off too, 0 turning it off; a key, a paste and a take-control key that cannot act flash, a mouse report, the drawer's and the palette's keys do not; what each screen reverses or turns plain, with nothing moved; the notice's name for each kind of key, a kitty host's included, merged when repeated | `inp_06_a_dropped_key_flashes_for_one_beat_at_a_time`, `inp_06_the_notice_names_the_key`, `inp_06_a_key_or_a_paste_no_session_takes_flashes`, `inp_06_the_prefix_then_an_unbound_key_says_so_without_a_flash`, `inp_06_a_key_that_takes_control_does_not_flash` (`../climon2-monitor-tui/src/interface/dropped.rs`), `inp_06_a_flash_reverses_the_reason_and_moves_nothing` (`../climon2-monitor-tui/src/screen/frame.rs`) |
| CHR-01 and REC-02 (Monitor, #1483): a finished session's history stays whole under the frame's tab `Failed (exit 2) · read-only history`, the control slot `Read-only`; with chrome off or on a host under 8 rows the tab takes the history's top row | `chr_01_a_finished_sessions_history_has_its_tab_and_reads_read_only` (e2e, `tests/chrome.rs`) |
| CHR-01, CHR-02, CHR-03, CHR-04, CHR-06, CHR-13 and TRM-01 (Monitor, #855, #1475): with chrome on the band tops the host, the label, slots and hint one cell in from each end, over half blocks framing the session with a cell of padding, the session sized to the host less 5 rows and 4 columns; Toggle chrome shows the bar with no frame and is kept across a restart, a short host shows the bar; Hide all drawers gives the session the whole host, and the sessions list over it brings nothing back; a click or wheel notch on the band, the frame or its padding never reaches the session, a click on the session's first cell does, and one on the hint opens the palette | `chr_01_the_band_tops_the_framed_session`, `chr_03_toggle_chrome_shows_the_status_bar_and_is_kept`, `chr_04_hide_all_drawers_gives_the_session_the_whole_host`, `chr_06_a_click_on_the_band_or_frame_never_reaches_the_session` (e2e, `tests/chrome.rs`) |
| CHR-16 (Monitor, #856): an unknown item, an item listed twice and a bad width each stop the packaged monitor with 125 and the message naming the entry; `exec` checks them and `attach` ignores them | `installed_monitor_refuses_every_invalid_configuration_before_the_terminal_changes` (e2e, `tests/monitor.rs`), `the_status_bar_items_refuse_bad_entries_by_position` (`../climon2-core/tests/tui_config.rs`), `cfg01_exec_validates_the_monitor_section_and_attach_ignores_it` (`../climon2-core/tests/monitor_config.rs`) |
| TRM-01 (pure supplement): the cursor only inside the host; a wide character the edge would cut left blank; each rendition reaches its cell; DECSCUSR for every shape | `the_cursor_shows_only_inside_the_host`, `a_wide_character_the_host_edge_would_cut_is_left_blank`, `each_rendition_reaches_its_cell`, `each_colour_reaches_its_cell_as_the_same_kind`, `each_cursor_shape_has_its_decscusr` (`../climon2-monitor-tui/src/screen/canvas.rs`) |
| Spec #73 Enter (pure supplement, #108, #110): each row's kind by condition (connected, unconnected, retained, own); Enter chooses the highlighted row | `enter_kinds_follow_each_row_condition` (`src/registry.rs`), `keys_move_the_highlight_and_enter_switches_and_escape_closes` (`../climon2-monitor-tui/src/drawer/large/keys.rs`) |
| Client supervisor (#108): control and display records reach the terminal as delivered; Acquire, Ready and Resize submitted in order and answered as themselves; a request refused at submit is not pending and consumes no ID; the pending ledger is bounded; a request before the client opens is refused as not connected | `control_and_display_records_reach_the_terminal_as_delivered`, `requests_are_submitted_in_order_and_answered_as_themselves`, `a_request_before_the_client_opens_is_refused_as_not_connected`, `a_request_refused_at_submit_is_not_pending_and_consumes_no_id`, `the_pending_ledger_is_bounded_by_the_requests_the_library_may_hold` (`src/supervisor.rs`) |
| DRW-06, DSC-05 (pure supplement; #858): a highlighted row that leaves or stops matching leaves nothing highlighted until Up or Down highlights the first match | `updates_keep_the_highlight_until_its_row_goes_or_stops_matching` (`../climon2-monitor-tui/src/drawer/large.rs`) |
| KEY-10 and SET-06 (Monitor, amended by #859): hints off or `first_run_hint_shown` saved show no first-run toast; Ctrl+B opens the key bindings screen regardless; a later version's TOML file with unknown fields is honoured and kept | `no_first_run_toast_once_shown_or_without_hints_and_a_later_file_is_kept` (e2e) |
| SET-04, SET-05 (Monitor, #859; was HLP-01's Don't show again): a choice saved per climon2 home, a new file of version 1 and every current value, mode 0600 under umask 000, by rename (a hard link keeps the old bytes), nothing left behind, a file already under the temporary name replaced; restarts and another home | `preferences_are_saved_privately_and_atomically_per_home` (e2e) |
| SET-05 (Monitor; derived scenario: a save interrupted before its rename): saving first removes the temporary files of processes no longer running and keeps those of running processes and any other file | `saving_removes_temporary_files_that_ended_processes_left_behind` (e2e) |
| SET-06 (Monitor, #859; derived scenario: unreadable or broken preferences file): defaults, a notice toast and the log naming the problem, the file never rewritten implicitly | `an_unreadable_or_malformed_preference_file_is_a_notice_toast` (e2e) |
| SET-07 (Monitor, Fault, #859): a save that cannot create its temporary file or replace the preference file is a notice toast and logged, keeps the choice for the run only and leaves nothing behind; a later successful save replaces a broken file and keeps it as a backup | `a_failing_save_is_a_notice_toast_and_saves_nothing` (e2e) |
| SET-06 (Fault, #974): what cannot be kept as a backup is not replaced, and a replacement that fails leaves no backup | `set06_a_file_that_cannot_be_kept_is_not_replaced`, `set06_a_failed_replacement_leaves_no_backup` (`src/saved.rs`) |
| SET-07 (supplement, #974): a write raises a lower version and never lowers a higher one; a change that cannot be made writes nothing | `set07_a_write_never_lowers_the_version`, `set07_a_change_that_cannot_be_made_leaves_the_file` (`src/saved.rs`) |
| SET-06 (Monitor supplement, #974): a file that counts as missing is kept as a new backup before a save replaces it; an older file takes newer fields' defaults; unknown and retired fields give no notice | `set06_a_file_that_counts_as_missing_is_kept_as_a_backup`, `set06_an_older_file_takes_the_defaults_of_newer_fields`, `set06_an_unknown_or_retired_field_is_ignored` (`../climon2-monitor-tui/src/preferences.rs`) |
| SET-06, SET-08 (Monitor supplement, #1259): a file that cannot be read gives the defaults with a notice and is never replaced by that run, even once it can be read again, while each choice holds for the run; one that only a save cannot read fails that save; the first-run toast having shown gives no further notice | `set06_a_file_that_cannot_be_read_is_never_replaced`, `set06_a_file_a_save_cannot_read_is_not_replaced`, `set06_a_folder_in_place_of_the_file_is_left_alone` (`../climon2-monitor-tui/src/preferences.rs`); `set06_a_run_that_cannot_read_its_files_says_so_and_saves_nothing` (`../climon2-monitor-tui/src/interface/notices.rs`); `set08_a_file_that_cannot_be_read_is_never_replaced`, `set08_a_file_a_save_cannot_read_is_not_replaced` (`tests/bindings.rs`) |
| SET-06, SET-07 (pure supplement): every choice survives a restart; a missing, broken or part-bad file; a write keeps comments, layout and unknown keys; two monitors keep each other's choices; files private, and a failed write keeps the choice | `set06_every_choice_survives_a_restart`, `set06_a_missing_file_saves_nothing`, `set06_a_new_file_holds_every_current_value`, `set06_a_broken_file_counts_as_missing`, `set06_a_bad_field_falls_back_alone`, `set06_without_small_width_the_setting_decides`, `set07_a_write_keeps_comments_layout_and_unknown_keys`, `set07_a_choice_written_as_a_table_is_replaced`, `set07_two_monitors_keep_each_others_choices` (`../climon2-monitor-tui/src/preferences.rs`); `set07_files_are_private_and_a_failed_write_keeps_the_choice` (`../climon2-monitor-tui/src/preferences.unix.tests.rs`) |
| SET-06 (supplement, Windows, #1259): a start and a save wait out a program that holds a saved file, a start for one second in all and a save for one, and then leave the file as it was | `tests/saved_windows.rs` |
| SET-06 (supplement, #1259, #1626): the neutral half of `tests/saved_windows.rs` on Unix, where a folder stands for a file that cannot be read: a start reads the file and does not mark it unread; files a start cannot read are unread and that run never replaces them, even once readable; a save reads the file again and keeps another program's change; a save that cannot read the file leaves it and writes nothing beside it | `a_start_reads_the_file`, `a_start_that_cannot_read_its_files_never_replaces_them`, `a_save_reads_the_file_again_and_replaces_it`, `a_save_that_cannot_read_the_file_leaves_it` (`tests/saved.rs`) |
| SET-07 (Monitor supplement, #974): a later release's version, fields and value survive a write byte for byte; the reader and the writer take exactly the registry's fields, values and defaults | `set07_a_later_releases_file_survives_a_write_byte_for_byte`, `the_readers_fields_and_defaults_are_the_registrys`, `every_value_the_registry_allows_is_read_and_written` (`../climon2-monitor-tui/src/preferences.rs`) |
| KEY-03 (Monitor, over the empty monitor): with Ctrl+[ as the prefix, Escape cannot close the key bindings screen and prefix+x still exits | `with_escape_as_the_prefix_escape_cannot_close_the_key_bindings_and_prefix_x_still_exits` (e2e) |
| TST-01, TST-02, TST-03, TST-05, TST-08, NOT-02 (pure supplement), TST-04, TST-06 (supplement, #859): kinds and sessions; every kind in one queue with the overflow toast; identical notices merged; a requeued toast shown again first without a second bell; only attention and final outcomes ring; the consumer's timings, zero immediate; the nine spots with their margin, odd cells right and down, 40% wide; the margin shrinking, then waiting; moving a row at a time clear of kept cells, centre down then up; a remote session's machine; rounded borders coloured by kind, never bold or inverted, a link toast's in its label's colour (#1492); a session's name in its colour (#1492); the text fading to the background with RGB values, otherwise in one step | `tst_06_every_kind_shares_the_queue_and_only_session_news_rings`, `tst_06_an_identical_notice_is_not_queued_twice`, `tst_04_a_requeued_toast_shows_again_first_without_a_second_bell`, `the_timings_are_the_consumers` (`src/toast.rs`); `tst_01_a_toast_sits_at_its_spot_with_its_margin`, `tst_02_the_margin_shrinks_then_the_toast_waits`, `tst_03_a_toast_moves_away_from_its_edge_until_clear`, `tst_05_a_toast_names_its_machine_apart_from_its_text`, `tst_05_a_sessions_name_is_in_its_colour`, `tst_08_the_border_colour_shows_the_kind`, `tst_08_a_link_toasts_border_takes_its_labels_colour`, `the_border_runs_clockwise_from_the_top_left_corner`, `tst_08_with_rgb_values_the_text_fades_to_the_background`, `the_timings_come_from_the_settings_and_zero_is_immediate` (`../climon2-monitor-tui/src/toast.rs`); `tst_05_a_toasts_name_takes_its_rows_colour` (`../climon2-monitor-tui/src/screen/frame.rs`); `attention_episodes_and_finals_learned_while_running_are_announced` (`src/registry.rs`) |
| TST-04 (pure and Monitor supplement): only a toast the host has no room for goes back to the queue | `tst_04_a_toast_the_host_has_no_room_for_goes_back_to_the_queue` (`../climon2-monitor-tui/src/interface/notices.rs`); `tst_04_only_a_toast_with_no_room_goes_back_to_the_queue` (`../climon2-monitor-tui/src/screen/frame.rs`) |
| CHR-02, CHR-06, CHR-08, CHR-11, KEY-07, DRW-02, SET-01, INP-01 (pure and Monitor supplement): items that fit exactly give up nothing; a click on the hint opens the palette; the status bar covers the collapsed drawer's heading; the palette with chrome off, and an entry too narrow for its keys; the last row cut where the list ends; `drawer.selected` colours the frame and styles the title; a doubled prefix is its key in a dialog | `chr_02_items_that_fit_exactly_give_up_nothing` (`../climon2-monitor-tui/src/screen/status/row.rs`); `chr_06_a_click_on_the_drawers_hint_opens_the_palette`, `inp_01_a_doubled_prefix_is_its_key_in_a_dialog` (`../climon2-monitor-tui/src/interface/input.rs`); `chr_08_the_status_bar_covers_the_collapsed_drawers_heading` (`../climon2-monitor-tui/src/screen/slide.rs`); `chr_11_the_palette_with_chrome_off_has_no_frame_rows`, `key_07_a_narrow_entry_cuts_its_keys_and_marks_within_its_name` (`../climon2-monitor-tui/src/command_palette.rs`); `drw_02_the_last_row_is_cut_where_the_list_ends` (`../climon2-monitor-tui/src/drawer.rs`); `set_01_the_selected_setting_colours_the_frame_and_styles_the_title` (`../climon2-monitor-tui/src/theme.rs`) |
| KEY-10, TST-07, CHR-04, CHR-05 (Monitor supplement, #859): the first-run toast once per home, spelled for the key mode, saved once its title is written, none with hints off; Toggle bell saves, says Bell on or off and silences the bell, named with its state in the palette; Drawers hidden at start, Chrome on or off while hidden, and each error-slot notice once while hidden | `key_10_the_first_run_toast_shows_once_while_hints_are_on`, `tst_07_toggle_bell_saves_the_choice_and_says_it`, `chr_05_while_hidden_notices_are_toasts` (`../climon2-monitor-tui/src/interface/notices.rs`); `tst_07_toggle_bell_names_the_bells_state` (`../climon2-monitor-tui/src/command_palette.rs`) |
| TST-05, TST-08, LNK-08 (Monitor, #1492): a lost relay's link toast has a rounded border in `Link lost`'s colour, red by default and as `tui.theme.status.link_lost` sets it, without that label's bold or inverted style; a named session's copy toast has its name in the session's colour and the rest in the border's | `tst_08_a_link_toasts_border_is_in_its_labels_colour_alone` (e2e, `tests/machine_chip.rs`), `tst_05_a_named_sessions_toast_has_its_name_in_its_colour` (e2e, `tests/toasts.rs`) |
| KEY-10, TST-01, TST-07, TST-08, CHR-04, CHR-05, SET-06 (Monitor, #859): the first-run toast magenta at the bottom-right with its margin, saved and not shown again, at top-left below the drawer, Prefixed naming `Ctrl+5 then Ctrl+P`, none with hints off; Toggle bell's notice and saved choice across a restart; Drawers hidden and Chrome off while hidden; a broken preferences file a cut notice toast | `key_10_the_first_run_toast_shows_once_at_its_spot`, `key_10_no_first_run_toast_with_key_hints_off_and_prefixed_names_the_prefix`, `tst_07_toggle_bell_says_and_saves_the_choice`, `chr_05_while_hidden_notices_are_toasts_and_a_broken_file_is_one` (e2e, `tests/toasts.rs`) |
| TST-02, TST-03, TST-04 (Monitor, #2070): the margin, then the text giving way on a shrinking host, and the toast waiting there, on the too-small screen and through the exit screen; from every position, clear of a confirmation, the query line, the capture prompt and the focused annotations field, or waiting; placed again at once under the small drawer, a confirmation and a resize, or erased and shown again without a second bell | `tst_02_the_margin_shrinks_first_and_then_the_toast_waits`, `tst_02_the_exit_screen_shows_no_toast`, `tst_03_a_toast_never_covers_a_confirmation`, `tst_03_a_toast_never_covers_a_line_that_takes_keys`, `tst_04_a_shown_toast_is_placed_again_at_once`, `tst_04_a_toast_with_no_room_is_shown_again_without_a_second_bell` (e2e, `tests/toast_places.rs`) |
| TST-11 (Fault, #2114): a session lost with a typed key unanswered is said by one red toast that names it, and one lost with every key answered by none | `tst_11_a_session_lost_with_a_key_unanswered_is_said_and_one_without_is_not` (e2e, `tests/lost_keys.rs`) |
| KEY-10 (Fault, #2070): the first-run toast dismissed, or the monitor exited, before its title is drawn is not saved as shown; during its hold it is | `key_10_a_first_run_toast_dismissed_before_its_title_is_not_saved`, `key_10_an_exit_before_the_first_run_toasts_title_is_not_saved` (e2e, `tests/first_run_faults.rs`) |
| TST-09 (pure and Library supplement, #2082): a tip holds for its own time without a bell, shows behind every other toast, gives way to the next for good and goes back to its own slot when the host has no room; attention arriving under one is announced | `tst_09_a_tip_holds_for_its_own_time_in_silence`, `tst_09_a_tip_shows_after_every_other_toast`, `tst_09_a_tip_gives_way_for_good`, `tst_09_a_requeued_tip_waits_behind_the_others` (`src/toast.rs`), `tst_09_a_tip_is_for_every_view_and_gives_way_to_an_announcement` (`src/toast/views.rs`), `tst_09_attention_arriving_under_a_tip_is_announced` (`tests/presence.rs`) |
| TST-09, TST-10 (pure and Monitor supplement, #2082): the random number chooses among the tips that apply and have shown fewer than twice; keys, key hints, VS Code's terminal and the setting; a tip breaks at spaces onto at most three lines or waits; a start shares one and counts it once written, none with the first-run toast or a file that cannot be read; a count changes alone | `src/tips.rs`, `src/toast/tip.rs`, `src/interface/notices.rs` and `src/preferences.rs` of `../climon2-monitor-tui`, the tests named `tst_09_` and `tst_10_` |
| TST-09, TST-10 (Monitor, Fault, #2082): the tips through the packaged monitor | e2e, `tests/tips.rs`; its [README](../climon2-e2e/README.md) lists the tests |
| TST-01, TST-04 (pure supplement, #2070): a toast's place and its 40% are of the columns beside the small or collapsed drawer | `tst_01_a_toast_is_placed_beside_the_small_drawer` (`../climon2-monitor-tui/src/screen/mod.rs`) |
| LNK-03 and KEY-07 (supplement, #863, #1502): while the links dialog is closed each relay command is available, as it opens the dialog, and a palette's entry spells its key `P in the dialog`; in the dialog Pair relay applies always, Edit and Forget need a highlighted relay, Disconnect needs it dialled and Reconnect needs it disconnected or waiting, each otherwise unavailable with its reason | `lnk_03_a_relay_command_that_does_not_apply_says_why`, `an_elements_commands_need_it_open_and_take_control_its_screen`, `key_04_only_exit_the_jump_and_an_elements_own_commands_act_under_it` (`src/command.rs`); `keys_are_spelled_for_the_mode_and_the_prefix_as_a_digit`, `wkey_06_the_library_lists_every_command_with_why_it_cannot_run` (`tests/keys.rs`) |
| LNK-01 to LNK-06 (pure supplement, #863): Escape closes the dialog and opening it again changes nothing; a centred dialog at most 92 cells wide, at most the host's height minus 4, titled ` links ` in its gray rounded line, or with chrome off a bold heading and no line on the tint; bold headings, each state but `Linked` in its state's style, the highlighted row reversed across the box but for its state; the detail strip and message line after a separator, after another the buttons, naming the bound keys of the relay commands that apply, without the keys with key hints off; the table scrolling with Up, Down, PageUp, PageDown, Home and End, no wrapping; names cut with `…`; the relay a command acts on is the highlighted one while no pairing runs; forms inside the dialog with fields in a label column and the terminal's cursor in the focused one, Left, Right, Home and End moving it; the forget confirmation over it; a click on a row highlights it and a click elsewhere does nothing | `lnk_01_escape_closes_the_dialog_and_opening_it_again_changes_nothing`, `lnk_02_the_table_the_detail_strip_and_the_buttons`, `lnk_02_key_hints_and_chrome_change_the_frame_and_the_buttons` (`../climon2-monitor-tui/src/links/mod.rs`), `lnk_02_the_table_scrolls_to_keep_the_highlight_in_view` (`../climon2-monitor-tui/src/links/table.rs`), `lnk_02_the_tables_scroll_bar_is_beside_the_relays_rows_alone` (`../climon2-monitor-tui/src/links/draw.rs`), `sta_09_the_state_column_takes_each_states_style`, `lnk_03_relay_commands_act_on_the_highlighted_relay` (`../climon2-monitor-tui/src/links/mod.rs`), `lnk_06_a_click_on_a_row_highlights_it` (`../climon2-monitor-tui/src/links/table.rs`), `pair_04_the_pair_form_refuses_bad_input_and_says_why_a_pairing_failed`, `pair_09_a_new_relay_is_named_and_a_taken_name_is_asked_for_again`, `dlg_02_one_form_edits_the_name_and_the_address`, `dlg_02_forget_asks_first_with_cancel_focused` (`../climon2-monitor-tui/src/links/forms.rs`), `lnk_04_the_cursor_moves_and_text_goes_in_at_it` (`../climon2-monitor-tui/src/links/field.rs`) |
| LNK-02, LNK-04, STA-09 (pure supplement): a dialog too short for its table shows the highlighted row; a page is at least a row; a narrow name column leaves the state whole; a form's field takes the cursor keys, one cell wide too | `lnk_02_a_dialog_too_short_for_the_table_shows_the_highlighted_row`, `sta_09_a_narrow_name_column_leaves_the_state_whole`, `lnk_04_a_field_one_cell_wide_still_takes_the_cursor` (`../climon2-monitor-tui/src/links/draw.rs`); `lnk_02_a_page_is_at_least_a_row` (`../climon2-monitor-tui/src/links/table.rs`); `lnk_04_a_forms_field_takes_the_cursor_keys` (`../climon2-monitor-tui/src/links/forms.rs`) |
| LNK-03 and KEY-07 (pure supplement, #1502): a relay command chosen with the links dialog closed opens it with the focus on its button, or on Close when the highlighted relay has none or no relay is remembered; no press counts until a frame has shown the dialog; Up and Down keep the focus on the command, which moves to Close when its button goes; Forget asks first, on Cancel; Pair relay opens the form for a new relay; the palette's entry shows the keys for what it was opened over, not in italic | `lnk_03_a_command_chosen_with_the_dialog_closed_focuses_its_button`, `lnk_03_pair_chosen_with_the_dialog_closed_opens_its_form` (`../climon2-monitor-tui/src/links/bar.rs`); `key_07_a_relay_commands_entry_shows_its_key_in_the_dialog` (`../climon2-monitor-tui/src/command_palette.rs`) |
| LNK-03 and KEY-07 (Monitor supplement, #1502): from the palette with the dialog closed, Pair relay opens its form and Forget relay only opens the dialog, pressing nothing before a frame, then asking first on Cancel; over the open dialog the palette's Reconnect relay acts on the highlighted relay | `lnk_03_a_relay_command_chosen_in_the_palette_opens_the_dialog` (`../climon2-monitor-tui/src/interface/relays.rs`) |
| LNK-03 and KEY-07 (Monitor, #1502): the palette lists each relay command with its key `in the dialog` while the links dialog is closed; chosen there, Forget, Disconnect and Reconnect open it on their button, Down keeping the focus and Forget asking first, the focus moving to Close when the button goes; Pair opens it on its form; with no relay remembered Edit opens it on Close | `lnk_03_a_relay_command_chosen_in_the_palette_opens_the_dialog` (e2e, `tests/links_dialog.rs`) |
| LNK-03 (Monitor supplement, #863): the relay commands' keys reach nothing outside the dialog; in it Pair relay's key opens its form without the prefix, as the palette opened over the dialog does; a command that does not apply does nothing by key or from the palette | `lnk_03_relay_commands_run_in_the_dialog_by_key_and_from_the_palette` (`../climon2-monitor-tui/src/interface/relays.rs`) |
| LNK-03 and KEY-05 (Monitor supplement, #1487, #1498): a relay command saved with the key that opens the dialog runs in the dialog, and the key still opens it | `lnk_03_a_relay_command_shares_the_key_that_opens_the_dialog` (`../climon2-monitor-tui/src/interface/relays.rs`) |
| LNK-07 (pure supplement, #1211): the links slot's marks, this machine's then each relay's, the one the selected session comes from filled and its name after, `local` for this machine; no session selected; the store notice after the name; no down relay named; a down relay's mark in the `Link lost` colour, filled or not, in the drawer and on the tinted and the reversed bar, and like any other without colour; too narrow a row dropping the hint, then the name and the notice together, then the marks, and a slot with a set width cut instead | `lnk_07_the_slot_fills_the_mark_of_the_selected_sessions_machine_and_names_it`, `lnk_07_with_no_session_selected_no_mark_is_filled_and_no_name_follows`, `lnk_07_the_store_notice_follows_the_name`, `lnk_07_a_down_relay_is_not_named`, `lnk_07_a_down_relays_mark_is_in_the_link_lost_colour`, `lnk_07_without_colour_a_down_relays_mark_looks_like_any_other`, `lnk_07_too_narrow_a_row_drops_the_name_then_the_marks`, `lnk_07_the_hint_goes_before_the_name`, `lnk_07_a_listed_slot_gives_up_its_name_unless_its_width_is_set` (`../climon2-monitor-tui/src/screen/status/links_slot.rs`) |
| LNK-07 (Monitor supplement, #1211): from a home's own pairing store, a relay its user disconnected is not drawn as down, though the library gives its reason as it does for one that forgot this home, which is | `lnk_07_a_relay_its_user_disconnected_is_not_drawn_as_down` (`../climon2-monitor-tui/src/interface/relays.rs`) |
| LNK-07 (Monitor and Fault, #1211): the packaged hub monitor's status drawer has no links slot without a relay; with three, selecting a session of this machine and of each relay moves the filled mark and the name; a relay that cut its link has its mark in the `Link lost` colour, one its user disconnected does not; `changes not followed` follows the name while the pairing store is damaged; a click on the slot opens the links dialog | `lnk_07_the_links_slot_shows_where_the_selected_session_comes_from` (e2e, `tests/link_state.rs`) |
| LNK-09 (Monitor, #2071): with chrome on and off, a named and an unnamed session of this machine and of a relay show no machine in the label, and the links slot names it; as the host narrows the hint goes first, then the error, clipped from its end, then the links slot, its name before its marks, then the key mode, control and status, and last the label is cut, its title first | `lnk_09_no_label_names_a_machine_and_the_links_slot_does`, `lnk_09_a_narrow_host_drops_the_machine_before_the_label`, `lnk_09_the_error_goes_after_the_hint_and_before_the_links_slot` (e2e, `tests/labels_keys_settings.rs`) |
| LNK-08 (pure supplement, #863): a linked relay going down for each reason but its user's raises a toast about that relay saying its label, one marked `Pair again` one saying `Pair again`, the relay apart from the text so that it is drawn as a chip (#1474), and the store notice itself as it starts; a disconnect, a forget, a link coming back, a failed redial and a notice that holds raise none | `lnk_08_a_link_going_down_and_the_store_notice_raise_toasts` (`../climon2-monitor-tui/src/links/toasts.rs`) |
| LNK-02, LNK-03, LNK-04, LNK-05, LNK-08 (Monitor, #863): the packaged hub monitor's dialog, chrome and key hints on, lists every state with its buttons, edits, forgets, pairs and pairs again through its relay commands' keys, and a relay's lost link raises the toast ` yak ` then `Link lost`, and one that forgets this home ` yak ` then `Pair again`, its border in that label's colour (#1492) | `dlg_01_the_dialog_lists_every_relay_in_its_state`, `dlg_02_one_form_edits_a_relay_and_forget_asks_first`, `pair_09_the_dialog_pairs_names_and_pairs_again`, `loss_08_an_address_edit_and_reconnect_dial_at_once` (e2e, `tests/links_dialog.rs`) |
| LNK-04 (Fault, #2068): a PIN of 7 or 9 characters or with a letter, and a missing address, are refused before anything is dialled, the form kept; while a pairing runs typing, Escape, the jump, the palette and the dialog's own keys do nothing and exit works; relays that suggest `local` and an empty name are remembered as `relay` and `relay-2`, and Escape keeps the suffixed name | `lnk_04_a_bad_pin_or_no_address_is_refused_before_anything_is_dialled`, `lnk_04_only_exit_acts_while_a_pairing_runs`, `lnk_04_a_relay_that_suggests_local_or_nothing_is_named_relay` (e2e, `tests/link_pairing.rs`) |
| LNK-08 (Fault, #2068): each reason a relay gives for ending a link, and none, raises one toast in its label's colour; a disconnect, a forget, a failed redial, a link coming back and a pairing raise none; the store notice's toast is in the notice's colour and is not queued twice; none rings the bell | `lnk_08_each_loss_raises_one_toast_and_nothing_else_does`, `lnk_08_the_store_notice_is_a_toast_and_is_not_queued_twice` (e2e, `tests/link_toasts.rs`) |
| LNK-01 (Monitor, #2068): the dialog does not open over the palette, the sessions list, the annotations editor, the key bindings screen or the Delete confirmation; it opens over a session, which is not viewed meanwhile, and with the small drawer focused, and Escape goes back to each; the jump closes it first; exit works | `lnk_01_the_dialog_does_not_open_over_another_modal_element`, `lnk_01_escape_the_jump_and_exit_leave_the_dialog` (e2e, `tests/links_open.rs`) |
| INP-01, INP-02, TRM-02 (Monitor), COM-04 (Monitor, typed), EXT-03 (Monitor, Ctrl+C): typed bytes reach the selected session exactly, binary, invalid UTF-8 and Ctrl+C included; one literal prefix for a doubled one, both bytes for e, f, w, J and Ctrl+T, which no command binds, nothing for Ctrl+F, replies and reports; identical when split into ten reads; cursor and keypad keys follow the application's modes and the host keypad follows it | `typed_bytes_reach_the_selected_session_exactly_however_reads_split` (e2e) |
| INP-01 (Monitor, live and too-small screens), spec #73 Routing: Ctrl+B and Ctrl+G from a live session, their keys never reach it; on a too-small host input is discarded, never buffered, Ctrl+G still opens the large sessions drawer and prefix+x still exits | `global_actions_work_from_live_and_too_small_screens_and_input_is_never_buffered` (e2e) |
| INP-02 (Monitor, Escape; owner decisions on #105, #106, #109 and #2385): a cursor key or a mouse report split right after its Escape, its rest within 20 ms, or a cursor key split after its introducer closes no drawer or dialog; a lone Escape closes the topmost after 20 ms, with no other key; Escape then a key in one read closes the drawer or dialog and the key reaches the session, painted first | `a_lone_escape_closes_a_drawer_or_dialog_and_a_split_sequence_does_not` (e2e), `inp_02_a_lone_escape_closes_the_topmost_modal_after_20_ms`, `inp_02_a_sequence_whose_rest_comes_in_time_closes_nothing`, `inp_02_an_escape_waits_through_a_resize_and_a_key_ends_its_wait` (`../climon2-monitor-tui/src/interface/input.rs`), `inp_02_one_key_cut_too_long_drops_no_draft` (`../climon2-monitor-tui/src/interface/annotations.rs`), `only_closing_the_last_modal_reveals_the_canvas` (`../climon2-monitor-tui/src/interface/modals.rs`) |
| Spec #73 exit (owner decisions on #109 and #118): keys read with prefix+x reach the session before shutdown; a stuck session holds exit at most the operation deadline, inside the shutdown deadline; EXT-02 and EXT-04 (#118): its connection failing during shutdown with no confirmed Leave exits 125 naming it | `typed_bytes_reach_the_selected_session_exactly_however_reads_split`, `a_stuck_session_cannot_hold_exit_beyond_the_operation_deadline` (e2e); `stopping_waits_for_accepted_input_at_most_the_operation_deadline` (`src/supervisor.rs`) |
| COM-03 (Monitor, queue full), COM-04 (Monitor, chunks): a refused chunk is shown with the bytes not sent, earlier input accepted; only accepted input arrives | `a_full_input_queue_is_shown_and_only_accepted_input_arrives` (e2e) |
| INP-03 (Monitor), COM-04 (Monitor, paste cases): pastes exact, binary, prefix commands, nested and broken markers included, with application markers only while it has bracketed paste on, off and on again; a pending prefix as one literal before the paste, none pending after it; markers split across reads | `pastes_reach_the_selected_session_exactly_with_markers_only_when_it_asks` (e2e) |
| INP-03 (Monitor, Fault; owner decision on #111), COM-04 (Monitor, paste chunks): a paste refused partway shows `Paste truncated`, its later read is discarded, and the application gets the start marker, whole chunks and the end marker before the next key | `a_paste_refused_partway_is_truncated_and_its_application_gets_the_end_marker` (e2e) |
| INP-04 (Monitor, Fault): revocation in the middle of a paste (the rest discarded even once ready again after a hand-back), revocation with a prefix pending (the take-control key then takes control), a new restoration from a host resize in the middle of a paste (the end marker once that restoration is ready, before later keys; owner decision on #111), and a too-small host in the middle of a paste (the end marker at once; the rest discarded once there is room again) | `a_target_change_discards_the_rest_of_a_paste_and_a_pending_prefix` (e2e) |
| INP-04 (Monitor, Fault: disconnect): the selected session's daemon killed with a prefix pending discards the prefix, so the next key is no exit and reaches no other session | `a_disconnect_discards_a_pending_prefix` (e2e) |
| INP-05 (Monitor: application, chrome and large sessions drawer cases), INP-04 (Monitor: a modal in the middle of a gesture): clicks, a drag onto the top row and the wheel translated; a gesture begun on the top row stays local; the large sessions drawer opening mid-drag discards the rest; selector clicks reach no application; single-byte encoding; reporting off | `mouse_events_reach_the_application_translated_and_keep_their_gesture` (e2e) |
| INP-05 (Monitor; owner decision on #111): the host mirrors the application's mouse tracking level (1003, 1000), back to the monitor's own (1002) while the application reports nothing, the large sessions drawer covers it or another client's takeover has it, and again once it takes input | `the_host_mirrors_the_application_mouse_tracking_level` (e2e), `the_host_mouse_tracking_is_written_when_it_changes` (`../climon2-monitor-tui/src/screen/mod.rs`) |
| FOC-01 (Monitor: application focus): focus follows menus, host focus and switching, once per change, the current focus once when reporting is enabled | `application_focus_follows_selection_menus_and_host_focus_once_each` (e2e) |
| FOC-02 (Monitor; owner decisions on #111): a host that never reports focus leaves sessions usable, and a session without `focus-v1` shows nothing about it in its top row | `without_focus_support_sessions_stay_usable_and_nothing_is_shown` (e2e) |
| TRM-05 (Monitor; owner decisions on #112), FOC-01 (Monitor, history case): the wheel scrolls history a row a notch while the application does not report the mouse, `History` in the control slot, the cursor hidden out of view; output keeps the view anchored; typing returns it live and reaches the application with no focus change from scrolling; at the oldest row of an untruncated history no notice; 210 rows with 200 kept evict the anchor to the notice above the oldest kept row, one notch down leaving it; on the alternate screen the wheel sends nothing, then cursor keys (normal, then application cursor mode) with alternate scroll on; no native host scrollback | `the_wheel_scrolls_anchored_history_and_typing_returns_live` (e2e) |
| TRM-06 (Monitor; owner decision on #112): a label as wide as the status bar is whole, every other item dropped, and one a cell longer truncated with `…`; a wide character crossing the limit leaves a blank; combining marks stay with their base; an empty title keeps the latest nonempty one; a status change does not move the label | `overflowing_titles_are_truncated_statically_with_an_ellipsis` (e2e) |
| TRM-01 (Monitor; #108's note on #112): each underline style, cursor shape and blink, a hidden cursor, the 1049 alternate screen entered and left with the normal screen and cursor restored, and a synchronized update spanning two writes shown whole | `underline_styles_cursor_styles_screens_and_synchronized_updates_reach_the_host` (e2e) |
| TRM-04 (Monitor): under continuous output, resizes to a narrower host, one too small and back show only coherent frames (the last frame clipped or padded, `Terminal too small` alone, the session at its new size), and the session gets each size sent and none while too small | `resizes_under_continuous_output_show_only_coherent_frames` (e2e) |
| TRM-04 (Fault, #2069): of every frame written to the host, none shows a line of a restoration superseded or cut off by a lost connection, nor half of one still arriving: the last whole one stays until the next completes; scrolled through, the history is then the new restoration's lines alone | `trm_04_a_superseded_or_partial_restoration_is_never_drawn_and_history_is_replaced` (e2e, `tests/monitor/under_fault.rs`) |
| INP-01 (pure input-router supplement): the global actions with default and custom prefixes; a doubled prefix; unknown suffixes; a lone prefix waits | `the_prefix_and_a_prefix_commands_key_run_the_command`, `a_doubled_prefix_is_one_literal_prefix`, `an_unknown_suffix_is_the_prefix_and_that_key`, `a_lone_prefix_waits_indefinitely` (`../climon2-monitor-tui/src/router/mod.rs`) |
| INP-02 (pure input-router supplement): every split routes identically, and sends an application the same bytes even with a released Escape; a split cursor key is never an Escape; Escape and a key; a lone Escape waits for the next byte, and one bound for an application is released at once, once, never as or after a prefix; Ctrl+[ as the prefix; broken and overlong (64 and 65 bytes) sequences; cursor and keypad encodings | `every_split_of_the_reads_routes_identically`, `a_split_cursor_key_is_never_an_escape`, `escape_and_a_key_in_one_read_are_escape_then_that_key`, `a_lone_escape_waits_for_the_next_byte` (`../climon2-monitor-tui/src/router/scan.rs`), `a_lone_escape_for_an_application_is_released_at_once` (`../climon2-monitor-tui/src/router/mod.rs`), `an_application_receives_the_same_bytes_for_every_split` (`../climon2-monitor-tui/src/router/encode.rs`), `with_escape_as_the_prefix_bare_escape_waits_and_alt_keys_are_actions` (`../climon2-monitor-tui/src/router/mod.rs`), `a_broken_sequence_is_its_bytes`, `an_overlong_sequence_is_discarded` (`../climon2-monitor-tui/src/router/scan.rs`), `cursor_keys_follow_the_application_cursor_mode`, `keypad_keys_follow_the_application_keypad_mode` (`../climon2-monitor-tui/src/router/encode.rs`); `the_host_keypad_mode_is_written_when_it_changes` (`../climon2-monitor-tui/src/screen/mod.rs`) |
| TRM-02, INP-03, INP-05, FOC-01 (pure input-router supplement): replies, mouse and focus reports and pastes are never keys and never complete a pending prefix; a paste discards one, as a prefix it begins after | `replies_reports_and_pastes_are_never_keys`, `mouse_and_focus_reports_never_complete_or_clear_a_pending_prefix`, `a_paste_discards_a_pending_prefix_and_leaves_none` (`../climon2-monitor-tui/src/router/scan.rs`) |
| INP-03 (pure input-router supplement): pasted bytes exact, binary and broken end markers included, however reads split; each read's part, holding back only what may begin the end marker | `pasted_bytes_are_exact_however_reads_split`, `each_read_brings_its_part_of_a_paste` (`../climon2-monitor-tui/src/router/scan.rs`) |
| INP-04 (pure supplement): a target change discards a pending prefix; a gesture whose owner stops taking input is discarded through its release; a bracketed paste cut short owes its end marker once under the current authority of the same control period, never after it (owner decision on #111) | `a_target_change_discards_a_pending_prefix` (`../climon2-monitor-tui/src/router/mod.rs`), `a_gesture_whose_owner_stops_taking_input_is_discarded_through_its_release` (`../climon2-monitor-tui/src/mouse.rs`), `a_cut_paste_owes_its_end_marker_under_the_current_authority` (`src/terminal.rs`), `a_closing_part_ends_a_cut_paste_under_the_current_authority` (`../climon2-embed/src/stream.rs`) |
| INP-05 (pure supplement): SGR reports parsed, malformed ones not; clicks translated below the top row at the edges and one past; gesture ownership; the events each reporting mode asks for; SGR, UTF-8 and single-byte encodings at their limits and one past | `sgr_reports_parse_and_malformed_ones_do_not`, `a_click_inside_the_application_is_translated_below_the_top_row`, `each_gesture_keeps_the_target_its_press_found`, `an_application_receives_only_the_events_its_mode_asks_for`, `each_encoding_is_written_as_the_application_set_it` (`../climon2-monitor-tui/src/mouse.rs`) |
| INP-03, COM-03, COM-04 (pure supplement; owner decision on #111): input in chunks with every unsent byte carried; a paste exact between markers only when bracketed; a truncated paste reported once, its rest discarded, its application owed exactly the rest of the start marker and the end marker, paid when the library has room and before later input | `input_goes_in_chunks_and_a_refusal_carries_every_unsent_byte`, `a_paste_is_exact_between_the_markers_only_when_bracketed`, `a_truncated_bracketed_paste_owes_its_end_marker_and_discards_the_rest`, `a_truncated_paste_owes_only_what_its_application_lacks`, `a_paste_truncated_after_one_byte_of_its_start_marker_owes_the_rest`, `a_new_paste_waits_behind_what_an_earlier_one_owes` (`../climon2-embed/src/stream.rs`); `a_refused_paste_shows_that_it_was_truncated` (`src/terminal.rs`) |
| FOC-01, FOC-02 (pure supplement): Focus once per desire under ready authority, a newly ready restoration's current desire once, none without `focus-v1`, control or a running command; `focus-v1` lasts until the client ends; Open says whether `focus-v1` was selected; Focus and paste parts as their native requests | `focus_follows_each_new_desire_under_ready_authority_once`, `focus_support_lasts_until_the_client_ends` (`src/terminal.rs`), `opening_says_whether_focus_and_status_were_selected` (`src/supervisor/client.rs`), `focus_and_paste_parts_become_their_native_requests` (`../climon2-embed/src/instance.rs`) |
| COM-04, EXT-03 (pure input-router supplement): typed bytes reach an application exactly | `typed_bytes_reach_the_application_exactly` (`../climon2-monitor-tui/src/router/encode.rs`) |
| COM-04 (#1281): at a `request_bytes` too small for a chunk with its cost, typing, pastes and their markers go in chunks that fit; a remote session's typing is cut to the lesser of what its relay accepts and the monitor's own limits | `input_and_a_pastes_markers_go_in_chunks_that_fit_with_their_cost` (`src/supervisor.rs`), `str_01_typing_is_cut_to_what_both_the_relay_and_the_monitor_allow` (`tests/streams.rs`), `a_paste_of_a_chunk_as_large_as_the_request_queue_is_cut_to_fit` (e2e) |
| COM-03, COM-04 (pure supplement): chunks of at most `chunk_bytes`; the first refusal carries every unsent byte and consumes no request ID; a refusal is shown | `input_is_submitted_in_chunks_and_a_refusal_carries_every_unsent_byte` (`src/supervisor.rs`), `refused_input_shows_what_was_not_sent` (`src/terminal.rs`) |
| REC-01 (Monitor, Fault: transport loss), REC-02 (Monitor, Fault: full history; the tab `Disconnected · Reconnecting... · read-only history` and `Read-only` in the control slot while scheduled and while running (#1483); control asked for again after the reconnect, owner decision of 2026-12-22), COM-03 and COM-05 (Monitor: indeterminate work never replayed, a fresh attempt sent nothing old), DSC-05 (Monitor, Fault: loss keeps the selection), Enter on disconnected and unconnected Starting rows (derived) (#116) | `a_lost_connection_keeps_its_history_read_only_while_its_retry_is_scheduled`, `a_lost_connection_keeps_its_history_read_only_until_the_reconnect_takes_control` (e2e, Fault peers) |
| REC-02 (Monitor: full history under its tab, scrolled or not, no history), REC-01 (Monitor: a gone daemon and a known outcome stop retry), HDL-01 (Monitor case: `c2 kill` from another terminal), COM-06 (Monitor), DSC-05 (Monitor: every row final or gone, discovery continues), Enter on final rows (derived), global actions from the read-only screens (#116); a wheel notch on the small sessions drawer beside the read-only history scrolls the drawer, never the history (CHR-06, #1475) | `killed_and_ended_sessions_stay_read_only_and_are_never_retried` (e2e) |
| REC-01 (Monitor, Fault: missing library, repaired installation, permanently rejected protocol, visible exponential retry with jitter and cap), LIB-02 (Monitor), DSC-05 (Monitor, Fault: every row unavailable) (#116) | `failed_clients_retry_with_backoff_until_repaired_or_rejected_for_good` (e2e, Fault peers) |
| REC-01 (Monitor, Fault: contained panic), LIB-05 (Monitor: the panicking instance stays on its row) (#116) | `a_contained_panic_is_retried_on_its_own_row` (e2e, hooked only) |
| REC-01, COM-05 (pure supplement over the fake library): a failure is retried in the next generation only after the old instance is destroyed and its owner joined, with backoff doubling to the cap, from the start again after an open; permanent rejections, invalid configuration, known outcomes and unconfirmed cleanup retry nothing, scarce resources are retried, also a client the monitor stopped itself, and an Open refusal is Unavailable with the refusal; a missing library is loaded again when due, a wrong release never; a session proven gone is never retried, a retry already scheduled dropped; each loader refusal, create refusal and terminal evidence's retry class (#116) | `a_failed_client_is_retried_after_its_cleanup_in_a_fresh_generation`, `rejections_known_outcomes_and_unconfirmed_cleanup_retry_nothing`, `a_missing_library_is_loaded_again_when_its_retry_is_due`, `a_session_proven_gone_is_never_retried`, `a_scheduled_retry_is_dropped_once_its_session_is_gone`, `only_a_refusal_a_later_load_may_not_repeat_is_retried` (`src/supervisor.rs`), `a_retry_class_tells_the_row_whether_it_is_retried_or_rejected` (`src/supervisor/client.rs`), `create_refusals_and_terminal_evidence_say_whether_to_retry` (`../climon2-embed/src/instance.rs`), `only_a_refusal_a_later_load_may_not_repeat_is_retried` (`../climon2-embed/src/load.rs`) |
| REC-01 (pure supplement): the delay doubles from `retry.initial_ms` to `retry.cap_ms` (at the cap and one doubling past it), saturating; jitter over the whole spread at its ends and one past, within the cap; fresh random values (#116) | `the_delay_doubles_from_its_start_to_its_cap`, `jitter_spreads_each_delay_either_way_within_the_cap`, `each_random_value_is_fresh` (`src/supervisor/backoff.rs`) |
| REC-02 (pure supplement): rows keep recovery through a retry's Starting, never a first start; a reconnect clears recovery and the old stale status (#107's review); rejection replaces retrying; a gone session stops recovery for good, not for connected or final rows; the last applied content is retained read-only across generations, none before one; only rows neither connected nor final show it; the take control screen, history, or no content over what recovery does; the diagnostic; the wheel scrolls read-only history on its normal screen only; a gone session says so in its error slot over its terminal's own error, such as a request its lost connection cancelled (#116) | `recovery_follows_a_lost_client_until_it_reconnects_or_its_session_is_gone` (`src/registry.rs`), `the_last_applied_content_is_retained_read_only` (`src/terminal.rs`), `a_selected_row_without_a_view_shows_the_take_control_screen_its_history_or_no_content`, `only_a_row_neither_connected_nor_final_shows_its_retained_history`, `a_gone_session_says_so_in_its_error_slot_over_a_cancelled_request` (`src/session.rs`), `the_wheel_scrolls_read_only_history_only_on_its_normal_screen` (`../climon2-monitor-tui/src/interface/input.rs`), `a_lost_session_shows_its_history_or_what_its_recovery_does` (`../climon2-monitor-tui/src/screen/frame.rs`) |
| NOT-03 (Monitor and Fault), DRW-10 (Monitor: the jump from the large sessions drawer, #858), INP-01 (Monitor: Ctrl+F from the empty, large sessions drawer, help, take control screen and live screens), STA-08 (Monitor, jump case): the newest connected attention chosen at the keypress, overlays closed, control taken only when not held and nothing taken from a client that controlled the session since this monitor left it (the take control screen, unacknowledged, until the take-control key; ADR 0019), acknowledged once ready; acknowledged and disconnected rows never chosen; with none, `No sessions need attention` in the body for 3 seconds, or the top row's error slot with the selection kept | `ctrl_f_jumps_to_the_newest_connected_attention_and_acknowledges_it_once_ready` (e2e) |
| STA-08 (Monitor: acknowledgement timing), DRW-03 (Monitor, acknowledgement case), FOC-01 (Monitor, viewing cases), NOT-03 (deferred acknowledgement cancelled), INP-01 (Ctrl+F from history and too-small screens): visibility, closing help and host focus-in never acknowledge; closing the large sessions drawer while the host is unfocused or the view scrolled back acknowledges only once focus returns or the view is live; a modal opening cancels a deferred acknowledgement; Ctrl+F on a too-small host acknowledges once there is room, from history once live | `acknowledgement_waits_until_viewed_and_closing_help_or_focus_in_never_acknowledges` (e2e) |
| DRW-03 and STA-08 (Monitor, close case): closing the large sessions drawer back to a covered session that needs attention acknowledges it once ready | `status_keeps_updating_for_background_covered_and_revoked_rows` (e2e) |
| NOT-04 (Contract and Monitor): exact root OSC 7501 bytes, the initial state and each aggregate change only, disconnected rows not counted, no session report or bell forwarded, the root clear on exit; the host's title pushed first, set to the count initially and at each change only, and restored last (#1504); every released scenario checks the host heard only those | `the_host_hears_the_attention_state_once_per_change_and_the_clear_on_exit` (e2e); `assert_host_reports` in every `assert_released` |
| NOT-04 (Monitor, #1504), a host without a title stack: the title counts, never becomes the session's own, and stays `🔗 climon2` after exit | `not_04_a_host_without_a_title_stack_keeps_the_title_without_a_count` (e2e) |
| NOT-04 (pure supplement, #1504): the title's exact bytes with and without a count; what the released host hears last, also when no report was made | `not_04_the_hosts_title_counts_the_sessions_needing_attention` (`../climon2-monitor-tui/src/title.rs`), `not_04_the_host_is_handed_the_report_then_the_title` (`../climon2-monitor-tui/src/attention.rs`), `not_04_the_released_host_hears_the_clear_and_gets_its_title_back` (`../climon2-monitor-tui/src/lib.rs`), `not_04_a_started_interface_has_told_the_host_its_attention_and_title` (`../climon2-monitor-tui/src/interface.rs`), `an_unreleased_host_gets_its_keyboard_and_title_back` (`../climon2-monitor-tui/src/host.rs`) |
| NOT-04 (pure and Monitor supplement, #1905): while the host takes nothing, any number of attention changes leaves waiting only what waited before; it is then handed the newest state alone, and nothing when that is what it last heard; a state not yet handed on follows what waits as the monitor ends | `not_04_only_the_newest_state_is_handed_on_and_only_when_it_changed` (`../climon2-monitor-tui/src/attention.rs`), `not_04_a_stopped_host_is_owed_only_the_newest_attention_state` (`../climon2-monitor-tui/src/interface/reports.rs`) |
| STA-01, STA-03, STA-04, STA-05 (Monitor: representative sequences through a real daemon), INP-01 (Monitor: uppercase J and a pasted Ctrl+F are input): root `working`, `idle`, `blocked`, `done`, `error` and `clear`, OSC 133 boundaries and accepted input show the right row states | `representative_status_sequences_show_the_right_row_states` (e2e) |
| NOT-03, NOT-04 (pure supplement): the jump target by newest change then full session ID, and the count of rows needing attention (#1504), excluding acknowledged, final, disconnected and not-connected rows | `the_attention_target_is_the_newest_connected_row_needing_attention` (`src/registry.rs`) |
| NOT-03, NOT-04, STA-08 (pure supplement): host reports' exact bytes, initial state and changes only; the notice up to 3 seconds and not at them; a deferred acknowledgement submitted once viewed, kept across restorations of its period, cancelled on a context change | `the_host_hears_the_initial_attention_state_and_changes_only`, `the_notice_shows_for_three_seconds`, `a_deferred_acknowledgement_submits_once_its_target_is_viewed`, `a_deferred_acknowledgement_is_cancelled_when_its_target_context_changes` (`src/attention.rs`) |
| FOC-01, STA-08 (pure supplement): Set viewing on each change within a control period under the current authority, only with `status-v1`; a superseded Acknowledge owed again; Set viewing and Acknowledge as their native requests; Open says `status-v1` was selected | `viewing_is_reported_on_each_change_within_a_control_period`, `an_acknowledge_a_newer_restoration_superseded_is_owed_again` (`src/terminal.rs`), `viewing_and_acknowledge_become_their_native_requests` (`../climon2-embed/src/instance.rs`), `opening_says_whether_focus_and_status_were_selected` (`src/supervisor/client.rs`) |
| FOC-01, STA-08 (pure supplement; owner decision on #114, 2026-11-17): Focus and Set viewing coalesce per session: none of a kind while one is unanswered, then the latest desire once if it differs from the last sent, each kind waiting only for its own answer; a revocation keeps waiting for the answer, the end of the client does not; an Acknowledge follows only Set viewing true sent in the held control period | `focus_and_viewing_wait_for_their_answers_and_then_send_the_latest_desire`, `only_the_end_of_the_client_forgets_unanswered_focus_and_viewing`, `an_acknowledge_follows_only_viewing_true_submitted_in_the_period` (`src/terminal.rs`) |
| CTL-05, LIM-02, FOC-01, STA-08 (Monitor; owner decision on #1266): a Ready, Resize, Focus and Set viewing a relay's library refuses as full goes once another request is answered, a save among them, Resize as the latest size; typing refused is shown and not repeated; with nothing unanswered the refusal is shown and does not wait; nothing waits over the next link | `tests/refused.rs` |
| CTL-05, LIM-02, FOC-01, STA-08, REC-02 (pure supplement; #1266): the same for one terminal: a Ready only for the restoration it was for, the others under the authority held then and only if they still differ; only those four, and only for want of room; the end of the client ends the wait | `src/terminal.rs` |
| LIM-02 (pure supplement over the fake library; #1266): a refusal for want of room waits only while another request than a Kill is unanswered | `a_request_without_room_waits_only_for_another_requests_answer` (`src/supervisor.rs`) |
| NOT-03 (pure supplement): the notice in the top row's error slot before the session's own error, or in the body before the startup progress | `a_late_collection_shows_in_the_error_slot_unless_the_session_has_its_own` (`../climon2-monitor-tui/src/screen/top.rs`), `the_body_says_the_startup_progress_or_the_state_and_any_incompleteness` (`../climon2-monitor-tui/src/screen/frame.rs`) |
| NOT-01 (Monitor), NOT-02 (Monitor: the queue), INP-05 (Monitor: toast clicks), with fake daemons: a final known at the first connection never toasts; attention pending at startup toasts once with the hint, its title held and its bell rung only once written however late the host reads the startup output; six episodes in a burst show three toasts and then `More events occurred. Check sessions list`; a final learned while running toasts once without a hint; clicks only dismiss; menus toast nothing again; one bell per toast | `toasts_announce_each_episode_and_final_once_and_queue_three_then_more` (e2e) |
| STA-06 (Monitor), CTL-03 (Monitor: notifications), NOT-01 (Monitor: a final learned while viewed), NOT-02 (Monitor: shape, ellipsis, bell), TRM-03 (Monitor: toast resize): progress and incomplete OSC 99 toast nothing; OSC 9 toasts once, yellow, bottom-right, with the hint; resized to 80x25 it is 32 cells with `…`, no second bell; OSC 777 and OSC 99 within the pending episode toast nothing; a final learned while viewed never toasts, even once a menu opens; a new episode toasts again; prefix+x exits while one draws | `notifications_toast_once_per_episode_and_progress_never_does` (e2e) |
| FOC-01 (Monitor: toast cases), NOT-01 (Monitor: menu opening), INP-05 (Monitor: toast cases): attention seen while viewed toasts once the large sessions drawer opens; a covering toast defers the cancel's acknowledgement until no toast covers the session; keys reach the session under a toast; a drag begun before a toast keeps its target over it; a click on the toast only dismisses it | `a_covering_toast_stops_viewing_while_keys_and_drags_still_reach_the_session` (e2e) |
| CFG-01 (Monitor: hints and bell): with both off, no hint in the empty state, top row, large sessions drawer, take control screen or toast and no key introduction or bell, while every binding works and toasts and host reports go on | `without_key_hints_or_bell_no_hint_shows_and_no_bell_rings` (e2e) |
| KEY-13 (Contract): every key that works everywhere runs a registered command, and every command is listed once with an ID and a name | `key_13_every_key_that_works_everywhere_runs_a_registered_command` (`tests/keys.rs`) |
| KEY-11 (Contract, #1498): a command has one default key, but Next and Previous session; the dropped second defaults run nothing, after the prefix or not; every default Ctrl key is browser-safe, the others use Alt with an arrow or the prefix; the default keys are the keyboard design's; the byte of each default Ctrl key runs its command alone in Direct mode and after the prefix in Prefixed mode, and otherwise reaches the session | `key_11_a_command_has_one_default_key`, `key_11_the_dropped_second_defaults_run_nothing`, `key_11_every_default_key_is_browser_safe`, `the_default_keys_are_the_keyboard_designs` (`tests/keys.rs`); `key_11_each_default_ctrl_key_runs_its_command_in_both_modes` (`../climon2-monitor-tui/src/router/mod.rs`) |
| KEY-01 (pure input-router supplement, #851): each mode follows the routing table; a custom prefix awaits and a default equal to it is dropped; Ctrl and Alt keys follow the mode through the router | `key_01_each_mode_follows_the_routing_table`, `key_01_a_custom_prefix_awaits_and_a_default_equal_to_it_is_dropped` (`tests/keys.rs`); `key_01_ctrl_and_alt_keys_follow_the_key_mode` (`../climon2-monitor-tui/src/router/mod.rs`) |
| KEY-02 (pure supplement): a letter names its key and Shift is another binding; a saved entry takes its key from a default; an element's own keys act only inside it | `key_02_a_letter_names_its_key_and_shift_is_another_binding`, `a_saved_entry_takes_its_key_from_a_default`, `an_elements_own_keys_act_only_inside_it` (`tests/keys.rs`) |
| KEY-04, KEY-05 (pure supplement): under a modal element only exit, the jump and its own commands act; a session command acts on the highlighted row with the drawer focused, else the selected session, and with none says `No session selected`; next and previous select the neighbouring row | `key_04_only_exit_the_jump_and_an_elements_own_commands_act_under_it`, `key_05_a_session_command_acts_on_the_highlighted_row_or_the_selected_session`, `an_elements_commands_need_it_open_and_take_control_its_screen` (`src/command.rs`); `key_05_with_no_session_a_session_command_is_unavailable`, `next_and_previous_session_select_the_neighbouring_row` (`tests/keys.rs`) |
| KEY-06, KEY-12 (supplement, the registry's part): keys spelled for the mode, the prefix `Ctrl+]` as `Ctrl+5` | `keys_are_spelled_for_the_mode_and_the_prefix_as_a_digit` (`tests/keys.rs`) |
| KEY-08, SET-08 (supplement, #853, #959): saved entries replace the defaults; a single key string is a one-key list; bad entries, a broken file and shared keys fall back with one notice; a saved prefix key is dropped; a file saved before #1498 changed the defaults keeps its meaning; captures, deletes and resets are saved, keep comments and unknown entries, and survive a restart; a replaced key leaves the command that had it; keys that may not work everywhere are marked; the commands fall into six groups (#1501), and a search keeps the palette's order within each | `saved_entries_replace_the_defaults`, `set08_bad_entries_fall_back_with_one_notice`, `set08_a_broken_file_counts_as_missing`, `set08_a_file_saved_before_the_defaults_changed_keeps_its_meaning`, `key_08_changes_are_saved_and_survive_a_restart`, `key_09_a_replaced_key_leaves_the_command_that_had_it`, `key_08_keys_that_may_not_work_everywhere_are_marked`, `key_08_the_commands_fall_into_six_groups` (`tests/bindings.rs`), `key_08_the_best_match_comes_first_in_its_group` (`tests/palette.rs`) |
| SET-07, SET-08 (supplement, #975): a later release's version, fields, unknown command and unbindable entry survive a write of another command byte for byte; an unknown or retired command's entry is ignored without a notice and takes no key; a reset removes an ignored entry, and a reset of every command keeps unknown ones; a file that counts as missing is kept as a new backup; `bindings` written inline, dotted or as tables is still changed | `set07_a_later_releases_file_survives_a_write_byte_for_byte`, `set08_an_unknown_or_retired_commands_entry_is_ignored`, `set08_a_reset_removes_an_ignored_entry`, `set08_a_file_that_counts_as_missing_is_kept_as_a_backup`, `set07_entries_written_another_way_are_still_changed` (`tests/bindings.rs`) |
| SET-08 (Monitor supplement, #975): the saved key bindings file's first problem is one notice toast; Reset and Reset all remove an ignored entry from the screen | `set08_the_saved_key_bindings_files_problem_is_one_toast` (`../climon2-monitor-tui/src/interface/notices.rs`); `set08_an_ignored_entry_can_be_reset` (`../climon2-monitor-tui/src/bindings.rs`) |
| KEY-13 (Contract, #975): the keyboard documentation lists exactly the registered commands, with their IDs, names and default keys | `key_13_the_keyboard_documentation_lists_every_command` (`tests/keys.rs`) |
| WKEY-03 (Library supplement, #1320): a key named in the file's text is refused, asks first or binds with its notes exactly as a key a host sent | `wkey_03_a_named_key_is_checked_as_a_sent_key_is` (`tests/bindings.rs`) |
| WKEY-06 (Library supplement, #1320): whether a command can run, and why not, for the session a consumer names, one no longer listed counting as none; every command listed in the palette's order with its answer | `wkey_06_a_command_is_available_for_the_session_a_consumer_names`, `wkey_06_the_library_lists_every_command_with_why_it_cannot_run` (`tests/keys.rs`) |
| KEY-09, SET-03 (Library, pure, #853): a captured key is refused with its reason (the prefix, a kept key, `Ctrl+Alt`, `Alt+Shift+O`, take control, outside the vocabulary), an Alt key and a legacy host's Ctrl key are noted, and `Shift` with a letter is a prefix command; a decoded key is checked as its name would be | `key_09_captured_keys_are_refused_with_their_reasons_or_noted` (`tests/bindings.rs`); `a_decoded_key_is_checked_as_its_name_would_be` (`../climon2-core/src/keys/key.rs`) |
| KEY-09, SET-08 (supplement): a key no other command holds leaves the file's other entries byte for byte; a file with no `bindings` changes no key and is no mistake | `key_09_a_free_key_leaves_the_other_entries_as_written`, `set08_a_file_without_bindings_changes_no_key` (`tests/bindings.rs`) |
| KEY-08, KEY-09, SET-08 (pure supplement, #1501): moving changes no key and stops at the last command; Shift+Tab reaches Confirm; a short, a narrow and a chrome-off screen; keys in full only when cut; the kitty-only warning; where the prompt and a confirmation are; a failed save outranks a captured key's notes | `key_08_moving_changes_no_key_and_stops_at_the_last_command` (`../climon2-monitor-tui/src/bindings.rs`); `key_08_shift_tab_moves_the_focus_to_confirm`, `set08_a_failed_save_outranks_a_captured_keys_notes` (`../climon2-monitor-tui/src/bindings/capture.rs`); `key_08_only_a_lone_kitty_key_says_the_palette_alone_reaches_it`, `key_08_a_short_host_shows_the_highlighted_row_within_its_area`, `key_08_keys_are_shown_in_full_only_when_cut`, `key_09_the_screen_says_where_the_prompt_and_a_confirmation_are`, `key_08_a_confirmation_with_chrome_off_has_a_heading_row`, `key_08_a_confirmation_on_a_narrow_host_still_draws` (`../climon2-monitor-tui/src/bindings/draw.rs`) |
| KEY-08, KEY-09 (Monitor, pure, #853, #1501): the screen's title, search, columns, groups, headings, markers, sources, reason line and buttons, and what a short one keeps; typing, `R` and `Shift+R` included, searches; Tab, Enter, Space and clicks reach the buttons; navigation, delete, reset one and all with a confirmation; while a key is captured neither the search nor a button takes one; capture with refusals, a paste ignored, Escape cancelling and replacement asking with Cancel focused; a saved file's problem and a failed save shown; the router hands every key on while capturing; a captured key acts at once | `key_08_the_screen_lists_every_command_by_group`, `key_08_the_search_filters_the_list_under_its_headings`, `key_08_a_heading_and_the_highlight_cross_the_list`, `key_08_the_cursor_is_in_the_search_while_it_has_the_keys`, `key_08_a_short_screen_keeps_the_part_that_has_the_keys` (`../climon2-monitor-tui/src/bindings/draw.rs`), `key_08_the_highlighted_row_shows_its_keys_and_reasons_in_full`, `key_08_what_is_typed_searches`, `key_08_tab_and_clicks_reach_the_buttons`, `key_08_delete_and_reset_one_and_all_are_saved`, `set08_problems_and_failed_saves_show_on_the_screen` (`../climon2-monitor-tui/src/bindings.rs`), `key_09_capture_refuses_with_reasons_and_asks_before_replacing`, `key_09_the_search_and_the_buttons_take_no_key_of_a_capture` (`../climon2-monitor-tui/src/bindings/capture.rs`), `key_08_a_heading_is_on_a_band_or_underlined` (`../climon2-monitor-tui/src/theme.rs`), `key_08_keys_and_pastes_edit_the_query` (`../climon2-monitor-tui/src/query.rs`); `while_capturing_every_key_goes_on_as_sent` (`../climon2-monitor-tui/src/router/mod.rs`); `a_key_captured_on_the_key_bindings_screen_acts_at_once` (`../climon2-monitor-tui/src/interface/modals.rs`) |
| KEY-08, SET-08 (Monitor, #853): Ctrl+B opens the key bindings screen with the saved file's problem; a key captured for exit acts at once, is saved with every other byte of a later release's file kept (#975), and survives a restart | `key_08_a_rebinding_survives_a_restart` (e2e, `tests/keys.rs`) |
| SET-08 (Fault, #2068): the key bindings screen says why a key was not saved: the file could not be read at the start, or at the save, or no backup of it can be kept (Linux), with an earlier backup or none; the key holds for the run and the file is left as it was | `set_08_the_screen_says_why_no_key_is_saved_after_an_unreadable_start`, `set_08_the_screen_says_why_a_key_was_not_saved`, `set_08_the_screen_says_a_backup_could_not_be_kept` (e2e, `tests/bindings_unsaved.rs`) |
| KEY-08, KEY-09 (Monitor, #1501): the packaged monitor's key bindings screen opens on its search, filters under bright headings on a band, and changes, removes, resets one and all and closes by its buttons, each change saved | `key_08_the_screen_is_searched_and_its_buttons_act` (e2e, `tests/keys.rs`) |
| KEY-08, KEY-09 (Monitor, #854): the key bindings screen says Legacy keys on a host that answers no `CSI ? u` and Enhanced keys on a kitty host; on a kitty host a capture gets the key the host names (Ctrl+Shift+S, Alt+X, Escape cancelling) | `key_08_the_key_bindings_screen_says_whether_keys_are_enhanced` (e2e, `tests/host_queries.rs`); `key_09_a_capture_on_a_kitty_host_gets_the_key_the_host_names` (`../climon2-monitor-tui/src/router/kitty.rs`); `key_09_a_kitty_host_captures_the_key_it_names` (`../climon2-monitor-tui/src/bindings/capture.rs`) |
| KEY-06 (Monitor), KEY-01 (Monitor, Ctrl+G): prefix+2 and prefix+1 switch the mode at once, shown in the top row, saved across a restart; Ctrl+G opens the session list or reaches the session by mode | `key_06_the_key_mode_switches_at_once_and_is_kept_across_a_restart` (e2e, `tests/keys.rs`) |
| KEY-02 (Monitor, #2071): `r` and `Shift+R` saved for two commands each run their own, shown as `R` and `Shift+R`; `j` and `J`, bound to nothing, reach the session with the prefix; `R` and `r` saved for two commands are one shared key, which the key bindings screen says, and both commands have their defaults | `key_02_a_letters_two_spellings_are_one_key_and_shift_makes_another` (e2e, `tests/labels_keys_settings.rs`) |
| KEY-12 (Monitor, #2071): the prefix set as `Ctrl+]`, `Ctrl+^` or `Ctrl+_`, or as `Ctrl+5`, `Ctrl+6` or `Ctrl+7`, is one key and shows as its digit in the first-run toast, the palette hint, the palette, the `No command on` notice, the key bindings screen and the drawers-hidden notice, its bracket spelling nowhere | `key_12_the_prefix_shows_as_its_digit_however_it_is_set` (e2e, `tests/labels_keys_settings.rs`) |
| KEY-11, KEY-01 (default keys), KEY-05 (drawer focused): each default Ctrl key runs its command alone in Direct mode and after the prefix in Prefixed mode, and reaches the session the other way round; with the small drawer focused the prefix twice, and in Direct mode the prefix then a bound key, still reach the session | `climon2-e2e` `tests/keys.rs`: `key_11_each_default_runs_its_command_in_both_modes` |
| KEY-14, KEY-01, KEY-04, KEY-09, SET-03 (supplement, #1499): in both key modes the prefix then `Tab` or `Shift+Tab` is Focus next or previous area, and either alone goes to the session; under a dialog both are unavailable, from the annotations editor available; their keys are fixed: no key is captured for them, none removed, and a saved entry for one is ignored; `Tab` and `Shift+Tab` are refused in capture and in `keybindings.toml` with `Tab moves between areas` and `Shift+Tab moves between areas`, the file's other entries keeping their meaning | `key_01_each_mode_follows_the_routing_table`, `keys_are_spelled_for_the_mode_and_the_prefix_as_a_digit` (`tests/keys.rs`); `key_14_the_focus_commands_keys_are_fixed`, `set08_bad_entries_fall_back_with_one_notice`, `key_09_captured_keys_are_refused_with_their_reasons_or_noted`, `wkey_03_a_named_key_is_checked_as_a_sent_key_is` (`tests/bindings.rs`); `key_04_only_exit_the_jump_and_an_elements_own_commands_act_under_it` (`src/command.rs`); `tab_and_shift_tab_are_kept_for_moving_between_areas` (climon2-core) |
| KEY-14, KEY-04, KEY-01, CHR-11, CTL-02 (pure and Monitor supplement, #1499): the focus commands open, restore or show the small drawer with the keys, saving the cleared collapse and resizing once, and give the keys back; they do nothing under each dialog, form and confirmation; the palette opens over the key bindings screen, but not over its capture or confirmation; the palette and that screen show the keys as fixed; Tab is told from `Ctrl+I` on a kitty host, and is the prefix or the take-control key where that is `Ctrl+I` | climon2-monitor-tui: `key_14_the_focus_commands_give_the_small_drawer_the_keys_and_back`, `key_14_prefix_tab_brings_hidden_drawers_back_with_the_small_one`, `key_04_the_focus_commands_do_nothing_under_a_dialog`, `key_04_the_palette_opens_over_the_key_bindings_screen`, `key_14_a_focus_commands_key_cannot_be_changed`, `key_07_the_palette_is_an_untitled_dialog_of_twelve_entries`, `key_01_a_kitty_host_tells_tab_from_ctrl_i`, `key_01_tab_is_the_prefix_ctrl_i`, `ctl_02_tab_is_the_take_control_key_ctrl_i` |
| KEY-14, DRW-09, DRW-12, KEY-05 (Monitor supplement, #1479, #1480, #1499): on a narrow host prefix `Tab` clears the saved collapse and the drawer stays folded; the collapse and focus commands share the saved collapse; a key sent on reaches the session past the focused drawer | `key_14_on_a_narrow_host_prefix_tab_clears_the_collapse_and_the_drawer_stays_folded`, `drw_12_the_collapse_command_and_the_focus_commands_share_the_saved_collapse` (`../climon2-monitor-tui/src/interface/focus.rs`); `key_05_a_key_sent_on_reaches_the_session_past_the_focused_drawer` (`../climon2-monitor-tui/src/interface/input.rs`) |
| KEY-14, DRW-09, DRW-13 (Monitor, #1499 with #1480 and #1481): on an 8-row host with five sessions and a collapsed drawer, prefix `Tab` at 89 columns gives the drawer the keys and clears the saved collapse, still shown collapsed and the session not resized; at 120 columns it is small with one-line rows; prefix `Shift+Tab` gives the keys back | `key_14_prefix_tab_on_a_narrow_and_a_short_host` (e2e, `tests/collapsed_drawer_hosts.rs`) |
| KEY-14 (from the session), KEY-01, KEY-05 (Monitor, #1499): in both key modes prefix `Tab` and prefix `Shift+Tab` give the small drawer the keys from collapsed, last used large and every drawer hidden, clearing the saved collapse for `Ctrl+S` and a restart, and give them back; the session receives neither | `key_14_prefix_tab_gives_the_small_drawer_the_keys_whatever_it_was` (e2e, `tests/collapsed_drawer.rs`) |
| KEY-04, KEY-09, KEY-14, SET-03, CHR-11 (Monitor, #1499): a saved entry with `Tab` is ignored with its reason beside one that holds; the palette opens over the key bindings screen; `Tab` and `Shift+Tab` are refused in a capture; under each dialog the focus commands do nothing and reach no session | `key_04_the_focus_commands_wait_under_a_dialog_and_tab_is_never_bound` (e2e, `tests/keys.rs`) |
| KEY-14, ANN-04, DRW-05 (Monitor, #1500): in both key modes, with chrome on and off, the focus commands go session, drawer, editor and round, and from the editor back to the drawer; `Tab` from the note and `Shift+Tab` from the name go on to the drawer, and from it into the name and the note; the field left is saved; the session's program reads one focus-out and one focus-in a round, and no `Tab`; attention is acknowledged as the keys come back | `key_14_the_keys_go_round_the_areas_and_tab_walks_the_stops` (e2e, `tests/annotations_focus.rs`) |
| KEY-14, ANN-04 (Monitor, #1500): with the drawer closed `Tab` and `Shift+Tab` wrap in the editor and prefix `Shift+Tab` gives the session the keys, from which it opens the drawer beside the editor; a collapsed drawer takes the keys from the editor collapsed and widens only from the session | `key_14_the_editor_passes_a_closed_drawer_and_leaves_a_collapsed_one` (e2e, `tests/annotations_focus.rs`) |
| KEY-14, ANN-04, ANN-08 (pure and Monitor supplement, #1500): the areas and stops in turn, both ways; the drawer highlights the session edited, and the editor then has the keys on the selected one; a drawer closed, hidden or without a row is passed; the keys go once the save is answered, any key meanwhile changing nothing; the row edited comes in sight, and a drag of the border ends; a draft that cannot be saved keeps them from the focus commands, `Tab`, `Shift+Tab` and Enter | `key_14_the_keys_go_round_the_areas_and_tab_round_the_stops`, `key_14_the_drawer_has_the_keys_on_the_session_edited`, `key_14_the_editor_passes_a_drawer_that_does_not_show`, `key_14_a_field_that_cannot_be_saved_keeps_the_keys`, `key_14_the_drawer_has_the_keys_once_the_save_is_answered`, `key_14_the_drawer_brings_the_session_edited_in_sight` (`../climon2-monitor-tui/src/interface/focus.rs`); `ann_04_tab_from_the_note_and_shift_tab_from_the_name_end_the_stops`, `ann_04_the_keys_go_on_to_the_drawer_once_the_field_is_saved`, `ann_08_tab_and_enter_keep_a_draft_that_cannot_be_saved` (`../climon2-monitor-tui/src/annotations/keys.rs`); `keys_move_the_highlight_without_wrapping_or_switching` (`../climon2-monitor-tui/src/drawer/keys.rs`); `key_14_a_key_that_moves_the_focus_ends_a_drag` (`../climon2-monitor-tui/src/drawer/mouse.rs`) |
| KEY-15 and CHR-02 (pure supplement, #1482): the prefix waits from its press until the next key, a doubled prefix or a target change; the key mode's slot is then the bold cue at its own width, over the bar's tint or reversed with it; a narrowing header drops the hint once the error does not fit whole, then the clipped error, what follows the links slot's marks and the marks, then the key mode, control and status, the cue giving up the mode's name instead and never going, the label cut last; with `tui.status_bar.items` the others go from the end and the cue stays, in exactly its cells when its width is set | `a_lone_prefix_waits_indefinitely`, `a_target_change_discards_a_pending_prefix` (`../climon2-monitor-tui/src/router/mod.rs`), `key_15_a_target_change_ends_the_wait_for_the_prefixs_key` (`../climon2-monitor-tui/src/interface.rs`), `chr_02_too_narrow_a_header_drops_the_hint_the_error_then_the_links`, `key_15_the_cue_never_goes_from_a_narrow_header`, `key_15_a_listed_key_mode_shows_the_cue_and_stays`, `key_15_the_cue_is_bold_in_the_bars_own_look`, `chr_02_an_item_of_one_cell_keeps_its_place` (`../climon2-monitor-tui/src/screen/status/row.rs`) |
| KEY-15 and CHR-02 (Monitor, #1482): with chrome on and off, in both key modes, the slot says `Direct · prefix…` or `Prefixed · prefix…` in bold from the prefix's press until a command's key, an unbound key or the prefix again; on a 24-column host the header is the label and `prefix…`; with every drawer hidden nothing says it | `key_15_the_band_says_the_prefix_waits_for_its_key` (e2e, `tests/keys.rs`) |
| KEY-07 (supplement): ordered-subsequence matching ignoring case with the letters it used, a closer match scoring higher; with a query, score order with table-order ties; with none, recent commands first, then table order | `key_07_the_matcher_finds_the_query_in_order_ignoring_case`, `key_07_a_closer_match_scores_higher`, `key_07_matches_sort_by_score_with_ties_in_table_order`, `key_07_an_empty_query_lists_recent_commands_first` (`tests/palette.rs`) |
| KEY-07 (pure supplement, #852, #1484): the untitled dialog, at most 72 cells wide and centred on its full height so that its `[ Type a command ]` field stays put while the list filters, a rule under the field, its line and rule gone or bare with chrome off, the field kept on a short host; 12 entries scrolling, keys right-aligned, matched letters in `palette.match`, unavailable entries italic with their reason; editing and pasting the query; Enter and a click run only what can run, on what the palette was opened over, and it comes first next time; Send next key passes one key through, on a kitty host as its legacy bytes | `key_07_the_palette_is_an_untitled_dialog_of_twelve_entries`, `key_07_the_field_stays_put_while_the_list_filters`, `key_07_a_short_host_keeps_the_field`, `key_07_the_query_matches_names_in_order_and_marks_the_letters`, `key_07_enter_runs_what_can_run_and_it_comes_first_next_time`, `key_07_twelve_entries_show_and_the_list_scrolls_to_the_highlight` (`../climon2-monitor-tui/src/command_palette.rs`), `key_07_a_click_on_an_entry_runs_it_and_elsewhere_does_nothing` (`../climon2-monitor-tui/src/command_palette/mouse.rs`); `send_next_key_passes_one_key_through_unchanged` (`../climon2-monitor-tui/src/router/mod.rs`); `key_07_the_palette_keys_and_send_next_key_work_on_a_kitty_host` (`../climon2-monitor-tui/src/router/kitty.rs`); `the_palette_runs_a_command_as_its_key_does` (`../climon2-monitor-tui/src/interface/modals.rs`) |
| KEY-07 (Monitor): Ctrl+P, after the prefix in Prefixed mode, opens the untitled palette on its field; typed, edited and pasted queries; Enter on an unavailable command does nothing; a run command acts as its key; recent commands first for an empty query; a click outside closes it and one on an entry runs it; Send next key sends a command's key to the session | `key_07_the_palette_finds_and_runs_commands` (e2e, `tests/keys.rs`) |
| KEY-07 (pure and Monitor supplement, #1489): a query that matches nothing says `No command matches` in italic, and Enter runs nothing | `key_07_the_query_matches_names_in_order_and_marks_the_letters` (`../climon2-monitor-tui/src/command_palette.rs`), `key_07_the_palette_finds_and_runs_commands` (e2e, `tests/keys.rs`) |
| KEY-07, KEY-08, DRW-03 and LNK-04 (pure and Monitor supplement, #2068): a character of two to four bytes, typed a byte at a time, split between reads or reported by a kitty host, goes whole into the palette, the key bindings screen, the sessions list's search and a links form; bytes of no character lose nothing typed after them | `key_07_typed_bytes_are_put_together_into_characters`, `key_07_bytes_of_no_character_hold_nothing_back` (`../climon2-monitor-tui/src/characters.rs`), `key_07_every_text_field_takes_whole_characters` (`../climon2-monitor-tui/src/interface/modals.rs`) |
| CLP-01 (Monitor, amended by #851 and ADR 0023): a copy toasts and nothing reaches the host until `Ctrl+Y`, which pulls the target session's copy from its daemon and writes it, says so when there is none, and does nothing over a modal element | `the_monitor_offers_each_copy_and_writes_one_only_on_the_copy_key` (e2e, `tests/clipboard.rs`) |
| CLP-02 (Monitor, ADR 0023): a monitor that starts after a copy was made toasts nothing for it and still pulls it | `a_monitor_that_starts_later_pulls_the_copy_the_daemon_holds` (e2e, `tests/clipboard.rs`) |
| CLP-01 (pure supplement, #476, ADR 0023): each record read as what it says or ignored; a toast for each newer copy, none for the copy already there unless it was made while disconnected; too-large toasts naming the limit that refused; the toast wording, never a key, never the text; sizes in bytes and KiB; a run asking and handing over the whole copy at its end, ending without asking when it cannot succeed, handing over nothing past its bounds or when refused or cut off; the newest run winning the one pull; one OSC 52 write ending in BEL, with the check notice past 600,000 bytes | `a_record_is_read_as_what_it_says_or_ignored`, `a_pull_result_names_the_copy_or_none`, `a_newer_copy_toasts_and_a_known_one_does_not`, `a_copy_already_there_toasts_only_when_made_while_disconnected`, `too_large_toasts_name_the_limit_that_refused`, `sizes_are_bytes_then_kib`, `a_run_asks_and_hands_over_the_whole_copy_at_its_end`, `a_run_that_cannot_succeed_ends_without_asking`, `a_pull_that_breaks_its_bounds_hands_over_nothing`, `a_refused_pull_ends_its_run_as_the_sessions_reach_says`, `a_lost_connection_ends_its_run_and_a_removed_session_is_forgotten`, `the_newest_run_wins_and_an_abandoned_pulls_bytes_are_discarded`, `a_second_run_for_the_same_session_is_served_by_the_pull_in_flight`, `a_run_waits_for_its_sessions_abandoned_pull_to_end`, `a_run_unfinished_after_a_second_is_fetching` (`src/clipboard/tests.rs`); `a_copy_is_one_clipboard_write_ended_by_bel`, `a_write_past_600_000_bytes_says_to_check_it` (`../climon2-monitor-tui/src/clipboard.rs`) |
| NOT-01, NOT-02, FOC-01, INP-05 (pure supplement, #115): once-per-run deduplication and viewed suppression; the three-toast queue and its overflow toast; the timings at each boundary; the hold and bell starting when the full title has been written; no title, so no bell, for a toast dismissed before it; early dismissal; drawing, colour and erasing; clockwise border order; covering, hits, clicks and dismissal over a covered canvas; wide characters at the left edge; gestures under way | `each_episode_and_final_outcome_toasts_once_unless_viewed`, `the_queue_holds_three_toasts_and_one_more_stands_for_the_rest`, `the_hold_starts_when_the_title_has_been_written`, `a_toast_dismissed_before_its_title_never_titles`, `a_dismissed_toast_ends_early_and_the_next_begins` (`src/toast.rs`), `a_toast_draws_holds_fades_and_erases_on_time`, `an_early_dismissal_erases_only_what_was_drawn`, `a_toast_draws_its_border_and_label_in_its_colour`, `the_border_runs_clockwise_from_the_top_left_corner`, `the_toast_takes_reports_outside_gestures_and_a_click_dismisses_it`, `a_wide_character_cut_by_the_toast_is_blanked` (`../climon2-monitor-tui/src/toast.rs`); `attention_episodes_and_finals_learned_while_running_are_announced` (`src/registry.rs`); `each_gesture_keeps_the_target_its_press_found` (`../climon2-monitor-tui/src/mouse.rs`) |
| DSC-02 (Monitor), LIM-06 (Monitor, start case): stalled newer starts with one start slot and a burst of one start newest first with the oldest's turn after each newer start; every session started; the large sessions drawer lists them and prefix+x exits meanwhile (#120) | `stalled_newer_starts_give_the_oldest_session_its_turn_while_the_monitor_responds` (e2e) |
| DSC-02, LIM-06 (pure supplement): newest first with ascending ID ties; the oldest's turn after exactly the burst, not before; continuous newer arrivals never starve the oldest; retries in arrival order alternate with first starts; ineligible sessions (stalled release, admission interval) keep their place and block no other (#120) | `first_starts_run_newest_first_with_ascending_id_ties`, `the_oldest_gets_a_turn_after_each_burst_of_newer_starts`, `continuous_newer_arrivals_never_starve_the_oldest`, `retries_and_first_starts_take_turns`, `ineligible_sessions_keep_their_place_and_block_no_other` (`src/supervisor/queue.rs`) |
| DSC-02 (Fault: one release stalled), Linux amendment, `deadlines.load_ms` owner decision: a FIFO-stalled load shows `library loading slowly`, never aborted; the loaded release's running client still reports, the large sessions drawer and exit respond; once the open returns the release is refused and a session created meanwhile starts (#120) | `a_stalled_release_load_is_reported_and_never_holds_up_the_monitor` (e2e); `a_slow_load_is_reported_and_never_blocks_a_loaded_release` (`src/supervisor.rs`) |
| LIM-04 (Monitor, Fault: memory), relaxed qualification (raised reservation), Awaiting resources rows (not-connected order, Enter read-only with condition and diagnostic, acquired by itself once admitted) (#120, #1963) | `a_resource_blocked_session_awaits_resources_until_capacity_is_freed` (e2e) |
| LIM-04 (Monitor, Fault: operating-system limits): the soft descriptor limit less the headroom bounds admission; raising it admits the blocked session, which is selected and so acquired (#120, #1963, Linux) | `the_operating_system_descriptor_limit_bounds_admission_until_it_rises` (e2e); `the_descriptor_headroom_below_the_os_limit_bounds_admission` (`src/supervisor.rs`) |
| LIM-04 (pure supplement): reservations at capacity and one past, for memory and descriptors; one reservation per holder (shared release counted once, raised in place, kept when a raise fails); release and load thread together or neither; freeing; configured, loader, qualified (greater) and per-instance amounts; partially started instances held until joined; a blocked session admitted once capacity is freed; the release reserved before load and raised before create at the boundary, its handle loaded once (#120) | `a_reservation_is_admitted_at_its_capacity_and_refused_one_past_it`, `each_holder_counts_once_until_freed`, `holdings_reserved_together_are_admitted_whole_or_not_at_all`, `a_release_reserves_its_configured_amount_then_the_greater_qualified_one`, `an_instance_reserves_its_share_stacks_and_descriptors` (`../climon2-embed/src/admission.rs`), `a_session_admission_cannot_reserve_is_resource_blocked_until_capacity_is_freed`, `a_release_is_raised_to_its_qualified_reservation_before_any_create` (`src/supervisor.rs`) |
| LIM-01 (Monitor), relaxed qualification: qualified workers above `resources.max_workers_per_client` and a library share too small for the qualified instance allocation rejected explicitly, at the limit and one past, before any create (#120) | `too_many_qualified_workers_is_an_explicit_rejection_before_any_create` (e2e); `too_many_qualified_workers_is_an_explicit_rejection` (`src/supervisor.rs`), `unsupported_release_requirements_are_rejected_explicitly` (`../climon2-embed/src/admission.rs`) |
| LIM-01 (Monitor): a release that needs no workers reserves no worker stack and is admitted with `resources.max_workers_per_client` at zero (#1222) | `a_release_without_workers_is_admitted_where_none_is_allowed` (e2e); `an_instance_without_workers_reserves_no_worker_stack` (`../climon2-embed/src/admission.rs`) |
| Awaiting resources rows (pure supplement): label, not-connected order by entry time kept across reasons, diagnostic, settled for the startup wait, never eligible or the attention target; loading slowly keeps Starting and awaited (#120) | `awaiting_resources_rows_are_settled_and_never_chosen` (`src/registry.rs`), `a_resource_blocked_row_is_settled_for_the_startup_wait` (`src/initial.rs`) |
| DEL-01 (Monitor: default Cancel, nothing sent on cancel, no input leaking out of the dialog, identity), DEL-02 (Monitor: removal only after definitive termination, a gone session's Remove, dismissal against rediscovery of stale metadata over two passes, a fallback that takes control (owner decision, 2026-12-22), logs kept) (#117; Remove for a gone session, owner decision on #116) | `delete_terminates_or_removes_only_the_confirmed_session` (e2e) |
| INP-01 and NOT-03 (Monitor, Delete-dialog cases: Ctrl+G and Ctrl+B inert, Ctrl+F cancels and jumps, prefix+x exits), cancelling Delete never acknowledges (confirmed scenario) (#117) | `inside_the_delete_dialog_ctrl_f_cancels_and_jumps_and_prefix_x_exits` (e2e) |
| DEL-01 (Fault: repeated Delete deduplicated, other sessions usable), DEL-02 (Fault: a rejected Kill keeps its row and error) (#117) | `a_held_kill_is_sent_once_and_a_refused_one_keeps_its_row_with_why` (e2e, Fault peers) |
| DEL-02 (Fault: a lost Kill never replayed, the passive client learns the outcome, cleanup and join before dismissal, dismissal against rediscovery of a still-answering daemon, a fallback sent one Acquire) (#117) | `a_lost_kill_is_never_sent_again_and_removal_waits_for_the_outcome_and_cleanup` (e2e, Fault peers) |
| DEL-01 (Monitor and Fault: finishing while asked switches to Remove for the same session through a reorder), DEL-02 (Fault: an already-final row's cleanup before dismissal, no Kill) (#117) | `a_session_ending_while_asked_is_only_removed_after_its_cleanup` (e2e, Fault peers) |
| DEL-01 (Fault: the dialog closes with its dropped row, retargeting nothing) (#117); EXT-02 (Monitor, Fault: a client still in its Open at exit fail-stops, naming its session) (#118) | `a_dialog_whose_row_is_dropped_closes_without_retargeting` (e2e, Fault peers) |
| DEL-01, DEL-02 (pure supplement over the fake library): one Kill through an open client or a Kill-only instance (no Open, request 2, its release loaded first), removed only after cleanup and join; a refused Kill (the client's, a Kill-only instance's or its release's) ends the Delete and restarts a held retry; a lost one never resent, learned by a passive retry; a final or gone session removed without a Kill; unconfirmed cleanup and an unanswered Kill reported (#117) | `a_confirmed_kill_removes_its_session_only_after_cleanup`, `a_refused_kill_ends_its_delete_and_a_lost_one_is_never_sent_again`, `a_final_or_gone_session_is_removed_without_a_kill_after_its_cleanup` (`src/supervisor.rs`) |
| DEL-01, DEL-02, LIM-04, LIM-05 (pure supplement over the fake library; #117 with #119 and #120): a Kill-only instance is reserved by admission and takes a start slot like any start, ahead of the queue; one admission refuses is reconsidered once per `retry.admission_ms`; a Kill takes the client's last request ID and is refused unsent after it; a Kill-only instance with no generation left refuses its Kill and frees its reservation | `a_kill_only_instance_waits_for_admission_like_any_instance`, `a_blocked_kill_only_instance_waits_out_its_admission_interval`, `a_kill_only_instance_waits_for_a_start_slot`, `a_kill_after_the_last_request_id_is_refused_unsent`, `a_kill_only_instance_without_a_generation_refuses_its_kill` (`src/supervisor.rs`) |
| DEL-01, DEL-02 (pure supplement): offers, confirmation, Terminating and Removing, refused and unconfirmed Kills, run-local dismissal; answers' verdicts and a Kill's carried result; Kill requires no family; the dialog's keys, rendering and Delete key; fallback selection and highlight (#117); a row under a Delete holding its place until it goes or the Delete fails, and counting for the attention jump and initial selection only by its status now (ST-17, ST-18; #2078) | `delete_offers_remove_once_final_or_gone_and_dismissal_is_run_local` (`src/registry.rs`), `st_17_a_terminating_row_keeps_its_place_whatever_its_session_does`, `st_17_a_terminating_row_keeps_its_place_whatever_its_link_does`, `st_17_a_failed_delete_gives_the_row_its_status_place`, `st_18_a_removing_row_keeps_its_place`, `a_held_row_counts_for_the_jump_only_while_it_needs_attention_now`, `initial_selection_goes_by_a_held_rows_status_now` (`src/registry.rs`), `answers_say_how_they_ended_and_carry_a_kills_command_result` (`src/supervisor/client.rs`), `a_kill_requires_no_family` (`../climon2-embed/src/instance.rs`), `cancel_has_the_focus_until_tab_or_the_arrows_move_it`, `the_confirmation_shows_the_label_status_and_offer_with_cancel_focused` (`../climon2-monitor-tui/src/delete.rs`), `a_removed_row_falls_back_to_its_place_then_the_row_before` (`src/delete.rs`), `the_list_follows_the_highlight_and_a_delete_moves_it` (`../climon2-monitor-tui/src/drawer.rs`) |
| #74 risk proof: plain and hooked sibling binaries without nested builds | `cargo_builds_the_plain_or_hooked_monitor_binary_for_its_tests` (`tests/build.rs`, plain and hooked runs); fixtures `workspace_binaries_contain_test_hooks`; xtask `release_check_builds_unhooked_binaries_in_a_private_target` |
| #74 release checks: version, architecture and test-hook marker | xtask `version_check_rejects_a_missing_or_wrong_version_monitor`; Linux `linux_packaging_rejects_a_non_x86_64_or_hooked_monitor`; macOS `binary_check_rejects_a_single_architecture_monitor`, `binary_check_rejects_a_hooked_monitor` |
| STA-09 (Monitor: the large sessions drawer's list, the status bar and the Delete confirmation, #848, #1473): each label's cells and a cell of padding each side, and only they, take its state's colour and style: Running and Succeeded green, Failed red, Disconnected white, only Needs attention solid, none dim | `sta_09_each_label_is_drawn_in_its_states_colour_and_style` (e2e, `tests/colours.rs`) |
| STA-09 (Monitor, the small drawer, #1476): each row's label and a cell of padding each side, and only they, take its state's colour and style, or the one set; only `Needs attention` is solid, whatever its session's colour | `sta_09_the_small_drawer_draws_only_each_label_in_its_states_style` (e2e, `tests/colours.rs`) |
| STA-09 and SET-01 (Monitor, `fill`, #1473): Running, and a live status set to `fill`, is green on its colour mixed 30% into the host's background, padding included, where the host answered both colours and `COLORTERM` is `truecolor` or `24bit`, or is not set in Windows Terminal (#1509); plain green without 24-bit colour or without the answers; `inverted` wins over `fill` | `sta_09_running_is_green_on_a_quiet_fill_where_the_host_allows` (e2e, `tests/colours.rs`) |
| CHR-09 (Monitor, the state labels, #848, #1473): the check no longer covers Disconnected, white by default, on a host whose bright black is unreadable; Disconnected set to bright black is not left at its default, so it stays bright black there and on a readable host; nothing is dim | `chr_09_the_check_covers_no_disconnected_label_nor_a_set_colour` (e2e, `tests/colours.rs`) |
| CHR-10 (Monitor, `NO_COLOR` and `tui.color`, #848, #1473): `NO_COLOR` set and not empty, no cell has a colour while bold and inverted still apply; set and empty, colours are drawn; `tui.color = "never"` draws no colour and no fill on a host that answers its colours and takes 24-bit colour | `chr_10_no_color_draws_no_colour_unless_it_is_empty`, `chr_10_color_never_draws_no_colour` (e2e, `tests/colours.rs`) |
| SET-02 (Monitor, #2071): an unknown status, unknown fields and a `tui.keys.bindings` table are ignored and fields left out keep their defaults; with `NO_COLOR` set, or `tui.color` `"never"`, no colour query is sent and no `color`, tint or session colour drawn, while bold stays, the status bar is reversed and the small drawer has its edge; `NO_COLOR` with an invalid `color` is refused with 125 | `set_02_unknown_names_are_ignored_and_fields_left_out_are_defaults`, `set_02_without_colour_none_is_asked_for_and_styles_stay`, `set_02_an_invalid_color_is_refused_with_no_color_set` (e2e, `tests/labels_keys_settings.rs`) |
| STA-09 (Library supplement, #848): every row's status is a label the state table gives its state value; ST-15 apart from ST-11; the links dialog's states, Pair again, No transport and Relay full included, and none while Linked | the row helper `shown` of `tests/common/mod.rs`, `sel_05_and_sel_06_each_reason_is_labelled_and_explained`, `sel_07_a_down_row_shows_its_history_under_its_relays_state` (`tests/link_state.rs`), `dlg_01_each_relay_is_listed_with_its_state_release_and_offers` (`tests/dialog.rs`), `each_states_text_is_its_label`, `each_state_has_its_id` (`src/state.rs`), `each_standing_shows_its_state` (`src/relays.rs`) |
| STA-09, CHR-09 and CHR-10 (pure supplement, #848, #1473): each state's colour and style as its setting gives it; every label padded; Running's quiet fill only with the host's colours, 24-bit colour and colour on, never when inverted; the fill's 30% mix; `COLORTERM`, Windows Terminal's `WT_SESSION` (#1509) and `tui.color`; the contrast check only for a colour left at its default; the large sessions drawer's, top row's, Delete confirmation's and links dialog's label cells; OSC 4, 10 and 11 replies read at any time (and used only during the wait, #854); WCAG's ratio; monochrome; a toast's fade never dim | `sta_09_each_state_has_its_colour_and_style`, `sta_09_running_is_filled_only_where_the_host_allows`, `sta_09_the_settings_change_each_label`, `the_settings_read_colorterm_and_the_color_setting`, `sta_09_windows_terminal_takes_24_bit_colour`, `chr_09_unreadable_bright_black_labels_take_the_default_foreground`, `chr_09_a_label_set_to_bright_black_is_not_checked`, `chr_10_no_color_draws_no_colour` (`../climon2-monitor-tui/src/theme.rs`), `the_fill_mixes_30_percent_of_the_colour_into_the_background` (`../climon2-monitor-tui/src/palette.rs`), `each_colour_reply_gives_its_colour`, `bright_black_is_unreadable_below_the_wcag_ratio` (`../climon2-monitor-tui/src/palette.rs`), `the_contrast_ratio_is_wcags` (`../climon2-monitor-tui/src/mix.rs`), `colour_replies_give_their_colour` (`../climon2-monitor-tui/src/router/scan.rs`), `sta_09_a_status_label_is_its_own_pill` (`../climon2-monitor-tui/src/drawer/large/draw.rs`), `the_status_bar_is_tinted_or_reversed` (`../climon2-monitor-tui/src/screen/status.rs`), `sta_09_the_state_column_takes_each_states_style` (`../climon2-monitor-tui/src/links/mod.rs`), `a_toast_draws_its_border_and_label_in_its_colour` (`../climon2-monitor-tui/src/toast.rs`) |
| STA-10, SEL-04, TST-05, CLP-01, DRW-08 (Monitor, #1474): a packaged hub monitor draws the chip of a relay named `yak` beside each of the relay's rows in the sessions list and none beside this machine's, though both titles start `yak: `; the search still finds the relay's sessions by its name; the Delete confirmation, a copy toast and a link toast start with the chip for the relay and have none for this machine; the band names no machine and the small drawer shows it as plain bright black text; with `tui.theme.machine` bold and not inverted the chip is bold and reversed no more than its row | `sta_10_only_a_remote_sessions_machine_is_a_chip`, `sta_10_the_band_and_small_drawer_have_no_chip_and_the_setting_styles_it` (e2e, `tests/machine_chip.rs`) |
| STA-10, SEL-04, TST-05, CLP-01, DRW-08 (pure supplement, #1474): a remote session's machine is a chip, the name padded a space each side and cut cell-safe to 16 cells, reversed unless `tui.theme.machine` says otherwise and still reversed in monochrome; in the large drawer's machine column, blank for a local row, and drawn the other way about on the highlighted row; before a toast's text, a copy's and a link toast's included, fading with it; before the label in the Delete confirmation; plain bright black text in the small drawer. No name, title or label is reversed, whatever it holds: a machine's name and `: `, a padded name, wide and combining characters, an escape sequence's text | `sta_10_a_chip_is_the_padded_name_cut_cell_safe`, `sta_10_the_chip_is_reversed_unless_set_and_stands_apart_on_a_reversed_row` (`../climon2-monitor-tui/src/theme.rs`); `sta_10_only_a_remote_rows_machine_is_a_chip`, `drw_02_a_name_is_bold_in_its_sessions_colour` (`../climon2-monitor-tui/src/drawer/large/draw.rs`); `tst_05_a_toast_names_its_machine_apart_from_its_text` (`../climon2-monitor-tui/src/toast.rs`); `sta_10_a_toast_draws_only_its_machine_as_a_chip`, `tst_05_the_line_under_a_chip_starts_at_the_toasts_edge`, `sta_10_a_toasts_chip_is_styled_by_the_setting_and_fades_with_its_text` (`../climon2-monitor-tui/src/toast/chip.rs`); `tst_05_a_toast_names_a_remote_rows_machine_only` (`../climon2-monitor-tui/src/screen/frame.rs`); `sta_10_the_confirmation_names_a_remote_machine_as_a_chip` (`../climon2-monitor-tui/src/delete.rs`); `drw_02_small_rows_are_three_lines_and_a_rule` (`../climon2-monitor-tui/src/drawer.rs`); `a_toast_names_its_relay_apart_from_its_text` (`src/toast.rs`); `a_link_toast_names_its_relay_apart_from_its_text` (`tests/monitor.rs`) |
| #1455 colour arithmetic (pure supplement, #1469): a colour moved a share toward another, each channel rounded; black or white, whichever has the better WCAG contrast on a colour | `a_mix_moves_each_channel_its_share_toward_the_other`, `ink_is_black_or_white_whichever_reads_better` (`../climon2-monitor-tui/src/mix.rs`) |
| ANN-01, ANN-02, ANN-03, ANN-04, ANN-05 (Monitor, #861, #1493): Ctrl+R opens the editor under the session's frame, no palette hint on the band, the session resized once as it opens and once as it closes; Tab saves only the name, which the band and the heading then show as `name • title`; the picker moves both ways, saving the colour, which the frame takes, and Enter moves on; a two-line note is saved by Escape, which closes the editor and brings the hint back; a second monitor shows all three | `ann_01_each_field_is_saved_and_shown` (e2e, `tests/annotations_editor.rs`) |
| ANN-02, CHR-04 (Monitor, #1493): beside the small drawer the editor starts at its edge; a colour refused shows a message, which takes a row more from the session and the next key gives it back; a long note wraps and scrolls in its four rows; the Revert cue cuts a long label short; Hide all drawers does nothing; each change resizes the session once | `ann_02_the_editor_resizes_the_session_and_its_note_scrolls` (e2e, `tests/annotations_editor.rs`) |
| ANN-02 (Monitor, #2068): a name and a note typed with letters of two to four bytes are saved as typed, and Backspace takes a whole letter off | `ann_02_letters_outside_ascii_are_saved_as_typed` (e2e, `tests/annotations_editor.rs`) |
| ANN-02 (Monitor, #1494): with 60 cells beside the small drawer the full form; with 59 a row a field, the colour's name after the name; with 39 the host's whole width, the drawer ending above it; a message takes a row more and Ctrl+R gives it back; the note's one row scrolls to its cursor; each change resizes the session once | `ann_02_a_narrow_host_shows_a_row_a_field_then_the_whole_width` (e2e, `tests/annotations_small.rs`) |
| ANN-02 (Monitor, #1494): on hosts of 15 rows down to 5, chrome on and off, without the tint, with and without a message: every field shows, the session frame from 10 rows, 11 with a message, otherwise the `─` edge where the session keeps a row too; at 5 rows the message takes the note's row until the next key | `ann_02_a_short_host_shows_every_field` (e2e, `tests/annotations_small.rs`) |
| CHR-08, ANN-02 (Monitor, #1494): with chrome off the editor, beside the drawer and of the whole width, sits on the tint, blended or the colour set; on a host that answers no colour queries and in monochrome a `─` edge runs along its top instead, and the drawer keeps its `│` edge | `chr_08_without_chrome_the_editor_is_on_the_tint_or_under_an_edge` (e2e, `tests/annotations_small.rs`) |
| ANN-09 (Monitor, #1494): chrome on and off, a host shrunk from 5 rows to 4 or to 3 closes the editor, saving the name's or the note's draft; the palette hint returns, and `Host too small` shows at once, or once the host has grown back from the too-small screen | `ann_09_a_host_that_shrinks_saves_the_name_or_the_note` (e2e, `tests/annotations_small.rs`) |
| ANN-10 (Monitor, Pair, Fault, #1494): a remote session's name whose save fails as its link is lost stays at 4 rows, alone with its message, and is back after the too-small screen; a second Escape at 4 rows discards it with no toast; saved at 4 rows once the link is back, the editor closes with `Host too small` | `ann_10_a_failed_draft_outlives_a_host_too_small` (e2e, `tests/annotations_link.rs`) |
| ANN-02, ANN-10 (pure supplement, #1494): under 40 cells beside the drawer the editor takes the whole width, any edge and the one field of a 4-row host too; the drawer ends above it, down to no row at all, at rest and as it comes back from large; a failed save's draft holds the toast back until it is saved | `ann_02_under_forty_cells_the_editor_takes_the_whole_width` (`../climon2-monitor-tui/src/annotations/layout.rs`), `ann_02_the_drawer_ends_above_an_editor_of_the_whole_width`, `ann_02_an_editor_may_leave_the_drawer_no_row` (`../climon2-monitor-tui/src/screen/editing.rs`), `ann_10_a_failed_draft_holds_the_toast_back` (`../climon2-monitor-tui/src/interface/annotations.rs`) |
| ANN-01, ANN-02, CHR-04 and CHR-12 (pure supplement, #1493): opening, closing and showing or clearing the message are each one change of the session's size, at once; the session frame gives way where it would leave the session no row; the editor sits under the frame, or under the session with chrome off, beside the drawer; the full form drawn as specified, its heading and focused caption bold; the note wrapped at spaces, scrolling to its cursor | `ann_01_the_editor_resizes_the_session_once_a_change`, `ann_02_the_session_frame_gives_way_to_the_editor`, `ann_02_the_editor_sits_under_the_frame_beside_the_drawer`, `ann_02_with_chrome_off_the_editor_is_under_the_session`, `chr_04_opening_the_editor_leaves_the_bands_slide` (`../climon2-monitor-tui/src/screen/editing.rs`), `ann_02_the_full_form_is_six_rows_and_a_message`, `ann_02_other_hosts_give_each_field_its_own_row`, `ann_02_an_edge_sets_the_editor_apart_without_the_tint` (`../climon2-monitor-tui/src/annotations/layout.rs`), `ann_02_the_full_form_is_drawn_as_specified`, `ann_02_the_heading_and_the_focused_caption_are_bold`, `ann_02_other_hosts_show_a_row_a_field`, `ann_02_a_long_note_wraps_and_scrolls_in_its_four_rows` (`../climon2-monitor-tui/src/annotations/draw.rs`), `ann_02_the_note_wraps_at_spaces_and_inside_long_words`, `ann_02_a_tab_shows_as_a_space` (`../climon2-monitor-tui/src/annotations/wrap.rs`) |
| ANN-03, ANN-07 (Monitor, #1203): with the picker focused on two monitors, each colour chosen on one, by key past either end of both rows and between them, and by a click on a swatch of each row (#1210), shows at once in the other's picker with no message; Ctrl+R saves the colour from when the picker got the focus; Enter and Escape change nothing more | `ann_03_each_colour_chosen_is_saved_at_once` (e2e, `tests/annotations_editor.rs`) |
| CHR-10 (Monitor, #1210, #1475): a black session's label on the band and its name in the sessions drawer are bright black, while the session frame and the marker are black; a bright black session has bright black for all | `chr_10_a_black_session_is_named_in_bright_black` (e2e, `tests/annotations_editor.rs`) |
| CHR-09 and CHR-10 (pure supplement, #1210): the text of a black or bright black session, its lines and marks, and the contrast check on its text; and in monochrome a coloured session's label reversed with the rest of the status bar | `chr_10_a_black_sessions_name_is_bright_black_and_its_frame_black` (`../climon2-monitor-tui/src/drawer.rs`), `chr_10_a_black_sessions_label_is_bright_black`, `chr_10_in_monochrome_a_coloured_sessions_label_stays_reversed` (`../climon2-monitor-tui/src/screen/status.rs`), `chr_10_a_black_sessions_heading_is_readable` (`../climon2-monitor-tui/src/screen/editing.rs`) |
| ANN-02, ANN-04 (Monitor, #1496): the Revert cue shows at the heading's right only while the focused field differs from its value when focused, naming the command alone with key hints off; Ctrl+R and a click on the cue each restore the name, the colour, saved at once, and the note, with nothing else sent | `ann_04_revert_by_key_and_by_a_click_on_the_cue` (e2e, `tests/annotations_edits.rs`) |
| ANN-03 (Monitor, Fault, #1496, #2068): while its save is unanswered the colour picked shows on the session's frame, the drawer row's frame and name, the band's label and the heading, and only the latest choice is sent after it; without the keys in the picker the stored colour shows; a refused save takes them all back to the stored colour with an error naming only the field, and one Escape closes | `ann_03_the_colour_picked_previews_and_a_failed_save_takes_it_back` (e2e, `tests/annotations_edits.rs`) |
| ANN-04 (Monitor, #1496): the wheel over the note scrolls it a row a notch, no further than its ends, with the keys in the name, in the session and in the note, whose cursor stays, unseen out of view, until the next key; over the heading, the name, the picker and the scroll bar it does nothing; no report reaches the program | `ann_04_the_wheel_over_the_note_scrolls_it` (e2e, `tests/annotations_edits.rs`) |
| ANN-05 (Monitor, #1496): keys and pastes past the name's and the note's limits, with CR LF, tabs, a control character and characters of several bytes across the limit: the daemon is sent the longest start that fits, spaces untrimmed, and no message shows | `ann_05_past_a_limit_text_is_cut_with_no_message` (e2e, `tests/annotations_edits.rs`) |
| ANN-06 (Monitor, Fault, #2068): a name and a note the daemon refuses as invalid or while terminating keep the draft, the focus and the keys with an error naming only the field; the first Escape warns, the second discards; a draft taken later is stored | `ann_06_a_refused_save_keeps_the_draft_until_a_second_escape` (e2e, `tests/annotations_edits.rs`) |
| ANN-07 (Monitor, #1496): another monitor's change to the focused name or note replaces the draft with no message and no cue, the cursor kept inside the new value or at the end of a shorter one; leaving then sends nothing, Revert restores the new value, a later change is saved, and a colour changed elsewhere shows in place | `ann_07_a_change_elsewhere_replaces_the_draft` (e2e, `tests/annotations_edits.rs`) |
| ANN-01, ANN-09 (Monitor, #861): Ctrl+R does nothing on a 4-row host; on 5 rows the editor opens below the status bar; shrinking to 4 rows saves the draft, closes the editor and raises `Host too small` | `ann_09_a_host_too_small_closes_the_editor` (e2e, `tests/annotations_editor.rs`) |
| ANN-01, ANN-03, ANN-04, ANN-08 (Monitor, #861): a click on the label opens the editor; a click on the note saves the name and focuses the note; a click on a swatch saves its colour; a click in the session gives it the keys, and one on the note takes them back (#1495); exit saves the focused note first | `ann_04_clicks_focus_and_choose_and_exit_saves_first` (e2e, `tests/annotations_editor.rs`) |
| ANN-04, KEY-05 (Monitor, #1495): with the full form on a host of 120 columns, and with a row a field beside the collapsed drawer on one of 80, a click in the session saves the field and gives it the keys, reaching no program; the editor stays open with no cursor, Escape going to the session; a click on a drawer row saves, switches and has the editor on that session; a click on the editor and Rename take the keys; the session is resized once | `ann_04_clicks_move_the_keys_out_of_the_editor_and_back`, `ann_04_clicks_move_the_keys_of_the_compact_editor` (e2e, `tests/annotations_focus.rs`) |
| ANN-04 (Monitor, #1495, #1919, #2068): what is typed in the same burst as a click that gives the session the keys, or as an Escape that closes the editor and resizes the session, reaches the session; so does, whole, a letter outside ASCII begun in the editor | `ann_04_keys_typed_right_after_the_keys_leave_reach_the_session`, `ann_04_a_letter_the_keys_move_in_goes_whole_to_the_session` (e2e, `tests/annotations_focus.rs`) |
| ANN-08, ANN-04 (Monitor, #1495): attention the selected session asks for waits while the editor holds the keys and is acknowledged once they are back; the attention jump without the keys acknowledges as usual and leaves the editor open, following it, and with them saves the draft and closes it; exit without the keys ends the monitor | `ann_08_the_session_is_viewed_while_the_editor_does_not_hold_the_keys` (e2e, `tests/annotations_focus.rs`) |
| KEY-04 (Monitor, #1495): in both key modes the palette, the sessions list, the drawer, the links dialog, the key bindings screen and Hide all drawers wait while the editor holds the keys, and act while it is open without them | `key_04_the_editor_is_modal_only_while_it_holds_the_keys` (e2e, `tests/annotations_focus.rs`) |
| ANN-04, ANN-06, ANN-08 (Monitor, Pair, Fault, #1495): a click in the session while a remote session's name is edited has the keys wait for the save, what is typed meanwhile going nowhere; the link lost, the draft, the keys and `Name not saved:` stay; not connected, clicks on a drawer row and in the session, the focus commands, `Tab` and `Shift+Tab` (KEY-14, #1500) keep them, with `Not connected: changes not saved` | `ann_04_a_field_that_cannot_be_saved_keeps_the_keys` (e2e, `tests/annotations_link.rs`) |
| ANN-03, ANN-04, ANN-06 to ANN-08, KEY-04, KEY-14 (pure and Monitor supplement, #1495): the keys leave at once with nothing to save, otherwise once every save is answered, for where the last click sent them; until then no key acts; a failed save, a draft that cannot be saved and a click on the editor keep them; without them there is no draft, focused caption, cursor or field kept clear of toasts, the editor follows the selection, and commands act past it; the wheel and the session frame move no keys; the focused drawer's cue is above the open editor | `ann_04_the_keys_leave_the_editor_and_come_back`, `ann_04_the_keys_wait_for_the_save_and_a_failure_keeps_them`, `ann_03_the_keys_leave_the_picker_once_its_colours_are_saved`, `ann_08_a_draft_that_cannot_be_saved_keeps_the_keys`, `ann_07_a_change_elsewhere_says_nothing_without_the_keys` (`../climon2-monitor-tui/src/annotations/keys.rs`), `ann_04_without_the_keys_no_field_is_focused` (`../climon2-monitor-tui/src/annotations/draw.rs`), `ann_04_the_cursor_is_the_sessions_without_the_keys`, `key_04_the_drawers_cue_is_above_an_editor_without_the_keys` (`../climon2-monitor-tui/src/screen/editing.rs`), `ann_04_clicks_move_the_keys_and_the_editor_follows_the_selection`, `ann_08_commands_act_past_an_editor_without_the_keys` (`../climon2-monitor-tui/src/interface/annotations.rs`), `ann_04_a_character_begun_goes_on_whole` (`../climon2-monitor-tui/src/characters.rs`) |
| ANN-08 (Monitor, #861): an ended session's editor is read-only and says `The session has ended` | `ann_08_an_ended_session_is_read_only` (e2e, `tests/annotations_editor.rs`) |
| STR-08 (Pair, #862): the hub monitor reads and saves a relay's session's name, colour and note, which a monitor on the relay's machine shows; cleared fields are unset there | `str_08_a_remote_sessions_annotations_are_read_and_saved` (e2e, `tests/annotations_link.rs`) |
| STR-09 (Pair, #862): while the hub monitor edits a relay's session's note, another monitor's note replaces the draft with no message (#1496) and its rename shows in place; what the hub monitor types after that is saved and wins | `str_09_two_monitors_editing_one_remote_session_last_save_wins` (e2e, `tests/annotations_link.rs`) |
| STR-10 (Monitor, Pair, Fault, #943): behind a packaged relay, a session of the second-release fixture, whose daemon withholds `annotations-v1`, is read-only in the hub monitor's editor with `This session's daemon cannot store a name, colour or note.`, no reason of the relay's own and no value it was never sent; typing changes nothing | `str_10_a_remote_session_whose_daemon_lacks_annotations_is_read_only` (e2e, `tests/annotations_link.rs`) |
| LOSS-06 (Monitor, #505, #1163, #1963): the selected session is taken after a reconnect, in whichever order the link's end, the client's end and the relink are heard, also after the selection moved away and back; not one another client took before the drop, nor one not selected | the `loss_06_` tests of `tests/streams.rs`; `loss_06_a_session_selected_again_before_the_clients_end_is_taken`, `loss_06_an_unmoved_selection_is_taken_back_in_any_order` (`src/monitor/heard.rs`) |
| LOSS-06 for a view that retakes (#505, #737, #1314): only a session controlled at the drop, with no selection change since the link ended | the `loss_06_` tests of `src/reacquire.rs`; `a_session_lost_while_selected_is_retaken_for_its_holder` (`src/monitor/holder.rs`) |
| LIM-15 for a view that retakes (#2139): a session whose stream fell behind is asked for again as its new client opens, once, only if it was selected and controlled at that end with no selection change since; the reason is the relay's, said once before the stream's end, and no other end counts | the `lim_15_` tests of `src/reacquire.rs`; `lim_15_a_holder_that_retakes_has_back_a_session_whose_stream_fell_behind` (`src/monitor/heard.rs`); `a_stream_that_fell_behind_says_so_before_its_end` (`src/relayed.rs`) |
| CTL-02, CTL-09, TRM-04, LIM-03 (Contract, #1963): a selected row is taken as its client opens, once, local or remote, selected by Enter or by a fall, first started or connecting again; not one left meanwhile, one another client took, or one whose client the monitor dropped, until the user asks; on a too small host once there is room | `ctl_02_a_row_selected_while_starting_is_taken_as_its_client_opens`, `ctl_02_an_unavailable_row_is_taken_as_it_connects_again`, `ctl_02_a_session_left_before_its_client_opens_is_not_taken`, `ctl_09_a_session_another_client_took_is_not_taken_as_its_client_opens`, `lim_03_a_session_the_monitor_dropped_is_not_taken_as_its_client_opens`, `trm_04_a_session_that_opens_on_a_too_small_host_is_taken_once_there_is_room` (`src/monitor/choosing.rs`) |
| LOSS-10 (Pair, Fault, #862): a lost link keeps the last values read-only, `Not connected: changes not saved` for a draft and `Not connected` afresh; a change made in the gap arrives with the new stream's first Annotations record | `loss_10_a_lost_link_keeps_the_last_values_read_only_until_it_returns` (e2e, `tests/annotations_link.rs`) |
| LIM-14 (Monitor, #862): `payload.wire_frame_bytes` or `queues.event_bytes` below 16,384 is refused at start, naming the setting; at 16,384 the hub monitor links and the largest annotations record crosses both ways | `lim_14_a_ceiling_or_event_queue_below_16384_is_refused_at_start` (`src/startup.rs`); `installed_monitor_refuses_every_invalid_configuration_before_the_terminal_changes` (e2e, `tests/monitor.rs`); `lim_14_the_largest_annotations_record_crosses_at_the_least_ceilings` (e2e, `tests/annotations_link.rs`) |
| HOS-06 (Library, #862): an Annotations record breaking a limit, before Initial metadata, or on a stream whose Open did not select `annotations-v1` ends only its stream, reported once, and is never read; one at the limits is read | the `hos_06_` tests of `src/relayed/checked.rs` |
| HOS-06 (Monitor, Fault, #862): a hostile relay's bad Annotations records end only their streams, logged as `relay broke the rules of a session stream`; the link and the at-limits session carry on, its name inert text | `hos_06_bad_annotations_end_only_their_own_stream` (e2e, `tests/hostile.rs`) |
| STR-02 (Contract, #862): the hub monitor's Open asks for `annotations-v1`, and a save crosses as Set annotations | `str_02_the_monitor_open_asks_for_the_clipboard_and_annotations_families` (`tests/streams.rs`); `set_annotations_crosses_as_its_record` (`src/relayed/record/requests.rs`) |
| STR-07 (Monitor, ADR 0023): a remote copy is announced by an ordinary record and pulled only by the copy command, every run again; a session with no copy, and a copy over the hub monitor's limit, are answered without asking the relay; the hub monitor bounds the size stated and the bytes received; a copy made while the link was down is announced on reconnecting, and a link that drops during a pull says the copy did not arrive | `str_07_a_remote_copy_is_announced_and_pulled_by_the_copy_command`, `str_07_a_session_with_no_copy_is_answered_without_asking`, `str_07_a_copy_larger_than_the_hub_monitors_limit_is_refused_without_asking`, `str_07_the_hub_monitor_bounds_the_size_stated_and_the_bytes_received`, `str_07_a_copy_made_while_the_link_was_down_is_announced_on_reconnecting` (`tests/streams/copies.rs`) |
| HOS-03, LOG-07 (Monitor, ADR 0023): notices, bytes and ends a relay sends unasked, text smuggled in them included, raise toasts with sizes only, ask for nothing and hand over nothing before the copy command; a remote copy's bytes reach no log at any level | `hos_03_remote_copies_never_write_the_clipboard_unasked`, `log_07_a_remote_copy_reaches_no_log_at_any_level` |
| ANN-01, ANN-03 to ANN-08, ANN-10 (pure supplement, #861): host keys and pastes as the editor takes them; name and note editing, Enter, Tab and Shift+Tab saving only a changed field, cleared as unset, never trimmed; Revert field; clicks on fields and swatches; a failed save's draft, focus and message and the two Escapes; Escape, exit and the jump saving first; read-only editing nothing; moving by the note's wrapped rows; the layout on a 4-row host; colours drawn and named | `ann_04_the_hosts_keys_are_the_editors`, `ann_04_the_name_is_edited_and_enter_saves_it`, `ann_04_revert_and_clicks`, `ann_06_a_failed_save_keeps_the_draft_and_escape_warns_first`, `ann_08_escape_saves_then_closes_and_read_only_edits_nothing` (`../climon2-monitor-tui/src/annotations/mod.rs`), `ann_04_typing_backspace_delete_and_moving_by_character`, `ann_04_home_end_up_and_down_move_by_row`, `ann_04_a_wrapped_line_is_moved_in_by_its_rows` (`../climon2-monitor-tui/src/annotations/text.rs`), `ann_10_a_four_row_host_shows_the_field_being_edited`, `ann_04_a_click_finds_its_field_and_swatch` (`../climon2-monitor-tui/src/annotations/layout.rs`), `ann_10_a_picker_alone_or_cut_stays_in_its_rows`, `ann_04_a_long_name_shows_its_cursor`, `ann_03_colours_are_drawn_and_named` (`../climon2-monitor-tui/src/annotations/draw.rs`) |
| ANN-02 to ANN-07, ANN-10 (pure and Monitor supplement, #1496): the note takes lines; keys and pastes past a limit, a paste cleaned and then cut, one read in parts, and one the field did not see begin; the cue only with something to revert, never read-only, without the keys or as they leave, placed over the note's bracket and cutting the label; Revert after a failed save; another monitor's change over a draft, a failed save's draft, a save not yet answered and a waiting colour; the preview only with the keys in the picker and only on its session's row; the wheel over the note alone, within its rows, its cursor hidden out of view; a draft dropped on a 4-row host closing the editor | `ann_04_the_note_takes_lines`, `ann_05_a_key_past_a_limit_is_ignored_with_no_message`, `ann_05_a_paste_is_cleaned_then_cut_to_what_fits`, `ann_05_a_paste_in_parts_is_cleaned_and_cut_as_one`, `ann_05_the_notes_own_bytes_count`, `ann_05_a_paste_belongs_to_the_field_it_began_in` (`../climon2-monitor-tui/src/annotations/typing.rs`), `ann_04_the_cue_shows_only_while_there_is_something_to_revert`, `ann_06_revert_ends_a_failed_saves_draft`, `ann_07_a_change_elsewhere_replaces_the_draft`, `ann_07_a_change_elsewhere_drops_a_failed_saves_draft`, `ann_07_a_change_elsewhere_shows_over_a_save_not_yet_answered`, `ann_03_a_colour_changed_elsewhere_drops_a_waiting_choice`, `ann_03_the_colour_being_picked_previews_while_the_picker_has_the_keys` (`../climon2-monitor-tui/src/annotations/revert.rs`), `ann_04_the_wheel_scrolls_the_note_and_moves_no_cursor`, `ann_04_the_wheel_keeps_the_message_and_the_keys_leaving` (`../climon2-monitor-tui/src/annotations/scroll.rs`), `ann_04_a_click_on_the_cue_reverts_the_field` (`../climon2-monitor-tui/src/annotations/keys.rs`), `ann_02_the_revert_cue_ends_the_heading` (`../climon2-monitor-tui/src/annotations/layout.rs`), `ann_02_the_revert_cue_ends_the_heading_row`, `ann_04_a_cursor_the_wheel_left_out_of_view_does_not_show`, `ann_02_the_notes_cursor_stays_before_the_bracket` (`../climon2-monitor-tui/src/annotations/draw.rs`), `ann_02_the_revert_cue_names_the_commands_key` (`../climon2-monitor-tui/src/screen/editing.rs`), `ann_04_the_wheel_scrolls_only_over_the_note`, `ann_03_the_colour_picked_previews_on_the_sessions_row`, `ann_10_a_draft_dropped_on_a_small_host_closes_the_editor` (`../climon2-monitor-tui/src/interface/annotations.rs`) |
| ANN-03, ANN-06, ANN-07 (pure supplement, #1203): one save for each of the seventeen choices, along both rows and across (#1210), or by swatch, and none for the stored colour, leaving the picker or Escape; one save at a time, then the latest choice; Revert field; a choice still waiting saved before the editor closes; a failed save back on the stored colour, one Escape closing; a colour changed elsewhere in place with no message | `ann_03_each_choice_is_saved_along_both_rows_and_across`, `ann_03_a_swatch_clicked_is_saved`, `ann_03_a_held_key_sends_one_colour_at_a_time`, `ann_03_a_colour_still_waiting_is_saved_before_the_editor_closes`, `ann_03_a_failed_colour_save_returns_to_the_colour_stored`, `ann_03_a_colour_changed_elsewhere_shows_in_place_and_is_reverted_to` (`../climon2-monitor-tui/src/annotations/picker.rs`) |
| ANN-06 (supplement, #1203): saves a lost connection leaves unanswered are answered: stored when their values came back, failed otherwise | `ann_06_a_lost_connection_answers_its_saves` (`src/annotations.rs`), `ann_06_a_lost_connection_answers_the_saves_it_leaves` (`tests/streams.rs`) |
| ANN-01, ANN-06, ANN-07, ANN-08 (Contract, #861): the editor's commands need 5 rows; a change becomes Set annotations; an annotations record is the whole value; a save's own record raises nothing and another monitor's names its fields; the read-only reasons' texts | `ann_01_the_editors_commands_need_five_rows` (`src/command.rs`), `a_change_of_annotations_becomes_set_annotations` (`../climon2-embed/src/instance.rs`), `an_annotations_record_is_the_whole_value` (`src/supervisor/client.rs`), `ann_07_a_change_no_save_brought_is_another_monitors`, `ann_07_a_saves_own_values_are_not_another_monitors`, `ann_08_each_read_only_reason_says_why` (`src/annotations.rs`) |
| ANN-01, ANN-04, ANN-08, INP-01 (Monitor supplement, #861, #1493, #1498): the open editor takes its rows from the session; a drawer that stops resizes the session with no editor; `Ctrl+R` is Revert field only in the editor; a draft lost with the connection says so; a key the links dialog shares is its own only on its table | `ann_01_the_open_editor_takes_its_rows_from_the_session`, `ann_01_a_drawer_that_stops_resizes_the_session_with_no_editor`, `ann_04_ctrl_r_is_revert_field_only_while_the_editor_holds_the_keys`, `ann_08_a_draft_lost_with_the_connection_says_so`, `inp_01_a_shared_key_is_the_links_dialogs_only_on_its_table` (`../climon2-monitor-tui/src/interface/annotations.rs`) |
| ANN-01 (#600): a session `c2 exec` started with a name, a colour and a note has them in `c2 list` and in the first monitor to attach | `annotations_given_to_exec_are_listed_and_shown` (e2e, `tests/annotations_editor.rs`) |
| DRW-02, DRW-06, TST-05 (pure supplement, #861): a named small row has its name in its colour and its frame takes it, and the large drawer's line does not; the search string has the name; a toast names a named session `name • title` | `drw_02_small_rows_are_three_lines_and_a_rule`, `drw_02_the_selected_row_is_framed_like_a_tab` (`../climon2-monitor-tui/src/drawer.rs`), `drw_06_a_named_sessions_search_string_has_its_name` (`src/search.rs`), `tst_05_a_toast_names_its_machine_apart_from_its_text` (`../climon2-monitor-tui/src/toast.rs`) |

Not yet claimed: CHR-09's
`drawer.separator` and set colours, and CHR-10's `tui.color` and
`tui.theme` settings, which the redesign's drawers and settings tickets
build. NOT-01's reconnect case (the
toast ledger lasts the run, but no scenario yet reconnects a session after its toast), a toast beside a canvas narrower or shorter than the
host, which leaves the session viewed (pure supplement only, `a_toast_is_dismissed_over_a_canvas_it_covers`), FOC-02's host-native
copy (a host manual check), INP-04's disconnect case in the middle of a
paste or gesture (the selection stays on the lost session, so nothing
else could receive the rest, and a reconnect replays none of it),
mandatory identity exhaustion's coordinated failure
(#120's open question; #118's fail-stop does not cover it), new clients of a loaded
release during a stalled load on glibc (#120's open question), and the universal archive's runtime on both architectures, which
only CI builds (`dist`) and executes (`archive` on arm64, release
qualification on both).
