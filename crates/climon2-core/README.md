# climon2-core

Pure contracts for platform, CLI, daemon and client callers. Core performs no
process/terminal access and contains no platform selection; its only
filesystem access is `config::ConfigSource::read`, one read of `config.toml`.
`test_hook_marker!` is preserved.

## Public boundaries

- `SessionId`, `VersionName`, `Timestamp`: `FromStr` and validated Serde strings;
  canonical lowercase hyphenated GUID, SemVer path component, and RFC 3339 UTC
  with exactly three fractional digits. `ContractError` reports invalid input.
- `protocol`: the frozen hello of ADR 0001, the only exchange that crosses
  releases, kept apart from daemon wire revision 1 (`wire`). The
  version-private post-hello message set it once held is retired (#104).
  `Frame::{new,type_code,body}`, `read_frame(&mut impl Read)` and
  `write_frame(&mut impl Write, &Frame)` are its bounded exact byte-stream
  framing: the length includes the type byte, 1–1,048,576 bytes
  (`frame_length([u8; 4])` checks a prefix), and hello `0x01` is the only
  type; any other is an error before its body is read.
- `protocol::{HelloRequest,HelloReply}::{to_frame,from_frame}`: the hello
  request `{"protocol":1}` and the reply's frozen required fields as
  object-only JSON. Unknown JSON fields are ignored; parse errors do not echo
  untrusted values into diagnostics. `HelloReply::is_live_session` is the
  cross-version probe check, which ignores the daemon's release and
  protocol.
- `hello`: optional hello-reply extensions. `Capabilities` (`attach`, `kill`,
  `state-v1`, `client-startup-v1`; attach and kill each also need
  `client-startup-v1`) and `SessionState` (lifecycle `starting`, `attached`,
  `detached` or `terminating`, attachment count, controlled) are parsed
  leniently: absent grants nothing, malformed is reported and never trusted,
  unknown tokens are ignored. `daemon_wire_v1` is `Valid`
  only when the capabilities include `daemon-wire-v1` and `daemon_wire_v1`
  holds positive u32 `max_request_frame_bytes` and `max_server_frame_bytes`;
  neither is `Absent`, anything else is `Malformed`, and none of these ever
  makes a session stale. `advertise_revision1` builds the daemon's reply
  frame: exactly those frozen tokens, then the families of a revision-1
  `Advertisement`, the state, and its `daemon_wire_v1` limits. It cannot omit
  the frozen tokens or state.
- `wire`: the platform-neutral, stateless daemon wire revision 1 codec shared
  by the daemon and the client library: framing, shared types and all ten
  request and fifteen server messages. Roles, ordering, authority,
  request-ID sequencing and whether a Response's result belongs to its
  request's operation belong to the connection owners: a stateless codec
  does not know which request an ID names.
  - `read_frame(&mut impl Read, FrameLimit)` and
    `write_frame(&mut impl Write, &Frame, FrameLimit)`: `u32be length | u8
    type | body`, the length counting type and body. `FrameLimit` is a
    positive local ceiling; pass the smaller of it and the peer's advertised
    maximum when writing. Oversize is `frame_too_large`, decided from the
    prefix before any body is read; zero is `invalid_frame_length`; closure
    between frames is `Ok(None)` and inside a frame `truncated_frame`;
    transport errors stay `WireError::Io`. A frame the limit refuses is
    never written. Otherwise the frame goes out in one `write_all`, so an I/O
    error can leave part of it written; close the connection on any error.
  - `FrameLimit::frame_length([u8; 4])`: the length a prefix declares, under
    the same rules as `read_frame`, so a nonblocking reader knows how many
    bytes a frame still needs without parsing frames itself. `defines(type)`:
    whether revision 1 defines a frame type in either direction (`0x30`–`0x3e`
    and `0x40`–`0x4f`).
  - `Request::from_frame` (daemon side: Open `0x30`, Input `0x31`, Resize
    `0x32`, Acquire `0x33`, Ready `0x34`, Set viewing `0x35`, Acknowledge
    `0x36`, Leave `0x37`, Kill `0x38`, Focus `0x39`, Break `0x3a`, Set
    annotations `0x3b`, Yield `0x3c`, Retake `0x3d`, Pull clipboard `0x3e`)
    and
    `ServerMessage::from_frame` (client side: Response `0x40`, Initial
    metadata `0x41`, Title changed `0x42`, Status changed `0x43`,
    Notification `0x44`, Progress changed `0x45`, Control granted `0x46`,
    Control revoked `0x47`, Restoration begin `0x48`, Display `0x49`,
    Restoration complete `0x4a`, Geometry `0x4b`, Command final `0x4c`,
    Fatal error `0x4d`, Clipboard `0x4e`, Annotations changed `0x4f`) return a `FatalCode`: `wrong_direction` for a type
    documented for the other direction, `unknown_message_type` otherwise,
    `invalid_json` for broken JSON or UTF-8, `invalid_request_id` for a
    malformed `request_id` (the message type decides: every request and the
    Response carry one), and `invalid_record` for any other schema
    violation: unknown, duplicate or missing members (nullable ones
    included), wrong types (an enum member is only its JSON string name, never
    serde's `{"name":null}` form, and a result's or command result's `kind`
    never its variant index), non-object records and inconsistent values.
    `ControlRecord::to_frame` encodes members in their documented order.
    `Request::request_id()` is the ID every request carries: its Response
    echoes it, and the receiver's ID sequence consumes it even when it
    rejects the request.
  - Binary records: `Input` (`0x31`: request ID, control period and
    restoration ID) and `Display` (`0x49`: control period and restoration
    ID) start with a header of nonzero big-endian u64 counters; the payload
    after it is exact bytes, never cut at a NUL or checked as UTF-8. A body
    shorter than its header (24 or 16 bytes) is `invalid_record`, whatever
    bytes it holds; in a complete header, a zero request ID is
    `invalid_request_id` (the message type decides, as for JSON) and any
    other zero counter `invalid_record`. An empty payload decodes: the
    session daemon rejects empty Input with an operational error, and an
    empty Display is an invalid operation for the client to judge.
    `Input::to_frame` and `Display::to_frame` encode them; a frame is 25
    (Input) or 17 (Display) bytes plus the payload, so callers chunk
    payloads to the frame limit.
  - `Clipboard` (`0x4e`, `clipboard-v1`, ADR 0023) is binary too: a kind
    byte, then what the kind names. `Copied(HeldCopy)` (`01`) and
    `Held(HeldCopy)` (`05`, the copy held when the connection opened) carry
    a copy number and a size, `TooLarge` (`02`) the session's limit, each a
    nonzero big-endian u64; `Chunk(CopyChunk)` (`03`) carries 1 to
    `Clipboard::CHUNK_BYTES` (65,535) bytes of a pulled copy, exact like
    Display's; `End` (`04`) carries nothing. Any other kind or length is
    `invalid_record`. Only a chunk carries a copy's bytes. `PullClipboard`
    (`0x3e`) is its request ID alone, and its success is
    `Success::Clipboard { copy }`: the `HeldCopy` whose chunks follow, or
    null when the session holds none.
  - Shared types: `Counter` (canonical decimal string 1 through
    18446744073709551615), `AuthorityIds` (a control period and restoration
    ID named together: one `authority` field in Rust, while every record
    that carries them keeps its flat `period` and `restoration_id` members,
    or the same header counters, on the wire; `Success::Acquired` and
    `Success::Ready` carry an `AuthorityResult` with `changed`), `Guid`
    (lowercase canonical hyphenated, validated exactly like `SessionId`),
    `Geometry` (positive columns and rows), `Utc`
    (`YYYY-MM-DDTHH:MM:SS.mmmZ` on a real date, seconds 00-59; stricter than
    the frozen `Timestamp`, whose RFC 3339 also admits a leap second and a
    `t` or space separator), `CommandResult` (raw u32 exit or signal number with
    optional name; `final_state`), `Status` (episodes exactly for the two
    attention states), `Progress` and `Percent` (0-100, present as the state
    requires), `Available<T>` (unavailable carries null) and `Error` with a
    nonempty `ErrorCode`. `OperationalCode` and `FatalCode` are the two
    catalogues; an unknown code stays an explicit non-success.
  - Messages: `Open` (`Requested` keeps required and optional `Families`
    disjoint; `Mode` pairs monitor with no geometry and interactive with a
    geometry), `Resize`, `Acquire`, `Ready`, `SetViewing`, `Acknowledge`,
    `Leave`, `Kill`, `Focus`, `Yield` and `Retake` (`yield-v1`, ADR 0019),
    `Response` (`Outcome::Ok` holds a `Success`;
    every non-success holds an `Error`: a `Rejection` at most a known final
    command result, and a failed or indeterminate `Failure` at most a
    `KnownResult`, either the operation's known result in its success shape
    or a Kill's `PartialTermination`, never a confirmed termination, which
    `Failure::new` refuses; any other pairing of outcome, result and error
    is `invalid_record`), every documented result variant,
    `InitialMetadata`, `TitleChanged`, `StatusChanged` (never a final
    state), `Notification`, `ProgressChanged`, `ControlGranted` (a
    `GrantReason`), `ControlRevoked` (a `RevocationReason`),
    `RestorationBegin`, `RestorationComplete`, `ActualGeometry` (the
    Geometry event), `CommandFinal` (status null or the agreeing final
    status) and `FatalError`. `Family`, `FrameLimits` and `Advertisement`
    describe revision-1 support in hello.
- `protocol::TerminalSize::{initial,resize}`: the host size the CLI hands the
  daemon it starts, with the 80x24 fallback for an unknown (zero) size.
  `hello_time_remaining(elapsed)` is an absolute two-second budget, not a
  per-read timeout. Callers must enforce it on their transport, starting before
  connect or at accept. Constants also describe hello, startup, hang-up grace
  and PTY drain deadlines.
- `metadata::SessionMetadata::{from_json,to_json}`: eleven typed frozen fields.
  `NonZeroU32` expresses format version/depth; future versions are accepted.
  `from_json` validates the `.pty` filename and matching GUID.
  The optional Linux `daemon_linux_identity` (`LinuxProcessIdentity`) is
  additive; its `boot_id` is a `BootId`, which holds only what the
  canonical-GUID rule that `SessionId` and `Guid` share accepts, so `from_json`
  refuses any other.
  The optional `daemon_origin` (`SessionOrigin`, #133) records where the
  daemon was created, for diagnostics: an optional `MachineId` (non-empty
  ASCII letters, digits and hyphens) and, on Linux, an optional PID namespace
  inode.
- `owner` is the home owner record of ADR 0014: `from_json` and `to_json`
  for `<home>/owner` (a `SessionOrigin` naming at least one member; unknown
  members ignored), and `Refusal`, whose messages a command that refuses a home
  prints: `Foreign` (naming the owner, that climon2 does not work across
  machines yet, and `c2 home release`), `Unchecked` and `Unreadable` (naming
  the record, `c2 home release` and deleting it). `SessionOrigin::is_same_place`
  decides whether two origins are one host: their stable machine IDs when both
  have one, otherwise their PID namespaces.
  `metadata_session_id` filters candidate filenames.
  `metadata::MetadataPath` accepts absolute Unix, drive-rooted Windows and UNC
  display paths independently of the reader OS.
  `metadata::DisplayCommand::from_runtime` is a **one-way** lossy UTF-8
  projection; never reconstruct runtime argv/cwd from metadata.
- `layout::HomeLayout::resolve`: only an absent override defaults to
  `<user-home>/.climon2`. Explicit empty/relative overrides fail.
  `root`, `config`, `monitor_preferences`, `sessions`, `metadata`,
  `session_logs`, `general_logs` return paths. `HomeLayout::at` is the layout
  of a home an invocation already resolved, such as its canonical home, used
  as it is (#155); `resolve` ends in it.
- `layout::ExecutableLayout::from_cli_path`: accepts a caller-canonicalized
  absolute CLI path with a validated SemVer parent; `from_binary_path` does the
  same for any `VersionBinary`, so the monitor resolves its executable home
  exactly as the CLI does. `root`, `version`, `binary`
  and `client_invocation` locate version-matched companions. The latter returns
  `Invocation { program, args }`, exactly `attach --metadata <absolute-path>`;
  other client configuration belongs in environment. `.exe` naming is inferred
  from the explicit input, never from a target cfg.
  `VersionBinary` enumerates CLI/daemon/client/monitor; `parse_current` validates the
  current file, permitting one LF or CRLF terminator, not arbitrary trimming.
- `layout::client_library_name` is the client library's file name in every
  version folder: Cargo's name for `climon2-client`'s cdylib on the target,
  built from `std::env::consts::{DLL_PREFIX, DLL_SUFFIX}`
  (`libclimon2_client.dylib` on macOS, `libclimon2_client.so` on Linux), never
  from a target cfg.
- `layout::home_hash8` hashes exact canonical-home encoded bytes, not lossy
  text. `RuntimeLayout::{new,directory,socket_path}` supplies naming and a
  caller-selected socket byte limit. The platform supplies the runtime root,
  canonicalization, UID, ownership/mode checks and socket operations.
- `cli::CliArgs::parse`: arguments **exclude** argv[0]. Exec retains
  `CommandArgs { command: OsString, args: Vec<OsString> }`, including empty
  trailing arguments and option-looking tokens, a `lifetime::Start`:
  `--detached` selects `Detached`, else `--keep` selects `Kept`, otherwise
  `Ordinary` (#423); and a
  `nested` start: `--nested` or `-n` selects `session::NestedStart::Deliberate`,
  otherwise `Warned` (#139). exec's options (`--keep`, `--detached`,
  `--nested`, `--force`, each with a one-letter short form that clusters)
  come first, in any order, each at most once; a repeated one is the
  command, and any other argument starting with `-` there, `-h` included,
  is a usage error. An
  optional `--` then separates exec from a command, so `exec -- --detached`
  runs a command named `--detached`. Attach and kill take exactly one
  `selector::Selector`. List permits only `--json`; `monitor` takes nothing
  or one of its verbs (`monitor::MonitorArgs`: `pair`, `list`, `edit`,
  `disconnect`, `reconnect` and `forget`, each with a one-letter shortcut,
  their flags in any order and each once; `edit` needs `--name`,
  `--address` or both, as `monitor::Edit`); `-h <command>` is that command's
  help, and version takes no arguments. Every command also parses under its
  one-letter shortcut (`e`, `a`, `k`, `l`, `m`, `r`, `h`), listed by
  `cli::commands()`; names never match by prefix. `Usage::exit_code` returns
  2; `cli::help` renders help and `Usage::hint` the usage hint.
- `lifetime::Lifetime`: a session's [lifetime policy](../../GLOSSARY.md#sessions), `Ordinary` or `Kept`
  (zero clients allowed until command completion or Kill). `name`/`FromStr`
  spell the daemon's `--lifetime ordinary|kept` startup argument.
  `lifetime::Start` is how `exec` starts a session: `Ordinary`, `Kept`
  (`--keep`) or `Detached` (`--detached`); `lifetime()` gives its policy and
  `attaches()` whether exec attaches to it at once.
- `selector::Selector`: 1 to 32 hex digits after removing hyphens and folding
  case; anything else is a `UsageError`. `select` picks exactly one candidate by
  unique prefix or full ID; no match or ambiguity (listing every full ID) is a
  `SelectionError`.
- `config`: `ConfigSource::read` reads `config.toml` once (absent reads as
  empty, so every setting takes its default; unreadable is an error). The
  `toml` crate parses it through serde; `serde_path_to_error` names each
  invalid setting by its full dotted path, and a parse error gives its line
  and column (`config.toml is malformed: <reason> at line L, column C`). `exec()`
  validates the whole file into `ExecConfig` (scrollback `MaxRows`, an integer
  0..=100000, default 10000, client settings, and the daemon's notification
  `Assembly` limits (#98) and its largest clipboard copy, `clipboard`, a
  `ClipboardLimit` (ADR 0023), both read from the validated `monitor`
  section); `attach()` validates only the `client` section into
  `AttachConfig`; `monitor()` validates `client`, `monitor` and `tui` into
  `MonitorConfig`, ignoring `scrollback`; `exec()` validates `tui` too.
  Unknown fields are ignored; repeated keys are malformed TOML; errors name
  their class.
  - `MonitorConfig` (spec #73 Configuration model): `escape_prefix()` gives
    the prefix, `take_control_key()` the take-control key (TOML has no null,
    so neither can be turned off), `settings()` gives `MonitorSettings` with
    `limits`, and `tui()` the `tui` section.
  - `config::tui::TuiSettings` (spec #845 SET-01, SET-02, #849): every `tui`
    setting with its documented default, read by a hand-written walker so
    each fault gets the message the configuration guide lists:
    `show_key_hints`, `show_tips`, `animations`, `color` (`ColorSetting::colours` applies
    `NO_COLOR`), the sessions drawer widths, `animation_ms`, `toast`, the
    status bar items, the `theme` (`theme.rs`: colours, styles merged field
    by field) and the `keys` mode (`keys.rs`). No command's keys are a
    setting (#1274): a `tui.keys.bindings` table is as unknown as any other
    name.
    `Display` writes every effective value as JSON in the file's own shape.
  - `config::Limits` holds the eleven `monitor.limits` groups of
    docs/for-humans/behaviour/monitor/operational-limits.md, with its defaults. Each setting is
    read as its native `u32` or `u64` (overflow, null and other types are
    errors). `Limits` exists only once every setting is within its range and
    the cross-field rules hold (sub-budgets, reservations and the other
    monitor byte budgets within their totals, client queues within the queue
    and client budgets, the client library's share within the client budget,
    progress reserves,
    chunk and record capacity, quanta, retry delays; the daemon's
    notification assembly limits are in no monitor total). `clipboard()`
    gives `payload.clipboard_kib` as a `config::ClipboardLimit` (1 to
    65,536 units of 1,024 bytes, 1,024 by default; `kib()`, `bytes()`),
    which `exec` passes to the daemon it starts and a monitor reads as the
    largest copy it pulls. Its `pull_bytes()` is the one pull allowance, the
    copy and its OSC 52 write to the host: 2,392 bytes for each unit and 8
    more. One rule holds it: `memory.total_bytes` holds the pull allowance,
    stated for `clipboard_kib` so that an unset limit falls to what a set
    total holds (ADR 0022, ADR 0023). No client budget counts a copy.
    `assembly()`
    gives those limits as `config::Assembly`, which exists only within the
    settings' ranges (positive counts and bytes, 1 to 3,600,000 ms), so the
    daemon can check its arguments with it. A range
    refusal has `MaxRows`'s shape, `<setting> must be an integer from <min> to
    <max>`, from the same range type; a broken rule names both settings and
    their values. Its fields are private and read through accessors grouped
    by consumer: `library()` (the client library's `native::Limits`, whose
    `client_bytes` is the library's share of `memory.client_bytes`: its
    request and event queues, one wire frame and its instance allocation),
    `model()` (the rest of `memory.client_bytes` and `history.max_rows`),
    `history_rows()`, `discovery()`, `lanes()`, `admission()`, `retry()`,
    `memory()`, `cadence()` and `search_bytes()`; settings without one are
    only reported. `hold(MandatoryAllocation { size, parser, current_model,
    recent_page })` refuses, as `ConfigError::Invalid`, limits
    that cannot hold one session's mandatory allocation, which the monitor
    charges with `climon2-vt` since core cannot (#167): `memory.total_bytes`
    must hold the monitor's one shared parser, the current model and
    recent page and the library's share together (#166), then `client_bytes`
    the model, page and library's share, and
    `history_bytes_total`, then `history_bytes_per_session`, the page. Each
    total comes before the budgets it contains, so a refusal names the limit
    to raise, with the session size and both values. Holding it admits the
    largest session, not a restoration staged beside it (at least 33,932,174
    bytes in the model's share of a client's budget, 36,029,326 in the total
    beside the library's share, at 500x200). `exec` does not apply it.
    Operating-system limits are left to admission (#120).
- `calendar::date(seconds)`: the day in UTC, as `2026-11-28`, that a moment
  in seconds since the Unix epoch falls on, as the relay's screen and the
  hub monitor's links dialog show when a pairing was made or last linked.
- `pairing` (spec #488 Storage, #500): the pairing store each side of a
  monitor link keeps in the `links/` folder of a climon2 home. It does no
  I/O: files are read and replaced through the `KeyFiles` trait, which the
  platform's key storage seam implements. Each file is one line of JSON and a
  newline, with exactly these fields in this order:
  - `relay-identity.json` (`RELAY_IDENTITY_FILE`), the relay's identity:
    `{"version":1,"public_key":<key>,"private_key":<key>}`.
  - `hub-monitors.json` (`HUB_MONITORS_FILE`), what a relay remembers:
    `{"version":1,"hold":<bool>,"hub_monitors":[...]}`, each hub monitor
    `{"public_key":<key>,"name":<string>,"paired_at":<seconds>,"last_linked_at":<seconds or null>}`.
  - `relays.json` (`RELAYS_FILE`), a hub monitor's record per relay:
    `{"version":1,"relays":[...]}`, each relay
    `{"name":<string>,"address":<string>,"relay_public_key":<key>,"public_key":<key>,"private_key":<key>,"paired_at":<seconds>,"last_linked_at":<seconds or null>,"disconnected":<bool>,"forgotten_by_relay":<bool>,"reconnects":<count>}`,
    and `"transport":<plugin name>` when the relay is reached through a
    transport plugin (#2399). A record without `transport` names none, the
    field is not written for such a record, and a value that is no plugin
    name makes the file damaged.
    `public_key` and `private_key` are the home's keypair for that
    pairing, which every monitor of the home dials with (#710).
    `forgotten_by_relay` is true once the relay answered any monitor of the
    home "not paired": every monitor shows the relay as `Pair again` and
    none dials it until a new pairing replaces the record (#507, #710).
    `reconnects` counts the reconnects the home's users asked for: each one
    raises it, so that every monitor waiting to dial the relay again dials
    at once, and a record without it reads as zero (#790).
    `last_linked_at` is when any monitor of the home last linked with the
    relay, to within a minute: a monitor writes it on link-up only when the
    stored value is more than a minute old, or absent, and it never moves
    backwards (#786).

  A key is 64 lowercase hexadecimal digits (32 bytes). A time is whole
  seconds since the Unix epoch, and `last_linked_at` is `null` until the first
  link. `load_relays` and `load_hub_monitors` read a missing file as no
  pairings (and no hold). Anything else that is not a whole valid file is an
  `InvalidData` error, `damaged pairing file <name>: <reason>`, never an empty
  store: broken JSON, another JSON type, a missing, unknown or mistyped
  field, a key in another form (`malformed at line <l> column <c>`), a
  `version` other than 1 (`version <n> is not one this release reads`), more
  than 64 records, and two records for one peer. No error and no debug text
  carries a value from a file: `PrivateKey` prints as `PrivateKey(withheld)`
  and gives its bytes only through `expose`.
  `Pairings<T>` is one side's records: at most `MAX_PAIRINGS` (64), known by
  the other side's public key (`Pairing::peer`). `insert` replaces the record
  for the same peer where it stands and refuses a new peer as `StoreFull`
  once 64 are kept; `remove` forgets one and returns it. `RelayPairings` adds
  the relay's `hold`. `save_relays` and `save_hub_monitors` replace their
  file. `relay_identity_at_start` returns the stored identity, or makes one
  with the caller's function and stores it when the file is missing. It is
  the only function that creates an identity, and only a relay's start calls
  it; a damaged identity is an error and is never replaced.
- `monitor_status` (#792; spec #705 as amended on 2026-12-08, resolutions
  #780 and #769): a running hub monitor's status file, which the monitor
  library keeps in `links/status/` (`FOLDER`) under its monitor instance ID
  for `c2 monitor list`. It does no I/O: `encode` gives one line of JSON and
  a newline, `{"version":1,"process":<pid>,"instance":<32 hex digits>,"relays":[...]}`,
  each relay `{"relay_public_key":<key>,"link":<report>,...}`: `"idle"`,
  `"dialling"`, `"linked"` with `"release":<string>` and, for a relay
  reached through a transport plugin, `"through":"stored"` or
  `"through":{"candidate":<host:port>}` (#2404), or `"down"` with
  `"cause":<code>`, `"retry":"backoff"|"slow"|"never"` and, for an
  incompatible relay, `"behind":"relay"|"monitor"`. The causes are
  `link_lost`, `relay_stopping`, `relay_restarting`, `cut`, `not_paired`,
  `on_hold`, `busy`, `replaced`, `protocol_violation`, `relay_full`,
  `incompatible`, `disconnected`, `forgotten`, `stopped` and `no_transport`
  (#2403). A relay with no
  report yet is absent. `"transports"`, left out when empty, gives each
  transport plugin the monitor needs:
  `{"name":<name>,"state":<state>,"why":<sentence>}`, the state one of
  `plugin::Condition`'s seven in snake case and `why` the sentence shown for
  the reason, which may quote the plugin's own words as plain text. A state
  this release does not know reads as none. The file holds no label, no
  reason text of a link and no other store fact.
  `decode` reads the header, `process` and `instance`, whatever the
  `version` (`Read::Other`), and the whole file at version 1
  (`Read::Current`); a cause it does not know reads as `Cause::Unknown`, and
  fields it does not know are tolerated. Anything else is an `InvalidData`
  error, `damaged status file: malformed at line <l> column <c>`.
- `keys`: `Key` (`key.rs`) is a device-neutral key with Ctrl, Alt and Shift,
  parsed from strings such as `Ctrl+G`, `Shift+Tab` or `Ctrl+Up` and shown
  in one canonical spelling; `KeyError` says why a string is no key or a key
  cannot be bound. `ControlKey` is one C0 control byte named in the `Ctrl+` vocabulary, where
  `Ctrl+5`, `Ctrl+6` and `Ctrl+7` also name `Ctrl+]`, `Ctrl+^` and `Ctrl+_`.
  `ClientSettings` holds the escape prefix (default `Ctrl+]`) and take-control
  key (default `Ctrl+T`); either may be disabled, take-control may not be
  `Ctrl+[` (Escape), and enabled bindings may not share a byte.
- `startup_envelope::StartupEnvelope`: the schema-1 `CLIMON2_CLIENT_STARTUP`
  JSON, `attach` with exact settings or `kill`, at most 4096 bytes; a present
  envelope is used exactly or rejected.
- `title::{encode,default_title}`: percent-encodes C0, DEL and C1 per UTF-8
  byte; the default title joins the command argv with single spaces.
- `utf8::whole_characters`: how much of some output can be written without
  cutting a UTF-8 character; only an incomplete, so far valid character at the
  end is held back. The Windows console needs it, because it decodes each
  write on its own (#321).
- `enclosing` (#681) holds the names of the session variables and reads them.
  `Enclosing::read(environment, is_own)` is the session a process is inside:
  the one `CLIMON2_SESSION_ID` names, if `is_own` finds the `SessionTerminal`
  in `CLIMON2_SESSION_TERMINAL` (`<daemon PID>:<daemon start>:<device>`) to
  be the process's own; a malformed depth means 1. `climon2-platform`'s
  `enclosing` supplies `is_own`, and everything but the relay asks there.
  `inherited_depth` and `inherited_id` need no terminal: they say how many
  sessions the environment came through and which was last. Only the relay
  decides by them.
- `session::SessionEnvironment::for_session`: preserves inherited OS-string
  values except the replaced keys: the session's ID, depth and inherited
  depth, `TERM=xterm-256color` and `COLORTERM=truecolor` are always set, and
  any inherited `CLIMON2_CLIENT_STARTUP`, `CLIMON2_SESSION_TERMINAL` and
  `CLIMON2_SESSION_ANNOTATIONS` are dropped. The caller gives the enclosing
  session, if any, which makes the new one nested. `depth` is nonzero; an
  increment beyond u32 returns
  `DepthOverflow`. `nested_warning` contains exact stderr text without newline.
  `ordinal` handles English teen/century exceptions. `notice(start,
  nested)` is what exec shows before it starts the session (#139): `Quiet` at
  top level or for a `Deliberate` start, else `Warn` for a session started
  detached and `Ask` (the warning, then `PROMPT`) for one exec attaches to.
  `Answer::read` takes `Input`s (one key, `Gone`, or `Ended(status)`) from
  a closure until Enter (CR or LF, `Start`) or Ctrl+C (`Cancel`), ignoring
  other keys and taking nothing after the answer; `Gone` and `Ended` answer
  too, and an `Interrupted` error is retried. `Answer::status` is exec's exit
  status when nothing starts: `Cancel` 130 (`exit::INTERRUPTED`), `Gone` 129,
  `Ended` its own. `Answer::or_ended` makes an ending recorded by the time
  the prompt is done win over any answer, Enter included.
- `exit::{ExitStatus,LaunchFailure}::code`: neutral platform-exit input,
  preserving raw command u32 codes, checked `128+signal`, and classifications
  for own failure 125, usage 2, launch 127/126 and terminal gone 129.
- `failure::Failure`: how the CLI, the client executable and the monitor fail
  (#155): an exit `code`, a `message` and the `logs` that recorded it. Each
  re-exports it as its `Error`; its thin main prints `climon2: error: ` and
  the failure. The diagnostic is one line, control characters escaped, then
  ` (logs: <path>)` once `logged`; the first logs named keep it. An
  `io::Error` converts with the climon2 error code, 125.
- `diagnostics`: content-free logging. `CappedWriter` caps a log at
  `LOG_LIMIT` (8 MiB), ending it with one `log limit reached` notice once
  something is dropped; `subscriber`/`dispatch` build a plain-text,
  UTC-timestamped `tracing` dispatcher from a `CLIMON2_LOG` `Filter`, or the
  build's `default_filter()` (`trace` in debug builds, `info` in release).
- `native`: the `#[repr(C)]` declarations of native client interface revision 1
  ([`client-v1.h`](../../docs/for-humans/protocol/monitor-client/client-v1.h)), shared by
  the client library, the client executable and the monitor without new crate
  edges. Names map mechanically (`cm1_optional_text` is `OptionalText`,
  `CM1_SUCCESS` is `SUCCESS`, `final` is `r#final`); `BOOTSTRAP` names the
  frozen `climon2_client_get_interface` symbol and `Bootstrap` is its type.
  They are plain data: core never dereferences or validates a native record.
  `REQUEST_COST` is what the interface says a request costs `request_bytes`
  beside its bytes, the one place that cost is written: the client library
  charges it, and `Limits::largest_input` leaves room for it (#1281).

## Specification tests

Integration tests call only these public boundaries:

| Rules | Named tests |
|---|---|
| #20 / ADR 0001 partial I/O, raw bytes and bounds; COM-01 (Contract after retirement): hello is the frozen layout's only type, the retired private ones included | `issue20_frozen_frame_handles_partial_io_and_raw_bytes`, `issue20_frame_bounds_include_type_and_reject_truncation_before_allocation` |
| #20 exact hello codes and JSON, sizes and deadlines | `issue20_hello_has_its_exact_wire_code_and_json`, `issue20_hello_json_is_an_object_with_required_typed_fields`, `issue20_size_rules_and_absolute_deadline_do_not_restart_for_partial_io` |
| ADR 0001 / #27 unknown hello fields, and probes that ignore the release and protocol | `adr0001_hello_ignores_future_fields_for_probes` |
| COM-01 (Contract after retirement): the frozen hello examples published in the reference still decode | `protocol_reference_hello_examples_use_the_public_wire_contract` |
| ADR 0005 GUID/SemVer/time validation | `adr0005_guid_and_version_are_validated_without_normalizing_untrusted_paths`, `adr0005_created_at_requires_real_utc_calendar_time_with_exact_milliseconds` |
| ADR 0005 / #26 frozen fields, future999 and one-way display | `adr0005_append_only_goldens_include_future999_and_unknown_fields`, `adr0005_frozen_fields_reject_missing_wrong_types_invalid_values_and_filename_mismatch`, `adr0005_metadata_requires_a_json_object_not_a_positional_array`, `adr0005_metadata_paths_are_absolute_cross_os_display_strings_not_native_paths`, `adr0005_display_is_lossy_only_and_never_used_as_runtime_argv` |
| ADR 0005 optional Linux process identity is additive; #157 its `boot_id` accepts exactly the canonical GUIDs that session IDs and wire GUIDs accept (case, length, hyphen positions, hex digits, whitespace and the other GUID spellings) | `linux_process_identity_is_additive_and_rejects_malformed_boot_ids`, `adr0005_linux_boot_ids_accept_exactly_the_canonical_guids_session_ids_accept` |
| ADR 0005 / #133 optional session origin (machine ID and Linux PID namespace) is additive, with its own goldens, and a malformed one makes the record unreadable | `adr0005_session_origin_is_additive_and_records_machine_and_pid_namespace`, `adr0005_session_origin_rejects_malformed_machine_ids_and_namespaces` |
| ADR 0014 / #133 the machine ID decides whether two origins are one host, and the PID namespace only without one on either side | `issue133_the_machine_id_decides_and_the_pid_namespace_only_without_one` |
| ADR 0014 `--force`, once, among exec's options and first on attach, kill, list and monitor (`CliArgs::Forced`, `unforced`) | `issue133_force_is_an_option_of_every_command_the_owner_check_can_refuse` |
| ADR 0014 `owner::forgive` skips only a foreign or unreadable record under `--force`, and `forced_warning` names it | `issue133_force_skips_only_a_foreign_or_unreadable_record` |
| ADR 0014 / #403 `home` and `h` take nothing, or `release` and optionally `--force` | `issue133_home_takes_nothing_or_release` |
| ADR 0014 / #133 the owner record names a machine or a PID namespace, and refusals name the owner, `c2 relay` and `c2 home release` | `issue133_an_owner_record_names_a_machine_or_a_pid_namespace`, `issue133_refusals_name_the_owner_and_the_way_forward` |
| #17/#18/#28 home, layout, hash and frozen invocation | `issue17_home_defaults_only_when_unset_and_never_accepts_empty_or_relative`, `adr0001_version_matched_client_has_exact_frozen_invocation`, `issue18_runtime_hash_is_sha256_of_exact_canonical_home_and_socket_is_bounded` |
| #155 a resolved climon2 home is its own layout | `issue155_a_resolved_climon2_home_is_its_own_layout` |
| #155 one failure type for the CLI, client executable and monitor: one-line diagnostic, the first logs named keep it, I/O failures carry the climon2 error code | `issue155_a_failure_reads_as_one_line_without_logs`, `issue155_a_logged_failure_names_its_logs_on_the_same_line`, `issue155_the_first_logs_to_record_a_failure_keep_it`, `issue155_an_io_failure_has_the_climon2_error_code` |
| #74 monitor executable home and the CLI's own-version monitor | `issue74_monitor_resolves_the_same_layout_as_the_cli` |
| #84 executable home: absolute and canonical by type; each version's client library in that version's folder | `issue84_executable_home_is_absolute_and_names_each_versions_client_library` |
| #105, #849 home layout: `monitor-preferences.toml` at the climon2 home's root | `issue105_the_monitor_preference_file_is_in_the_climon2_home` |
| #974 the preferences registry: every field ever added is kept with its type and at least its values, live or retired, and never reused; defaults and replacements exist; the table in the saved files specification is generated from it | `tests/preferences_registry.rs` |
| #974 one value of any TOML file changed or added, every other byte kept | `put_changes_or_adds_one_value_of_any_file`, `put_refuses_what_is_not_one_value` (`tests/config_edit.rs`) |
| #975 the command ID registry: every command ID ever added is kept, live or retired, and never reused | `tests/command_registry.rs` |
| #975 one value of any TOML file removed with its line, every other byte kept | `remove_takes_one_value_out_of_any_file`, `remove_refuses_what_is_not_a_line_of_its_own` (`tests/config_edit.rs`) |
| #74 `monitor`/`m` start the monitor and `mon` is gone (INP-01 derived refusal, #287) | `issue74_monitor_and_m_start_the_monitor_and_mon_is_gone` |
| commands and verbs: full name or explicit shortcut, never a prefix; shortcuts distinct at each level | `tests/cli_names.rs` |
| #287 shortcuts are pure synonyms, unique and named in help; `-h` alone is help | `shortcuts_parse_exactly_as_their_full_commands`, `every_command_has_its_own_single_letter_shortcut`, `issue29_help_and_version_flags_take_no_arguments` |
| any other flag before exec's command is a usage error | `exec_rejects_any_other_flag_before_the_command` |
| every flag has a one-letter short form equal to its long one; short flags cluster; help is help only alone; a usage error names its problem and command; help shows every command, verb and flag | `tests/cli_flags.rs` |
| CFG-01 (Contract): missing file, tables and fields mean every documented default; `show_key_hints` moved to `tui` and `bell` is not read; every setting's range at its limit and one past it, overflow of its native type included, a range refusal naming its setting; no setting takes a null, wrong types and duplicates at every level; unknown and unrelated settings ignored; every retired setting, the toast limits included, ignored whatever its value (`tests/config_registry.rs`); the client library's share within a client's budget; the cross-field rules at their limit and one past, the daemon's assembly limits in no monitor total; one read of the home's file | `cfg01_missing_objects_and_fields_mean_every_documented_default`, `cfg01_hints_moved_to_tui_and_bell_is_not_read`, `cfg01_every_setting_accepts_the_lower_limit_of_its_range`, `cfg01_every_setting_accepts_the_upper_limit_of_its_range`, `cfg01_one_past_every_range_is_rejected`, `cfg01_no_known_setting_takes_a_null`, `cfg01_wrong_types_are_errors`, `cfg01_duplicate_known_fields_are_errors`, `cfg01_unknown_and_unrelated_settings_are_ignored`, `cfg01_sub_budgets_fit_their_totals`, `cfg01_reservations_fit_the_total`, `cfg01_other_monitor_byte_budgets_fit_the_total`, `cfg01_every_retired_setting_is_ignored_whatever_its_value`, `cfg01_daemon_owned_assembly_limits_are_outside_the_total`, `cfg01_client_queues_fit_the_client_budget`, `lim01_the_client_library_share_fits_the_client_budget`, `cfg01_progress_reserves_leave_room_in_their_event_allowances`, `cfg01_the_largest_chunk_fits_usable_capacity`, `cfg01_the_largest_record_fits_usable_capacity`, `cfg01_quanta_and_retry_delays_are_ordered`, `cfg01_the_snapshot_is_one_read_of_the_home_configuration` |
| #1054 the config registry's "checked by" and "given to": a wrong type for each setting is refused, naming it, by exactly the reads its entry lists; a file that changes one setting changes what exactly its listed artefacts are handed, and at least one, a limit it moves aside; a setting that reaches none is a fault whatever it lists (#1283), and a wrong list is a fault (`tests/config_registry.rs`) | `every_setting_is_checked_by_exactly_the_reads_it_lists`, `a_wrong_checked_by_is_a_fault`, `every_setting_is_given_to_exactly_the_artefacts_it_lists`, `a_wrong_given_to_is_a_fault`, `a_limit_that_moves_another_is_not_credited_with_its_artefacts` |
| LIM-01 (Monitor, #108, #119, #120): the monitor reads its library, model, discovery, scheduling, UI and admission limits from the snapshot, the library's share of the client budget apart from the model's | `the_monitor_reads_its_library_discovery_and_scheduling_limits` |
| CFG-01 (Contract, exec and attach cases): exec validates the `monitor` and `tui` sections, attach ignores them | `cfg01_exec_validates_the_monitor_section_and_attach_ignores_it` |
| CFG-01 (Contract, mandatory model and recent page, #167, #166): the total holds the monitor's one parser and one 500x200 session's documented current model and recent page together, beside the client library's share, then a client's budget the model, page and library's share, and the history total, then a session's history budget, the page: each accepted at its limit and refused one byte short, each total named before the budgets it contains | `cfg01_the_total_holds_the_parser_and_the_largest_current_model_and_recent_page`, `cfg01_the_client_budget_holds_the_largest_current_model_and_recent_page`, `cfg01_the_history_total_holds_the_largest_recent_page`, `cfg01_the_history_budget_holds_the_largest_recent_page` |
| STO-01, STO-02 (Contract, #500) and spec #488 user story 38: the three pairing files hold the specified fields as one line of version 1 JSON and are read back; a side that never paired has none; a missing relay identity is made only at a relay's start and never made again or replaced; every damaged shape, another version and unusable key files are errors naming the file, never an empty store, and no error or debug text carries a private key; at most 64 pairings per side, in memory and in a file; a record for the same peer replaces the old one; a forgotten pairing frees its place | `sto01_the_hub_monitor_keeps_one_record_per_relay_in_relays_json`, `sto01_saved_relays_are_read_back`, `sto01_the_relay_keeps_its_hub_monitors_and_its_hold_in_hub_monitors_json`, `sto01_saved_hub_monitors_are_read_back`, `sto01_a_side_that_never_paired_has_no_pairings`, `sto02_a_missing_relay_identity_is_created_on_the_relays_start`, `sto02_only_a_relays_start_creates_the_identity`, `sto02_an_identity_that_cannot_be_made_is_an_error`, `sto02_a_damaged_file_is_an_error_and_never_an_empty_store`, `sto02_a_file_of_another_version_is_refused`, `sto02_the_error_says_why_the_file_is_damaged`, `sto02_errors_and_debug_text_never_carry_a_private_key`, `sto02_key_files_that_cannot_be_used_are_an_error`, `at_most_64_pairings_are_kept_per_side`, `a_file_holds_at_most_64_pairings`, `a_record_for_the_same_peer_replaces_the_old_one`, `a_forgotten_pairing_is_removed_and_frees_its_place` |
| STO-02 (Contract, #787; resolution #778, item 1): an unreadable store is neither damaged nor empty: every read fails with `pairing::Unreadable`, which names the file and keeps the operating system's error, and `pairing::unreadable` tells it from damage and from every other error | `sto02_an_unreadable_store_keeps_the_systems_error_and_is_never_damage` |
| #792 (Contract; spec #705, S3, as amended): a status file holds its header and each relay's typed report as one line of version 1 JSON and reads back; every cause has its own code; an unknown cause reads as unknown and extra fields are tolerated; the header of another version is read; a damaged file is an error | `tests/monitor_status.rs`: `a_status_file_holds_its_header_and_each_relays_report`, `every_cause_has_its_own_code`, `an_unknown_cause_reads_as_unknown_and_extra_fields_are_tolerated`, `the_header_of_another_version_is_read`, `a_damaged_status_file_is_an_error`, `a_version_1_file_must_have_its_relays` |
| #2404 (Contract; spec #2370; #938): a status file gives each transport plugin's state and why and what a link goes through, a state it does not know reading as none, and each is worded as it is shown | `tests/monitor_status.rs`: `a_status_file_holds_the_transport_plugins_and_what_a_link_goes_through`, `what_a_link_goes_through_is_worded` |
| CMD-01, CMD-02 (Contract, #513): every `c2 monitor` verb parses under its name and its shortcut, bare `monitor` starts the monitor and an unknown verb is a usage error; `edit` needs a name, an address or both; `pair` takes `--name` and `list` `--json`; each flag once, in any order; the monitor reads back what the CLI hands it | `issue513_every_monitor_verb_has_a_one_letter_shortcut`, `issue513_edit_needs_a_name_an_address_or_both`, `issue513_pair_takes_a_name_and_list_takes_json`, `issue513_monitor_arguments_read_back_for_every_verb`, `issue513_an_edit_names_what_it_changes` |
| INP-01 (Contract, amended by #644): the monitor shares the client bindings and their rules, and neither the escape prefix nor the take-control key can be turned off | `inp01_the_monitor_shares_the_client_keys_and_neither_can_be_turned_off` |
| CFG-01 (Docs): the [configuration guide](../../docs/for-humans/guide/configuration.md)'s settings block, uncommented, spells out every client and monitor default, and its prose keeps the Escape/Alt warning about a `Ctrl+[` escape prefix | `cfg01_the_guide_documents_every_default_and_the_escape_warning` |
| Generated guide (#1057): the configuration guide's settings block is the `c2 config --defaults` text after its header and its "Settings no longer used" table lists every retired setting, both rendered from the config registry; `CLIMON2_CONFIG_GUIDE=write` rewrites them (`tests/config_guide.rs`) | `the_guide_shows_every_setting_and_every_retired_one_as_the_registry_renders_them`, `the_settings_block_is_every_default_and_no_retired_setting`, `the_retired_table_has_a_row_for_each_retired_setting`, `rewriting_replaces_only_the_text_between_the_markers` |
| SET-01 (Contract, #849, #1473, #1477): every `tui` setting at its limits, `fill` and `brighten` on any style included; each listed fault refused with its message, the first error only; a style without `fill` keeps its default's, and `inverted` wins over `fill`; one without `brighten` keeps its default's, on for the two highlights alone | `set01_every_setting_accepts_its_limits`, `set01_each_fault_is_refused_with_the_listed_message`, `set01_only_the_first_error_is_reported`, `set01_fill_keeps_its_default_when_missing_and_inverted_wins_over_it`, `set01_brighten_keeps_its_default_when_missing_and_is_read_on_any_style`, `the_status_bar_items_are_read_in_order`, `the_status_bar_items_refuse_bad_entries_by_position` |
| SET-01 and DRW-09 (Contract, #1480): `small.min_width` at its limits and beyond, refused with its message; a file without it takes 30 and keeps its width; no pair of drawer widths is refused | `set01_every_setting_accepts_its_limits`, `set01_each_fault_is_refused_with_the_listed_message`, `set01_the_small_drawers_floor_may_be_left_out_and_fits_any_width` |
| SET-01 (Contract, #1474): `tui.theme.machine` is a style, `{ inverted = true }` unless set; a file without it keeps working; a part of the wrong type is refused with its message | `set01_the_machine_chip_is_inverted_unless_set`, `set01_each_fault_is_refused_with_the_listed_message` |
| SET-02 (Contract and Docs, #849): every default is the documented one and the guide's settings block spells them out; unknown names, a `tui.keys.bindings` table included, are ignored and styles merge field by field; `NO_COLOR` means never but an invalid `color` still fails | `set02_every_default_is_the_documented_one`, `set02_the_guide_documents_every_tui_default`, `set02_unknown_names_are_ignored_and_styles_merge_field_by_field`, `set02_no_color_means_never_but_an_invalid_color_still_fails` |
| KEY-12 (Contract supplement, #2071): `client.escape_prefix` takes `Ctrl+5`, `Ctrl+6` and `Ctrl+7` as `Ctrl+]`, `Ctrl+^` and `Ctrl+_`, the same key as the take-control key in either spelling | `key_12_a_digit_names_the_control_key_that_it_sends` (`tests/keys.rs`), `missing_tables_and_fields_mean_defaults`, `known_tables_reject_wrong_types_bad_keys_and_conflicts` (`tests/config.rs`) |
| #29 recovered argv/environment/depth/ordinal rules | `issue29_exec_list_attach_and_kill_parse_exact_arguments_and_reject_usage_errors`, `issue29_help_and_version_flags_take_no_arguments`, `issue29_top_level_ignores_stray_depth_and_sets_session_vars_and_terminal_identity`, `projected_environment_replaces_term_and_colorterm_and_drops_startup_envelope`, `issue29_a_nested_session_is_one_deeper_and_replaces_empty_term`, `enclosing::tests::a_missing_or_malformed_depth_is_one`, `issue29_nested_ordinals_include_teens_centuries_and_explicit_depth_overflow` |
| #681 a process is inside the session its environment names only on that session's terminal; the inherited depth counts the others | `src/enclosing.rs` unit tests, `only_the_inherited_depth_counts_a_session_the_process_is_outside` |
| #139 `--nested`/`-n` beside `--keep` and `--detached`; the nested-start notice; the prompt's answer and exit statuses | `exec_nested_option_is_a_leading_option_beside_keep_and_detached`, `only_a_warned_nested_start_warns_and_only_one_that_attaches_asks`, `the_prompt_answers_on_the_first_enter_or_ctrl_c_and_maps_to_exit_statuses` |
| Kept sessions (#73/#78, #423): `exec --keep [--]` and `exec --detached [--]`, both meaning `--detached`, literal `exec -- --keep` | `exec_keep_and_detached_select_the_start_and_double_dash_keeps_them_literal` |
| #423 a start's lifetime policy and whether exec attaches; the daemon's `--lifetime` spellings | `lifetime::tests::a_start_gives_the_lifetime_policy_and_whether_exec_attaches`, `lifetime::tests::each_lifetime_parses_from_its_name_and_nothing_else_does` (unit) |
| #17 / #20 exit mapping | `issue17_failures_remain_distinct_from_command_status_and_signal_mapping` |
| DOC-01 (Contract case for the daemon wire pages and the hello reply): every published example decodes to its documented values and re-encodes byte-identically, except the hello reply without revision 1, which climon2 no longer encodes and only decodes | `published_request_examples_round_trip_byte_identically`, `published_control_request_examples_round_trip_byte_identically`, `published_focus_examples_round_trip_byte_identically`, `published_response_and_fatal_error_examples_round_trip_byte_identically`, `published_core_metadata_examples_round_trip_byte_identically`, `published_control_and_restoration_examples_round_trip_byte_identically`, `published_binary_examples_round_trip_byte_identically`, `every_revision1_page_example_is_exercised`, `published_hello_reply_examples_decode_and_the_encoded_ones_round_trip` |
| COM-01 (codec case): revision 1 needs its token and valid frame limits, otherwise unavailable; known families; unique, disjoint capability arrays; the daemon's reply leads with exactly the frozen tokens and keeps the state beside its revision-1 advertisement; the published hello examples carry these advertisements | `a_revision1_advertisement_needs_its_token_and_valid_frame_limits`, `advertised_families_are_the_known_revision1_tokens`, `revision1_support_is_advertised_beside_the_frozen_tokens_and_state`, `capability_arrays_are_unique_case_sensitive_and_disjoint`, `the_daemon_reply_leads_with_the_frozen_tokens_and_a_state_beside_the_mandatory_reply`, `published_hello_reply_examples_decode_and_the_encoded_ones_round_trip` |
| COM-02 (codec case): framing: partial I/O, the local frame ceiling at its limit and one past it, zero and type-only lengths, truncation and transport failures; a prefix alone decides the admitted length; the frame types revision 1 defines | `revision1_frames_survive_partial_io_and_end_cleanly_at_a_frame_boundary`, `the_local_frame_ceiling_admits_its_limit_and_rejects_one_byte_more`, `zero_length_is_invalid_and_a_type_only_frame_has_an_empty_body`, `a_stream_ending_inside_a_frame_is_truncated`, `transport_failures_are_reported_as_io_errors`, `a_prefix_alone_decides_the_admitted_frame_length`, `revision1_defines_the_request_and_server_types_only` |
| COM-04 (codec case): binary Input and Display carry `00 ff 41`, NUL anywhere, invalid UTF-8 and all 256 byte values unchanged, through fragmented reads and chunking | `published_binary_examples_round_trip_byte_identically`, `input_and_display_carry_arbitrary_bytes_unchanged`, `binary_payloads_survive_fragmented_reads_and_chunking` |
| LIM-01 (exec-provided assembly limits): exec reads the daemon's notification assembly limits from `monitor.limits`, defaults when absent, and refuses one out of range | `exec_passes_on_the_daemon_notification_assembly_limits` (and, inline, the `config::limits` range test) |
| LIM-01 (exec-provided clipboard limit, ADR 0023): exec reads the largest copy the new session's daemon holds from `monitor.limits.payload.clipboard_kib`, 1,024 when absent, and refuses one out of range or past what a set total holds; an unset limit falls to what a set total holds | `exec_passes_on_the_largest_clipboard_copy`, `an_unset_clipboard_limit_falls_to_what_a_set_total_holds`, `a_set_clipboard_limit_past_what_a_set_total_holds_is_refused` (and, inline, the `config::limits::clipboard` tests) |
| CLP-02 (codec case, ADR 0023): a Clipboard notice names a copy by number and size, never by value; chunks carry 1 to 65,535 bytes; Pull clipboard is its request ID alone and its success names the held copy or none; each is refused in the wrong direction; the published examples round-trip | `a_notice_names_a_copy_by_number_and_size_never_by_value`, `clipboard_is_a_server_message_and_pull_clipboard_a_request`, `pull_clipboard_is_its_request_id_alone`, `a_pulls_success_names_the_held_copy_or_none`, `published_clipboard_examples_round_trip_byte_identically` |
| LIM-01 (codec case): the local frame ceiling at its limit and one past it, decided from the length prefix before any body is read | `the_local_frame_ceiling_admits_its_limit_and_rejects_one_byte_more`, `a_prefix_alone_decides_the_admitted_frame_length` |
| COM-02 (codec case): types and directions, every member of every JSON record at every depth (required even when null, unique, documented, and a string member, a `kind` included, only a JSON string), JSON and UTF-8, request IDs, every control period and restoration ID and every geometry at both bounds, booleans, grant and revocation reasons, binary headers at their length and counter bounds, capability arrays, integers, GUIDs, UTC times, episodes, progress and notifications | `requests_are_identified_by_type_and_direction`, `server_messages_are_identified_by_type_and_direction`, `request_ids_are_canonical_decimal_counters`, `only_requests_and_responses_carry_request_ids`, `requests_reject_unknown_duplicate_and_missing_members`, `requests_must_be_complete_utf8_json_objects`, `unsigned_fields_are_plain_integer_tokens`, `open_geometry_is_null_for_monitor_and_positive_for_interactive`, `an_interactive_open_encodes_its_documented_members_in_order`, `every_member_of_every_json_record_is_required_unique_and_documented`, `string_members_accept_only_json_strings`, `every_kind_is_only_its_json_string_name`, `every_period_and_restoration_id_is_a_counter_at_both_bounds`, `every_geometry_has_positive_u32_columns_and_rows_at_both_bounds`, `viewing_and_focus_are_json_booleans`, `grant_and_revocation_reasons_are_their_documented_names`, `binary_headers_are_complete_or_invalid_records`, `binary_header_counters_are_nonzero_u64s`, `success_results_reject_undocumented_shapes`, `connection_ids_are_lowercase_canonical_guids`, `adr0005_linux_boot_ids_accept_exactly_the_canonical_guids_session_ids_accept`, `fatal_errors_carry_each_connection_fatal_code`, `utc_times_are_exact_calendar_milliseconds`, `status_episodes_belong_only_to_attention_states`, `progress_percent_matches_its_state`, `notifications_are_normalized_records_from_known_sources`, `capability_arrays_are_unique_case_sensitive_and_disjoint` |
| COM-03 (codec case): every documented result variant; outcome, result and error pairing (a known final result only on a rejection; a failed or indeterminate outcome may carry the operation's known result or a Kill's partial termination, never a confirmed one); catalogue and unknown error codes | `every_documented_success_result_round_trips`, `responses_pair_each_outcome_with_its_result_and_error`, `error_codes_are_nonempty_and_unknown_codes_stay_non_successes` |
| COM-06 (codec case): normal exit differs from signal; a final status agrees with the command result; Status changed never carries the final state; a partial Kill result or a known final result is never a successful confirmation | `command_results_distinguish_normal_exits_from_signals`, `command_final_status_is_terminal_and_agrees_with_the_result`, `initial_metadata_terminal_status_agrees_with_a_known_result`, `status_episodes_belong_only_to_attention_states`, `responses_pair_each_outcome_with_its_result_and_error` |
| CTL-03 (codec case): unavailable, unset and empty values stay distinct | `initial_metadata_reports_availability_explicitly`, `title_changes_distinguish_unset_from_empty` |
| STA-07 (codec case): status records keep exact UTC change times and attention-only episodes; a change time is written exactly from Unix milliseconds up to the last four-digit year | `utc_times_are_exact_calendar_milliseconds`, `utc_times_are_written_from_unix_milliseconds`, `status_episodes_belong_only_to_attention_states` |
| DOC-01 layout case: Rust native declarations equal `client-v1.h` sizes, alignments, field offsets and sizes, tags and result codes (clang checks the host's native target; pull request CI runs x86-64 GNU/Linux and arm64 macOS; release qualification adds x86_64 macOS) | `rust_native_declarations_match_the_published_header`, `a_layout_difference_is_reported_against_the_header` |

`tests/config.rs`, `tests/diagnostics.rs`, `tests/hello.rs`, `tests/keys.rs`, `tests/selector.rs`,
`tests/startup_envelope.rs` and `tests/title.rs` specify those modules one rule
per test. `tests/monitor_config.rs` specifies the monitor's configuration
snapshot from a hand-written table of every `monitor.limits` setting, its range
and native type, and the documented defaults. `tests/tui_config.rs` specifies
the `tui` section.

`tests/wire_framing.rs`, `tests/wire_requests.rs`, `tests/wire_server.rs`,
`tests/wire_binary.rs` and `tests/wire_examples.rs` specify the revision-1
codec. Their doc comments cite the acceptance-matrix IDs above as codec
cases: pure, platform-neutral evidence that supplements, and never replaces,
the daemon contract and library layers.
`tests/wire_examples.rs` reads each example, JSON or hex dump, from its
published page.

`adr0005_every_checked_in_golden_is_readable_by_the_current_reader` automatically
discovers every golden. `malformed_metadata_and_control_errors_do_not_echo_external_values`
guards diagnostic privacy.

`tests/goldens/metadata-*.json` is append-only: add fixtures, never rewrite or
remove existing fixtures. Platform file modes, atomic publication, PID reuse,
liveness, TTYs and actual OS deadlines belong to the platform/daemon/client
test suites.
