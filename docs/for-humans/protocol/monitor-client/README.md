# Native client interface revision 1

**Status: developer-confirmed specification for [#71](https://github.com/jackgeek/climon2/issues/71).
Implemented for the bootstrap and the immutable description
([#75](https://github.com/jackgeek/climon2/issues/75)), the instance
lifecycle calls ([#85](https://github.com/jackgeek/climon2/issues/85)),
passive monitor connections ([#93](https://github.com/jackgeek/climon2/issues/93)),
control and display ([#94](https://github.com/jackgeek/climon2/issues/94)),
status, viewing and acknowledgement ([#95](https://github.com/jackgeek/climon2/issues/95)),
notifications and progress ([#98](https://github.com/jackgeek/climon2/issues/98)),
termination: Kill, Command final and their terminal evidence
([#96](https://github.com/jackgeek/climon2/issues/96)), the snapshot's
measurements, counters, limits and deadlines
([#99](https://github.com/jackgeek/climon2/issues/99)), notifications and
progress ([#98](https://github.com/jackgeek/climon2/issues/98)), simultaneous
mixed releases ([#97](https://github.com/jackgeek/climon2/issues/97)), and the
validation of the bootstrap and description before create by the shared loader
([#84](https://github.com/jackgeek/climon2/issues/84)).** The
shipped [client library](../../../../GLOSSARY.md#sessions)
(`libclimon2_client.dylib` on macOS, `libclimon2_client.so` on Linux, and,
since [#318](https://github.com/jackgeek/climon2/issues/318),
`climon2_client.dll` on Windows) returns revision 1's description and rejects
other revisions as specified below. Of the requirements it reports, the two
descriptor counts are measured, with headroom; the memory and stack sizes are
chosen limits; and the worker count is 0, because the library starts no worker
([#1222](https://github.com/jackgeek/climon2/issues/1222))
([values and evidence](../../../../crates/climon2-client/README.md),
[#297](https://github.com/jackgeek/climon2/issues/297)). All eleven [function-table](../TERMS.md#function-table) calls follow
the rules below, with one gap: snapshot reports no shared-release allocation.
Snapshot's instance allocation counts every block the library's allocator
holds for work on that instance, its diagnostics, workers, queued requests,
records, deliveries and connection included
([#180](https://github.com/jackgeek/climon2/issues/180)), except each
worker's thread handle, which the Rust standard library allocates outside the
library's allocator. State a library dependency keeps for the whole process
or a caller's thread is shared-release allocation, so it is not counted.
`submit` accepts `CM1_OPEN` in both modes, `CM1_LEAVE`, `CM1_ACQUIRE`,
`CM1_INPUT`, `CM1_RESIZE`, `CM1_READY`, `CM1_VIEWING`, `CM1_ACKNOWLEDGE`,
`CM1_FOCUS`, `CM1_BREAK` ([#326](https://github.com/jackgeek/climon2/issues/326))
and `CM1_KILL`. An instance opens a
[passive monitor connection](../../../../GLOSSARY.md#attachment-and-control) or an
interactive attachment to its [session daemon](../../../../GLOSSARY.md#sessions)
over [daemon wire revision 1](../daemon-client/README.md), delivers
Response, Initial metadata, Title, Status, Notification, Progress,
Clipboard ([#476](https://github.com/jackgeek/climon2/issues/476),
[#1273](https://github.com/jackgeek/climon2/issues/1273)), Command
final, Control granted and revoked, Restoration begin and complete, Display,
Geometry and diagnostic records, and attempts
[Leave](../daemon-client/request-leave.md) once on shutdown. It sends
[Kill](../daemon-client/request-kill.md) on an auxiliary connection of its own.
The [monitor](../../../../GLOSSARY.md#sessions) loads the library and calls every function except snapshot
([#106](https://github.com/jackgeek/climon2/issues/106) to [#120](https://github.com/jackgeek/climon2/issues/120)).
[Implemented behavior](#implemented-behavior) records the choices this page
leaves open. The [C ABI](../TERMS.md#c-abi)
[header](client-v1.h) is authoritative for declarations, numeric tags and field
order of what the library implements, the `annotations-v1` family
([#607](https://github.com/jackgeek/climon2/issues/607)) included.
This page owns their semantics. The [examples](examples.c) compile but
do not link to a shipped library. [Declaration checks](check.py) are not runtime
compatibility evidence.

Read the [overview](../README.md), [domain glossary](../../../../GLOSSARY.md),
[technical terms](../TERMS.md), [embedding](../library-embedding.md),
[daemon wire](../daemon-client/README.md), [terminal contract](../terminal-integration.md),
[lifecycle](../../behaviour/monitor/lifecycle.md), and
[operational limits](../../behaviour/monitor/operational-limits.md) together.


**Builds on:** [daemon-client](../daemon-client/README.md). The library
relays these calls and records over the daemon wire, so the pages here link
straight to the daemon message each one relays.

**Audience:** Integrators and Contributors.

## Shared terms

Every page here inherits the representation, shared values, ownership and
ordering rules in the sections of this page below. The
[technical terms](../TERMS.md) explain protocol vocabulary such as the
[function table](../TERMS.md#function-table).

## Contents

Every release ships the client library (`libclimon2_client.dylib` on macOS,
`libclimon2_client.so` on Linux), whose
[compatibility check](request-hello.md) bootstrap and
description are implemented. Its local instance lifecycle is implemented too
([#85](https://github.com/jackgeek/climon2/issues/85)): [create](request-create.md),
run, [shutdown](request-shutdown.md), the notification
descriptor, [event delivery](event.md) and release, destroy,
the [snapshot](request-snapshot.md),
[client outcome](event-outcome.md) evidence and library
[diagnostics](event-diagnostic.md). So are passive monitor
connections ([#93](https://github.com/jackgeek/climon2/issues/93)):
[request](request.md) admission, monitor-mode
[Open](request-open.md),
[Leave](request-detach.md), and their
[Response](response.md),
[Initial metadata](event-initial-metadata.md),
[Title](event-title.md) and diagnostic records. So are the
control, display, status, Kill, notification and progress entries
([#94](https://github.com/jackgeek/climon2/issues/94) to [#96](https://github.com/jackgeek/climon2/issues/96), [#98](https://github.com/jackgeek/climon2/issues/98)). The monitor is the caller ([#106](https://github.com/jackgeek/climon2/issues/106) to
[#120](https://github.com/jackgeek/climon2/issues/120)), except for the snapshot. The extension entries are agreed, not
implemented.
All entries inherit the [shared communication contract](../README.md#shared-in-process-communication-contract)
and its semantic examples. The [header](client-v1.h),
the rules on this page and per-page C examples
assign calls/records, not serialized messages. Helpers for create/run/destroy,
shutdown/handle release, notification and measurements are indexed in
[function calls and ownership](README.md#function-calls-and-ownership).

| Operation or event | Direction | Purpose |
|---|---|---|
| [Request](request.md) | Monitor -> client; extensions either way | Identify and correlate work. |
| [Response](response.md) | Opposite its request | Report one explicit outcome. |
| [Event](event.md) | Client -> monitor; extensions either way | Report unsolicited changes. |
| [Initial metadata](event-initial-metadata.md) | Client -> monitor | Atomic availability/status barrier before gap-free changes. |
| [Compatibility check](request-hello.md) | Monitor <-> library | Validate release identity and embedding support. |
| [Create](request-create.md) | Monitor owner thread -> library | Copy validated startup/limits and create local instance handles. |
| [Shutdown](request-shutdown.md) | Monitor -> library control handle | Independent nonblocking shutdown intent. |
| [Resource/progress snapshot](request-snapshot.md) | Monitor <-> library | Observe allocation/queue/resource and progress measurements. |
| [Open](request-open.md) | Monitor -> client | Verify daemon support and establish the intended connection role. |
| [Input](request-input.md) | Monitor -> client | Forward literal application bytes. |
| [Resize](request-resize.md) | Monitor -> client | Request controlling geometry. |
| [Take control](request-take-control.md) | Monitor -> client | Explicitly request takeover. |
| [Viewing](request-viewing.md) | Monitor -> client -> daemon | Report selected presentation independently of retained control. |
| [Readiness](request-ready.md) | Monitor -> client -> daemon | Report current complete restoration applied. |
| [Acknowledge attention](request-acknowledge.md) | Monitor -> client -> daemon | Explicitly acknowledge current pending attention. |
| [Application focus](request-focus.md) | Monitor -> client -> daemon | Optional non-user core focus state/forwarding report. |
| [Break](request-break.md) | Caller -> client -> daemon | Optional core Ctrl+Break for the command's console, Windows only. |
| [Set annotations](request-set-annotations.md) | Monitor -> client -> daemon | Optional core change of a session's name, colour or note from any connection. |
| [Pull clipboard](request-pull-clipboard.md) | Monitor -> client -> daemon | Optional core request for the clipboard copy the daemon holds, from any connection (#476 amendment, ADR 0023). |
| [Yield](request-yield.md) | Monitor -> client -> daemon | Optional core request that gives up a session the monitor stops showing and keeps a passive connection (ADR 0019). |
| [Retake](request-retake.md) | Monitor -> client -> daemon | Optional core request for control the monitor yielded, granted only if nobody controlled the session since (ADR 0019). |
| [Detach](request-detach.md) | Monitor -> client | Request deliberate detach. |
| [Kill](request-kill.md) | Monitor -> client | Confirm command termination and daemon cleanup through a standalone role. |
| [Extension request](request-extension.md) | Either endpoint, through client | Request negotiated plugin work regardless of control. |
| [Control](event-control.md) | Client -> monitor | Report grant or revocation. |
| [Restoration start](event-restoration-start.md) | Client -> monitor | Begin a distinct restoration. |
| [Display](event-display.md) | Client -> monitor | Deliver ordered presentation updates. |
| [Restoration completion](event-restoration-complete.md) | Client -> monitor | End the identified restoration. |
| [Last screen](event-last-screen.md) | Client -> monitor | Begin the last screen of a session that ends while the monitor has yielded it; it comes with no control. |
| [Geometry](event-geometry.md) | Client -> monitor | Report actual geometry. |
| [Title state/change](event-title.md) | Daemon core -> client -> monitor | Supply current daemon title and ongoing changes regardless of control. |
| [Session status](event-session-status.md) | Daemon core -> client -> monitor | Supply effective activity/attention status and its change timestamp. |
| [Notification metadata](event-notification.md) | Daemon core -> client -> subscriber | Relay a recognized logical notification independently of control. |
| [Progress metadata](event-progress.md) | Daemon core -> client -> subscriber | Relay progress information without implying attention or control. |
| [Clipboard copy](event-clipboard.md) | Daemon core -> client -> subscriber | Give notice of the clipboard copy the daemon holds, and deliver a pulled copy's bytes, never setting a clipboard (#476 amendment, ADR 0023). |
| [Annotations](event-annotations.md) | Daemon core -> client -> monitor | Supply a session's current name, colour and note and their changes regardless of control. |
| [Session end](event-session-ended.md) | Client -> monitor | Report command/session completion. |
| [Client outcome](event-outcome.md) | Client -> monitor, when possible | Report client completion or failure. |
| [Diagnostic](event-diagnostic.md) | Client -> monitor | Explicit inert native/daemon/transport error metadata. |
| [Extension event](event-extension.md) | Either endpoint, through client | Report negotiated plugin information regardless of control. |

| Supporting file | Purpose |
|---|---|
| [client-v1.h](client-v1.h) | The C header: authoritative declarations, numeric tags and field order. |
| [examples.c](examples.c) | C examples of each call; they compile but do not link to a shipped library. |
| [layout.c](layout.c) | Compile-time checks of the header's struct layouts, and that the `annotations-v1`, `clipboard-v1` and `yield-v1` additions fit without changing them. |
| [check.py](check.py) | CI check that the header and examples compile and every page is indexed here. |

## Representation and compatibility

Revision 1 targets the supported platform C calling conventions (macOS arm64
and x86_64, x86-64 GNU/Linux, and x86-64 Windows MSVC under the Microsoft x64
convention, agreed on
[#216](https://github.com/jackgeek/climon2/issues/216) and implemented in
[#318](https://github.com/jackgeek/climon2/issues/318)), with 64-bit pointers, natural alignment and
no packing. All calls use the platform C calling convention. No Rust layouts,
C enums, `bool`, `size_t`, variadic calls, callbacks or unwinding cross this
interface.
The header fixes every field and tag; the platform fixes padding/alignment.
Never serialize these structs or compare their padding.

The bootstrap symbol is `climon2_client_get_interface`. Its signature is frozen
independently of the negotiated table. `requested_revision=1` returns
`CM1_SUCCESS` and a nonnull immutable `cm1_description` supporting precisely 1.
Unsupported revisions return `CM1_UNSUPPORTED_REVISION` and null. Null output
storage returns `CM1_INVALID_ARGUMENT`; containable bootstrap failure returns
`CM1_INTERNAL_ERROR` and null, which a loader reports as a recoverable failure,
not as a malformed description: a later load may succeed. A
`CM1_INTERNAL_ERROR` that leaves the output storage as the caller set it, or
sets it, breaks this contract and is a malformed description, which is not
recoverable: a caller must not rely on a retry (owner decision on
[#84](https://github.com/jackgeek/climon2/issues/84)). A loader need not
remember a refusal, so a retry repeats the load and its checks. No other bootstrap
results are permitted. Bootstrap opens
no [daemon](../../../../GLOSSARY.md#sessions) connection and creates no instance.
Description, table, [capability](../../../../GLOSSARY.md#sessions) tokens and release
text live until process exit; all eleven function pointers are nonnull.
`requirements` are bounded, qualified
resource requirements, not guesses based on a release number.

Validate requested revision and exact release before create; create also checks
`expected_release` against its own identity. A supported revision never permits
using a different release's library for a [session](../../../../GLOSSARY.md#sessions).
One load is shared by same-release instances; distinct release libraries have
independent state and
allocator ownership. Retain every opened library until process exit, including
later-rejected handles. [Loader rules](../library-embedding.md#artifact-and-dependency-lookup)
prevent private dependency cross-binding.

Published revision-1 layouts and semantics are frozen. Incompatible changes,
including added operation/event variants, require a new revision. New releases
may continue supporting 1. Capability selection changes available optional
behavior, not struct layouts. Three amendments added variants behind a new
optional family, so a caller that never asks for the family never meets
them: `CM1_BREAK` under `break-v1`
([#326](https://github.com/jackgeek/climon2/issues/326)),
`CM1_CLIPBOARD`, `CM1_PULL_CLIPBOARD` and `CM1_CLIPBOARD_RESULT` under
`clipboard-v1` ([#476](https://github.com/jackgeek/climon2/issues/476),
[#1273](https://github.com/jackgeek/climon2/issues/1273)), and
`CM1_YIELD`, `CM1_RETAKE`, their results `CM1_YIELDED`, `CM1_RETAKEN` and
`CM1_RETAKE_DECLINED`, and the grant reason `CM1_RETAKE_CONTROL` under
`yield-v1` ([ADR 0019](../../../adr/0019-control-follows-showing.md),
[#1309](https://github.com/jackgeek/climon2/issues/1309)). None changes
a layout another family uses; the request, record and result unions keep
their sizes. `cm1_clipboard` itself was rewritten before any release
delivered it
([ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)). Unknown core tags, invalid active fields and
nonzero named `reserved` fields reject explicitly. Validate only the active
union member, not padding or inactive storage. Zero-initialized records are
convenient construction, not permission to omit required active fields.
There is no generic extension tag or unknown-field skipping.

`CM1_BREAK` ([#326](https://github.com/jackgeek/climon2/issues/326)) was
nevertheless added within revision 1, and the `annotations-v1`
declarations ([#850](https://github.com/jackgeek/climon2/issues/850)) and
the `clipboard-v1` pull
([#1273](https://github.com/jackgeek/climon2/issues/1273)) and the
`yield-v1` requests ([#1309](https://github.com/jackgeek/climon2/issues/1309))
follow it: each takes the next unused tag of its list and adds
only a union member that fits within the union's existing size, so no
published struct grows, moves or changes meaning. Each is gated by a
capability the library's description lists, so a library without it never
delivers its records and rejects its request tag as unsupported.

Future [plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) declarations,
name/revision negotiation and opaque relay require a separately specified
interface revision. Revision 1 publishes none; they are not prerequisites for
current core support. Unknown optional capability names cannot enable plugin
traffic, and an unknown core tag cannot be treated as plugin data.

## Shared values

Lengths and counted-list counts are `uint64_t`. Tags, presence/availability
values, count limits and durations are `uint32_t`; flag bytes are `uint8_t` with
only 0 and 1 valid. Nonnull output pointers designate writable caller storage.
Any nonempty buffer/list requires a nonnull readable pointer covering its entire
length/count. Empty buffers/lists use null and zero. Check lengths, multiplication
overflow and operational ceilings before allocating or copying. Validating
lengths cannot make invalid native addresses or wrong-library handles safe.

| Header type | Required interpretation |
|---|---|
| `cm1_bytes` | Arbitrary bytes for Input/Display; validated [UTF-8](../TERMS.md#unicode-and-utf-8) elsewhere. No trailing terminator is counted. Text can contain embedded [NUL](../TERMS.md#nul); it is inert, never a C string or terminal instruction. |
| `cm1_tokens` | Counted `cm1_bytes` array of nonempty case-sensitive tokens. Unique; required/optional lists disjoint. |
| `cm1_guid` | 16 [GUID](../TERMS.md#guid) bytes in canonical textual order: `00112233-4455-6677-8899-aabbccddeeff` becomes `00 11 22 ... ff`, without host-endian UUID field swapping. |
| `cm1_utc` | Exactly 24 [ASCII](../TERMS.md#ascii) bytes, valid [UTC](../TERMS.md#utc) `YYYY-MM-DDTHH:MM:SS.mmmZ`, real calendar date and seconds 00..59. No trailing NUL. Preserve daemon-stored effective-change time, not receipt time. |
| `cm1_path` | On Unix, `encoding=CM1_NATIVE_UNIX`; absolute, nonempty length-delimited native Unix bytes starting `/`, without NUL. Invalid UTF-8 is preserved. On Windows (#318), `encoding=CM1_NATIVE_WINDOWS`; absolute drive-letter or UNC path as nonempty UTF-16LE code units, so an even byte length, at most 32767 code units (the longest Windows path), without NUL and without a required `\\?\` prefix. Unpaired surrogates are preserved. Each platform rejects every other encoding. |
| `cm1_geometry` | Positive `uint32_t` columns/rows, not pixels. Supported sizing/clamping remains with the terminal/operational contracts. |
| `cm1_authority` | Nonzero generation, period and restoration ID. Never substitute one identity for another. |
| `cm1_optional_text` / `cm1_optional_path` / `cm1_optional_command` | `present` is 0/1. Absent value is inactive and ignored; present value follows its own constraints. A present empty text is valid. |
| `cm1_title` | `CM1_UNAVAILABLE`/`CM1_UNSET` require null/zero `value`; `CM1_VALUE` permits empty or nonempty UTF-8. Unavailable is not supported-unset or supported-empty. |
| `cm1_available_status` / `cm1_available_progress` | `available` is 0/1. Available requires a valid value; unavailable value is inactive, never a fabricated idle/clear/no-progress value. |

All [counters](../TERMS.md#counter) are nonzero `uint64_t`, maximum
18446744073709551615; never wrap. Public request IDs increase strictly per
instance's accepted submissions. Local rejection does not advance the high-water
mark or produce a later response. Period/restoration/episode scopes and ordering
are the daemon's [shared types](../daemon-client/README.md#shared-types), mapped
losslessly to integers. No new native period, restoration or episode counter
is invented.

The caller assigns a [connection generation](../TERMS.md#connection-generation)
in startup, strictly increasing per immutable
[session](../../../../GLOSSARY.md#sessions) across attempts during this monitor run.
Every delivery reports it. One instance permits at most one Open attempt;
passive reconnect creates a fresh instance after old cleanup/join. Generation
exhaustion explicitly prevents further attempts, never wraps. Accepted old work
cannot cross into a new attempt. Kill's auxiliary connection is correlated by
its public request ID, never represented as new authority on the opened stream.
Public IDs are mapped to distinct per-wire-connection IDs.

`cm1_status.state` maps in order to idle/running/needs_attention/acknowledged/
completed/failed. `episode_present=1` with nonzero `episode_id` is required only
for needs_attention/acknowledged; otherwise presence is 0 and ID is 0.
The episode survives acknowledgement, coalesces while pending, and differs from
a timestamp. Unknown/unsupported status is `available=0` plus explicit capability
information, not another status enum. A wire value outside the agreed enum is
a protocol error, never normalized to idle or cleared.

`cm1_progress.state` maps to none/normal/indeterminate/error/paused.
`percent_present` is 0/1; present percent is 0..100. Normal requires it;
none/indeterminate forbid it; error/paused permit either. Absent percent is 0.
100 is not command completion.

`cm1_command_result.kind` is `CM1_EXIT` or `CM1_SIGNAL`. `value` is raw unsigned
32-bit exit code, or positive source-host signal number. Exit requires absent
`signal_name`; signal permits an absent or UTF-8 name. Exit 143 differs from
signal 15. Final identity is session GUID plus fixed category `final outcome`,
not result kind or a new counter. If status and result coexist, completed
requires exit zero; failed requires nonzero exit or signal. Never revive a final
session or accept inconsistent repeats as new final events.

## Startup, limits and resources

Create copies `cm1_startup` and all nested buffers before returning. Session ID,
generation, nonempty expected release, and metadata/home/runtime absolute paths
are required. Metadata, hello session identity, daemon release and expected release
must agree before role effects. These paths are explicit per-instance inputs;
do not substitute process environment, cwd, signals or standard streams.
Creation performs local resource setup only: no daemon I/O or internal workers.
It returns all instance/communication/control handles or none; partial local
setup is rolled back before returning failure.

`cm1_settings` is the caller's fully resolved validated snapshot.
An enabled escape key is a byte 0..31. An enabled take-control key is a
byte 0..31 or a printable byte 33..126 (default 116, `t`, since
[#851](https://github.com/jackgeek/climon2/issues/851)). A disabled key requires byte zero.
Take-control cannot be 27; enabled escape and take-control cannot coincide.
The library never interprets submitted Input as shortcuts; executable/monitor
wrappers own routing. This snapshot does not permit the library to own the host.

`cm1_diagnostics.log_path` is an optional absolute native path. Absent means no
library file logging; failures still use explicit error records/results.
`filter` is required nonempty UTF-8 using the existing diagnostic filter grammar
([current logger](../../../../crates/climon2-core/src/diagnostics.rs)).
Validate it even when file logging is disabled. Diagnostic files are
instance-scoped and content-free; no process-global subscriber or stderr writes.
The current session-log cap remains unchanged.

All `cm1_limits` fields are required effective values, never zero-as-default.
The caller resolves configuration defaults and checks aggregate admission.
Create rejects values it cannot honor with `CM1_UNSUPPORTED_LIMIT`; it never
raises or silently lowers them; `drain_payload_bytes` below
`metadata_record_bytes` or `chunk_bytes` is one such value, since a delivery
must hold a whole record. `effective_limits` equals the accepted snapshot.
The library owns allocations only within its remaining share of `client_bytes`;
the caller subtracts/reserves monitor-owned model/history/staging capacity before
supplying that ceiling. No double-counted independent 64 MiB allowances.

| Header fields | Owning configuration under `monitor.limits` |
|---|---|
| `client_bytes` | Remaining admitted library share of `memory.client_bytes`. |
| `request_bytes`, `request_records`, `event_bytes`, `event_records`, `progress_bytes`, `progress_records`, `deliveries`, `operations` | Same-named `queues` fields; progress is reserved inside events, not added on top. |
| `chunk_bytes`, `drain_records`, `drain_payload_bytes` | Same-named `transfer` fields. |
| `wire_frame_bytes`, `metadata_record_bytes`, `title_bytes`, `notification_title_bytes`, `notification_body_bytes` | Same-named `payload` fields. |
| `max_workers` | `resources.max_workers_per_client`; zero is permitted. |
| `operation_ms`, `kill_ms`, `restoration_stall_ms`, `restoration_total_ms`, `delivery_stall_ms`, `leave_ms`, `cleanup_ms`, `start_ms` | Same-named `deadlines` fields. |

Wire-frame ceilings apply to local daemon parsing/sending, not native framing.
The daemon's advertised receive/server limits must fit before Open. Text/metadata
limits cover capability/release/error fields too; oversized required records
explicitly fail instead of truncating to a healthy value. Notification assembly,
application-source parsing and assembly deadlines belong to the daemon, not
this native client's startup. Aggregate memory/history, discovery/load/admission,
retry, render, host/shutdown and process-memory measurements remain caller-owned.
The caller enforces startup and whole-process cleanup deadlines even if run stalls.
The library reports its internal deadlines without claiming it can interrupt
stalled native code.

`cm1_requirements` gives qualified release allocations, minimum instance local
allocations, owner/worker stack reservations, required worker count and
instance/load descriptors. Include auxiliary Kill resources in the bounds.
These are bounded requirements for any supported revision-1 operation, not
guarantees against native initializer faults. Before the library is loaded, the
caller reserves its configured release memory, load descriptors and loader
stack. The qualified requirements are read from this bootstrap once the
library is loaded (relaxed pre-load qualification, confirmed 2026-11-08,
[#120](https://github.com/jackgeek/climon2/issues/120)). Before any create the
release's reservation is raised to the greater of configured and qualified
release memory and load descriptors, and each instance reserves the greater of
configured and qualified stacks and instance descriptors, respecting worker
limits and aggregate accounting. A raise that aggregate capacity cannot cover
leaves the release resource-blocked, its handle loaded, until admission
reconsiders it. Requirements incompatible with admitted
limits reject explicitly: admission owns their upper bounds. A qualified
worker count above the configured maximum is such a rejection; the maximum is
never raised. The monitor implements this
([#120](https://github.com/jackgeek/climon2/issues/120)). The shared loader
itself checks only that the requirements are present: each one an instance
needs is nonzero (local allocation, owner stack and instance descriptors, and
a worker stack whenever workers are required), and `reserved` is zero.
`workers` may be zero, as the shipped library's is: such a release needs no
worker stack, so the caller reserves none and ignores `worker_stack_bytes`, and
a `max_workers` of zero is enough for it.
Release resources count once and remain until exit.
The shipped library reports the same requirements on every platform, large
enough for the one that needs most
([#679](https://github.com/jackgeek/climon2/issues/679)). On
Linux the [notification descriptor](../TERMS.md#pollable-notification-descriptor) is one `eventfd`, created close-on-exec and
nonblocking; it stays readable until the library clears it and counts once in
`instance_descriptors`. On macOS it is the read end of a close-on-exec pipe,
readable while it holds a byte; both ends of the pipe count in
`instance_descriptors`. On Windows ([#216](https://github.com/jackgeek/climon2/issues/216),
implemented in [#318](https://github.com/jackgeek/climon2/issues/318)) it is one unnamed,
non-inheritable manual-reset event per instance. The library sets it while
there is work or closure to observe and resets it when drained, so it is
level-triggered like the `eventfd`, and it counts once in
`instance_descriptors`. Its `HANDLE` travels in the same `int32_t` output:
64-bit Windows kernel handles have only 32 significant bits, and the caller
sign-extends the value back to a `HANDLE` ([ADR 0008](../../../adr/0008-windows-notification-handle-in-int32.md)). The caller waits on it, never sets,
resets or closes it.

`snapshot` supplies bounded nonblocking current/peak instance and shared-release
allocation, queue-byte measurements, record/delivery/operation/worker/descriptor
counts, and monotonic actual accepted-input/delivered-display/drain/release counters.
Counter exhaustion fails explicitly rather than silently wrapping.
Event bytes/records include queued and drained-unreleased deliveries; all
allocation capacity counts, not just payload length.
Shared-release allocation is deduplicated by loaded release, never charged once
per instance. Stacks/reservations are accounted from qualified requirements and
actual worker counts as required by #69.
Snapshot is observational, not proof of daemon acceptance, readiness, cleanup
or application consumption.
The monitor combines it with its own measurements required by
[operational evidence](../../behaviour/monitor/operational-limits.md#required-implementation-evidence).

## Function calls and ownership

All table calls return `cm1_call`: success has `code=CM1_SUCCESS`, zero origin
and empty error buffers. Failure has a nonzero code, nonzero origin, nonempty
stable UTF-8 error code and diagnostic message. Error text is borrowed until
the next table call to that library on the same calling thread; copy it first.
No error allocation is freed by the caller. Failed calls clear output structs,
except run preserves its initialized report
of known terminal/cleanup evidence even on failure.
Notification failure writes -1. They retain no submitted buffers. A failed
release/destroy leaves its object valid and owned.

| Call | Thread and semantics |
|---|---|
| `create(startup, out)` | Dedicated caller-created owner thread, once. Copy/validate and return three handles plus effective limits; no role effects. |
| `run(instance, out)` | Owner thread, once. Execute accepted work/connection I/O until shutdown, final outcome, Leave, or failure. Return a separate worker-cleanup report. Does not destroy instance/handles/deliveries or join the owner thread. |
| `destroy(instance)` | Owner thread, after run returns with complete worker cleanup. `CM1_BUSY` if run/workers/owned handles/deliveries remain. Success frees instance and borrowed notification; no later use. |
| `submit(communication, request)` | Thread-safe, caller serializes IDs. Bounded validation/copy/admission only; no daemon I/O, waits or terminal processing. Success is queued, not daemon success. |
| `drain(communication, out)` | One monitor consumer, nonblocking. One bounded immutable delivery, empty, or terminal; no joining or direct descriptor I/O. |
| `release_delivery(delivery)` | Thread-safe same-library release exactly once, after all readers finish. Makes that delivery's records/buffers invalid. |
| `shutdown(control)` | Thread-safe nonblocking idempotent shutdown intent, independent of queue space. Does not prove Leave, cleanup or join. May precede run. |
| `release_communication(communication)` | After stream terminal, all deliveries released and concurrent submit/drain/snapshot/notification/poll use ended. Releases caller handle; no later calls. Busy if stream/deliveries still active. |
| `release_control(control)` | After stream terminal and all concurrent shutdown calls ended. Does not destroy the instance. Busy if stream still active. |
| `notification(communication, out_fd)` | Thread-safe bounded lookup of borrowed nonnegative platform pollable descriptor. Caller polls only, never reads/writes/closes. Library signaling/rearming cannot miss work/closure. |
| `snapshot(communication, out)` | Thread-safe bounded local measurement, available through terminal until handle release. No I/O/wait/join. |

Wrong-owner-thread calls return `CM1_WRONG_THREAD`. No concurrent destruction
or handle release with permitted uses is allowed. Handles are not cross-library
or cross-instance interchangeable; stale/wrong pointers remain caller misuse,
not a promised safe rejection mechanism.

`cm1_drained.kind=CM1_DELIVERY` returns a nonnull delivery and nonempty immutable
record array with `count` within accepted drain bounds; terminal is null.
`CM1_EMPTY` has null pointers/count zero. `CM1_TERMINAL` has no delivery/records,
count zero and a nonnull immutable `cm1_terminal` valid until destroy.
Terminal remains repeatedly observable outside ordinary queue capacity only
after earlier queued records have drained. Drained unreleased objects remain
charged and may make further drain return `CM1_FULL`; they never disappear.

Submit returns synchronous full/closed/malformed/unsupported/ID rejection
without ownership or later response. Reserve mandatory outcome capacity before
acceptance. Accepted requests execute FIFO except independent shutdown. Recheck
authority at execution. Known unexecuted cancellation/staleness is rejected;
unknown effects are indeterminate, never replayed. Each accepted request has one
outcome while healthy; terminal failure additionally makes any still-unanswered
accepted IDs explicitly indeterminate in the caller's bounded pending ledger.
Never fabricate individual responses after an unrecoverable delivery failure.

## Requests and result mapping

`cm1_request` contains `tag`, reserved zero, positive `request_id` and precisely
the named active argument member below. Every request is monitor/caller -> client.
Core capability support is `daemon-wire-v1`; monitor Open additionally requires
`monitor-v1`. Required/optional tokens are unique, disjoint and dependency-valid.
The library intersects its support with daemon advertisements; unsupported
required support rejects before effects, unknown optional support is not selected.
After Open, acquisition/optional operations check the selected support, never
release versions. Lack of title/status/progress/focus/break/annotations/yield is explicit and does not
fabricate supported empty/clear values.

| Native tag / args | Exact fields and allowed state | Wire / success result |
|---|---|---|
| `CM1_OPEN` / `open` | `mode` monitor/interactive, geometry zero/zero for monitor and positive for interactive, required/optional lists. Once per instance; no prior role. | [Open `0x30`](../daemon-client/request-open.md); `CM1_OPENED` / `opened` with fresh connection GUID and effective selected tokens. |
| `CM1_INPUT` / `input` | Current authority and nonempty exact user bytes; selected ready/applied/painted target only. No shortcuts, injected input or host replies. | [Input `0x31`](../daemon-client/request-input.md); `CM1_INPUT_ACCEPTED` / `accepted_bytes` equals full payload. |
| `CM1_RESIZE` / `resize` | Current authority and positive desired geometry; selected controller only, including restoration before readiness. | [Resize `0x32`](../daemon-client/request-resize.md); `CM1_RESIZE_ACCEPTED`, no active result member. |
| `CM1_ACQUIRE` / `generation` | Current opened generation; passive or attached, explicit selection/takeover only. No geometry/episode. | [Acquire `0x33`](../daemon-client/request-acquire.md); `CM1_ACQUIRED` / `authority` changed flag plus period/restoration. |
| `CM1_READY` / `authority` | Matching current complete restoration transactionally applied; paint/selection not required. | [Ready `0x34`](../daemon-client/request-ready.md); `CM1_READY_RESULT` / `authority` changed plus period/restoration. |
| `CM1_VIEWING` / `flag` | Current authority plus 0/1 `value`; true requires ready/unobstructed selected presentation; false may clear during restoration/background. | [Viewing `0x35`](../daemon-client/request-viewing.md); `CM1_VIEWING_RESULT` / `flag` changed/value; accepted_bytes zero. |
| `CM1_ACKNOWLEDGE` / `authority` | Current controller ready and latest viewing true. No observed episode. Explicit user selection/menu-close context, never visibility/focus-in alone. | [Acknowledge `0x36`](../daemon-client/request-acknowledge.md); `CM1_ACKNOWLEDGEMENT` / `changed`, including no-change success. |
| `CM1_LEAVE` / `generation` | Current opened connection; no period/readiness requirement. Atomic registration/membership departure including promotion race. | [Leave `0x37`](../daemon-client/request-leave.md); `CM1_LEFT` / `attachment_detached` distinguishes passive deregistration from attachment detach. |
| `CM1_KILL` / `required` | This immutable session; standalone or alongside Open, through a separate hello-validated first-role connection. No takeover/role replacement; at most one pending Kill. | [Kill `0x38`](../daemon-client/request-kill.md); `CM1_TERMINATION` / `termination` with present result and complete daemon cleanup. |
| `CM1_FOCUS` / `flag` | Current ready authority plus desired 0/1 state, selected focus or valid retained-controller focus-out; selected `focus-v1`. Never user Input or acknowledgement. | [Focus `0x39`](../daemon-client/request-focus.md); `CM1_FOCUS_RESULT` / `flag` changed/value and accepted_bytes 0 or 3. |
| `CM1_BREAK` / `authority` | Current ready authority; selected `break-v1`, which only Windows session daemons advertise. Never user Input. | [Break `0x3a`](../daemon-client/request-break.md); `CM1_BREAK_SENT`, no active result member. |
| `CM1_SET_ANNOTATIONS` / `set_annotations` | Field mask plus colour, name and note; selected `annotations-v1`. Any opened role, controlling or not; no authority. #607 amendment. | [Set annotations `0x3b`](../daemon-client/request-set-annotations.md); `CM1_ANNOTATIONS_RESULT` / `changed`. |
| `CM1_YIELD` / `generation` | Current opened generation; selected `yield-v1`. Controller, attachment that does not control, or passive (a no-op). ADR 0019. | [Yield `0x3c`](../daemon-client/request-yield.md); `CM1_YIELDED` / `changed`, 1 when the connection was an attachment. A controller's release Display precedes it, and it ends the held period with no revocation. |
| `CM1_RETAKE` / `retake` | Current opened generation and the nonzero period last held; selected `yield-v1`. ADR 0019. | [Retake `0x3d`](../daemon-client/request-retake.md); granted: Control granted `CM1_RETAKE_CONTROL` and Restoration begin first, then `CM1_RETAKEN` / `authority` changed plus period/restoration. Declined: `CM1_RETAKE_DECLINED`, no active result member, no effect. |
| `CM1_PULL_CLIPBOARD` / no arguments | Selected `clipboard-v1`. Any opened role, controlling or not; no authority. One pull at a time for each instance. #476 amendment, ADR 0023. | [Pull clipboard `0x3e`](../daemon-client/request-pull-clipboard.md); `CM1_CLIPBOARD_RESULT` / `copy` with whether a copy is held, its number and its size. Its bytes follow as `CM1_CLIPBOARD` records. |

Shutdown's internal Leave has no public request ID and is recorded separately
in terminal evidence. If an explicit Leave is already executing, join that
departure attempt; never submit/replay another Leave after uncertain execution.
Kill-only run ends after its result; a Kill on an opened instance ends that
auxiliary request, without repurposing the opened role.

`cm1_response` carries public `request_id`, one of `CM1_OK`, `CM1_REJECTED`,
`CM1_FAILED`, `CM1_INDETERMINATE`, explicit `result_tag`, error, and matching
active result. Success requires the matching table result and empty error.
Rejected guarantees no operation execution; failed does not. Non-success requires
an error and may preserve a matching known partial result; otherwise
`CM1_RESULT_NONE` means no active result.
Initial Open/Kill rejection may use `CM1_KNOWN_FINAL` / `known_final`.
Failed/indeterminate Kill may use termination with optional command and
cleanup incomplete/unknown. Success never has absent command or incomplete
cleanup. Other unknown/mismatched result variants are protocol failures.
Authoritative results learned through Initial metadata, known-final rejection,
Kill or Final share the same final deduplication identity and stop completion
retry; neither metadata nor a partial Kill result proves daemon cleanup.

## Events and ordering

`cm1_record` has native `tag`, reserved zero, startup generation and exactly the
active `data` member below. All events are client -> monitor. The generation
applies to responses too, including Kill auxiliary results. No event has a
public request ID except the correlated Response payload.

| Tag / data | Required fields / source |
|---|---|
| `CM1_RESPONSE` / `response` | Correlated outcome above; [wire `0x40`](../daemon-client/response.md). |
| `CM1_INITIAL_METADATA` / `metadata` | Title/status/progress availability and optional known command; atomic [wire `0x41`](../daemon-client/event-initial-metadata.md). |
| `CM1_TITLE` / `title` | Supported unset/value title only, `title-v1`; [wire `0x42`](../daemon-client/event-title-changed.md). |
| `CM1_STATUS` / `status` | Effective nonfinal state/time/episode, `status-v1`; [wire `0x43`](../daemon-client/event-status-changed.md). Final transition is not duplicated here. |
| `CM1_NOTIFICATION` / `notification` | Source OSC9/99/777, optional source_id/title/body, optional nonzero episode; `notification-v1` plus `status-v1`; [wire `0x44`](../daemon-client/event-notification.md). Source ID is not episode ID; title/body cannot both be absent/empty. |
| `CM1_PROGRESS` / `progress` | Normalized valid current progress, `progress-v1`; [wire `0x45`](../daemon-client/event-progress-changed.md). |
| `CM1_GRANTED` / `granted` | Nonzero period/restoration, effective geometry, reason attach/take-control/hand-back/successor; [wire `0x46`](../daemon-client/event-control-granted.md). |
| `CM1_REVOKED` / `revoked` | Period/restoration and reason takeover/session-ending; [wire `0x47`](../daemon-client/event-control-revoked.md). Membership persists. |
| `CM1_RESTORATION_BEGIN` / `restoration` | Period/restoration plus effective geometry; [wire `0x48`](../daemon-client/event-restoration-begin.md). |
| `CM1_LAST_SCREEN_BEGIN` / `restoration` | Period/restoration plus session geometry of a [last screen](event-last-screen.md), with no grant and no authority; [wire `0x48`](../daemon-client/event-restoration-begin.md#last-screen) with `last_screen` true; `yield-v1`. |
| `CM1_DISPLAY` / `display` | Period/restoration and nonempty exact binary bytes; [wire `0x49`](../daemon-client/event-display.md). |
| `CM1_RESTORATION_COMPLETE` / `barrier` | Matching period/restoration; [wire `0x4a`](../daemon-client/event-restoration-complete.md). Sent, not applied/painted. |
| `CM1_GEOMETRY` / `geometry` | Period and effective geometry, no restoration field; [wire `0x4b`](../daemon-client/event-geometry.md). |
| `CM1_FINAL` / `final` | Authoritative command and terminal status if selected, unavailable otherwise; [wire `0x4c`](../daemon-client/event-command-final.md). |
| `CM1_DIAGNOSTIC` / `diagnostic` | Explicit origin/code/message; [wire fatal `0x4d`](../daemon-client/event-fatal-error.md) when deliverable, or content-free library diagnostic. A fatal failure also persists in terminal evidence. |
| `CM1_CLIPBOARD` / `clipboard` | Kind copied or held with the copy's number and size, too large with the session's limit as its size, chunk with exact bytes of a pulled copy, or end; `clipboard-v1`; [wire `0x4e`](../daemon-client/event-clipboard.md). #476 amendment, ADR 0023. |
| `CM1_ANNOTATIONS` / `annotations` | Whole current name, colour and note, `annotations-v1`; [wire `0x4f`](../daemon-client/event-annotations-changed.md), first right after `CM1_INITIAL_METADATA` (wire [`0x41`](../daemon-client/event-initial-metadata.md)), then after each change. #607 amendment. |

Open success precedes exactly one Initial metadata barrier, then gap-free
selected-family changes. Interactive grant/restoration follows metadata.
Passive metadata does not refresh a cached terminal. Grant precedes restoration
begin, ordered display chunks, matching complete; metadata may interleave.
A newer begin/revocation invalidates previous readiness and forbids later
old-authority display. Monitor-mode bytes use effective geometry even on
background grants/promotion. Apply whole model/history transactionally before
Ready; selected Input additionally waits for coherent paint.

Immediate causal changes precede their correlated success response. Resize
acceptance need not have a final geometry yet. Real accepted application Input
clears pending/acknowledged attention at the daemon; local submission does not.
Focus never does. Required records are never lossily coalesced. Backpressure
includes drained-unreleased objects and cannot freeze other instances or
independent shutdown.

## Errors, terminal evidence and cleanup

Synchronous `cm1_call.code` values are `CM1_SUCCESS` through
`CM1_RELEASE_MISMATCH` in the header; value 12 is retired and never returned.
Non-success diagnoses respectively
unsupported revision, malformed arguments, unsupported operation/capability,
invalid public ID, capacity full, closed submission/stream, outstanding ownership,
wrong thread, unsupported limit, exhausted resources, containable internal
failure, local deadline expiry and exact-release mismatch.
Corresponding library error strings are `unsupported_revision`,
`invalid_argument`, `unsupported_operation` (or `unsupported_capability`),
`invalid_request_id`, `queue_full`, `closed`, `busy`, `wrong_thread`,
`unsupported_limit`, `resource_limit`, `internal_error`,
`timeout`, `release_mismatch`.
Rejected submission never consumes its ID. Full can be retried only as local
admission of the same still-unaccepted work and still-current authority, never
replay of accepted work.

Asynchronous daemon errors preserve the
[complete wire catalog](../daemon-client/README.md#errors-and-bounded-delivery)
with daemon origin, including Kill's `cleanup_failed`; framing/transport failure uses transport origin.
Native execution errors additionally use `stale_generation`, `cancelled`,
`release_mismatch`, `invalid_configuration`, `unsupported_limit`, `timeout`,
`delivery_stalled`, `internal_error`, and,
with library origin, `invalid_state`, `resource_limit`, `io_error`,
`metadata_gone`, `unsupported_revision` and `unsupported_capability`
([decided on #93](https://github.com/jackgeek/climon2/issues/93);
`metadata_gone` [#985](https://github.com/jackgeek/climon2/issues/985)).
Malformed core responses/events are `invalid_record` with explicit failure,
not success-shaped defaults. Unknown error strings stay explicit non-success;
text is not a retry classification. Stable origin/code and known partial effects
remain separate from diagnostic prose.

`cm1_terminal` is not another command-final event. It reports this generation's
client outcome stopped/failed, retry none/passive/permanent, Leave evidence,
attachment-detached flag, connection-closed flag and optional failure error.
Stopped has no error; failed requires one. Retry passive is only for safely
recoverable startup/transport/contained-worker failure after cleanup/join;
permanent rejection/configuration stops retry. Definitive command completion
uses retry none, as does an Open whose session metadata is gone
(`metadata_gone`), which proves the session over without proving its
command's result. Never infer command result from terminal reason.

Leave evidence is not-required/confirmed/rejected/failed/indeterminate.
Confirmed requires daemon acceptance; attachment_detached is 1 only for a
confirmed attachment departure, 0 for confirmed passive deregistration or all
other states. Not-required requires no remaining possible registration/attachment
(including never-opened and authoritative final closure).
Connection-closed concerns all owned daemon connections, including auxiliary
Kill. Closure never retroactively confirms Leave.
Required Leave rejection/failure/uncertainty makes client outcome failed with
the specific Leave error, even if worker cleanup succeeds. Shutdown uses retry
none; its failure never starts a new passive instance.

Run publishes terminal evidence after ordinary queued deliveries, then returns
`cm1_run_report` with separate workers-cleanup complete/incomplete/unknown.
Terminal does not assert that workers have finished. Failed cleanup returns a
non-success call with a separate error; copy call diagnostics before another call.
On successful run, cleanup is complete; failed client/Leave outcomes may still
be reported even though local worker cleanup succeeded.
Run's report error buffers have the synchronous lifetime; drained records'
buffers live until delivery release; terminal buffers live until destroy.

After terminal, the monitor drains/releases all objects, ends polling/concurrent
calls and releases communication/control handles. The owner thread waits for
this release handshake after run, then destroys the instance. Successful destroy
proves local object release, not daemon acceptance or owner-thread completion.
The caller joins that thread separately. Outstanding handles/deliveries return
busy without freeing state.
Incomplete/unknown worker cleanup prevents successful destroy/replacement and
uses the bounded fail-stop policy; a failed run never erases that ownership.

Shutdown may interrupt FIFO ordinary execution but never fabricate outcomes.
It closes admission, rejects known-unexecuted work and attempts required atomic
Leave once before closing, including promotion races. Uncertain Leave/Kill/input
is never replayed. The notification resource remains valid until destroy.
Native faults/abort can terminate all instances; incomplete cleanup past the
agreed deadline uses whole-process fail-stop, never thread killing, forced unload,
replacement while old code runs or false joins.

## Public call walkthroughs

The per-page C fragments compile inside a caller context with validated
`api`/`communication` and current nonzero `generation`/`period`/`restoration_id`.
Event examples are constructed record values, not invented daemon requests.
[`examples.c`](examples.c) supplies full startup/Open/Input and release functions.
Its paths stand for real validated installation/metadata; it does not create a
session or bypass admission. Copy returned diagnostic text before the next call.

| Step | Valid caller observations and obligations |
|---|---|
| Load/check | On a load worker, load the absolute exact-release library with eager/local resolution, retain its handle, resolve the frozen bootstrap, and check revision/release/qualified resources. `example_bootstrap` illustrates validation after resolution; the direct symbol call stands for the resolved entry point. |
| Create/publish | On the dedicated owner thread, `example_create` returns three handles. Publish communication/control to the monitor through caller-owned synchronized handoff. No daemon I/O/workers have started. |
| Open/run | `example_open` submits ID 1; accepted buffers are copied. Owner calls `example_owner_finish` (run) while monitor polls/drains. Open response then Initial metadata establishes support; explicit acquisition/restoration/application precedes Input. |
| Input/drain | `example_input` submits literal `00 ff 41` under current authority only after selected paint. `example_drain` returns a batch/empty/terminal. Process records before `example_release_batch`; no record pointers survive release. Handle full/rejected admission explicitly. |
| Shutdown | `example_shutdown` requests independent intent even with full queues. Continue drain/release until terminal; preserve Leave/closure/client evidence separately. Run may still be cleaning workers. |
| Release/destroy/join | After all concurrent uses/polling end and deliveries release, `example_release_handles_after_terminal` releases handles, preserving ownership on failure. Signal this completed handoff to the owner. Run report must show complete worker cleanup before `example_destroy_after_release`; join the owner afterward. Retain dylib handles until process exit. |

For same/mixed-release usage, suppose sessions A/B use release `0.1.0`, while C
uses `0.2.0`. Load/validate two descriptions, each supporting revision 1.
Create A and B on separate owner threads using the *same* first description's
table, and C on a third thread using the second table. Each has independent
startup/settings/limits/IDs/generation/queues and its own communication/control
handles. Release A/B deliveries only with the first table and C deliveries only
with the second. A stalled A must not stop B/C or independent shutdown.
Both loaded handles remain through exit, even after all three instances are
destroyed/joined. A revision-compatible `0.2.0` library reporting the wrong release
for A is rejected before create, not substituted or unloaded. This is a valid
public-interface timeline, not a runtime test or a release prerequisite for plugins.

## Implemented behavior

The Library-layer tests for
[passive connections](../../../../crates/climon2-e2e/README.md#library-layer-passive-monitor-connections-testspassivers-93)
([#93](https://github.com/jackgeek/climon2/issues/93)), for
[control and display](../../../../crates/climon2-e2e/README.md#library-layer-control-and-display-testscontrolrs-94)
([#94](https://github.com/jackgeek/climon2/issues/94)), for
[status, viewing and acknowledgement](../../../../crates/climon2-e2e/README.md#library-layer-status-viewing-and-acknowledgement-testsstatusrs-95)
([#95](https://github.com/jackgeek/climon2/issues/95)) and for
[notifications and progress](../../../../crates/climon2-e2e/README.md#library-layer-notifications-and-progress-testsnotificationsrs-98)
([#98](https://github.com/jackgeek/climon2/issues/98)) and for
[termination](../../../../crates/climon2-e2e/README.md#library-layer-termination-teststerminationrs-96)
([#96](https://github.com/jackgeek/climon2/issues/96)) and for
[limits and accounting](../../../../crates/climon2-e2e/README.md#library-layer-limits-and-accounting-testslimitsrs-99)
([#99](https://github.com/jackgeek/climon2/issues/99)) and for
[mixed releases](../../../../crates/climon2-e2e/README.md#library-layer-mixed-releases-testsmixedrs-97)
([#97](https://github.com/jackgeek/climon2/issues/97)) are the evidence for
this section.

- **Description.** `capabilities` lists exactly the families the library
  relays: `daemon-wire-v1`, `monitor-v1`, `title-v1`, `status-v1`
  ([#95](https://github.com/jackgeek/climon2/issues/95)), `notification-v1`,
  `progress-v1` ([#98](https://github.com/jackgeek/climon2/issues/98)),
  `focus-v1`, `break-v1` ([#326](https://github.com/jackgeek/climon2/issues/326)),
  `clipboard-v1` ([#476](https://github.com/jackgeek/climon2/issues/476)),
  `annotations-v1` ([#850](https://github.com/jackgeek/climon2/issues/850))
  and `yield-v1` ([#1309](https://github.com/jackgeek/climon2/issues/1309)):
  every revision-1 family. `clipboard-v1` is requested whatever the limits:
  no record carries a whole copy
  ([#1273](https://github.com/jackgeek/climon2/issues/1273)).
  A required family outside the description is `CM1_UNSUPPORTED_OPERATION`
  with `unsupported_capability`; an optional one is not requested.
- **Startup.** Create refuses a path that breaks the platform's `cm1_path`
  rule (on Unix, `PATH_MAX` bytes or more; on Windows, more than 32767 code
  units or an odd byte length), and a `filter` the current logger's grammar does not accept, with
  `CM1_INVALID_ARGUMENT` (`invalid_argument`).
- **Admission.** `submit` checks the tag (`CM1_OPEN` to `CM1_RETAKE`), reserved
  zero and a nonzero ID before the operation's arguments. A token list is null
  and zero or a pointer and a positive count; tokens are nonempty UTF-8, each
  named once across both lists. A request's footprint, `sizeof(cm1_request)`
  plus `sizeof(cm1_bytes)` and the bytes of each token, must fit
  `request_bytes` before any token is read. A request counts against
  `request_records` and `request_bytes` until it executes and against
  `operations` until its Response is queued. Input carries nonempty bytes,
  at most `chunk_bytes` (`invalid_argument`), and is charged
  `sizeof(cm1_request)` plus its bytes. Each outstanding request
  reserves one record of `event_records`, and one record's charge plus
  `metadata_record_bytes` of `event_bytes`, for its outcome; without room, `submit` is `CM1_FULL`
  (`queue_full`). Records that wait to be drained or released leave that
  room free for `operations` requests
  ([#1227](https://github.com/jackgeek/climon2/issues/1227)), so output a
  caller is slow to drain never makes `submit` refuse: a caller sees
  `CM1_FULL` when `request_records`, `request_bytes` or `operations` is
  full, or when it leaves so many Responses undrained that they fill the
  room themselves. The library keeps less room only under limits that could
  not also hold one record of the largest size: one record's charge plus the
  greater of `chunk_bytes` and `metadata_record_bytes`. Nor does it accept a request whose
  outcome would leave no room for one more record of
  `metadata_record_bytes`, even with nothing waiting
  ([#1267](https://github.com/jackgeek/climon2/issues/1267)).
- **Records.** A record is charged to `event_bytes` twice `sizeof(cm1_record)`, for the
  `cm1_record` and the library's own copy it points into, plus the bytes it
  owns once: copied text and token arrays. It is charged from its queueing
  until its delivery's release. The library's own error text is static and
  costs nothing. While the event queue has no room for a record, the library
  stops reading the connection, so daemon records wait, in order. The queue
  is full for Display and other ordinary work before `event_bytes` and
  `event_records` are reached: they may use neither the progress reserve nor
  the room kept for outcomes. A delivery holds the oldest records, at
  most `drain_records`, stopping before `drain_payload_bytes`; a record never
  exceeds it alone, because create refuses `drain_payload_bytes` below
  `metadata_record_bytes` or `chunk_bytes`. A Display owns its bytes. `drain` is `CM1_FULL` while `deliveries` deliveries are
  outstanding. Every received [frame](../TERMS.md#frame), type byte included,
  must fit `metadata_record_bytes`, except a Display and a Clipboard, and
  every title `title_bytes`; any breach fails the connection with library
  `resource_limit`. A Display is bounded only by the daemon's server frames,
  which the hello fits to `wire_frame_bytes`, since the daemon never learns
  `chunk_bytes`: the library delivers it as `CM1_DISPLAY` records of at most
  `chunk_bytes` bytes each, in order, under its authority
  ([#94](https://github.com/jackgeek/climon2/issues/94)). A Clipboard chunk
  is bounded and delivered the same way, as `CM1_COPY_CHUNK` records.
- **Records under small limits.** Create accepts limits whose event room,
  `event_bytes` less `progress_bytes`, cannot hold the largest record and its
  charge. No record then waits for room that can never come
  ([#1267](https://github.com/jackgeek/climon2/issues/1267)). A Display
  arrives as records smaller than `chunk_bytes`, and so does a Clipboard
  chunk. Where that event room cannot hold two
  records of `metadata_record_bytes`, the progress reserve gives way. Where
  `event_bytes` cannot, a frame must fit half of it less one record's charge,
  or it fails the connection with library `resource_limit`.
  `effective_limits` still equals the accepted snapshot.
- **Backpressure.** While a record waits for event room the library reads
  nothing, so no answer behind it can arrive, and `operation_ms` and
  `leave_ms` do not expire. Instead `delivery_stall_ms` bounds the wait,
  restarting each time a waiting record is queued; on expiry the connection
  fails with library `delivery_stalled`, retry passive
  ([owner decision on #94](https://github.com/jackgeek/climon2/issues/94)),
  whose message states how many records were still undelivered, waiting
  for room ([#99](https://github.com/jackgeek/climon2/issues/99)),
  and the requests it held back stay unanswered. Once nothing waits, request deadlines apply again.
- **Open.** The session metadata, read up to `client_bytes`, must name the
  startup's session (`invalid_configuration`) and release
  (`release_mismatch`). A file that is not found is library `metadata_gone`
  with retry none: the session's daemon removes its metadata only once the
  session is over, so another instance cannot succeed
  ([#985](https://github.com/jackgeek/climon2/issues/985)). A file that
  exists but cannot be read (permission denied, a Windows file pending
  deletion, any other read error) is library `io_error`, retry passive. Hello, within
  `start_ms` and its 2-second limit, must name the same session, protocol 1
  (`unsupported_revision`) and release, and advertise revision 1 validly
  (`unsupported_revision`) with `monitor-v1` for monitor mode and every required family
  (`unsupported_capability`) and server frames within `wire_frame_bytes`
  (`unsupported_limit`). These refusals have library origin; an unreachable
  socket is transport `io_error`, and a reply that is not a hello transport
  `invalid_record`. A refused Open is never sent: it is `CM1_REJECTED` with the
  refusal and the stream ends. The Open sent names the required families and
  the optional ones both sides support; the daemon's selection must contain
  every required family and nothing unrequested (`invalid_record`).
- **Commands.** Acquire, Input, Resize, Ready, Set viewing, Acknowledge,
  Focus and Break wait, like Leave, for the Initial metadata. Another generation is
  `stale_generation`, no role or a Leave under way `invalid_state`, Focus
  without `focus-v1` selected, Break without `break-v1` selected, and Set viewing or Acknowledge without
  `status-v1` selected ([#95](https://github.com/jackgeek/climon2/issues/95)), `unsupported_capability`, and a frame
  over the daemon's request ceiling `unsupported_limit`: each rejected
  without being sent. The flag of Set viewing and Focus is 0 or 1 with
  reserved bytes zero (`invalid_argument` at `submit`). The daemon
  judges the period and restoration, and for Set viewing and Acknowledge
  readiness and the latest viewing (`not_ready`, `not_viewing`, copied with
  daemon origin). A success must carry its own result, Input's every byte
  and Set viewing's the viewing it asked for; a command's rejection carries
  no known final result (`invalid_record` otherwise). Set viewing's success
  is `CM1_VIEWING_RESULT` with changed, the viewing now and zero
  `accepted_bytes`; Acknowledge's is `CM1_ACKNOWLEDGEMENT` with changed,
  zero when nothing was pending.
- **Status** ([#95](https://github.com/jackgeek/climon2/issues/95)). With `status-v1` selected, the Initial metadata's
  status is available and every Status changed after it is delivered as
  `CM1_STATUS`, each with the daemon's state, episode (present exactly for
  needs_attention and acknowledged) and stored change time, copied exactly,
  whatever the control: passive, background or revoked. Without it the
  status is unavailable, never a fabricated idle or cleared value. An
  available Initial metadata status must be final exactly when the command
  result is known. A Status changed before the Initial metadata, without
  `status-v1` selected, or once the final result is known, and an Initial
  metadata whose status availability differs from the selection or
  disagrees with the result, fail the connection with transport
  `invalid_record`, as does a status the shared codec refuses (a final
  state in Status changed, or an episode outside attention). A status
  record owns no buffer: it is charged its record alone.
- **Notifications and progress** ([#98](https://github.com/jackgeek/climon2/issues/98)).
  With `notification-v1` selected, each Notification after the Initial
  metadata is delivered as `CM1_NOTIFICATION`: its source (`CM1_OSC9`,
  `CM1_OSC99` or `CM1_OSC777`), its episode (present exactly when the wire
  episode is not null) and its source identifier, title and body as
  optional text, present exactly when not null, copied exactly. With
  `progress-v1` selected, the Initial metadata's progress is available and
  each Progress changed is delivered as `CM1_PROGRESS`, with the state's
  code and the percentage, absent (and zero) when null. Both arrive
  whatever the control: passive, background or revoked. A notification title
  over `notification_title_bytes` or body over `notification_body_bytes`
  fails the connection with library `resource_limit`, never truncated; one
  with neither title nor body, a Notification or Progress changed before the
  Initial metadata or without its family selected, and an Initial metadata
  whose progress availability differs from the selection fail it with
  transport `invalid_record`. A notification is charged its record and its
  text; a progress record its record alone.
- **Clipboard copies** ([#476](https://github.com/jackgeek/climon2/issues/476),
  [#1273](https://github.com/jackgeek/climon2/issues/1273)).
  With `clipboard-v1` selected, each Clipboard after the Initial metadata is
  delivered as `CM1_CLIPBOARD`, whatever the control: a notice
  (`CM1_COPIED`, `CM1_COPY_HELD` or `CM1_COPY_TOO_LARGE`) with its number
  and size and no bytes, a `CM1_COPY_CHUNK` with exact bytes, or a
  `CM1_COPY_END`. The library holds no copy: it passes on what the daemon
  sends. Each is ordinary work, a notice charged its record alone and a
  chunk its record and its bytes. `CM1_PULL_CLIPBOARD` waits, like other
  commands, for the Initial metadata; without `clipboard-v1` selected it is
  `unsupported_capability`, rejected without being sent. Its success must
  carry `CM1_CLIPBOARD_RESULT`. Chunks must follow a result that named a
  copy and add up to exactly its size before their end; one before the
  Initial metadata or without the family selected, one the shared codec
  refuses, and one that breaks that order fail the connection with
  transport `invalid_record`.
- **Yield and Retake** ([ADR 0019](../../../adr/0019-control-follows-showing.md),
  [#1309](https://github.com/jackgeek/climon2/issues/1309)). Each names the
  current opened generation, and Retake a nonzero period. Each waits, like
  other commands, for the Initial metadata; without `yield-v1` selected it
  is `unsupported_capability`, rejected without being sent. A Yield's
  success must carry `CM1_YIELDED`, and it ends the authority the role held
  and any restoration under way, with no revocation: a later Display of
  that authority fails the connection with transport `invalid_record`. A
  Retake's success must carry `CM1_RETAKEN` or `CM1_RETAKE_DECLINED`; a
  grant for it is delivered with reason `CM1_RETAKE_CONTROL`. Any other
  result fails the connection with transport `invalid_record`.
- **Presentation.** Control granted, revoked, Restoration begin and
  complete, Display and Geometry follow the Initial metadata and name the
  authority the role holds: a grant only when none is held; a revocation,
  Display or complete only the held period and restoration; a beginning,
  which makes its restoration current, or a Geometry only the held period.
  Restoration IDs increase within a period: a beginning names the granted
  restoration once, right after the grant, or a newer one.
  Anything else, and an empty Display
  ([owner decision on #81](https://github.com/jackgeek/climon2/issues/81)),
  fails the connection with transport `invalid_record`. The Display just
  before a Control revoked, or before a successful Leave of an attachment,
  is the release: it resets what the application set on the caller's
  terminal under the held authority, and the caller applies it before
  ending its presentation
  ([#108](https://github.com/jackgeek/climon2/issues/108)).
- **Failures.** Transport origin covers the socket, framing and the wire's
  rules: `io_error`, `truncated_frame`, the wire's framing codes,
  `invalid_record` and `invalid_request_id`. Daemon origin covers the daemon's
  own errors, copied. Library origin covers `timeout`,
  `delivery_stalled`, `cancelled`,
  `invalid_state` (a second Open, a Leave or command without a role or
  while a Leave is unanswered, or a Kill while another is pending),
  `stale_generation`, `resource_limit` and the Open
  refusals above. A failure ends the connection, queues one diagnostic when it
  fits and fails terminal evidence with its error.
- **Deadlines and loss.** `start_ms` bounds an Open until its Initial metadata,
  `leave_ms` each Leave, and `operation_ms` each command; on expiry that request is `CM1_INDETERMINATE`
  `timeout` and the connection fails. No other Response is fabricated: a
  request lost with the connection stays unanswered for the caller's pending
  ledger. Requests still queued when the stream ends are `CM1_REJECTED`
  `cancelled`.
- **Leave.** A Leave waits for the Initial metadata. The daemon's answer ends
  the stream, except a rejection, which keeps the registration. Shutdown
  rejects queued requests, waits for an Open under way, then attempts its own
  Leave once; an Open whose hello completes after shutdown is never sent and
  is `CM1_REJECTED` `cancelled`.
- **Command final.** After an Initial metadata that did not know the
  result, the daemon's Command final becomes one `CM1_FINAL` record: the
  command result as sent (a normal exit keeps its raw code, a signal its
  number and optional name, so exit 143 is not signal 15) and, exactly when
  `status-v1` is selected, its final status (completed for exit 0, failed
  otherwise; [#95](https://github.com/jackgeek/climon2/issues/95)),
  otherwise status unavailable. It calls for no retry, and the connection reads on: the last output, the release
  Display, Control revoked `session_ending` and the close may follow. A
  finished session's view freezes at the Command final: later Displays are
  only its last output and the release. A second Command final, consistent
  or not, one after an Initial metadata that knew the result, one before
  the Initial metadata and one whose status is present when `status-v1` is
  not selected, or absent when it is, are `invalid_record`;
  a record already queued, a Command final included, stays deliverable
  after any failure. Once the result is known, from the Initial metadata
  or a Command final, the daemon closing the connection between frames
  with no Leave under way ends the stream cleanly: stopped, no error, retry
  none, Leave not required
  ([owner decision on #94](https://github.com/jackgeek/climon2/issues/94)).
  A connection reset counts as a close here. Linux resets the connection
  when the daemon closes it with request bytes still unread, after the
  library has read everything the daemon sent
  ([#292](https://github.com/jackgeek/climon2/issues/292)). Windows would
  discard what the library had not read yet, so there a daemon whose session
  ends waits up to one second for the library to close its end first
  ([#2224](https://github.com/jackgeek/climon2/issues/2224)).
  A close inside a frame is still `truncated_frame`. Any other close is a
  failure: without final evidence it calls for passive retry, and a close
  that meets an unanswered Leave leaves that Leave indeterminate. Closure
  never makes a result or a Leave known. The library does not compare a
  Kill's result with a Command final, which arrive on different
  connections ([owner decision on #96](https://github.com/jackgeek/climon2/issues/96)).
- **Kill.** `CM1_KILL`'s required list is admitted as an Open's lists are
  (unique nonempty UTF-8 tokens, each relayed, charged with the request).
  Like Leave, it waits for the Initial metadata of an Open under way. At
  execution the library reads the session metadata and exchanges hello
  on a new connection of the Kill's own, with the same checks as an Open
  except that `monitor-v1` is not needed: every required family must be
  advertised. Hello is bounded by `kill_ms` and its 2-second limit. It
  then sends one wire Kill, request ID 1, revision 1, naming the required
  families, and waits for its answer until `kill_ms` after the Kill
  started. A Kill refused before it is sent is `CM1_REJECTED` with the
  refusal; one whose hello completes after shutdown is `cancelled`. At
  most one Kill is pending per instance: another meanwhile is
  `CM1_REJECTED` `invalid_state` at once. The answer maps to a Response:
  success is `CM1_OK` with `CM1_TERMINATION`, the command result present
  and cleanup `CM1_CLEANUP_COMPLETE`; a rejection carries `CM1_KNOWN_FINAL`
  when the daemon sent one; a failed or indeterminate answer carries its
  partial `CM1_TERMINATION`, an optional command result and cleanup
  incomplete or unknown. A partial termination belongs only to a Kill: on
  an Open, Leave or command's Response it is `invalid_record`, and that
  request stays unanswered. A lost answer, one later than `kill_ms`
  (`timeout`), a Fatal error, an uncorrelated or mismatched Response and
  any other record are `CM1_INDETERMINATE` with that error. The library
  then closes the connection and never sends the Kill again. On an
  instance with an opened role, the Kill only answers its request; the
  role and its stream go on. An instance that never executed an Open ends
  its run after the Kill's result: stopped with no error after a
  confirmed termination, otherwise failed with the Kill's error. Shutdown
  waits for a Kill under way, bounded by `kill_ms`.
- **Terminal evidence.** Retry is none once shutdown is requested, once a
  Leave the caller asked for is sent, answered or lost, and once the
  command's final result is known, from a known-final rejection, the
  Initial metadata's command result, a Command final or a Kill's
  termination result, also when that comes after the failure that ended
  the stream. Shutdown requested only after that failure leaves its retry
  as it was. Retry is otherwise permanent for the
  library's `unsupported_revision`, `unsupported_capability`,
  `invalid_configuration`, `release_mismatch` and `unsupported_limit`
  refusals and the daemon's `unsupported_revision` and
  `unsupported_capability`; passive otherwise, including a lost or late
  Kill answer, whose outcome only a fresh passive instance may learn. Leave
  is not required when no
  Leave was attempted, since closing the connection ends a passive
  registration, and indeterminate when one was lost, late or answered
  against the wire's rules. Every
  connection, a Kill's included, is closed before terminal evidence is
  published.
- **Limits and measurements** ([#99](https://github.com/jackgeek/climon2/issues/99)).
  Create also refuses, with `CM1_UNSUPPORTED_LIMIT`, a progress reserve
  (`progress_bytes`, `progress_records`) that is not smaller than the
  event allowance it is reserved inside, and a `client_bytes` below the
  sum of the described instance allocation, `request_bytes`, `event_bytes`
  and one `wire_frame_bytes` frame, and a `max_workers` below the
  described `workers`. The reserve is for protected progress:
  Initial metadata, Status changed, Command final, Control
  granted and revoked, Restoration begin and complete and diagnostics use
  it first, and then any other room but that kept for outcomes. Ordinary
  work (Display, Title changed, Notification, Progress changed and Geometry
  records) never uses it, nor does a Response or the
  outcome room `submit` reserves for each accepted request. A record never overtakes an earlier one
  waiting for room. A restoration is timed from its Restoration begin
  until its Restoration complete, or a revocation: it fails the connection
  with library `timeout`, retry passive, when no Display of it is queued
  within `restoration_stall_ms` (each queued Display restarts that
  deadline) or when it has not completed within `restoration_total_ms`.
  An allocation that fails at run time may abort the process, as a native
  fault does. `snapshot` reports `input_bytes_accepted`, the bytes
  of every Input `submit` accepted, counted at acceptance (a rejected
  Input counts nothing); `display_bytes_delivered`, the bytes of every
  Display record drained; `records_drained`; and `deliveries_released`.
  Each grows by checked addition and never wraps: it may reach
  18,446,744,073,709,551,615, and one that would pass it makes every later
  `snapshot` `CM1_RESOURCE_LIMIT` (`resource_limit`) with its output
  cleared, while submission, draining, release and shutdown go on. Public
  request IDs end at the same value: after it, every ID is
  `invalid_request_id`. The library numbers each connection's wire
  requests from one; a request that would need an ID past the last is
  refused before it is sent with library `resource_limit` and consumes no
  ID: a command or an explicit Leave is `CM1_REJECTED` and the role goes
  on, and shutdown's own Leave ends the stream with Leave failed and that
  error. A Leave concludes the stream (no retry) only once it is sent.
  No descriptor left in the process (`EMFILE` or `ENFILE`) while reading
  the session metadata or connecting is library `resource_limit`, retry
  passive, rather than an unreadable or missing file or an unreachable daemon.
- **Signals.** Sending never raises `SIGPIPE` in the embedding process.

## Required runtime evidence

Later implementation must exercise actual packaged libraries through this header:

- Multiple same-release instances and simultaneous mixed releases, with distinct
  private dependency behavior detecting cross-binding; independent settings,
  paths, errors, resources and progress.
- Bootstrap missing/unsupported/mismatched releases before creation/connection;
  unknown tags/reserved values, bad IDs, null/length/overflow/text/path validation,
  unsupported required/optional capabilities and unsupported limit rejection.
- Copy-on-acceptance and no retained rejected buffers; literal `00 ff 41`;
  immutable batch lifetime, same-library allocator release, retained diagnostic
  lifetimes, outstanding-object/handle busy destruction and borrowed descriptor
  wakeup/closure races on both supported architectures.
- Every operation/result/event mapping, arbitrary exits versus signals,
  partial Kill/known-final results, loss versus final outcome, atomic metadata,
  UTC/episode identities across passive fresh-instance recovery and no replay.
- Causal grant/restoration/geometry/result ordering, applied versus painted Ready,
  Focus state versus forwarding, Input attention clearing, viewing/explicit
  acknowledgement, passive succession/Leave races and repeated shutdown.
- Full queues, retained deliveries, progress reserves, cancellation/indeterminate
  pending work, run cleanup/handle release/destroy/join, stalled/native-fault
  whole-process failure, independent instances and all #69 measurements.

[Declaration checks](check.py) compile C examples/layout assertions for every
declared target and validate reference reachability. They deliberately do not use a mock
library as production compatibility evidence. [Final acceptance #62](https://github.com/jackgeek/climon2/issues/62)
assigns the agreed [acceptance matrix](../../behaviour/monitor/acceptance.md).
Actual-monitor conformance remains an unexecuted release gate.
