# Configuration

Every setting in the config file, its default and its allowed values.

climon2 reads an optional `<climon2 home>/config.toml`. Only `c2 config set`
creates it: it sets one setting, in a new small file when you have none (see
[Changing a setting](commands.md#changing-a-setting)). To start from a file
that lists every setting instead, save what `c2 config --defaults` prints:
each one commented out at its default, the same as the block below. Remove
the `# ` before each setting you change:

```sh
c2 config --defaults > ~/.climon2/config.toml
```

Never send the output of `c2 config` over a `config.toml` you already have:
the shell empties the file before `c2` reads it, and your own comments and
order are not in the output. To see the value each setting has now, yours or
its default, run `c2 config` (see [Settings](commands.md#settings)). To set
one setting in the file or remove one, run `c2 config set` or
`c2 config unset`.

## Every setting

This is what `c2 config --defaults` prints after its three header lines,
which name the climon2 version that printed it. Each setting has its
description and allowed values above it. The runtime directory and the
three lists of status items have no single default, so each shows what
leaving it out does and an example instead. The example folder is the one
Linux and macOS print; Windows prints one of its own.

<!-- The settings below are generated from the config registry. -->

```toml
[client]
# The key that starts a command in an attached session. A Ctrl key: Ctrl+A to Ctrl+Z, Ctrl+[, Ctrl+\, Ctrl+], Ctrl+^, Ctrl+_ or Ctrl+Space.
# escape_prefix = "Ctrl+]"
# The key that takes control of a session shown elsewhere; not the escape prefix. A Ctrl key, or a key that types one printable character.
# take_control_key = "T"

[scrollback]
# Rows of history a session keeps for redrawing; 0 keeps none. 0 to 100000.
# max_rows = 10000

[runtime]
# The folder session sockets are made in, as an absolute path; only you may have access to it.
# Unset: climon2 makes a folder for each climon2 home. Example:
# directory = "/home/you/.c2-run"

[monitor.limits.memory]
# Most memory the monitor tracks in all, in bytes. 1 to 9223372036854775807.
# total_bytes = 603979776
# Memory for each session: its client library and terminal model, in bytes. 1 to 9223372036854775807.
# client_bytes = 67174400
# Most memory one session's local history may use, in bytes. 1 to 9223372036854775807.
# history_bytes_per_session = 16777216
# Most memory every session's local history may use together, in bytes. 1 to 9223372036854775807.
# history_bytes_total = 268435456

[monitor.limits.history]
# Rows of local history the monitor keeps for each session. 200 to 100000.
# max_rows = 10000

[monitor.limits.resources]
# Stack reserved for each owner, worker and load thread, in bytes. 1 to 9223372036854775807.
# stack_bytes = 2097152
# Most worker threads a client may run. 0 to 4294967295.
# max_workers_per_client = 2
# File descriptors reserved for each client. 1 to 4294967295.
# descriptors_per_client = 12
# File descriptors reserved for each release load. 1 to 4294967295.
# descriptors_per_load = 12
# File descriptors left free below the operating system's limit. 1 to 4294967295.
# descriptor_headroom = 64
# Memory reserved for each newly opened release, in bytes. 1 to 9223372036854775807.
# release_bytes = 67108864

[monitor.limits.queues]
# Most bytes of requests queued for one client. 1 to 9223372036854775807.
# request_bytes = 262144
# Most requests queued for one client. 1 to 4294967295.
# request_records = 64
# Most bytes of events queued or being delivered for one client. 1 to 9223372036854775807.
# event_bytes = 1048576
# Most events queued or being delivered for one client. 1 to 4294967295.
# event_records = 1024
# Bytes of the event allowance kept for progress events. 1 to 9223372036854775807.
# progress_bytes = 65536
# Events of the event allowance kept for progress events. 1 to 4294967295.
# progress_records = 32
# Most deliveries outstanding for one client. 1 to 4294967295.
# deliveries = 8
# Most ordinary operations outstanding for one client. 1 to 4294967295.
# operations = 16

[monitor.limits.transfer]
# Most bytes in one chunk of display output or input. 1 to 4294967295.
# chunk_bytes = 65536
# Most events one delivery drains. 1 to 4294967295.
# drain_records = 64
# Most payload bytes one delivery drains. 1 to 9223372036854775807.
# drain_payload_bytes = 65536

[monitor.limits.payload]
# Largest frame sent to or received from a daemon, in bytes. 1 to 4294967295.
# wire_frame_bytes = 1048576
# Largest session metadata record, in bytes. 1 to 4294967295.
# metadata_record_bytes = 16384
# Longest session title, in UTF-8 bytes. 1 to 4294967295.
# title_bytes = 4096
# Longest notification title, in UTF-8 bytes. 1 to 4294967295.
# notification_title_bytes = 4096
# Longest notification body, in UTF-8 bytes. 1 to 4294967295.
# notification_body_bytes = 8192
# Most notifications a session daemon assembles at once. 1 to 4294967295.
# assembly_records = 32
# Most bytes a session daemon holds for notifications it assembles. 1 to 9223372036854775807.
# assembly_bytes = 65536
# Largest clipboard copy a new session holds and a monitor fetches, in units of 1024 bytes. 1 to 65536.
# clipboard_kib = 1024

[monitor.limits.scheduling]
# Most hello probes in flight at once. 1 to 4294967295.
# probes = 8
# Most release loads at once. 1 to 4294967295.
# loads = 2
# Most client starts at once. 1 to 4294967295.
# starts = 8
# Newer client starts allowed before the oldest waiting one gets a turn. 1 to 4294967295.
# newer_start_burst = 8

[monitor.limits.discovery]
# Milliseconds between discovery passes. 1 to 3600000.
# pass_ms = 30000
# Most sessions one discovery batch reads. 1 to 4294967295.
# batch_records = 128
# Most bytes one discovery batch reads. 1 to 9223372036854775807.
# batch_bytes = 1048576
# Largest session metadata file discovery reads, in bytes. 1 to 9223372036854775807.
# metadata_file_bytes = 262144
# Deepest nesting discovery accepts in a session metadata file. 1 to 4294967295.
# metadata_depth = 32

[monitor.limits.deadlines]
# Milliseconds a client may take to start and read its first metadata. 1 to 3600000.
# start_ms = 10000
# Milliseconds an ordinary operation may take. 1 to 3600000.
# operation_ms = 5000
# Milliseconds a kill may take to report its outcome. 1 to 3600000.
# kill_ms = 10000
# Milliseconds a screen restoration may go without progress. 1 to 3600000.
# restoration_stall_ms = 5000
# Milliseconds a screen restoration may take in all. 1 to 3600000.
# restoration_total_ms = 60000
# Milliseconds a delivery may go without being drained or released. 1 to 3600000.
# delivery_stall_ms = 5000
# Milliseconds a daemon may take to answer a Leave. 1 to 3600000.
# leave_ms = 5000
# Milliseconds a client instance may take to clean up. 1 to 3600000.
# cleanup_ms = 10000
# Milliseconds before a release load still running is reported as slow. 1 to 3600000.
# load_ms = 10000
# Milliseconds every client may take to shut down. 1 to 3600000.
# shutdown_ms = 10000
# Milliseconds after shutdown for the last restoration and diagnostics. 1 to 3600000.
# final_host_ms = 1000
# Milliseconds a session daemon keeps a notification it is assembling. 1 to 3600000.
# assembly_ms = 5000

[monitor.limits.retry]
# Milliseconds before the first passive retry. 1 to 3600000.
# initial_ms = 1000
# Longest delay between passive retries, in milliseconds. 1 to 3600000.
# cap_ms = 30000
# How much each retry delay varies, in percent. 0 to 50.
# jitter_percent = 20
# Least milliseconds between reconsidering work admission blocked. 1 to 3600000.
# admission_ms = 1000

[monitor.limits.ui]
# Most frames the monitor draws a second. 1 to 120.
# fps = 30
# Milliseconds of one client's work at a turn. 1 to 50.
# client_quantum_ms = 2
# Milliseconds of every client's work in one interface turn. 1 to 50.
# background_quantum_ms = 8
# Longest search in the session list, in UTF-8 bytes. 1 to 9223372036854775807.
# search_bytes = 4096

[relay.limits.memory]
# Most memory the relay tracks in all, in bytes. 1 to 9223372036854775807.
# total_bytes = 268435456
# Most memory every client's queues may use together, in bytes. 1 to 9223372036854775807.
# queue_bytes_total = 67108864

[relay.limits.resources]
# Stack reserved for each owner, worker and load thread, in bytes. 1 to 9223372036854775807.
# stack_bytes = 2097152
# Most worker threads a client may run. 0 to 4294967295.
# max_workers_per_client = 2
# File descriptors reserved for each client. 1 to 4294967295.
# descriptors_per_client = 12
# File descriptors reserved for each release load. 1 to 4294967295.
# descriptors_per_load = 12
# File descriptors left free below the operating system's limit. 1 to 4294967295.
# descriptor_headroom = 64
# Memory reserved for each newly opened release, in bytes. 1 to 9223372036854775807.
# release_bytes = 67108864

[relay.limits.queues]
# Most bytes of requests queued for one client. 1 to 9223372036854775807.
# request_bytes = 262144
# Most requests queued for one client. 1 to 4294967295.
# request_records = 64
# Most bytes of events queued or being delivered for one client. 1 to 9223372036854775807.
# event_bytes = 1048576
# Most events queued or being delivered for one client. 1 to 4294967295.
# event_records = 1024
# Bytes of the event allowance kept for progress events. 1 to 9223372036854775807.
# progress_bytes = 65536
# Events of the event allowance kept for progress events. 1 to 4294967295.
# progress_records = 32
# Most deliveries outstanding for one client. 1 to 4294967295.
# deliveries = 8
# Most ordinary operations outstanding for one client. 1 to 4294967295.
# operations = 16

[relay.limits.transfer]
# Most bytes in one chunk of display output or input. 1 to 4294967295.
# chunk_bytes = 65536
# Most events one delivery drains. 1 to 4294967295.
# drain_records = 64
# Most payload bytes one delivery drains. 1 to 9223372036854775807.
# drain_payload_bytes = 65536

[relay.limits.payload]
# Largest frame sent to or received from a daemon, in bytes. 1 to 4294967295.
# wire_frame_bytes = 1048576
# Largest session metadata record, in bytes. 1 to 4294967295.
# metadata_record_bytes = 16384
# Longest session title, in UTF-8 bytes. 1 to 4294967295.
# title_bytes = 4096
# Longest notification title, in UTF-8 bytes. 1 to 4294967295.
# notification_title_bytes = 4096
# Longest notification body, in UTF-8 bytes. 1 to 4294967295.
# notification_body_bytes = 8192

[relay.limits.scheduling]
# Most hello probes in flight at once. 1 to 4294967295.
# probes = 8

[relay.limits.discovery]
# Milliseconds between discovery passes. 1 to 3600000.
# pass_ms = 30000
# Most sessions one discovery batch reads. 1 to 4294967295.
# batch_records = 128
# Most bytes one discovery batch reads. 1 to 9223372036854775807.
# batch_bytes = 1048576
# Largest session metadata file discovery reads, in bytes. 1 to 9223372036854775807.
# metadata_file_bytes = 262144
# Deepest nesting discovery accepts in a session metadata file. 1 to 4294967295.
# metadata_depth = 32

[relay.limits.deadlines]
# Milliseconds a client may take to start and read its first metadata. 1 to 3600000.
# start_ms = 10000
# Milliseconds an ordinary operation may take. 1 to 3600000.
# operation_ms = 5000
# Milliseconds a kill may take to report its outcome. 1 to 3600000.
# kill_ms = 10000
# Milliseconds a screen restoration may go without progress. 1 to 3600000.
# restoration_stall_ms = 5000
# Milliseconds a screen restoration may take in all. 1 to 3600000.
# restoration_total_ms = 60000
# Milliseconds a delivery may go without being drained or released. 1 to 3600000.
# delivery_stall_ms = 5000
# Milliseconds a daemon may take to answer a Leave. 1 to 3600000.
# leave_ms = 5000
# Milliseconds a client instance may take to clean up. 1 to 3600000.
# cleanup_ms = 10000

[tui]
# Whether the command palette hint and the first-run toast show.
# show_key_hints = true
# Whether anything moves; false also stops colours being queried.
# animations = true
# Whether the interface draws colour; NO_COLOR also turns it off. "auto" or "never".
# color = "auto"

[tui.chrome_dimensions.session_drawer]
# Width of the small sessions drawer: cells, or a percentage of the terminal. At least 8 cells, or "1%" to "100%".
# small.width = "20%"
# Width of the large sessions drawer: cells, or a percentage of the terminal. At least 8 cells, or "1%" to "100%".
# large.width = "80%"

[tui.animation_ms]
# Milliseconds a drawer takes to slide; 0 is immediate. 0 to 5000.
# drawer_slide = 150
# Milliseconds a drawer's text takes to fade out; 0 is immediate. 0 to 5000.
# drawer_text_fade_out = 100
# Milliseconds a drawer's text takes to fade in; 0 is immediate. 0 to 5000.
# drawer_text_fade_in = 100
# Milliseconds a toast's border takes to draw; 0 is immediate. 0 to 5000.
# toast_border = 400
# Milliseconds a toast stays before it fades. 0 to 5000.
# toast_hold = 2000
# Milliseconds a toast takes to fade; 0 is immediate. 0 to 5000.
# toast_fade = 300

[tui.toast]
# Where toasts sit: top, center or bottom, then -left, -middle or -right. "top-left", "top-middle", "top-right", "center-left", "center-middle", "center-right", "bottom-left", "bottom-middle" or "bottom-right".
# position = "bottom-right"
# Rows kept between a toast and the edge. 0 to 10.
# margin.rows = 1
# Columns kept between a toast and the edge. 0 to 10.
# margin.columns = 2

# What the status drawer and the status bar show, in order, and how wide.
# Unset: The status drawer and the status bar show their default items. Example:
# [[tui.status_bar.items]]
# item = "status"
# [[tui.status_bar.items]]
# item = "label"
# width = "50%"

[tui.theme.status]
# A style is { color, bold, inverted, italic }. A member left out keeps its default.
# How a session that needs attention is drawn.
# needs_attention = { color = "yellow", bold = true, inverted = true }
# How a session whose attention was acknowledged is drawn.
# acknowledged = { color = "cyan", inverted = true }
# How a running session is drawn.
# running = { color = "blue", inverted = true }
# How an idle session is drawn.
# idle = { color = "default", inverted = true }
# How a session whose command failed is drawn.
# failed = { color = "red" }
# How a session whose command succeeded is drawn.
# succeeded = { color = "green" }
# How a session still starting is drawn.
# starting = { color = "bright-black" }
# How a session waiting for the monitor's resources is drawn.
# awaiting_resources = { color = "bright-black" }
# How a session the monitor cannot show is drawn.
# unavailable = { color = "red" }
# How a session whose daemon is not connected is drawn.
# disconnected = { color = "bright-black" }
# How a session whose link was lost is drawn.
# link_lost = { color = "red" }
# How a session on hold is drawn.
# on_hold = { color = "bright-black" }
# How a session that needs a newer monitor is drawn.
# upgrade = { color = "magenta" }
# How a session whose link is disconnected is drawn.
# link_disconnected = { color = "bright-black" }
# How a session whose link is dialling is drawn.
# dialling = { color = "cyan" }
# How a session being ended is drawn.
# terminating = { color = "red" }
# How a session being removed is drawn.
# removing = { color = "bright-black" }
# How a session a full relay cannot carry is drawn.
# relay_full = { color = "bright-black" }
# How a session whose link must be paired again is drawn.
# pair_again = { color = "bright-black" }

[tui.theme.toast]
# The border of a toast about a copy. Its color: a colour name, "color(N)" or "#rrggbb".
# copy = { color = "cyan" }
# The border of a toast saying more toasts are waiting. Its color: a colour name, "color(N)" or "#rrggbb".
# overflow = { color = "bright-black" }
# The border of a notice toast. Its color: a colour name, "color(N)" or "#rrggbb".
# notice = { color = "bright-black" }
# The border of a hint toast. Its color: a colour name, "color(N)" or "#rrggbb".
# hint = { color = "magenta" }

[tui.theme.drawer]
# How the highlighted row of a drawer is drawn.
# highlight = { color = "default", inverted = true }
# How the selected session is drawn in the sessions drawer.
# selected = { color = "magenta", bold = true }
# How a drawer's titles are drawn.
# title = { color = "default", bold = true }
# How a drawer's separators are drawn.
# separator = { color = "bright-black" }
# The drawers' tint with chrome off: "auto", or a colour; "default" draws none. "auto", a colour name, "color(N)" or "#rrggbb".
# background = "auto"

[tui.theme.palette]
# How the command palette draws the letters a search matched.
# match = { color = "yellow", bold = true }
# How the command palette draws its highlighted command.
# highlight = { color = "default", inverted = true }
# How the command palette draws a command's keys.
# keys = { color = "default" }
# How the command palette draws a command that cannot run now.
# unavailable = { color = "default", italic = true }

[tui.theme.bar]
# How the status bar draws who controls the session.
# control = { color = "default" }
# How the status bar draws the key mode.
# mode = { color = "cyan" }
# How the status bar draws an error.
# error = { color = "red" }

[tui.keys]
# The key mode the monitor starts in: commands on their own keys, or after the prefix. "direct" or "prefixed".
# mode = "direct"

[web]
# The port the web monitor serves on localhost; if it is taken, the web monitor does not start. 1 to 65535.
# port = 7280
# The public addresses served besides localhost, as a browser's address bar shows them. At most 16 "https://" origins: a host name and an optional port, no path.
# addresses = []
# The transport plugin that makes the web monitor reachable from elsewhere. "none", or a transport plugin's name.
# transport = "none"
# Days without use after which a paired browser must be paired again. 1 to 365.
# pairing_days = 30
# The window width, in CSS pixels, from which a web view has the wide layout. 320 to 4096.
# wide_from_px = 700

# What the wide layout's header shows, in order, and how wide: CSS pixels or a percentage.
# Unset: The wide layout's header shows its default items. Example:
# [[web.header.items]]
# item = "status"
# [[web.header.items]]
# item = "label"
# width = 240

# What the phone layout's strip shows, in order, and how wide: CSS pixels or a percentage.
# Unset: The phone layout's strip shows its default items. Example:
# [[web.strip.items]]
# item = "status"
# [[web.strip.items]]
# item = "label"
# width = 240

[web.notifications]
# Whether a paired browser may turn notifications on; each browser still turns them on itself.
# enabled = true
# Seconds a notification waits while a web view of its browser is focused. 0 to 300.
# hold_seconds = 15
# Push service hosts notifications may be sent to besides the known ones. Exact host names, with no wildcard.
# extra_push_hosts = []

[web.limits]
# Most bytes one session's screen and history take when a web view shows it. 1048576 to 67108864.
# show_bytes = 4194304
```

<!-- End of the generated settings. -->

## Settings no longer used

A setting climon2 no longer uses is **retired**. Your file may still set
it, to any value, and climon2 ignores it. `c2 config` lists the retired
settings your file sets. A retired setting's value never moves to the
setting that replaced it.

<!-- The table below is generated from the config registry. -->

| Setting | No longer used since | Replaced by |
|---|---|---|
| `monitor.bell` | 0.1.0 | the monitor's "Toggle bell" command |
| `monitor.show_key_hints` | 0.1.0 | `tui.show_key_hints` |
| `client.clipboard` | 0.1.0 | nothing |
| `monitor.limits.ui.toast_records` | 0.1.0 | nothing |
| `monitor.limits.ui.toast_bytes` | 0.1.0 | nothing |

<!-- End of the generated table. -->

## How the settings work

**The file format.** It is [TOML](https://toml.io/en/v1.0.0): `# ` starts a
comment, and a key may be set only once. A `[section]` line starts a table, so
`[monitor.limits.memory]` holds `monitor.limits.memory.total_bytes`.

**Missing and unknown settings.** A missing file, table or field means the
default. Fields climon2 does not know are ignored. TOML has no null, so no
setting can be turned off by leaving it empty.

**Keys.** `escape_prefix` can be `Ctrl+A` to `Ctrl+Z`, `Ctrl+[`, `Ctrl+\`,
`Ctrl+]`, `Ctrl+^`, `Ctrl+_` or `Ctrl+Space`; `take_control_key` can be any
of those or one of the keys under **The take-control key** below. Both keys
always exist: leave one out to get its default. `take_control_key` cannot be `Ctrl+[` (that is
Escape), and the two bindings cannot be the same key. Think twice before
making `Ctrl+[` the escape prefix: Ctrl+[ is Escape, so it delays bare Escape,
and in the monitor legacy Alt+s/x/j/? may trigger the shortcuts.

**Clipboard.** When a program in a session copies text with OSC 52, the
session keeps the copy, the [monitor](monitor.md#copies) announces it, and
the copy goes to your clipboard only when you press `Ctrl+Y`; `c2 exec` and
`c2 attach` drop copies. No setting changes this. The old `client.clipboard`
setting is [no longer used](#settings-no-longer-used) and is ignored.
`monitor.limits.payload.clipboard_kib` sets the largest copy, in units of
1024 bytes (1 to 65536, default 1024). It is the one limit that is not in
bytes. `c2 exec` reads it as the largest copy a new session keeps, for that
session's whole life, and a monitor reads it when it starts as the largest
copy it fetches. See [Clipboard copies](terminals.md#clipboard-copies).

**Scrollback.** `scrollback.max_rows` (0 to 100000, default 10000) is how many
rows of normal-screen history a session keeps for redrawing. It is set when the
session starts; attaching never changes it. 0 keeps no history, but the screen
itself is still redrawn.

**Runtime directory.** A session listens on a socket, a file that `c2` and
the monitor connect to. `runtime.directory` is the folder those sockets are
made in. Leave it out and climon2 makes a folder for each climon2 home:
`/tmp/climon2-<user ID>-<hash>` on Linux and macOS, and
`%LOCALAPPDATA%\c2\<hash>` on Windows, where the hash stands for the home's
path.

- **The path** must be absolute, without `..`, and at most 61 bytes long on
  every platform, so that a socket's name still fits after it. climon2 expands
  neither `~` nor variables in the file.
- **Let climon2 make the folder.** When it is missing, climon2 creates it so
  that only you have access; the folder above it must exist. A folder that is
  already there must be a real folder, not a link, that you own and no other
  user may open. On Windows it must have exactly the permissions climon2 gives
  it, which a folder you make yourself does not. climon2 refuses any other
  folder and never changes it.
- **Choose a place that other users cannot change.** climon2 checks the folder
  itself, not the folders above it. Someone who can rename or replace one of
  those can cut you off from your sessions, and on Windows, where the folder's
  permissions are the only protection, could do more.
- **Choose a place that lasts.** A session whose socket is deleted keeps
  running, but nothing can reach it and `c2 list` no longer shows it. So avoid
  `$XDG_RUNTIME_DIR` (usually `/run/user/<user ID>`): Linux may not provide
  it, and normally deletes it when you log out, while a session started with
  `--keep` or `--detached` lives on.
- **Changing it moves nothing.** A session keeps the folder it started in, and
  `list`, `attach` and `kill` still reach it there. Only sessions you start
  afterwards use the new folder.
- **Two climon2 homes may name the same folder.** Each still lists and cleans
  up only its own sessions.

**Key hints.** When `tui.show_key_hints` (default true) is false, the
[monitor](monitor.md) hides the key hints it adds on its own. It never hides a
binding or text from an app. Hints appear in the empty screen, the top row,
the placeholder, the session list footer and toasts. False also stops the key
introduction from opening at start-up. The escape prefix then `?` still opens
it. Your **Don't show again** choice is stored apart from this setting, in
the [preferences file](../behaviour/monitor/saved-files.md), and never
changes it.

**Bell.** There is no bell setting. Toasts ring your terminal's bell unless
`bell = false` is saved in the
[preferences file](../behaviour/monitor/saved-files.md); the redesigned
interface's "Toggle bell" command will save it for you. The old
`monitor.bell` setting is [no longer used](#settings-no-longer-used) and is
ignored.

**Monitor limits.** `monitor.limits` holds the
[operational limits](../behaviour/monitor/operational-limits.md):
sizes in bytes, times in milliseconds (`_ms`), and counts. The monitor checks
and reports all of them, and enforces most. That document says which ones it
does not enforce yet. `history.max_rows` here is the monitor's own history; it
never changes `scrollback.max_rows`.

Each limit is a whole number in this range:

- Times: 1 to 3600000. But `ui.client_quantum_ms` and
  `ui.background_quantum_ms` are 1 to 50.
- `history.max_rows`: 200 to 100000. `ui.fps`: 1 to 120.
  `retry.jitter_percent`: 0 to 50. `resources.max_workers_per_client`: 0 or
  more.
- Everything else: at least 1. The upper bound is 4294967295 for counts, for
  `transfer.chunk_bytes`, and for the `payload` byte limits other than
  `assembly_bytes`. Other byte limits go up to 9223372036854775807.

The limits must also fit together:

- These must each fit inside `memory.total_bytes`: `memory.client_bytes`,
  `history_bytes_total`, the `resources.stack_bytes` and
  `release_bytes` reserves, and every monitor byte limit not already inside a
  smaller total (`transfer.drain_payload_bytes`, `discovery.batch_bytes`,
  `discovery.metadata_file_bytes` and `ui.search_bytes`).
- `history_bytes_per_session` must fit inside both `history_bytes_total` and
  `client_bytes`.
- `queues.request_bytes` and `event_bytes` must each fit inside
  `memory.client_bytes`.
- `payload.assembly_bytes` and `assembly_records` limit how the daemon builds
  notifications. They are not monitor memory, so no monitor total includes
  them.
- `memory.total_bytes` must hold the one copy a monitor fetches at a time,
  with its encoding for your terminal: 2392 bytes for each unit of
  `payload.clipboard_kib`, and 8 more. So `clipboard_kib` can be at most
  `total_bytes` minus 8, divided by 2392. A `clipboard_kib` your file leaves
  out falls to what a total you set can hold.
- For `c2 web`, `memory.total_bytes` must also hold one session and one web
  view at once: 101999055 bytes by default. That grows with
  `web.limits.show_bytes`, `resources.release_bytes`, `resources.stack_bytes`
  and `payload.clipboard_kib`. A total your file leaves out rises to hold
  them. `c2 config set` refuses a smaller one, also if you never run `c2 web`.
- `queues.progress_bytes` must be less than `event_bytes`, and
  `progress_records` less than `event_records`. This leaves room for normal
  work.
- `transfer.chunk_bytes` must fit inside `queues.request_bytes`, inside the
  normal event space (`event_bytes` minus `progress_bytes`), and inside
  `transfer.drain_payload_bytes`. `payload.metadata_record_bytes` must fit
  inside `progress_bytes`, that normal event space, and
  `drain_payload_bytes`.
- `ui.client_quantum_ms` must not be more than `ui.background_quantum_ms`, and
  `retry.initial_ms` not more than `retry.cap_ms`.
- `payload.wire_frame_bytes` and `queues.event_bytes` must each be at least
  16384, so that a [link](links.md) can carry a session's largest name,
  colour and note. The relay checks its own `payload.wire_frame_bytes` the
  same way.

Only the limits your file sets can disagree. A limit you leave out starts at
its default and then moves just far enough to fit the limits you set:

- When a rule compares two limits and you set one, the other follows it, up
  or down. Set `history_bytes_per_session = 1073741824` and
  `history_bytes_total` and `client_bytes` rise to 1073741824, then
  `total_bytes` rises to hold them. Set `total_bytes = 134217728` and
  `history_bytes_total` falls to 134217728.
- `transfer.chunk_bytes` and `payload.metadata_record_bytes` fall to fit the
  normal event space. If you set one of them and leave `event_bytes` out,
  `event_bytes` rises instead. `progress_bytes` is never lowered to make
  room.
- A limit that holds the client library's share or a terminal model (both
  described below) rises to hold it. Nothing inside them is lowered.

The values you set never change. Your file is still refused when two values
you set break a rule, when a limit you set is too small for what must fit
inside it, or when a limit would have to move back the way it came or go past
its range. That error names the limit
that moved, its new value and the setting it moved to fit, for example:
`monitor.limits.memory.history_bytes_total (1073741824, raised to fit
monitor.limits.memory.history_bytes_per_session) may not exceed
monitor.limits.memory.total_bytes (536870912)`.

Because of this, a later climon2 that changes a default never makes your
limits stop fitting together. A limit you set far from the defaults can
squeeze the ones you left out to tiny values without an error: set only
`event_bytes = 65536` and the chunk and metadata record fall to 1 byte. `c2 config` shows every limit that moved and the setting it fits.

`memory.client_bytes` is shared, per session, between the client library
and the monitor's copy of the session's terminal (its **terminal model**).
The library's share is its request and event queues, one wire frame, and its
1048576-byte instance memory: 3407872 bytes by default. It must fit inside
`client_bytes`, and the terminal model gets the rest. A session's clipboard
copy takes none of it: the session keeps the copy, not the monitor.

The monitor also refuses limits too small for one session's terminal model at
the largest session size, 500x200. (`exec` does not check this.) Such a model
needs 16966087 bytes for its current screen plus the history that holds its
latest page. So:

- `memory.client_bytes` must hold that plus the library's share (20373959
  bytes by default).
- `memory.total_bytes` must hold all that plus the monitor's one shared parser
  (22471111 bytes by default).
- `memory.history_bytes_total` and `history_bytes_per_session` must hold that
  history: 12115200 bytes.

A limit here that your file leaves out rises to hold the model; one you set
too small is refused. The error names the first limit to raise. Limits that only just pass will let
such a session in. But to redraw it next to its current model, the model's
share of a client's memory needs at least 33932174 bytes (36029326 in the total
with the parser, plus the library's share). The monitor redraws whenever the
session changes size.

## The relay

The [relay](links.md#run-a-relay) reads one setting of its own,
`relay.limits`, from the same file. Where it listens is no setting: the
`--listen` flag chooses each address, such as `0.0.0.0:7222` or
`[::]:7222`, and the relay remembers them (see
[run a relay](links.md#run-a-relay)).

`relay.limits` takes the names, defaults and checks of `monitor.limits` where a
field applies to a relay, except that `memory.total_bytes` defaults to 268435456.
It has one limit of its own, `memory.queue_bytes_total`: it must fit inside
`memory.total_bytes`, and `queues.request_bytes` and `event_bytes` must each fit
inside it.
A relay limit you leave out gives way to the ones you set in the same way.
The [relay's limits](../behaviour/monitor/operational-limits.md#the-relays-limits)
list which fields apply. The relay reads it once, when it starts.
The monitor and the other commands ignore it.

## The web monitor: `web`

The [web monitor](../../../GLOSSARY.md#web-monitor) reads the `web` table
once, when it starts, and again when it restarts for
[an upgrade](commands.md#the-web-monitor). Besides it, the web monitor uses `client.escape_prefix`,
`client.take_control_key`, `tui.keys.mode`, `tui.show_key_hints`,
`runtime.directory` and `monitor.limits`. No other `tui` setting changes it.

- `web.addresses` lists at most 16 origins, each `https://`, a host name and
  an optional port, with no path, such as `"https://web.example.com:8443"`.
  Upper-case letters are read as lower case and port 443 as no port, so
  `"https://Web.Example.com:443"` is `"https://web.example.com"`. An address
  given as numbers, such as `"https://192.0.2.1"`, is refused.
- `web.transport` is `"none"` or a transport plugin's name: 1 to 32 of `a-z`,
  `0-9` and `-`, starting with a letter. This version has no transport
  plugins, so [`c2 web`](commands.md#the-web-monitor) stops when the setting
  names one.
- `web.notifications.extra_push_hosts` lists host names exactly, with no
  wildcard, scheme or port, such as `"push.example.com"`. Capitals are read
  as lower case. A name with a dot after it and an address given as numbers
  are refused. The web monitor sends notifications to a listed host as it
  does to a known push service, so list only the push service of a browser
  you use; [`c2 web status`](commands.md#whether-it-runs) names a host that
  a browser needed. The list is read when `c2 web` starts.
- `web.header.items` and `web.strip.items` take the seven items of
  `tui.status_bar.items` (see [the status bar items](#the-status-bar-items)),
  each once. A `width` is CSS pixels, 1 to 65535, or `"1%"` to `"100%"`. An
  empty list hides all seven, which is not the same as leaving it out. See
  [the items of the web view](#the-items-of-the-web-view).

A list that names one entry twice is refused, naming the second, such as
`web.addresses[2]: "https://a.example" is listed twice`. `c2 config set`
writes every `web` setting, the two item lists as one inline array, such as
`[{ item = "status" }, { item = "label", width = 240 }]`.

### The items of the web view

The page that `c2 web` serves shows the items in one of two rows. A window at
least `web.wide_from_px` wide has the header, above the session, and a narrower
one has the strip, under it. Each row has a list of its own:

| Setting | Left out, the row shows |
|---|---|
| `web.header.items` | `label`, `status`, `control`, `key_mode`, `error`, `links` |
| `web.strip.items` | `label`, `status`, `control`, `links` |

- The items are shown in the order of the list. `links` in the header is the
  exception: it stays beside the buttons.
- An item with a `width` takes exactly that, and longer text is cut with `…`.
  A percentage is of the room that the row has for its items. Without a
  `width` an item is as wide as its text, and takes no room while it has none.
- When the row is too narrow, a `label` without a `width` is cut first, down
  to 64 pixels. Then items are dropped from the end of the list, one at a
  time. In the header's own list, `error` is cut before anything is dropped.
- The strip shows what is wrong with the session only when its list has
  `error`. Without it, the session's row in the sessions list says so.
- The strip's `control` is blank while this web view controls the session.
- The buttons are not items, so no list hides them.

`links` and `palette_hint` show nothing yet.

`c2 web` takes `--port`, `--address` and `--transport`, which each take the
place of `web.port`, `web.addresses` and `web.transport` for one run. They
never change the file.

## Who reads what

`exec` checks the whole file, `tui` included, before it starts the
session, so a mistake shows up at the first `c2` command that starts one.
`attach` checks only `client`. The monitor checks `client`, `runtime`,
`monitor` and `tui`. The relay checks `runtime` and `relay`. The
[web monitor](../../../GLOSSARY.md#web-monitor) checks every table, `relay`
included, so a mistake anywhere stops `c2 web`. `exec` checks `web` too.
`list` and `kill` do not read the file. `exec`, the monitor and the relay
also check the folder `runtime.directory` names; `c2 config` checks only its
path.

Any error exits 125 before anything starts. Errors include: bad TOML,
repeated keys, wrong types, bad key names, two bindings on one key, values out of range, limits that do
not fit together, and, for the monitor, limits too small for its terminal
model. A file that is not TOML is reported as
`config.toml is malformed: <reason> at line L, column C`. Any other error
starts `config.toml is invalid:` and names the setting by its full path,
such as `monitor.limits.ui.fps: invalid type: string "x", expected u32`.

`c2 config` makes all five checks at once and shows which commands refuse
the file and why (see [a file with mistakes](commands.md#a-file-with-mistakes)).

Each command reads the file once. There is no environment variable to
override it, nothing creates it but `c2 config set`, and changes are not
picked up while a command runs. Only `c2 config set` and `c2 config unset`
ever change it.

## The terminal interface: `tui`

The `tui` section holds the settings of the monitor's terminal interface,
specified in
[Specify the tui settings and the preference and key binding files](https://github.com/jackgeek/climon2/issues/614).
Most belong to the redesigned interface, whose design is in
[`docs/tui/`](../../tui/README.md) and which is being built now: the monitor
and `exec` already check every setting below, but today's monitor acts only
on `show_key_hints`. The relay's interface will share them. Their defaults
are under [Every setting](#every-setting).

**Who reads it.** The monitor checks `client`, `runtime`, `monitor` and `tui`.
`exec` checks the whole file, `tui` included, so a mistake shows up at the
first `c2` command that starts a session. `attach` checks only
`client`. As elsewhere in the file, a missing field takes its default, a name
climon2 does not know is ignored (a status or command ID included), and any
error exits 125 before anything starts.

**Settings that moved or went.** `monitor.show_key_hints` is now
`tui.show_key_hints`, and `monitor.bell` gave way to the monitor's "Toggle
bell" command, which turns the bell on or off and remembers your choice. Both
old settings are [no longer used](#settings-no-longer-used). There is no chrome
setting: the "Toggle chrome" command switches between a framed box for the
session's status at the top of the screen and a single status row with
borderless drawers, and remembers your choice. What the monitor remembers is
in [the files the monitor saves](../behaviour/monitor/saved-files.md).

**Key hints.** `tui.show_key_hints` (default true) shows how to open the
command palette in the status drawer, and the one-off first-run toast. False
hides both and never hides a binding.

**Session drawer widths.** The session list opens as a drawer on the left, in
a small or a large size. A width is a whole number of cells from 8 to 65535,
or exactly `"N%"` of the terminal's width, N a whole number from 1 to 100 with
no spaces, decimals or leading zeros. The result stays between 8 cells and the
terminal's width minus 10, and the large drawer is never narrower than the
small one. You can change the small width in the monitor; your choice is
remembered and replaces the setting until you remove it from the preferences
file.

**Animations.** `animations` (true or false) turns every animation on or off.
Each `animation_ms` value is a whole number from 0 to 5000 milliseconds; 0
makes that step immediate.

**Toasts.** `toast.position` is one of nine places: `top`, `center` or
`bottom`, then `-left`, `-middle` or `-right`. `toast.margin` keeps toasts
away from the edges: `rows` and `columns` are whole numbers from 0 to 10.

**Colours.** `color` is `"auto"` or `"never"`. Setting the `NO_COLOR`
environment variable to anything nonempty is the same as `"never"`, though a
`color` that is neither value is still an error. Without colour the monitor
sends no colour queries, ignores every `color` in `theme` and
`drawer.background`, and keeps `bold`, `inverted` and `italic`; drawers then
show their edges with lines and the status bar is reversed.

A colour is one of:

- `default`, the terminal's own text colour;
- an ANSI name in lower case: `black`, `red`, `green`, `yellow`, `blue`,
  `magenta`, `cyan`, `white`, or `bright-` and one of those;
- `"color(N)"`, written exactly so, for a 256-colour index N from 0 to 255;
- `"#rrggbb"`, with hex digits in either case.

ANSI names follow your terminal's theme; the others do not.

**Theme.** Each status under `theme.status`, and every other element under
`theme`, takes `color` and the true-or-false styles `bold`, `inverted` and
`italic`: the session list's highlighted row, selected session, titles and
separators (`drawer`), the command palette (`palette`) and the status bar's
slots (`bar`). A missing field takes the default above. A
toast border under `theme.toast` reads only `color`. Borders follow the
session's own colour and have no setting. `drawer.background` colours the
drawers with chrome off: `"auto"` blends your terminal's own background
slightly toward its text colour, `"default"` draws no tint, and any colour
paints it.

**Keys.** `keys.mode`, `"direct"` or `"prefixed"`, is the starting key mode
until you switch it in the monitor, which remembers your choice.

No setting holds a command's keys, apart from `client.escape_prefix` and
`client.take_control_key`. You change every other command's keys on the
monitor's key bindings screen, which saves them in
`<climon2 home>/keybindings.toml`. You may also edit that file: under
`[bindings]`, each command ID is written in quotes, because it contains dots,
and its value is a key, a list of up to two keys, or `[]` for none, so
`"links.open" = "Ctrl+L"` is the same as `"links.open" = ["Ctrl+L"]`. The
[keyboard design](../../tui/keyboard.md) lists every command and its default,
and the
[saved files specification](../behaviour/monitor/saved-files.md#the-saved-key-bindings-file)
describes the file.

In that file a key is written as its modifiers and its key joined by `+`. Names ignore
case and modifiers may come in any order, so `ctrl+t` and `Ctrl+T` are the
same key, as are `Shift+Ctrl+T` and `Ctrl+Shift+T`. With a modifier a letter's case does not matter; Shift is
always written out, so `Ctrl+Shift+T` is a different key from `Ctrl+T`. The
monitor shows every key one way: Ctrl, Alt, Shift, then the key, letters in
upper case. A key is one of:

- **A prefix command**, run after the prefix: one printable character other
  than a space; `Shift+` and a letter; or `Up`, `Down`, `Left`, `Right`,
  `PageUp`, `PageDown`, `Home`, `End` or `Delete`. A letter names its key, so `t` and
  `T` are the same key and an upper-case T is `Shift+T`. Other characters,
  such as `?` and `+`, are written as they are, never with Shift.
- `Ctrl+`, `Ctrl+Shift+`, `Alt+` or `Alt+Shift+` and a letter.
  `Ctrl+Shift+` keys work only in terminals with the
  [kitty keyboard protocol](../protocol/TERMS.md#kitty-keyboard-protocol).
  `Alt+` keys may not work on macOS unless the terminal sends Option as Alt
  (Meta), or in the web monitor; Zellij's default keys take `Alt+F`, `N`,
  `I`, `O`, `H`, `J`, `K`, `L` and `P`, and `Alt+Shift+P`. `Alt+Shift+O` cannot
  be bound, because it looks like the start of another key.
- `Ctrl+` or `Alt+` and `Up`, `Down`, `Left`, `Right`, `PageUp`, `PageDown`,
  `Home` or `End`.
- `Ctrl+]`, `Ctrl+^`, `Ctrl+_` or `Ctrl+Space`. `Ctrl+5`, `Ctrl+6` and
  `Ctrl+7` are the same keys as `Ctrl+]`, `Ctrl+^` and `Ctrl+_`, and the
  monitor shows them that way, because they are easier to press on many
  keyboard layouts. No other `Ctrl+<digit>` is a key.

These cannot be bound, with or without Shift, because they belong to the
terminal or the shell: `Ctrl+C`, `Ctrl+D`, `Ctrl+Z`, `Ctrl+\`, `Ctrl+H`
(Backspace), `Ctrl+I` (Tab), `Ctrl+J` and `Ctrl+M` (Enter), and `Ctrl+[`
(Escape). Neither can `Ctrl+Alt` with a letter, which is AltGr on Windows,
nor `session.take_control`, whose key is `client.take_control_key`.

No command may use the prefix, so a default that is the prefix is dropped:
with the prefix `Ctrl+P`, the palette keeps only prefix `P`. A key you give a
command is taken from any other command that had it.

**The take-control key.** `client.take_control_key` defaults to `t`, in
the monitor and in `c2 attach`, which takes control only while the session is
shown as controlled elsewhere or not controlled here. It is one printable
character other than a space, `Shift` and a letter, or one of the `Ctrl`
keys above; it travels to the session as one byte, so no `Alt` or named key
can be it, and it cannot be turned off. A plain character or `Shift` and a
letter never clashes with anything, because typed keys reach no session
while the placeholder shows. With `Ctrl` it cannot be the prefix or any
command's key, nor a key that cannot be bound.

**Error messages.** Each starts `config.toml is invalid:` and names the
setting by its full path. The first error found is reported:

- `tui.animation_ms.toast_hold must be an integer from 0 to 5000`
- `tui.chrome_dimensions.session_drawer.small.width must be 8 to 65535 cells or "1%" to "100%"`
- `tui.toast.position must be one of top-left, top-middle, top-right, center-left, center-middle, center-right, bottom-left, bottom-middle, bottom-right`
- `tui.color must be "auto" or "never"`
- `tui.theme.status.running.color is not a colour: "blu"`
- `tui.theme.drawer.highlight.bold must be true or false`
- `tui.keys.mode must be "direct" or "prefixed"`
- `tui.theme.status.idle must be a table`

A key that cannot be bound is refused with its reason, on the key bindings
screen and in the notice about a saved file that holds one. The reasons are
`Ctrl+C is interrupt`,
`Ctrl+D is end of input`, `Ctrl+Z is suspend`, `Ctrl+\ is quit`,
`Ctrl+H is Backspace`, `Ctrl+I is Tab`, `Ctrl+J is Enter`,
`Ctrl+M is Enter`, `Ctrl+[ is Escape`, `Ctrl+Alt is AltGr on Windows` and
`Alt+Shift+O looks like the start of another key`.

### The status bar items

The status drawer, the framed box at the top of the screen, shows the
session's label and the command-palette hint in its top border and a row of
slots inside: status, control, key mode, error and links. With chrome off a
single status bar row shows the same. `tui.status_bar.items` chooses what
both show, in what order and how wide:

```toml
[[tui.status_bar.items]]
item = "status"
width = 18

[[tui.status_bar.items]]
item = "label"

[[tui.status_bar.items]]
item = "error"
width = "40%"

[[tui.status_bar.items]]
item = "palette_hint"
```

Each entry names one `item`: `status`, `control`, `key_mode`, `error`,
`links` (which machine [the session comes from](links.md#in-the-redesigned-monitor)),
`label` (the session's name and title) or `palette_hint`. The list
order is the order on screen, and an item you leave out is hidden. In the
status drawer the label and the hint stay in the top border; the other items
fill the row inside.

`width` is optional: a whole number of cells from 1 to 65535, or `"N%"` of
the row, N a whole number from 1 to 100. An item with a width always takes
exactly that space, padded or cut with `…`; without one it takes the width of
what it shows. When the row is too narrow, items are dropped from the end of
the list first. `links` without a width first loses the name after its marks.

A long label, such as a remote session's name and title with its machine, can
push the items after it off the bar. Give `label` a width to keep them on it:
a longer label is cut with `…`. This list keeps the bar's usual order and
gives the label at most 40% of the row:

```toml
[[tui.status_bar.items]]
item = "label"
width = "40%"

[[tui.status_bar.items]]
item = "status"

[[tui.status_bar.items]]
item = "control"

[[tui.status_bar.items]]
item = "key_mode"

[[tui.status_bar.items]]
item = "error"

[[tui.status_bar.items]]
item = "links"

[[tui.status_bar.items]]
item = "palette_hint"
```

`c2 config set tui.status_bar.items` takes the list as one inline array in
quotes for the shell, such as
`'[{ item = "label", width = "40%" }, { item = "status" }]'`, and writes it
on one line. A list you wrote as `[[tui.status_bar.items]]` tables, as above,
is yours to edit by hand.

Without the setting, the drawer and the bar look as the
[chrome specification](../behaviour/monitor/chrome.md#choosing-the-items)
describes. The setting is read only at start-up, and the web monitor will not
read it. Its errors, with entries counted from 1, follow the other `tui`
errors above:

- `tui.status_bar.items[3].item must be one of status, control, key_mode, error, links, label, palette_hint`
- `tui.status_bar.items[3].item: "status" is listed twice`
- `tui.status_bar.items[3].width must be 1 to 65535 cells or "1%" to "100%"`
- `tui.status_bar.items must be a list of tables`
- `tui.status_bar.items[3] must be a table`
