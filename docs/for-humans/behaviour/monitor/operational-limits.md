# Monitor operational limits

**Status: agreed specification, implemented only as follows:
the relay applies `relay.limits` as [The relay's limits](#the-relays-limits)
says ([#514](https://github.com/jackgeek/climon2/issues/514)); the monitor and `exec` validate the `monitor.limits` configuration and the
monitor reports its effective values
([#82](https://github.com/jackgeek/climon2/issues/82)). At startup the monitor
alone also refuses limits that cannot hold one session's mandatory current
model and recent page
([#167](https://github.com/jackgeek/climon2/issues/167)), and the web monitor
limits that cannot hold one web view beside it
([#1384](https://github.com/jackgeek/climon2/issues/1384)). `exec` passes the
notification assembly limits to the session daemon, which enforces them
with the release-constant notification text and record bounds
([#98](https://github.com/jackgeek/climon2/issues/98)). `exec` also passes
it `payload.clipboard_kib`, the largest clipboard copy it holds, and the
monitor pulls no larger copy and keeps the pull allowance within
`memory.total_bytes`
([#1273](https://github.com/jackgeek/climon2/issues/1273)). Operating-system
limits are checked at admission
([#120](https://github.com/jackgeek/climon2/issues/120)). The client library
rejects native instance limits it cannot honour, bounds worker cleanup by
`cleanup_ms` and keeps its failure diagnostic within `event_bytes`
([#85](https://github.com/jackgeek/climon2/issues/85)). For passive monitor
connections it also enforces its request and event queues, outstanding
operations and their outcome reserves, deliveries, drain ceilings,
`wire_frame_bytes`, `metadata_record_bytes`, `title_bytes`, `start_ms` and
`leave_ms` ([#93](https://github.com/jackgeek/climon2/issues/93)),
`chunk_bytes`, `operation_ms` and `delivery_stall_ms` for control and display
([#94](https://github.com/jackgeek/climon2/issues/94)), `kill_ms` for Kill
([#96](https://github.com/jackgeek/climon2/issues/96)), and
`notification_title_bytes` and `notification_body_bytes` for notifications
([#98](https://github.com/jackgeek/climon2/issues/98)). It
keeps the progress reserve inside the event allowance for protected
progress, bounds each restoration by `restoration_stall_ms` and
`restoration_total_ms`, and never wraps its snapshot counters or wire
request IDs ([#99](https://github.com/jackgeek/climon2/issues/99)). The
session daemon keeps revision-1 connections within its own existing bounds,
emits frames, titles and metadata records within the derived release
constants, and never wraps request IDs, control periods or restoration IDs
([#90](https://github.com/jackgeek/climon2/issues/90), see the
[wire reference](../../protocol/daemon-client/README.md#implemented-bounds)).
The monitor ([#119](https://github.com/jackgeek/climon2/issues/119)) splits
`memory.client_bytes` between each library instance and its model; drops,
read-only and passively retried, a session whose model refuses an update;
charges reports in flight to each client's `queues.event_bytes`, failing a
client congested past `deadlines.delivery_stall_ms`; keeps history within
`history_bytes_per_session`, `history_bytes_total` and `total_bytes` by the
pressure order below; paints output at most `ui.fps` frames a second;
rotates client work within the `ui` quanta; and never wraps connection
generations or request IDs (see the
[monitor README](../../../../crates/climon2-monitor/README.md#memory-accounting-bounded-history-and-cadence-119)
for what it does not yet charge or enforce). It also
([#120](https://github.com/jackgeek/climon2/issues/120)) reserves each release
load and each client's create against `memory.total_bytes`, the operating
system's descriptor limit less `resources.descriptor_headroom` and the
`resources` reservations, raised to a loaded release's qualified
requirements; leaves what it cannot admit resource-blocked, reconsidered at
most once per `retry.admission_ms`; rejects qualified workers above
`resources.max_workers_per_client`; starts clients within `scheduling.loads`,
`scheduling.starts` and `scheduling.newer_start_burst`; and reports a load
past `deadlines.load_ms` (see the
[monitor README](../../../../crates/climon2-monitor/README.md#admission-and-fair-scheduling-120)
for what it does not yet do). The monitor also bounds discovery by
`scheduling.probes` and the `discovery` limits
([#106](https://github.com/jackgeek/climon2/issues/106)), the selector's
search by `ui.search_bytes`
([#113](https://github.com/jackgeek/climon2/issues/113)), initial selection
by `deadlines.start_ms` ([#266](https://github.com/jackgeek/climon2/issues/266)),
passive retries by the `retry` backoff
([#116](https://github.com/jackgeek/climon2/issues/116)), and shutdown by
`deadlines.shutdown_ms`, `operation_ms` and `final_host_ms`
([#118](https://github.com/jackgeek/climon2/issues/118)); nothing else
enforces the limits yet.** This resolves
[Define monitor operational limits](https://github.com/jackgeek/climon2/issues/69).
It supplies requirements and evidence, not executable code or a benchmark suite.

The [monitor](../../../../GLOSSARY.md#sessions) eagerly schedules a
[client](../../../../GLOSSARY.md#sessions) for every discovered
[live session](../../../../GLOSSARY.md#sessions). Finite resources cannot guarantee
unlimited simultaneous clients. Exhaustion must be visible, bounded and fair;
it never authorizes silent omission, client eviction or fabricated success.

Read the [glossary](../../../../GLOSSARY.md), [protocol overview](../../protocol/README.md),
[embedding contract](../../protocol/library-embedding.md),
[daemon wire](../../protocol/daemon-client/README.md),
[terminal integration](../../protocol/terminal-integration.md),
[status mechanics](../session-status.md), [selector](selector.md), and
[lifecycle](lifecycle.md) together. Complete native declarations are
specified in [native revision 1](../../protocol/monitor-client/README.md);
[final acceptance](https://github.com/jackgeek/climon2/issues/62) incorporates
the implementation obligations below.

## Configuration and communication of limits

Operational settings live in the existing
[climon2-home](../../../../GLOSSARY.md#installation) [TOML](../../protocol/TERMS.md#toml)
configuration, under `monitor.limits`. Read and validate one snapshot before
changing the [host](../../../../GLOSSARY.md#sessions) terminal. No live reload is implied.
Tables below name fields relative to `monitor.limits`; omitted fields use their
listed defaults. Byte fields use [bytes](../../protocol/TERMS.md#byte), duration fields
milliseconds, other counts integers, and jitter integer percentages. One
field is in units of 1,024 bytes and says so in its name,
`payload.clipboard_kib`.
[MiB](../../protocol/TERMS.md#mib) in explanatory tables is not a configuration suffix.

Null, wrong types, duplicate known fields, overflow and inconsistent settings
are explicit startup errors. Only values the file sets can be inconsistent: a
limit the file leaves unset gives way to the limits it sets
([#970](https://github.com/jackgeek/climon2/issues/970)), as
[Limits the file leaves unset](#limits-the-file-leaves-unset) describes.
Unknown/unrelated fields retain the existing ignore rule. Convert integers to their native types with checked bounds.
Byte/count budgets are positive; `resources.max_workers_per_client` may be zero.
History rows range from 200 through 100,000, duration fields from 1 through
3,600,000 ms, [frame](../../protocol/TERMS.md#frame) ceilings through positive `u32`,
and render ceilings from
1 through 120 fps. Processing quanta range from 1 through 50 ms, with the
per-client quantum no larger than the aggregate quantum. Retry initial delay
must not exceed its cap; jitter ranges from 0 through 50%.

Validate sub-budgets against the total, reserves against their containing queues,
chunk/record maxima against usable capacity, and the mandatory current model and
recent-page allocation requirements against history/client/aggregate limits.
There must be capacity for both ordinary work and the progress reserve.
Counts must fit the interface and applicable operating-system limits.
Changing a setting never makes an allocation-aware engine unnecessary.
These are ceilings, not instructions to preallocate every client's maximum.

The monitor checks the mandatory current model and recent page at startup,
before the host terminal changes, for one [session](../../../../GLOSSARY.md#sessions)
at the largest supported geometry, 500x200, as `climon2-vt` charges a
terminal model there
([ADR 0007](../../../adr/0007-daemon-owned-virtual-terminal.md#monitor-models-bounded-by-allocation-on-the-unchanged-engine)):
the current model (the 32 KiB reserve and both screens, 4,850,887 bytes) and
the first 1000-row history chunk, which holds its recent page and is admitted
at the first scroll (12,115,200 bytes), beside the monitor's one shared vte
parser (2,097,152 bytes,
[#166](https://github.com/jackgeek/climon2/issues/166)).
`memory.client_bytes` is split between the session's client library and
its terminal model
([#119](https://github.com/jackgeek/climon2/issues/119)): the
library's `client_bytes` is its request and event queues, one wire frame
and its 1,048,576-byte instance allocation (3,407,872 bytes by default),
which must fit `memory.client_bytes`, and the model may hold the rest,
never a second allowance. A monitor holds no
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) for a
session, so none is counted here
([ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)).
`memory.total_bytes` must hold the parser, the
model and page and the library's share, 22,471,111 bytes by
default; `memory.client_bytes` the model, page and library share,
20,373,959 bytes by default, since the parser is the monitor's, not a client's;
`memory.history_bytes_total`, then `history_bytes_per_session`, must hold
the page. Each total is checked before the budgets it contains, so a refusal
names the limit to raise, with both byte counts. `exec` does not make this
check: only the monitor has terminal models.

`c2 web` checks, too, that `memory.total_bytes` holds one session and one web
view at once ([#1384](https://github.com/jackgeek/climon2/issues/1384)): the
parser, that session's model, page and library share, its client's stack
(`resources.stack_bytes`), one release (`resources.release_bytes`), the room
for one clipboard copy, and what a web view reserves
([Web views in the total](#web-views-in-the-total)). That is 102,130,127 bytes
by default. A total that the file leaves out rises to hold them. One that it
sets lower stops `c2 web` at its start, naming the total. `c2 config` makes
the same check, and `c2 config set` saves no value that fails it. The terminal
monitor does not make it, as it has no web views.

The check guarantees admission, not restoration. A restoration is staged in a
second model beside the current one, whose first history chunk never yields
to it, and a restoration carries history, so it admits its own first chunk:
staging one at 500x200 needs room for both models, at least 33,932,174 bytes
in the model's share of a client's budget and, with the parser, 36,029,326
in the total beside the library's share and the copy (ADR
0007's 32.36 MiB per staged pair), more once the current model's history has
grown. Limits below that admit the largest session but cannot stage its
restoration, which follows every monitor-mode geometry change
([#89](https://github.com/jackgeek/climon2/issues/89)).

Report effective configured values, qualified reservations and exhaustion
diagnostics explicitly. Classification and peer visibility are:

| Class | Examples | How applicable values are learned |
|---|---|---|
| Fixed existing contract | Hello deadline; discovery cadence; activity timing; [counter](../../protocol/TERMS.md#counter) ranges; supported session geometry | Published frozen/agreed contracts; configuration cannot override them. |
| Configurable local ceiling on daemon wire | Request/receive frame ceiling, text/parser budgets | Read the local snapshot. Honor the daemon's advertised request/server frame limits in hello; do not add unagreed hello fields. |
| Configurable native instance contract | Queue bytes/records, payloads, outstanding operations/deliveries | Monitor supplies validated limits at creation; the library reports accepted/effective limits before ordinary work. [Revision 1](../../protocol/monitor-client/README.md#startup-limits-and-resources) assigns declarations, qualified resources and failure codes. |
| Configurable monitor-local budget | Aggregate memory, local history, rendering, discovery, admission, retry and deadlines | Startup configuration and explicit local diagnostics, not daemon negotiation. |
| Qualified resource requirement | Stacks, workers, descriptors, shared release resources, engine allocations | Release/engine qualification plus measured requirements; reserve before admitting work. |

A library must reject unsupported limits explicitly before opening an instance.
Do not silently raise caller limits or apply unknown release-specific defaults.
The native interface is tagged records, not serialized
[frames](../../protocol/TERMS.md#frame); it gets no invented frame limit or
[JSON](../../protocol/TERMS.md#json) parser.
Wire frame lengths count type plus body, excluding the four-byte prefix.
Outgoing frames fit both the local ceiling and the daemon's advertised maximum.
If the daemon's permitted server frames cannot fit the client's receive budget,
report an explicit resource/compatibility failure before ordinary Open rather
than promising an unsupported healthy stream. Smaller transfer chunks do not
change the daemon's advertisement.

An illustrative override is:

```json
{
  "monitor": {
    "limits": {
      "memory": {
        "total_bytes": 603979776,
        "client_bytes": 67174400,
        "history_bytes_per_session": 16777216,
        "history_bytes_total": 268435456
      },
      "history": { "max_rows": 10000 },
      "retry": {
        "initial_ms": 1000,
        "cap_ms": 30000,
        "jitter_percent": 20
      }
    }
  }
}
```

The monitor and `exec` validate this configuration, the monitor alone also
against its terminal models' mandatory allocation (above); only the limits
the status above lists are enforced. Only `exec` passes `payload.assembly_records`,
`payload.assembly_bytes`, `deadlines.assembly_ms` (#98) and
`payload.clipboard_kib` (#1273) on, to the daemon it
starts; a monitor's configuration never reconfigures a running daemon,
and it does not modify daemon `scrollback.max_rows`.

### Limits the file leaves unset

The values the file sets are never changed. A limit the file leaves unset
starts at its default. The rules between limits are then applied in their
documented order, and the first broken rule is mended, until none is broken:

- **Between two limits**, the unset one follows the set one: a larger side
  rises to fit, a smaller side falls to fit. When both are unset because an
  earlier mend moved one, the other follows in the same direction.
- **The chunk and the metadata record against the normal event space**
  (`queues.event_bytes` minus `queues.progress_bytes`): an unset chunk or
  record falls; a set one raises an unset `event_bytes`. `progress_bytes` is
  never lowered to make room.
- **The client library's share and the monitor's terminal model check**: an
  unset `memory.client_bytes`, `total_bytes`, `history_bytes_total` or
  `history_bytes_per_session` rises to hold them. Nothing in them is
  lowered, and the share is checked before any queue in it could fall to fit
  a smaller budget.
- **The pull allowance** ([Payloads and parser state](#payloads-and-parser-state)):
  an unset `payload.clipboard_kib` falls to the largest copy that a
  `memory.total_bytes` the file sets can hold. A set `clipboard_kib` raises
  an unset total, which the default never needs.

The file is refused when two values it sets break a rule, when a ceiling it
sets is too low for what must fit inside it (the refusal names the least
value that works), and when a limit would have to move back the way it
moved or leave its range. The last refusal names the moved limit, its moved
value and the setting that moved it, for example
`monitor.limits.memory.history_bytes_total (1073741824, raised to fit
monitor.limits.memory.history_bytes_per_session) may not exceed
monitor.limits.memory.total_bytes (536870912)`.

The same applies to `relay.limits`, and to `exec`, the monitor and the relay.
Only the monitor runs the terminal model check. The loader reports each limit
that moved, its value in use and the setting it fits, for `c2 config`
([#969](https://github.com/jackgeek/climon2/issues/969)) to show. So a changed
default never makes a file's limits stop fitting together; a limit set far
from the defaults can squeeze unset limits to useless values without an error.

## Memory, history and admission

| Field | Default |
|---|---:|
| `memory.total_bytes` | 603979776 (576 MiB) |
| `memory.client_bytes` | 67174400 (64 MiB and 64 KiB per client/session, including its monitor model) |
| `memory.history_bytes_per_session` | 16777216 (16 MiB) |
| `memory.history_bytes_total` | 268435456 (256 MiB) |
| `history.max_rows` | 10000 |
| `resources.stack_bytes` | 2097152 (2 MiB per owner/worker thread) |
| `resources.max_workers_per_client` | 2 |
| `resources.descriptors_per_client` | 12 |
| `resources.descriptors_per_load` | 12 |
| `resources.descriptor_headroom` | 64 |
| `resources.release_bytes` | 67108864 (64 MiB per newly opened release) |

Count owned allocation capacity, not only logical length: current/alternate
screens, local history, auxiliary cell data, parser/assembly state, retained
metadata and identities, requests, events, immutable deliveries,
[restoration](../../../../GLOSSARY.md#restoration-and-presentation) staging and
renderer/search/toast state, the frozen screen [Snapshot mode](text-selection.md#snapshot-mode) holds and a
[text selection](text-selection.md#copying)'s copy, at most 65,536 bytes,
until it is written. Ownership transfer moves accounting;
it does not duplicate it or let borrowed objects escape it. Copying does need
capacity for both copies until the old allocation is released.
All sub-budgets are included in the total, not added on top.

Reserve thread/worker, descriptor and release requirements before admission,
using the greater of configured reservation and qualified actual requirements.
Qualified requirements come from the release's bootstrap once it is loaded
(relaxed pre-load qualification, confirmed 2026-11-08): before the dynamic
loader opens a release, admission reserves its configured
`resources.release_bytes`, `resources.descriptors_per_load` and the loader's
stack; once loaded, and before any create, that reservation is raised to the
greater of configured and qualified. A raise aggregate capacity cannot cover
leaves the release resource-blocked, its handle loaded, reconsidered under the
admission rate limit.
Reservations also consume aggregate capacity. Shared release resources count
once; per-instance state counts separately. Successfully opened library handles,
including later-rejected ones, and their reservations remain until process exit.
A release without bounded qualified requirements is explicitly unsupported or
resource-blocked once loaded; it is not assumed to use the default
reservation.
The current library needs no worker threads, so a client reserves no worker
stack ([#1222](https://github.com/jackgeek/climon2/issues/1222)): by default
5,505,024 bytes, its library's share and its owner's stack.
Worker and descriptor use is measured and recorded per platform, because a
release's macOS, Linux and Windows libraries can differ, for example in
notification descriptors. PERF-01 and these figures are measured and recorded
for `windows-x86_64` too ([#388](https://github.com/jackgeek/climon2/issues/388)), and no
threshold is relaxed for it. The current library states one set of
requirements, large enough for every platform. Its memory and stack sizes are
chosen limits, because the measurement cannot see them from outside the monitor
([#297](https://github.com/jackgeek/climon2/issues/297)).
Qualified worker counts above the configured maximum require explicit rejection,
not silently raising that ceiling. Greater reservations apply to actual
stack/descriptor/shared-memory requirements, not permission to exceed a limit.
Operating-system descriptor/thread limits and headroom independently constrain
admission. Account partially started instances until cleanup is complete.

The number of local sessions of one release that the default limits admit
depends on which limit is reached first:

| Limit reached first | Sessions admitted |
|---|---:|
| `memory.total_bytes` (576 MiB) | 97 |
| The operating system's descriptor limit, when the monitor cannot raise it to 1,240 | (limit - 64 - 12) / 12, rounded down: 79 at 1,024 |

The memory left for sessions is the total less 2 MiB for the monitor's one
terminal parser and 64 MiB for the release. Descriptors are the limit less `resources.descriptor_headroom`
and the release's `resources.descriptors_per_load`, at
`resources.descriptors_per_client` each. Each further release reserves its own
64 MiB and 12 descriptors. Sessions past either limit wait as
resource-blocked.

On macOS and Linux the descriptor limit is the process's soft limit
(`ulimit -Sn`), often 256 in a macOS terminal and 1,024 on Linux. The monitor
and the relay each raise their own when they start
([#1256](https://github.com/jackgeek/climon2/issues/1256)), so you need not:

- **How far.** To what their configured limits need for memory, not
  descriptors, to run out first: by default 1,240 for the monitor's 97
  sessions and 511 for the relay's 36 streams. A limit already that high
  stays. Raising `memory.total_bytes` raises the need with it.
- **What can hold it lower.** The hard limit (`ulimit -Hn`) and, on macOS,
  the kernel's `kern.maxfilesperproc`. The soft limit then rises as far as
  they allow, and what does not fit waits or is refused as above. To admit
  more, raise the hard limit before you start the monitor or the relay.
- **What it leaves alone.** Sessions and their commands keep the limit of
  the shell that started them, and a relay that restarts for an upgrade puts
  the original limit back first. The client library never changes the limit
  of a program that embeds it.
- **The log.** Each logs `descriptor limit` with what it needed and the limit
  before and after, or `descriptor limit not raised` with the reason, and
  carries on either way.

Windows needs none of this: its limit, 16,777,216 handles for each process, is
far above what memory admits.

Admission reserves nothing for a session's terminal model, so this is what the
limits admit, not a promise that every model fits beside the reservations.

### Web views in the total

The web monitor (`c2 web`) is held to the same `memory.total_bytes`
([#1384](https://github.com/jackgeek/climon2/issues/1384)). Each connected web
view reserves in it, at once and whole, the most that the web monitor ever
holds for it:

| What is held | Bytes |
|---|---:|
| One [`show`](../../protocol/web-view/show.md): `web.limits.show_bytes` | 4,194,304 by default |
| What its session writes behind that | 1,048,576 |
| One message each way at its socket, with 4,096 bytes of buffer | 139,264 |
| One paste, until it is whole | 1,048,576 |
| 16 messages of its page that wait for the monitor | 1,048,576 |
| The last of each of eight state messages | 524,288 |
| **Together** | **8,003,584** (7.63 MiB) |

- The room is taken before the web view is told anything, and is free once its
  connection is over or lost. Nothing is held for a lost web view in the 15
  seconds for which its session is kept, so it reserves nothing then.
- When a web view finds too little, history yields first, in the order below,
  as much as is needed. Then a web view gives way or the new one is refused:
  the web view protocol says [which](../../protocol/web-view/README.md#memory-for-a-web-view).
  A session's client never gives way.
- What web views reserve is not there for sessions. A session that no longer
  fits waits as resource-blocked. Sessions that are connected first leave
  less for web views, and nothing is kept free for the first web view.
- While the web monitor makes a `show`, it holds copies of it for a moment.
  These are not reserved, and neither are the operating system's socket
  buffers.

The total is an enforceable tracked-allocation/reservation budget, **not a hard
whole-process resident-memory guarantee**. Report total process memory separately,
including mapping residency, native allocations, allocator overhead and stack
behavior. Trusted native initializers can crash or exceed a reservation; they
are not sandboxed by configuration. Measurements must expose that limitation.

Local history has both row and allocation ceilings. Discard oldest history
truthfully as it exceeds either ceiling, not required live terminal updates.
`memory.history_bytes_per_session` bounds a session's history while it
arrives, not only afterwards: a restoration that brings more than fits keeps
its newest rows and never stores the rest
([#2485](https://github.com/jackgeek/climon2/issues/2485)). While it arrives,
the history it is to replace yields to it, down to the chunk that holds the
newest page.
Under aggregate pressure, shorten unselected disconnected/final histories first,
least recently inspected first. The inspected history is shortened only after
other eligible caches. Keep the newest page of already-captured normal-screen
history: a page is the session's last accepted terminal height in rows, or fewer
rows if fewer exist. Preserve current normal/alternate-screen state separately.
Never completely erase that page merely to admit another session.
No history is fabricated for a passive client that never received display data.

The protected page/current model become admission obligations. In
`climon2-vt` the page's obligation arises at the normal screen's first
scroll, when the model admits its first history chunk, rather than when the
model is created: a model that never scrolled holds no history storage, and
the first scroll is rejected, keeping the page, if its chunk cannot fit
([#166](https://github.com/jackgeek/climon2/issues/166)). Shortening history
does not remove a row, release
[control](../../../../GLOSSARY.md#attachment-and-control), or turn partial restoration into
[readiness](../../../../GLOSSARY.md#protocol-and-plugin-concepts).
Label truncation and stale/error state accurately. An oversized update must fail
safely before exceeding allocation bounds, preserving the last safely captured
page rather than silently changing characters or checking only after allocation.
If existing mandatory state cannot fit, explicitly fail the affected client and
clean it up; if shared accounting/retention cannot remain safe, coordinate
monitor failure. Neither path permits discarding the protected cache.

Every discovered live identity gets a visible row and a client-start obligation.
Insufficient admission resources leave it **resource-blocked, awaiting client**
(the monitor shows `Awaiting resources`), with an actionable diagnostic and automatic fair retry. Existing clients remain
usable. Resource-blocked is local availability information, not a new daemon
activity/attention status. No arbitrary hidden session cap, silent omission or live-client eviction
is allowed. If all required identities/metadata cannot be retained, report
incomplete discovery and coordinate shutdown; do not present a complete list.
Explicit selector Delete remains the only run-local dismissal route.

### Allocation-aware terminal prerequisite

[ADR 0007](../../../adr/0007-daemon-owned-virtual-terminal.md) documents an unchanged
engine with unbounded combining marks per cell and an infallible current VT
interface. Row limits alone cannot establish a memory bound.
This decision explicitly reopens those narrow assumptions for future monitor
conformance. Qualification must provide bounded, allocation-aware parser/model
updates, including auxiliary data, resize and transactional restoration copies.
Checking size afterward, truncating accepted characters or relying on fewer
processes is not sufficient. No engine patch, replacement or daemon behavior
change is delivered here.

#76 adds `climon2-vt`'s monitor `Model` on the unchanged engine. It charges
each token's worst-case growth, from vte's own parse of the token, before
the engine sees it. It admits history storage in the engine's chunks,
stages restorations beside the current model and never reflows in place
([ADR 0007](../../../adr/0007-daemon-owned-virtual-terminal.md#monitor-models-bounded-by-allocation-on-the-unchanged-engine)).
Before it rejects live output or a restoration, its oldest history yields a
chunk at a time, never the chunk holding the newest page, and
`Model::shorten_history()` lets the monitor shorten history the same way.
Its tests show no stream passing a model's limit, including adversarial
ones; the owner accepted that evidence, with the measured reserve, as the
risk proof. The owner also decided that a monitor-mode geometry change is
always followed by a restoration at that geometry (a wire amendment that
[#89](https://github.com/jackgeek/climon2/issues/89) makes), and how
per-model cost is to meet PERF-01.
[#166](https://github.com/jackgeek/climon2/issues/166) implements that in
`climon2-vt`: one `Parser` per monitor, whose 2 MiB buffer the monitor
counts once, and the first history chunk admitted only at the first scroll.
The owner then raised the default `memory.total_bytes` from 512 MiB to
576 MiB and scoped PERF-01's 100 sessions to geometries up to 200x60
(2026-11-15). At 576 MiB this holds 4,734, 979 and 124 models at 80x24,
200x60 and 500x200 before they scroll, and 280, 109 and 35 once they hold
their first chunk; 500x200 records that measured capacity instead of 100
sessions
([ADR 0007](../../../adr/0007-daemon-owned-virtual-terminal.md#monitor-models-bounded-by-allocation-on-the-unchanged-engine)).
#83's read-only history view labels truncation: rows beyond the row ceiling
or released under pressure, and, as the owner decided, a full history that
output could have overrun once growth was capped or refused, because the
engine does not report the rows it discards there
([ADR 0007](../../../adr/0007-daemon-owned-virtual-terminal.md#read-only-views-for-painting)).
The monitor keeps a model per session through the shared parser
([#108](https://github.com/jackgeek/climon2/issues/108)) and, since #119,
shortens history by the pressure policy above: a session's own history
within its budget, then caches of sessions not connected, unselected ones
least recently inspected first, the selected one last. It does not yet
refuse a live model's growth for aggregate pressure before allocation, or
charge renderer, search, toast and identity state to the total, nor the
frozen screen of Snapshot mode, which is as large as the host's window, or a
text selection's copy.

## Queues and transfers

| Field | Default per client |
|---|---:|
| `queues.request_bytes` | 262144 |
| `queues.request_records` | 64 |
| `queues.event_bytes` | 1048576, jointly for queued events and outstanding deliveries |
| `queues.event_records` | 1024, including outstanding deliveries |
| `queues.progress_bytes` | 65536, reserved inside the event allowance |
| `queues.progress_records` | 32, reserved inside the event allowance |
| `queues.deliveries` | 8 |
| `queues.operations` | 16 ordinary accepted operations |
| `transfer.chunk_bytes` | 65536 display/input payload bytes |
| `transfer.drain_records` | 64 |
| `transfer.drain_payload_bytes` | 65536 per immutable delivery |

Record headers, auxiliary allocations and retained capacity count against byte
allowances; transfer payload maxima do not waive overhead. A drain stops before
either record or payload ceiling, never splits a metadata record, and never
splits a display/input chunk inside a required encoding boundary.
Per-client limits do not imply unconditional aggregate capacity. The monitor has
no setting for the queues of all its clients together: the owner removed
`monitor.limits.memory.queue_bytes_total` on 2026-12-17, before the first release
([#1283](https://github.com/jackgeek/climon2/issues/1283)). Each client's queues
fit inside `memory.client_bytes`, and admission reserves every client's queues
within `memory.total_bytes`.

Reserve space for mandatory outcomes/control/status/restoration-boundary progress
before accepting ordinary work. The reserve is not an alternate stream and
cannot overtake earlier terminal bytes. Enforce both bytes and records; releasing
neither a delivery nor its payload cannot be hidden by repeated drains.
Independent shutdown control remains callable even when ordinary queues are full.

Output that waits to be drained never makes `submit` refuse a request
([#1227](https://github.com/jackgeek/climon2/issues/1227); owner decision,
2026-12-17). The client library keeps room in the event allowance for the
outcomes of `queues.operations` requests, which no waiting record may take.
Each outcome is one record of 304 bytes plus `payload.metadata_record_bytes`.
The library reserves this room inside the allowance, as it does the progress
reserve, so it costs a client no memory and changes neither the number of
sessions that the [memory limits](#memory-history-and-admission) admit nor the
number of [streams a relay admits](#the-relays-limits). It takes the room from
waiting output instead. At the default limits:

| Part of the event allowance | Bytes | Records |
|---|---:|---:|
| Progress reserve | 65,536 | 32 |
| Kept for the outcomes of 16 requests | 267,008 | 16 |
| Left for waiting output and outcomes not yet drained | 716,032 | 976 |
| The whole allowance | 1,048,576 | 1,024 |

Output that does not fit its part waits, in order, in the connection and the
session daemon, and nothing is lost. A request is still refused when the
request queue or the operations are full. An outcome that waits behind output, undrained, uses the
last part, then the room kept for outcomes. So a request can also be refused
when more outcomes wait undrained than fit: beside a full queue of output that
takes 16 of them at the default limits.

The largest record must always fit beside the kept room: 304 bytes plus the
greater of `transfer.chunk_bytes` and `payload.metadata_record_bytes`. A
pulled clipboard copy arrives in records of at most `transfer.chunk_bytes`,
so no copy sets this size. Under
limits too small for both, the library keeps less room, and waiting output can
make it refuse a request before its operations are full. At the other default
limits that happens below 398,384 bytes of `queues.event_bytes` or 49
`queues.event_records`.

What the monitor does with a request refused for want of room depends on the
request ([#1266](https://github.com/jackgeek/climon2/issues/1266); owner
decision, 2026-12-17):

| Refused request | What the monitor does |
|---|---|
| Ready | Submits it again, unless its control period or restoration is over. |
| Resize | Submits the size the session should have by then. |
| Focus, Set viewing | Submits the value by then, if it differs from the one the daemon has. |
| Input | Shows how much was not sent, and never sends it by itself. |
| Any other | Shows the refusal. |

It tries again when the session answers another request, because that answer
frees room. No timer starts a try. A try that is refused waits for the next
answer. Each try carries the authority that the monitor holds at that moment,
and the end of the connection ends the wait. The first four requests show no
error while they wait. If no other request is unanswered, no answer will free
room, so the monitor shows the refusal and does not wait. That can happen only
under limits far below the defaults.

What says that input was lost stays in the error slot through every later
restoration of the same
[control period](../../../../GLOSSARY.md#attachment-and-control), as a resize
brings one
([#2244](https://github.com/jackgeek/climon2/issues/2244); owner decision,
2026-12-25). It goes when a newer message takes its place, when the user
selects the session again, or when the control period ends. This holds for:

- input refused for want of room, before a restoration begins or after it has
- more than 64 KiB typed during a restoration
- `Paste truncated`

Any other error goes with the next restoration.

Typing accepted after a refused Resize can therefore reach the session before
the new size does. For a session on another machine, the relay's refusal is
handled in the same way. So is the monitor's own limit on unanswered requests,
`queues.request_records` plus `queues.operations`.

No record waits for room that can never come
([#1267](https://github.com/jackgeek/climon2/issues/1267)). The checks on the
file compare `transfer.chunk_bytes` and `payload.metadata_record_bytes` with
the normal event space, `queues.event_bytes` less `queues.progress_bytes`,
without the 304 bytes that each record costs. So they accept limits under which
a full chunk does not fit. The library adapts to such limits. It does not
refuse them, and the default limits never need it:

- **Display.** The library splits a chunk into smaller records, as large as
  the room beside the outcomes of the requests then outstanding.
- **A pulled clipboard copy.** The library splits its chunks the same way:
  a copy is never refused for want of room in the queue.
- **Metadata.** One outcome and one record of `payload.metadata_record_bytes`
  always fit side by side. Where the allowance outside the progress reserve
  cannot hold both, the reserve gives way. Where the whole allowance cannot,
  the library accepts metadata records only up to half of `queues.event_bytes`
  less 304 bytes. A larger one fails the connection at once with
  `resource_limit`.
- **Requests.** A request is accepted only while one such metadata record still
  fits beside the outcome of every outstanding request.

These rules hold for `relay.limits` as well, since the relay uses the same
library.

Nor is input cut into chunks that can never be sent
([#1281](https://github.com/jackgeek/climon2/issues/1281)).
Each request costs `queues.request_bytes` 64 bytes beside the bytes it
carries. The checks on the file leave these out, so they accept a
`transfer.chunk_bytes` as large as `queues.request_bytes`. The monitor adapts:

- **One input request** carries at most `transfer.chunk_bytes`, or
  `queues.request_bytes` less 64 bytes if that is less. This holds for typing,
  pastes and the markers around a paste. At the default limits it is 65,536
  bytes.
- **On a remote session** the relay's client has limits of its own, so the
  relay says [how much one input request may carry](../../protocol/monitor-link/README.md).
  The hub monitor uses the lesser of that and its own.
- **Requests that cannot be split** are refused when they do not fit, with the
  reason shown. The largest is a save of a name and a note: 4,416 bytes at
  most, with its cost. The monitor's first request to a session needs 309
  bytes, so no session connects below that.

A chunk that fits can still find the queue full of earlier requests. It is then
refused, as any request is.

Full/malformed/unsupported submissions are synchronous explicit rejections and
retain no caller ownership; they create no later outcome. Locally rejected
[request IDs](../../protocol/TERMS.md#request-id) are not consumed. Accepted requests receive exactly one response
while healthy; response loss/failure makes unfinished work explicitly
[indeterminate](../../protocol/TERMS.md#indeterminate-outcome), never replayable by
assumption. Maintain at most one pending
[Kill](../../../../GLOSSARY.md#attachment-and-control) per immutable session
[GUID](../../protocol/TERMS.md#guid).

[Backpressure](../../protocol/TERMS.md#backpressure) affects only the congested
connection while others, selector input and exit progress. No required title,
status/episode transition, outcome, control boundary, restoration boundary or
terminal bytes may silently disappear or be lossily coalesced. Congestion beyond
the progress deadline explicitly fails the affected connection.
Discarding obsolete paints is different from discarding required records.

Do not add an unbounded pending-input queue. Visibly reject unaccepted input when
submit is full, distinguishing already-accepted earlier chunks. Continue global
prefix/selector/exit parsing. Selection/control/restoration changes never
redirect stale buffered input to another client or make it automatically replay.
[Selected-only input/resize](../../protocol/terminal-integration.md) and restoration/
paint readiness still apply.

## Payloads and parser state

| Field | Default |
|---|---:|
| `payload.wire_frame_bytes` | 1048576, local request/receive ceiling |
| `payload.metadata_record_bytes` | 16384, including variable fields |
| `payload.title_bytes` | 4096 [UTF-8](../../protocol/TERMS.md#unicode-and-utf-8) bytes |
| `payload.notification_title_bytes` | 4096 UTF-8 bytes |
| `payload.notification_body_bytes` | 8192 UTF-8 bytes |
| `payload.assembly_records` | 32 incomplete notification assemblies |
| `payload.assembly_bytes` | 65536 total incomplete assembly allocation |
| `deadlines.assembly_ms` | 5000 from assembly creation |
| `payload.clipboard_kib` | 1024, the largest clipboard copy in units of 1,024 bytes (1 MiB); 1 through 65536 |

Validate lengths before copying or allocating, including nested assembly state
and library-owned deliveries. [UTF-8](../../protocol/TERMS.md#unicode-and-utf-8) limits
count bytes, not characters; binary application/display bytes stay exact.
The existing 4,096-byte terminal-token body bound remains distinct from transfer
chunks and structured/multipart notification limits. No new raw terminal
sequence support is implied.

Oversized required metadata cannot become a truncated healthy title/status:
explicitly reject/fail the affected stream and label cached metadata uncertain.
Notification assembly overflow/expiry reports a diagnostic and no fabricated
completed notification. Individual fragments must satisfy existing token limits;
the completed notification must also fit its text and metadata-record ceilings.
Charge serialized daemon parsing allocations to the client budget; this does not
prescribe a serialized monitor-client parser.

### The largest clipboard copy

`payload.clipboard_kib` is the largest
[clipboard copy](../../../../GLOSSARY.md#status-and-attention), and the one
limit in the file that is not in bytes
([ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md),
[#1273](https://github.com/jackgeek/climon2/issues/1273)). No value turns
copies off. Two programs read it, each when it starts:

- **`c2 exec`** validates it and passes it on to the
  [session daemon](../../../../GLOSSARY.md#sessions) it starts. The daemon
  holds the session's last copy up to that size for as long as the session
  lives, and the limit is fixed for that time: changing the file changes
  only sessions started afterwards. A command's write past the limit
  replaces nothing, and its notice names the session's limit. Sessions
  started under different settings have different limits.
- **A monitor** reads it as the largest copy it pulls. A session may hold a
  copy larger than a monitor accepts. That monitor refuses the copy from
  its notice, without pulling it, and applies the same limit to the size a
  pull's answer states and to the bytes that arrive. Another monitor with a
  larger limit can still pull it. The relay has no such limit: it holds no
  copy.

A monitor holds no copy between pulls and pulls one copy at a time, so it
keeps room for exactly one: the **pull allowance**. It is 2,392 bytes for
each unit of `clipboard_kib`, and 8 more: the copy's own 1,024 bytes and
the 1,368 bytes of its base64 in the one write to the host, then the 8
bytes around that write. At the default that is 2,449,416 bytes, and at the
largest limit 156,762,120.

`memory.total_bytes` must hold the pull allowance. Stated for the limit:
`payload.clipboard_kib` may not exceed `memory.total_bytes` less 8, divided
by 2,392 and rounded down. The default total holds the largest limit there
is. The monitor always counts the allowance in what it tracks against
`memory.total_bytes`, whether or not a pull is under way, so starting a
pull changes nothing that histories may keep. `memory.client_bytes` counts nothing for a copy.

The session daemon's own use is about 2.4 times its limit: the copy it
holds and one write being read. While it still sends a pull of a copy that
has since been replaced, it holds that copy too. Sending a pull raises no
frame ceiling and no queue bound: the copy goes out in chunks of at most
65,535 bytes, only as the connection takes them.

## Annotations

**Status: implemented in the session daemon and the client library
([#607](https://github.com/jackgeek/climon2/issues/607),
[#850](https://github.com/jackgeek/climon2/issues/850)).** A session's
[annotations](../../../../GLOSSARY.md#annotations) have fixed bounds, the same
in every release and not configurable:

| Value | Bound |
|---|---:|
| Name | 64 [Unicode scalar values](../../protocol/TERMS.md#unicode-scalar-value), so at most 256 [UTF-8](../../protocol/TERMS.md#unicode-and-utf-8) bytes |
| Note | 4096 UTF-8 bytes |
| [Annotations changed](../../protocol/daemon-client/event-annotations-changed.md) body | 8494 bytes |

The event body limit is the worst case. A full name and note that need no
escaping take 4,398 bytes; 8,494 bytes is reached when
[JSON](../../protocol/TERMS.md#json) doubles every quote, backslash, line
feed and tab of a full note. A value over its bound is rejected, never
clamped or truncated. Annotations travel in their own record, never inside
Initial metadata, so they add nothing to that record, and every annotations
record fits the default `payload.metadata_record_bytes` alone. The bounds are
the same for annotations given to `c2 exec`, for those in a
[hello reply](../../protocol/daemon-client/hello-reply.md#optional-fields),
which takes at most the same 8,494 bytes for them, and for a change
([#600](https://github.com/jackgeek/climon2/issues/600)). The session
daemon and the client library never log annotation values, as they never
log titles.

## Discovery, loading and start scheduling

| Field | Default |
|---|---:|
| `scheduling.probes` | 8 |
| `scheduling.loads` | 2 release loads |
| `scheduling.starts` | 8 client starts |
| `scheduling.newer_start_burst` | 8 |
| `discovery.pass_ms` | 30000 |
| `discovery.batch_records` | 128 |
| `discovery.batch_bytes` | 1048576 |
| `discovery.metadata_file_bytes` | 262144 |
| `discovery.metadata_depth` | 32 |

Preserve the agreed immediate first pass, next pass one second after the preceding
pass finishes, and non-overlapping passes, including selector refresh.
Every hello probe keeps its frozen two-second deadline.
Enumeration, file parsing, probes and result collection are incremental and
off the UI thread; no whole-directory unbounded temporary collection is allowed.
File/depth/parse failures produce per-entry diagnostics, never metadata deletion.

A pass deadline or lack of actual scan/probe progress reports incomplete
discovery, retaining known rows and structured uncertainty. Unchecked metadata,
disappearance or failed probes do not prove command completion or override an
established client. Continue with bounded scan/probe scheduling state next pass,
fair to older entries even while the directory changes. Progress/no-progress
reporting must distinguish a completed empty pass from an incomplete one.

Use separate bounded load/start lanes. Share one load attempt per release;
sessions waiting on it do not each consume a running-start slot.
First attempts start newest-first; after eight newer starts, give the oldest
waiting eligible candidate a turn. Retries share bounded capacity and must not
monopolize first starts. Memory/descriptor/thread admission precedes execution.
Continuous arrivals and one newer stalled release must not indefinitely prevent
older eligible clients of already loaded releases from starting. Progress and
cleanup deadlines also apply to discovery workers. Load workers have none: the
system loader serializes loading and a load cannot be cancelled, so a load that
never returns is a native fault, like a crash, and can block later loads
([library embedding](../../protocol/library-embedding.md#loading-and-instance-lifetime)).
When both first starts and passive retries wait, they take turns for start
slots (owner decision on #120). A Kill-only instance for a resource-blocked
row goes through admission at the head of the queue (owner decision on #120;
Delete is [#117](https://github.com/jackgeek/climon2/issues/117)'s).
Initial selection remains pinned under the status/lifecycle rules, independently
of scheduling fairness; failure never silently selects/acquires another session.

## Deadlines and progress

| Field | Default |
|---|---:|
| `deadlines.load_ms` | 10000 total load/validation; diagnostic only: a load past it is reported as loading slowly, never aborted (owner decision on [#120](https://github.com/jackgeek/climon2/issues/120)) |
| `deadlines.start_ms` | 10000 through passive initial metadata synchronization |
| `deadlines.operation_ms` | 5000 per ordinary accepted operation |
| `deadlines.kill_ms` | 10000 for Kill outcome |
| `deadlines.restoration_stall_ms` | 5000 without transfer/application progress |
| `deadlines.restoration_total_ms` | 60000 |
| `deadlines.delivery_stall_ms` | 5000 without drain/release progress |
| `deadlines.leave_ms` | 5000 for required Leave response |
| `deadlines.cleanup_ms` | 10000 for local instance cleanup/join |
| `deadlines.shutdown_ms` | 10000 for coordinated monitor shutdown |
| `deadlines.final_host_ms` | 1000 additional best-effort final restoration/diagnostics |

Use a [monotonic clock](../../protocol/TERMS.md#monotonic-clock).
Total deadlines start when the corresponding work starts/is locally accepted;
waiting resource-blocked rows consume bounded scheduling state, not infinite
active-start slots. A phase transition starts only its own applicable timer.
Unrelated title/heartbeat traffic and repeated signals do not reset deadlines.
Restoration progress means bytes successfully transferred/applied toward that
restoration; delivery progress means actual draining/releasing that relieves
congestion. Assembly has a fixed lifetime, not a fragment-reset timer.
Silence on a healthy connected session has no generic output timeout.

Timeout distinguishes known rejection/unexecuted work from indeterminate work.
Kill's deadline does not replace the daemon's five-second hang-up grace or prove
termination/cleanup. A Leave response proves only daemon acceptance, not connection
closure, workers, delivery release or join.

Shutdown is concurrent for passive, attached, partial and failing instances.
One global shutdown deadline bounds local phase timers; repeated exit/signals
never restart it. Keep draining/releasing while cleanup is possible.
If cleanup cannot be proven by the applicable deadline, attempt host restoration,
root attention clear and diagnostics within the final host allowance, then
fail-stop the entire monitor with the climon2 error code. Never kill an individual
thread, free a still-borrowed delivery, unload running code, or claim false detach/
join. A monitor-owned delivery leak/shared allocator failure is monitor-fatal;
client-local failure stays local only with provably safe cleanup.
Native abort/fault and uncatchable signals retain their lack of cleanup guarantees.
An ordinary session may end under existing leave policy on client
loss; this specification adds no universal session-survival promise.

## Passive retry

| Field | Default |
|---|---:|
| `retry.initial_ms` | 1000 |
| `retry.cap_ms` | 30000 |
| `retry.jitter_percent` | 20 |
| `retry.admission_ms` | 1000 |

For recoverable loss/startup/panic failure, double the base delay from initial to
cap, using overflow-safe saturation. Choose fresh uniform jitter from minus to
plus the percentage for each delay, then clamp the actual delay to the cap.
There is no lifetime attempt-count cutoff while recovery remains valid.
Keep at most one scheduled/active attempt per session and one shared load attempt
per release; retry records themselves consume memory.
Capacity release can wake admission; repeated reconsideration is rate-limited to
once per admission interval, not a busy loop.

Wait for old deliveries/handles, workers and owner-thread cleanup/join before a
replacement. Permanent protocol/interface rejection, invalid configuration,
definitive final outcome and shutdown stop automatic attempts.
Recovery is passive: it refreshes metadata and reconciles state, never
automatically takes control or replays input, Kill or other indeterminate work.
Cleanup that cannot finish follows fail-stop, not another retry.
Daemon-initiated passive succession is still valid, not a replayed takeover.

## UI, sampling and responsiveness

| Field | Default |
|---|---:|
| `ui.fps` | 30 |
| `ui.client_quantum_ms` | 2 |
| `ui.background_quantum_ms` | 8 per UI turn |
| `ui.search_bytes` | 4096 UTF-8 bytes |

Rotate bounded client/background work fairly. Bound each indivisible
parse/copy/render step too: checking a timer after an unbounded call cannot
establish a quantum. Supported-load evidence targets no more than 100 ms p99
application-input dispatch, selector/global-action response and attention
presentation latency; a measured stall of 250 ms or more requires diagnosis.
Exit initiation is responsive independently of eventual cleanup.
These are measurement targets under declared configuration/hardware, not
hard real-time operating-system guarantees. Nondefault scheduling configurations
must disclose their effect on these targets.

Toast state has no unbounded secondary queue: the queue holds three toasts,
the one on screen among them, in order (owner decision on #115, 2026-11-16).
When another toast would join a full queue, one extra toast saying `More
events occurred. Check sessions list` follows the three in its place, and every later one coalesces
into it until it shows; nothing fails a notification stream or connection.
There is no toast setting.
The selector's accepted visual timings are 400 ms border drawing, 2000 ms title
hold, 300 ms text fade and 400 ms erasure. The hold starts when the frame
showing the full title (with any ellipsis) has finished writing to the host,
and the toast's one bell rings then (owner decision on #115, 2026-11-17): a
host that accepts output late still sees every title for its whole hold.
Drawing, fading and erasure use elapsed time and skip obsolete animation
paints; never accumulate frames or block input/exit.

Host output never blocks the monitor (#285). The monitor writes to the host
only what it takes at once, and its one wait for host input also ends once
the host has room again. A frame the host has begun taking is finished
before anything else; while the host is backed up, a frame that comes
due is not drawn until the host has taken everything, and then only the
newest scene is drawn, so the host receives at most one frame behind it
once it reads again, never a backlog. The exit screen is the exception: it
is drawn at once even while the host is backed up, and replaces any frame
still waiting. Meanwhile keys, session
records, admission and timers are served as usual, and exit and shutdown
keep their deadlines. Only the final host phase waits for the host to take
the rest, within `deadlines.final_host_ms`. Over-limit search/
paste text is rejected visibly, without leaking to an application.

Snapshot accounting permits one retained viewport character baseline and one
candidate comparison snapshot per session where the daemon detector uses them;
account title and auxiliary allocation too. Bound both against the qualified
per-session detector/model requirements. Daemon-owned snapshots consume daemon
memory, reported separately; the monitor's aggregate budget does not cap another
process. Do not copy a viewport per output
byte or block daemon connection handling during comparison.
Preserve hardcoded 10,000 ms inactivity, fresh random 500-1500 ms sampling clamped
to the remaining running deadline, and all other agreed detector timing.
Budgeting does not invent plugin configuration or alter the detector machines.

## The relay's limits

A [relay](../../../../GLOSSARY.md#monitor-links) is the program `c2 relay`
runs so that a hub monitor on another machine can reach this machine's
sessions; the [monitor link behaviour](../monitor-link/README.md) describes
it. It reads its own `relay.limits` section of the same `config.toml`
([#514](https://github.com/jackgeek/climon2/issues/514); resolution
[#412](https://github.com/jackgeek/climon2/issues/412), items 5 to 8). Each
machine governs its own resources. A link states only what an end can accept,
so that the other never sends more: the largest record each end accepts, its
own `payload.wire_frame_bytes`, and the most input the relay's client for a
session accepts in one request
([#1281](https://github.com/jackgeek/climon2/issues/1281)).

`relay.limits` uses the field names, defaults and validation of
`monitor.limits` wherever a field applies, one field of its own,
`memory.queue_bytes_total`, and nothing else:

| Group | Fields | Difference from `monitor.limits` |
|---|---|---|
| `memory` | `total_bytes`, `queue_bytes_total` | `total_bytes` defaults to 268435456 (256 MiB). Only the relay has `queue_bytes_total`, 67108864 (64 MiB) by default. |
| `resources` | every field | None. |
| `queues` | every field | None. |
| `transfer` | every field | None. |
| `payload` | every field but `assembly_records` and `assembly_bytes` | `wire_frame_bytes` must be at least 16384, the least record ceiling a link allows; the monitor refuses a smaller `monitor.limits.payload.wire_frame_bytes` at start too. |
| `scheduling` | `probes` | None. |
| `discovery` | every field | None. |
| `deadlines` | every field but `load_ms`, `shutdown_ms`, `final_host_ms` and `assembly_ms` | None. |

The least record ceiling, and the least first credit of a session stream,
are 16,384 bytes, so every link carries the largest annotations record,
8,494 bytes, with its framing
([#616](https://github.com/jackgeek/climon2/issues/616)). The hub monitor
credits each stream its whole `queues.event_bytes`, so it also refuses a
`monitor.limits.queues.event_bytes` below 16384 at start.

The relay has no terminal models, history or interface of the monitor's
kind, so `memory.client_bytes`, `memory.history_bytes_per_session`,
`memory.history_bytes_total`, `history`, `retry` and `ui` do not exist for
it. Neither do the fields the table leaves out: how long a relay takes to
stop is no setting of its own (see "Stopping" below), only its admission
bounds the releases it loads and the clients it starts, and the session
daemon assembles notifications within the limits `exec` gave it. The owner
removed them on 2026-12-17, before the first release
([#1278](https://github.com/jackgeek/climon2/issues/1278),
[#1283](https://github.com/jackgeek/climon2/issues/1283)). Like any unknown
field they are ignored, whatever they hold. A refusal
names the setting by its `relay.limits` path. The rules between settings are
the monitor's where both settings exist: every byte budget fits
`memory.total_bytes`, and the rules between queues, transfers and
payloads hold; the client library's share (its queues, one wire frame and
its 1,048,576-byte instance allocation) fits `memory.total_bytes`, as the
relay has no client budget. The relay's own `memory.queue_bytes_total` fits
`memory.total_bytes` too, and each client's queues fit it.

The relay reads the section once, at its start, and logs
the effective values on its "relay started" line. A changed file takes effect
at the next start; an invalid one refuses that start with status 125.

What the relay does within these limits:

- **Client instances.** Each client instance the relay creates for a session
  stream takes its startup limits from `relay.limits`, with the library's
  share as its `client_bytes`. Its `transfer.chunk_bytes` is lowered where
  the hub monitor accepts less: a chunk with its framing fits the hub
  monitor's `payload.wire_frame_bytes` and its `queues.event_bytes`, so
  output is split to cross the link and none is left out
  ([#2203](https://github.com/jackgeek/climon2/issues/2203)). With the
  default limits at both ends nothing is lowered.
- **Admission.** Before a stream's client is made, the relay reserves what it
  needs as the monitor's admission does: a release's configured
  `resources.release_bytes` and `resources.descriptors_per_load` before it
  loads, the greater qualified amount once it has, kept while its handle is
  open; and for each client its library's share, owner and worker stacks and
  `resources.descriptors_per_client`, until its owner thread is joined.
  Memory is reserved within `memory.total_bytes` less each open
  connection's buffers (one 16,384-byte read and its largest record), and
  descriptors within the operating system's limit less
  `resources.descriptor_headroom`, the listener and each connection's
  socket. With one connection open, the default memory total admits 36
  streams of one release. A stream the relay cannot admit is refused with
  "relay out of resources", naming what is short; the hub monitor shows its row
  `Awaiting resources` and retries at its own `retry.admission_ms`. The
  relay never waits for room itself, and only open streams consume its
  admission.
- **Falling behind.** A stream whose drained events have waited to be sent,
  for credit or for room on the link, so that its client has not been
  drained, for three quarters of `deadlines.delivery_stall_ms`, a
  release-constant fraction, is left deliberately and ends as fallen
  behind, before the client library's own stall deadline could fail it.
  The wait starts when the first of them cannot be sent at once, and ends
  only once all of them have gone. The session keeps running, and the hub
  monitor's passive retry reopens the stream. The wait is a time, but the
  session daemon also bounds what it queues for one attachment: 16 MiB of
  live output. When a session writes more than that while the relay waits,
  its daemon skips the output and restores the session for the relay's
  client once it reads again, as for a local client
  ([ADR 0027](../../../adr/0027-a-client-that-falls-behind-is-restored-not-dropped.md)).
  The stream goes on.
- **Leaving.** A session daemon that does not accept a Leave is given up on
  after `deadlines.leave_ms`.
- **Stopping.** A relay that stops, or restarts for an upgrade, waits for
  its loads to return and its client instances to end: 30 seconds at most,
  for all its links together. If `relay.limits` gives a client longer than
  that to end (`deadlines.operation_ms` for the answer to a Yield it owes
  its session, then `deadlines.leave_ms`, then `deadlines.cleanup_ms`, then
  5 seconds), it waits that long instead. The 30 seconds are a chosen
  default, not a measured bound. They are longer than the 24 seconds that
  starting a new program once took on a Windows machine that checks new
  programs, the slowest start this project has recorded
  ([#740](https://github.com/jackgeek/climon2/issues/740)), and than the
  25 seconds a client may take by default. A load cannot be cancelled, and
  nothing else bounds one. After that the relay ends anyway, with the status
  it would have had, and its log says how many loads and clients had not
  ended ([#1275](https://github.com/jackgeek/climon2/issues/1275)). They
  end with the relay's process, as if it had been killed: an ordinary
  session that only such a client was attached to may end too. Only on Windows,
  during an upgrade restart, can they go on, until they are done or that
  process ends, because the old relay waits there for the new one.
  A link that ends while the relay goes on is waited for without a limit:
  what has not ended still uses the memory and descriptors that admission
  counts.
- **Sending.** A link connection never waits for a hub monitor that reads
  nothing. What its socket does not take at once waits, at most
  `memory.queue_bytes_total` bytes, since it is the clients' events on their
  way out; a connection that would hold more is over. So a stream's fall
  behind and the link's 15-second silence are still noticed. The relay
  keeps the link's backlog short, so a slow link delays Stream opened and
  Stream ended by seconds, not by every stream's credit (the owner's
  decision of 2026-11-29 on
  [#488](https://github.com/jackgeek/climon2/issues/488)):
  - The system keeps at most 16 KiB of what the relay wrote to the socket
    and has not yet sent (`TCP_NOTSENT_LOWAT`). That limits nothing in
    flight, so a fast link is not slowed.
  - The relay gives the link events only while nothing it gave before still
    waits for the socket, and then at most 16 KiB of them in one pass. The
    streams take turns: the one that used the last of the room goes last
    in the next pass. Every other event waits with its stream.
  - Stream opened, Stream ended, Stream refused, Request refused and every
    record of stream 0 need no room, so they go ahead of the events that
    wait. A stream that ends drops the events still waiting with it.
- **Discovery.** The relay's discovery passes keep `scheduling.probes` and
  the `discovery` group.

Release constants bound the rest: at most 128 advertised sessions per relay,
the first 128 a pass finds, with the relay's screen saying how many more are
not served; at most 64 remembered pairings on each side; at most 8
connections at once that have not completed pairing or the handshake, each
closed by the link's 30-second deadline and any further one closed at once;
and a stream-0 queue of 1,048,576 bytes and 1,024 records, which an honest
relay stays far below by keeping at most one pending advertisement change
per session. A session too large for the hub monitor's stated ceiling is not
advertised. On the hub monitor every advertised session's listing counts in
`monitor.limits.memory.total_bytes`.

## Counters and explicit results

Preserve wire [counter](../../protocol/TERMS.md#counter) values 1 through
18,446,744,073,709,551,615, without wrap/reuse.
Native request IDs strictly increase over the instance lifetime;
[revision 1](../../protocol/monitor-client/README.md#shared-values) assigns matching
`uint64_t` representations and fresh-attempt generation scopes.
A rejected local submission consumes no ID.
Before effects, reject work that requires an exhausted new counter.

Retire/replace the relevant correlation connection/instance only after safe
cleanup. New connection/instance domains cannot reset session-wide control,
restoration, attention or other daemon histories. If a session-wide domain cannot
advance, report `resource_limit` and stop affected new work, not restart the
command or invent an identifier. An exhausted delivery stream becomes explicitly
unavailable; protected cache and authoritative known outcomes survive.

Use existing wire operational/fatal codes as appropriate: `resource_limit` for
exhausted resources, `invalid_argument` for invalid arguments, `frame_too_large`
for oversized frames, `io_error` for transport failure and `cleanup_failed` for
failed daemon cleanup. Fatal error delivery on broken transport is best effort.
[Native errors](../../protocol/monitor-client/README.md#errors-terminal-evidence-and-cleanup)
assign distinct local timeout, queue-full, unsupported-limit, cleanup and
indeterminate results, never success-shaped fallbacks.
Report affected GUID/release, exhausted budget, effective values and the evidence
known: rejection, acceptance, daemon response, closure, final outcome, delivery/
handle release, worker completion and thread join. Do not log session content.

## Required implementation evidence

Automated boundary tests must exercise exactly at/one over byte, record, delivery,
operation, frame, text, assembly, search, toast and allocation limits. Include
UTF-8 boundaries, zero/overflow/invalid configuration, reserved-capacity behavior,
counter exhaustion, draining without release, allocation capacity versus length,
ownership-transfer/copy peaks and safely rejected unsupported release limits.
No trivial tests of constants substitute for observable behavior.

Test protected one-page retention at differing geometries and with less/no received
history; current/alternate state, combining/auxiliary growth, resize, authoritative
restoration replacement and staging peaks; selected-cache shortening only after
other eligible histories; explicit truncation/staleness without fabricated content.
Prove rejection before unsafe allocation, not an after-the-fact RSS observation.

Test resource-blocked visible rows, no silent omission/client eviction, identity
exhaustion failure, operating-system resource failures, mixed-release reservations,
partially started ownership, continuous discovery and fair continuation.
Stall newer starts/releases while older clients, selector and exit progress.
Exercise incomplete/empty discovery, oversized metadata, non-overlapping cadence,
bounded probes, deadline boundaries and no silent staleness cleanup.

Test full queues and missing release, required title/status traffic independently
of control, ordered restoration boundaries, readiness/paint/input/resize gates,
toast backlog, indeterminate work and no replay. Test passive retry saturation/
jitter/cap, no overlapping instances, permanent stopping and capacity-triggered
admission without busy looping. Preserve the detector's fixed activity timing.

Test accepted Leave versus closure/final outcome/worker cleanup/join separately;
lost responses, pending Kill, concurrent shutdown, repeated signals, worker/
loader/discovery stalls and monitor-held delivery leaks. Verify bounded
whole-process failure and truthful host-restoration/exit results, including native
crash exposure and ordinary leave policy. Incomplete cleanup is never successful
detach; protected history does not authorize unloading running code.

Require reproducible CPU/memory, startup/load and sustained-display measurements
for 1, 10 and 100 live sessions at 80x24 and 200x60, one release and ten mixed
releases where applicable, plus the 500x200 boundary geometry at 1 and 10
sessions and its measured capacity, about 35 sessions with history and 124
before any scroll at the default 576 MiB (owner, 2026-11-15,
[#166](https://github.com/jackgeek/climon2/issues/166)).
Cover passive idle, controlling background output, cold/warm loading, restoration/
switching, selected sustained display, reconnect storms, continuous arrivals and
stalled newer starts. Measure snapshot comparison/allocation and retained
per-session/aggregate history, queues, threads and shared libraries.
Declare OS/hardware, configuration, workload/rate/duration, admission failures,
CPU, total process memory and attributable components, startup/readiness latency,
input/selector/exit latency distribution and backlogs.

Compare standalone clients doing equivalent work. A session count is an evidence
point, not an admission cap or arbitrary-hardware promise. If defaults cannot
admit a scenario, report that outcome and repeat with disclosed sufficient
configuration where supported. Do not infer lower total use merely from fewer
processes. Acceptance records limitations honestly; this specification claims
none of this evidence has already been delivered. The
[measurement harness](../../../../crates/climon2-measure/README.md) that takes these
measurements on a candidate archive is implemented
([#121](https://github.com/jackgeek/climon2/issues/121)), except the ten
mixed-release cases, which it records `not run`; its reports belong to each
release candidate, not to this document.
