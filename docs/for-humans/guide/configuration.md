# Configuration

Every setting in the config file, its default and its allowed values.

climon2 reads an optional `<climon2 home>/config.toml`. `c2 config` shows
each setting with your value and its default, `c2 config set` sets one
setting in the file, and `c2 config unset` removes one (see
[Settings](commands.md#settings)). These are the defaults:

```toml
[client]
# Ctrl+[ is Escape: it delays bare Escape, and in the monitor legacy Alt+s/x/j/? may trigger the shortcuts.
escape_prefix = "Ctrl+]"
take_control_key = "T"

[scrollback]
max_rows = 10000

[monitor.limits.memory]
total_bytes = 603979776
client_bytes = 67174400
history_bytes_per_session = 16777216
history_bytes_total = 268435456
queue_bytes_total = 67108864

[monitor.limits.history]
max_rows = 10000

[monitor.limits.resources]
stack_bytes = 2097152
max_workers_per_client = 2
descriptors_per_client = 12
descriptors_per_load = 12
descriptor_headroom = 64
release_bytes = 67108864

[monitor.limits.queues]
request_bytes = 262144
request_records = 64
event_bytes = 1048576
event_records = 1024
progress_bytes = 65536
progress_records = 32
deliveries = 8
operations = 16

[monitor.limits.transfer]
chunk_bytes = 65536
drain_records = 64
drain_payload_bytes = 65536

[monitor.limits.payload]
wire_frame_bytes = 1048576
metadata_record_bytes = 16384
title_bytes = 4096
notification_title_bytes = 4096
notification_body_bytes = 8192
assembly_records = 32
assembly_bytes = 65536

[monitor.limits.scheduling]
probes = 8
loads = 2
starts = 8
newer_start_burst = 8

[monitor.limits.discovery]
pass_ms = 30000
stall_ms = 5000
batch_records = 128
batch_bytes = 1048576
metadata_file_bytes = 262144
metadata_depth = 32

[monitor.limits.deadlines]
load_ms = 10000
start_ms = 10000
operation_ms = 5000
kill_ms = 10000
restoration_stall_ms = 5000
restoration_total_ms = 60000
delivery_stall_ms = 5000
leave_ms = 5000
cleanup_ms = 10000
shutdown_ms = 10000
final_host_ms = 1000
assembly_ms = 5000

[monitor.limits.retry]
initial_ms = 1000
cap_ms = 30000
jitter_percent = 20
admission_ms = 1000

[monitor.limits.ui]
fps = 30
client_quantum_ms = 2
background_quantum_ms = 8
search_bytes = 4096
```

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
Escape), and the two bindings cannot be the same key.

**Clipboard.** When a program in a session copies text with OSC 52, the
[monitor](monitor.md#copies) offers the copy and sends it to your clipboard
only when you press `Ctrl+Y`; `c2 exec` and `c2 attach`
drop copies. No setting changes this, and an old `client.clipboard` field
is ignored like any other unknown field. Copies need
`monitor.limits.transfer.drain_payload_bytes` of at least 65536 (the
default) to reach the monitor. See
[Clipboard copies](terminals.md#clipboard-copies).

**Scrollback.** `scrollback.max_rows` (0 to 100000, default 10000) is how many
rows of normal-screen history a session keeps for redrawing. It is set when the
session starts; attaching never changes it. 0 keeps no history, but the screen
itself is still redrawn.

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
interface's "Toggle bell" command will save it for you. An old
`monitor.bell` is ignored like any unknown field.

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
  `history_bytes_total`, `queue_bytes_total`, the `resources.stack_bytes` and
  `release_bytes` reserves, and every monitor byte limit not already inside a
  smaller total (`transfer.drain_payload_bytes`, `discovery.batch_bytes`,
  `discovery.metadata_file_bytes` and `ui.search_bytes`).
- `history_bytes_per_session` must fit inside both `history_bytes_total` and
  `client_bytes`.
- `queues.request_bytes` and `event_bytes` must each fit inside both
  `memory.queue_bytes_total` and `memory.client_bytes`.
- `payload.assembly_bytes` and `assembly_records` limit how the daemon builds
  notifications. They are not monitor memory, so no monitor total includes
  them.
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
inside it, or when a limit would have to move back the way it came, go past
its range or drop below 16384 in `event_bytes`. That error names the limit
that moved, its new value and the setting it moved to fit, for example:
`monitor.limits.memory.history_bytes_total (1073741824, raised to fit
monitor.limits.memory.history_bytes_per_session) may not exceed
monitor.limits.memory.total_bytes (536870912)`.

Because of this, a later climon2 that changes a default never makes your
limits stop fitting together. A limit you set far from the defaults can
squeeze the ones you left out to tiny values without an error: set only
`event_bytes = 65536` and the chunk and metadata record fall to 1 byte. `c2 config` shows every limit that moved and the setting it fits.

`memory.client_bytes` is shared, per session, between the client library,
the session's last clipboard copy and the monitor's copy of the session's
terminal (its **terminal model**). The library's share is its request and
event queues, one wire frame, and its 1048576-byte instance memory: 3407872
bytes by default. The copy takes 65536 bytes. Both must fit inside
`client_bytes`, and the terminal model gets the rest.

The monitor also refuses limits too small for one session's terminal model at
the largest session size, 500x200. (`exec` does not check this.) Such a model
needs 16966087 bytes for its current screen plus the history that holds its
latest page. So:

- `memory.client_bytes` must hold that plus the library's share and the
  copy (20439495 bytes by default).
- `memory.total_bytes` must hold all that plus the monitor's one shared parser
  (22536647 bytes by default).
- `memory.history_bytes_total` and `history_bytes_per_session` must hold that
  history: 12115200 bytes.

A limit here that your file leaves out rises to hold the model; one you set
too small is refused. The error names the first limit to raise. Limits that only just pass will let
such a session in. But to redraw it next to its current model, the model's
share of a client's memory needs at least 33932174 bytes (36029326 in the total
with the parser, plus the library's share and the copy). The monitor redraws whenever the
session changes size.

## The relay

The [relay](links.md#run-a-relay) reads one setting of its own,
`relay.limits`, from the same file. Where it listens is no setting: the
`--listen` flag chooses each address, such as `0.0.0.0:7222` or
`[::]:7222`, and the relay remembers them (see
[run a relay](links.md#run-a-relay)).

`relay.limits` takes the names, defaults and checks of `monitor.limits` where a
field applies to a relay, except that `memory.total_bytes` defaults to 268435456.
A relay limit you leave out gives way to the ones you set in the same way.
The [relay's limits](../behaviour/monitor/operational-limits.md#the-relays-limits)
list which fields apply. The relay reads it once, when it starts.
The monitor and the other commands ignore it.

## Who reads what

`exec` checks the whole file, `tui` included, before it starts the
session, so a mistake shows up at the first `c2` command that starts one.
`attach` checks only `client`. The monitor checks `client`, `monitor` and
`tui`. The relay reads `relay`. `list` and `kill` do not read the file.

Any error exits 125 before anything starts. Errors include: bad TOML,
repeated keys, wrong types, bad key names, two bindings on one key, values out of range, limits that do
not fit together, and, for the monitor, limits too small for its terminal
model. A file that is not TOML is reported as
`config.toml is malformed: <reason> at line L, column C`. Any other error
starts `config.toml is invalid:` and names the setting by its full path,
such as `monitor.limits.ui.fps: invalid type: string "x", expected u32`.

`c2 config` makes all four checks at once and shows which commands refuse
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
on `show_key_hints`. The relay's interface will share them. These are the
defaults:

```toml
[tui]
show_key_hints = true      # false hides the command palette hint and the first-run toast
animations = true          # false: nothing moves, and colours are not queried
color = "auto"             # "never": no colour (NO_COLOR also does this)

[tui.chrome_dimensions.session_drawer]
small = { width = "20%" }  # cells, or "N%" of the terminal's width
large = { width = "80%" }

[tui.animation_ms]
drawer_slide = 150
drawer_text_fade_out = 100
drawer_text_fade_in = 100
toast_border = 400
toast_hold = 2000
toast_fade = 300

[tui.toast]
position = "bottom-right"  # top, center or bottom, then -left, -middle or -right
margin = { rows = 1, columns = 2 }

# [[tui.status_bar.items]] # what the status drawer and bar show: see "The status bar items"

[tui.theme.status]
needs_attention    = { color = "yellow", bold = true, inverted = true }
acknowledged       = { color = "cyan", inverted = true }
running            = { color = "blue", inverted = true }
idle               = { color = "default", inverted = true }
failed             = { color = "red" }
succeeded          = { color = "green" }
starting           = { color = "bright-black" }
awaiting_resources = { color = "bright-black" }
unavailable        = { color = "red" }
disconnected       = { color = "bright-black" }
link_lost          = { color = "red" }
on_hold            = { color = "bright-black" }
upgrade            = { color = "magenta" }
link_disconnected  = { color = "bright-black" }
dialling           = { color = "cyan" }
terminating        = { color = "red" }
removing           = { color = "bright-black" }
relay_full         = { color = "bright-black" }
pair_again         = { color = "bright-black" }

[tui.theme.toast]
copy     = { color = "cyan" }
overflow = { color = "bright-black" }
notice   = { color = "bright-black" }
hint     = { color = "magenta" }

[tui.theme.drawer]
highlight  = { inverted = true }
selected   = { color = "magenta", bold = true }
title      = { bold = true }
separator  = { color = "bright-black" }
background = "auto"

[tui.theme.palette]
match       = { color = "yellow", bold = true }
highlight   = { inverted = true }
keys        = { color = "default" }
unavailable = { italic = true }

[tui.theme.bar]
control = { color = "default" }
mode    = { color = "cyan" }
error   = { color = "red" }

[tui.keys]
mode = "direct"            # "direct": commands on their own keys; "prefixed": every command needs the prefix

[tui.keys.bindings]        # command ID, in quotes, to a key or a list of up to two keys
# "clipboard.copy" = "Ctrl+Y"
# "sessions.large" = ["Ctrl+G", "G"]
# "session.delete" = []
```

**Who reads it.** The monitor checks `client`, `monitor` and `tui`. `exec`
checks the whole file, `tui` included, so a mistake shows up at the
first `c2` command that starts a session. `attach` checks only
`client`. As elsewhere in the file, a missing field takes its default, a name
climon2 does not know is ignored (a status or command ID included), and any
error exits 125 before anything starts.

**Settings that moved or went.** `monitor.show_key_hints` is now
`tui.show_key_hints`. `monitor.bell` is removed: the monitor's "Toggle bell"
command turns the bell on or off and remembers your choice. There is no chrome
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
`keys.bindings` changes a command's keys; the
[keyboard design](../../tui/keyboard.md) lists every command and its default.
Each command ID is written in quotes, because it contains dots, and its value
is a key, a list of up to two keys, or `[]` for none.

A key is written as its modifiers and its key joined by `+`. Names ignore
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

No command may use the prefix, and two commands in this file may not share a
key. A binding here takes its key from another command's default, and a
default that is the prefix is dropped: with the prefix `Ctrl+P`, the palette
keeps only prefix `P`. Keys you change in the monitor's key bindings screen
win over this setting, and take their key from any command that had it. The
monitor saves them in `<climon2 home>/keybindings.toml`, which you may also
edit: each command's keys are written as here, a key, a list of up to two
keys, or `[]` for none, so `"links.open" = "Ctrl+L"` is the same as
`"links.open" = ["Ctrl+L"]`. The
[saved files specification](../behaviour/monitor/saved-files.md#the-saved-key-bindings-file)
describes the file.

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
- `tui.keys.bindings.exit: invalid key string "Ctrl+F1"`
- `tui.keys.bindings.exit: Ctrl+C cannot be bound: Ctrl+C is interrupt`
- `tui.keys.bindings.palette: Ctrl+] is the prefix`
- `tui.keys.bindings.exit and tui.keys.bindings.palette both use Ctrl+E`
- `tui.keys.bindings.session.take_control: set client.take_control_key instead`
- `tui.keys.bindings.palette has more than two keys`
- `tui.keys.bindings.palette must be a key or a list of up to two keys`
- `tui.theme.status.idle must be a table`

The reasons for keys that cannot be bound are `Ctrl+C is interrupt`,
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
`links`, `label` (the session's name and title) or `palette_hint`. The list
order is the order on screen, and an item you leave out is hidden. In the
status drawer the label and the hint stay in the top border; the other items
fill the row inside.

`width` is optional: a whole number of cells from 1 to 65535, or `"N%"` of
the row, N a whole number from 1 to 100. An item with a width always takes
exactly that space, padded or cut with `…`; without one it takes the width of
what it shows. When the row is too narrow, items are dropped from the end of
the list first.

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
