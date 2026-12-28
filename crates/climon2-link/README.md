# climon2-link

The link code of [monitor links](../../GLOSSARY.md#monitor-links): what a
[hub monitor](../../GLOSSARY.md#monitor-links) and a
[relay](../../GLOSSARY.md#monitor-links) say to each other over a plain byte
stream ([ADR 0011](../../docs/adr/0011-monitor-library-and-client-embedding.md)).
Monitor links are planned. So far this crate holds the interface every part
is driven through, the test harness that drives it, and four parts of the
[link protocol](../../docs/for-humans/protocol/monitor-link/README.md): the
opening exchange, pairing, a link connection between two ends that already
hold each other's keys, and the records that follow Hello, with the credit,
keepalives and limits that bound them. Link revision 1's protocol
transcripts are recorded and replayed in every test run.

## One implementation for every platform

The crate performs no input or output. It opens no socket, reads no file and
no clock, and draws no randomness of its own: its caller owns the byte stream
and hands the crate everything else. The hub monitor's side and the relay's
side therefore run the same code on every operating system, and a test can
decide the time and the randomness exactly.

The architecture guard (`xtask/tests/architecture.rs`) keeps it so. It fails
when this crate:

- depends on a crate outside its allowlist, whatever the kind of dependency.
  It never holds `climon2-platform`, an operating-system or socket crate, an
  async runtime or a source of randomness. Today it holds the cryptography
  of pairing, listed [below](#the-cryptography-of-pairing), and
  `curve25519-dalek` and `ml-kem` for the handshake (see
  [Cryptography](#cryptography));
- has a dependency for one platform only, or a build script;
- writes a `cfg` that names a platform: `unix`, `windows` or any `target_`
  key;
- names `std::net`, `std::os`, `std::fs`, `std::process` or `std::env`,
  renames `std` or imports all of it;
- writes the name of a standard clock, `Instant`, `SystemTime` or
  `UNIX_EPOCH`, or of the standard library's randomly keyed `HashMap`,
  `HashSet` or `RandomState`. Use `BTreeMap` and `BTreeSet`.

A change that needs a new dependency adds it to `LINK_ALLOWLIST` in that
test, where a reviewer sees it.

## Cryptography

The pinned-key handshake and the unit encryption are this crate's own code,
in `src/noise.rs`. The handshake is the
[Noise](../../docs/for-humans/protocol/TERMS.md#noise) pattern `IK` with
hybrid forward secrecy, `Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256`: an
X25519 exchange and an
[ML-KEM](../../docs/for-humans/protocol/TERMS.md#ml-kem)-768 exchange on
every connection. It is written straight through from the
[link protocol's "Pinned-key handshake" section](../../docs/for-humans/protocol/monitor-link/README.md#pinned-key-handshake),
which is its only specification. The
[hybrid link handshake ADR, ADR 0016](../../docs/adr/0016-hybrid-link-handshake.md)
records why.

The code is written over `curve25519-dalek` 5.1.0 for X25519, `ml-kem` 0.3.7,
`chacha20poly1305`, `hkdf` and `sha2`, each pinned exactly in `Cargo.toml`.
None draws randomness of its own. Each end draws twice from the caller's
`Randomness`, each draw one `fill`:

- the hub monitor, when it builds the initiation: 32 bytes of X25519
  ephemeral private key, then the 64-byte ML-KEM key seed;
- the relay, before it reads the initiation: 32 bytes of X25519 ephemeral
  private key, then 32 bytes of encapsulation randomness.

Both handshake payloads are empty and must stay empty. The initiation's
payload is encrypted before any ML-KEM secret exists, so anything placed
there would be protected by X25519 alone.

The accepted risk: this handshake code has had no formal audit, nor has
`ml-kem`, and the hybrid forward secrecy draft the two ML-KEM steps come
from has no published security analysis. The crates beneath the pinned ones
are pinned only by `Cargo.lock`.

Known-answer tests catch any change to the code, and any replacement or
upgrade of a crate, that changes a byte (SEC-08). No published vector exists
for the hybrid handshake, so outside authority reaches this code in two
steps:

- `tests/vectors/handshake_reference.py` is an independent reference in
  standard-library Python, run as `python3 -I`. It shares no code with this
  crate or with `ml-kem`. It first proves itself against the published
  cacophony vector for `Noise_IK_25519_ChaChaPoly_SHA256`, with the two
  ML-KEM steps switched off, and against all 80 of NIST's ACVP cases for
  ML-KEM-768. It then computes climon2's frozen vectors.
- `tests/vectors/handshake_vectors.txt` holds the four frozen vectors and
  their inputs. `python3 -I handshake_reference.py --write` rewrites it. The
  Rust tests read it:
  - the handshake alone, in `src/noise.rs`;
  - a whole link connection, in `tests/handshake.rs`, which also freezes the
    order of the draws;
  - an initiation whose encapsulation key fails the FIPS 203 check, which
    the relay answers with nothing;
  - a reply whose ML-KEM ciphertext is altered, which fails the dial on the
    payload's tag.
- `tests/vectors/ml_kem_768_acvp.txt` is NIST's cases, vendored. Its header
  names the upstream commit and the licence position.
  `ml_kem_768_acvp_vendor.py` made it. `tests/ml_kem_acvp.rs` holds the
  pinned `ml-kem` crate to them, through the calls the handshake makes.
- CI runs the reference on Linux. It fails if the cacophony vector or a NIST
  case fails, or if the vector file is not what the script computes.
- The link peers carry a second handshake that shares no code with this one
  (`crates/climon2-link-peers/src/handshake.rs`), held to the same vector
  file. The wire tests here include that file, and the hostile relay uses
  it, so this crate's handshake is always checked from outside.

## Public boundary

- `Time`: a moment on the caller's clock, as the time elapsed since a start
  the caller fixed. `Time::since_start(elapsed)` makes one and `elapsed()`
  reads it back.
- `Randomness`: the caller's source of random bytes, `fill(&mut [u8])`.
- `End`: one end of one byte stream. Its only method is
  `step(now, input, randomness) -> Output`.
- `Input`: what a step hands an end. `Tick` means nothing arrived (the byte
  stream started, or time passed), `Bytes` carries the next bytes in order,
  and `Closed` says the other end closed the byte stream.
- `Output`: the `bytes` to send next, whether to `close` the byte stream
  after them, and the end's `deadline` if it has one. A caller never steps an
  end again once it asks to close. When nothing arrives sooner, the caller
  steps the end with `Tick` at the deadline; each step's answer replaces the
  deadline before.
- `HubEnd` and `RelayEnd`: the two ends, described next.
- `StaticKey` and `PublicKey`: a long-term X25519 key pair and its public
  half. `StaticKey::from_private(bytes)` takes the 32 random bytes the caller
  drew once and stores; `public()` gives the half the other end pins.
  `Debug` never shows the private half.
  `PublicKey::fingerprint()` is the key fingerprint each side shows its
  user (#501): the first 16 bytes of the key's SHA-256 as eight colon-joined
  groups of four lowercase hexadecimal digits.
- `display_name(text)`: a suggested name as either side may show, store or
  suggest it, without control characters and cut at a character boundary
  to 64 bytes. A name from the other end is hostile text.
- `Revisions::published()`: every published link revision, which is what
  each release supports.
- `drive(end, carrier, randomness, between)` runs one end over a caller's
  `Carrier`, its byte stream and clock (#501). It steps the end, lets
  `between` see the end after each step and before its bytes are sent (the
  relay remembers a hub monitor there, before its confirmation goes), sends,
  and waits for bytes no longer than the end's deadline. `between` answers
  `Next::Wait`, `Next::Step` (step again at once, having given the end
  something to send) or `Next::Stop`. A byte stream that fails is closed as
  far as the end is told. `tests/drive.rs` scripts both the end and the
  carrier.

## The opening exchange

Every connection starts with the
[opening request](../../docs/for-humans/protocol/monitor-link/opening-request.md)
and the
[opening reply](../../docs/for-humans/protocol/monitor-link/opening-reply.md),
which pick the highest
[link revision](../../GLOSSARY.md#monitor-links) both ends support
([ADR 0010](../../docs/adr/0010-frozen-link-revisions-and-opening-exchange.md)).

- `Revisions::new(&[u16])` is the list of link revisions one end supports. It
  gives nothing unless the list is one to eight revisions, ascending, with no
  zero and no repeat.
- `HubEnd::new(purpose, revisions)` is the hub monitor's end. `Purpose` is
  `Pair` or `Link`. Its first step sends the 26-byte request and names a
  deadline 10 seconds on, by which the whole 20-byte reply must have arrived.
- `RelayEnd::new(revisions, invitations)` is the relay's end. Its first step
  is the moment it accepted the connection, and the whole request must arrive
  within 10 seconds of it. `invitations` is the relay's link invitation,
  described [below](#pairing): a hub monitor that connects to pair gets a
  pairing run only when it allows one.
- `opening()` on either end gives the `Opening`:
  - `Pending`: the exchange has not finished.
  - `Opened`: a revision was chosen. It holds the `purpose`, the `revision`
    and the `transcript`.
  - `Incompatible { theirs }`: the ends share no revision. `theirs` is the
    other end's list, so the caller can say which machine must upgrade.
  - `PairingUnavailable`: the relay can start no pairing run.
  - `Failed`: the other end's message was malformed, partial or late. A relay
    sends no byte in answer; for a hub monitor it is a failed dial.

  Every outcome but `Opened` closes the byte stream.
- `Transcript::as_bytes()` is the 46 bytes of the request followed by the
  reply, exactly as they crossed the byte stream. The key exchange that
  follows takes them as input, so an attacker who edits either message leaves
  the two ends with different transcripts and that exchange fails. Pairing's
  key exchange and the pinned-key handshake both take them.

An end keeps nothing between connections: each one is a new `HubEnd` or
`RelayEnd` and negotiates from scratch.

Three points go beyond the letter of the protocol pages, each the stricter or
simpler reading:

- A hub monitor treats a reply as a failed dial unless it is what a relay
  holding the list in that reply would answer. A chosen revision must be the
  highest in both lists, and a "no shared revision" refusal must come with a
  list that shares none.
- A relay that shares no revision with a hub monitor that came to pair
  answers "no shared revision", whether or not it could start a pairing run.
- Bytes that arrive with a whole opening message, behind it, make it
  malformed, on a connection opened to pair as on one opened to link.
  Neither end sends anything after its opening message until the other end
  has answered it, so only a broken or hostile end sends them. The relay
  closes without a byte in reply, and seats no pairing run, and for the hub
  monitor it is a failed dial. Bytes that arrive later belong to whatever
  follows the opening exchange.

## Pairing

A connection opened to pair carries the four messages of the
[pairing share](../../docs/for-humans/protocol/monitor-link/pairing-share.md)
and
[pairing confirmation](../../docs/for-humans/protocol/monitor-link/pairing-confirmation.md)
pages, then closes.

- `Pin` is the 8-digit PIN of a link invitation. `Pin::parse(typed)` ignores
  hyphens and spaces and gives nothing unless 8 digits remain. It shows as
  `1234-5678`; its `Debug` form hides the digits.
- `Introduction::new(key, name)` is what one end hands the other once the PIN
  is proven: its X25519 static public key and a suggested name of at most 64
  bytes. A name from the other end is hostile text.
- `Invitations::new(relay)` is a relay's link invitation, made with the
  relay's own introduction: its identity key and name. Copies share one
  invitation, so the relay keeps one and hands one to every `RelayEnd`.
  - `mint(now, randomness)` gives a new PIN and revokes the invitation before
    it. The invitation expires 5 minutes after `now` and survives two failed
    runs; the third uses it up.
  - `cancel()` ends a live invitation.
  - `set_full(full)` says whether the relay remembers as many hub monitors
    as it can (64). A full relay answers a hub monitor that proved the PIN
    with the answer "full" in its confirmation, pins nothing, and keeps its
    invitation live with every attempt it had (#513, owner decision on
    PAIR-09, 2026-11-29).
  - `invitation(now)` gives the `Invitation` as it stands: `None`,
    `Live { expires, attempts_left }`, `Paired(introduction)`, `Expired`,
    `UsedUp` or `Cancelled`. An ended invitation stays ended; nothing mints
    one by itself.
  - One pairing run at a time: while one is in flight, a second connection
    that comes to pair is refused with "pairing unavailable" and does not
    count.
- `HubEnd::pair(revisions, pin, introduction)` is a hub monitor's end that
  pairs. `introduction` holds the public key of a key pair made for this
  pairing alone.
- `pairing()` on either end gives the `PairingRun`: `Pending`,
  `Paired(introduction)` with the other end's key and name, `Full` when a
  full relay refused the pairing after the hub monitor proved the PIN, or
  `Failed { counted }`, where `counted` says whether the relay's share had
  crossed the byte stream, the moment from which a failure is one of the
  invitation's attempts. Either way the byte stream closes.

The relay pins the hub monitor's key, and the invitation is consumed, at the
step whose answer carries the relay's confirmation. A hub monitor's `Paired`
is not yet "paired": it reports that only once its first link with the
relay's key succeeds, which joins pairing to the pinned-key handshake and is
built later.

Each run must end 30 seconds after the relay accepted the connection, and
after the hub monitor's first step. A run whose invitation is revoked,
cancelled or expires before it ends fails at the relay's next step.

### The cryptography of pairing

Each crate is pinned to one exact version in `Cargo.toml` and is in the
architecture guard's allowlist. None has been audited.

| Crate | Version | Job |
|---|---|---|
| `pakery-cpace`, `pakery-crypto` | 0.6.2 | CPace on ristretto255 with SHA-512, following `draft-irtf-cfrg-cpace-21` |
| `rand_core` | 0.10.1 | The traits `pakery` draws the caller's randomness through; it holds no generator |
| `hkdf`, `hmac`, `sha2` | 0.13.0, 0.13.0, 0.11.3 | The pairing key schedule and the confirmation |
| `chacha20poly1305` | 0.11.0 | The box that carries each end's key and name |

The known-answer tests catch an upgrade that changes a byte:
`src/pairing/cpace.rs` runs the draft's published vectors of appendix B.3,
`src/pairing/keys.rs` holds climon2's frozen key schedule, and
`tests/pairing_vectors.rs` a whole frozen pairing connection.
`tests/vectors/pairing_reference.py`, which shares no code with this crate,
computed every frozen byte from the protocol pages after reproducing the
draft's and RFC 8439's own vectors. Run it with `python3` to see them again.

## The link connection

An end that holds the keys of a pairing goes on, after an opening exchange
that chose a revision for a link connection, to the
[handshake](../../docs/for-humans/protocol/monitor-link/handshake-initiation.md),
[Hello](../../docs/for-humans/protocol/monitor-link/hello.md) each way and
[units](../../docs/for-humans/protocol/monitor-link/README.md#units).

- `HubEnd::dialling(revisions, own, relay, hello)` is a hub monitor's end
  that links: `own` is its static key for this relay, `relay` the relay's
  pinned key, and `hello` the `Hello` it states.
- `RelayEnd::new(revisions, invitations).linking(identity, remembered, hello)` is
  a relay's end that links: `identity` is its identity key and `remembered`
  the public keys of the hub monitors it has paired with. A relay answers the
  handshake of any key, then sends Close with "not paired", and no Hello, to
  one it does not remember.
- `admitting(admission)` on a relay's end that links asks `admission`
  whether to refuse a remembered hub monitor. It is asked once, when that
  hub monitor's Hello arrives, of its key and of the monitor instance the
  Hello states. A reason it gives answers the Hello with Close giving that
  reason, and no Hello. The relay's caller decides it, for "on hold",
  "busy", "replaced" and "relay full". A key the relay does not remember
  still gets "not paired", so it learns nothing of the refusal.
- `Hello::new(release, name, largest_record)` gives nothing unless the
  release is 1 to 64 bytes, the name at most 64 and the largest record at
  least 4,096. `hello.listing(tokens)` lists link capability tokens; the
  tokens both ends list are `Peer::shared`, the capabilities in use. Link
  revision 1 defines one, `client::YIELD` (`yield-v1`, #1312): Yield,
  Retake, their answers and Last screen begin. A record says which
  capability it needs (`Request::capability`, `Event::capability`). Without
  it in use `send` refuses the record (`Refused::Uncarried`), and one that
  arrives ends the link as a protocol violation, as an unknown tag does
  (`tests/yielding.rs`).
- A Hello ends with a `MonitorInstance`, the sender's monitor instance ID:
  16 bytes with no length. `Hello::new` states `MonitorInstance::RELAY`, 16
  zero bytes, as a relay does. A hub monitor's Hello is
  `hello.from_monitor(instance)`, and `monitor_instance()` reads back what
  the other end stated. `MonitorInstance::short()` gives the first 8
  hexadecimal digits, as a log names a monitor. The link code does not
  compare instances: its caller decides what a repeated one means.
- `link()` on either end gives the `Link`:
  - `Pending`: the opening exchange, the handshake or the two Hellos are not
    done. A relay treats nothing as linked until the hub monitor's Hello has
    arrived, so a replayed handshake changes nothing.
  - `Established(Peer)`: the other end's proven `key` and its `hello`.
  - `Ended(Ended)`: `Failed` before the link was established, without a
    Close (for a hub monitor, a failed dial); `Left(reason)` when this end
    sent Close; `Closed(reason)` when the other end did; `Lost` when an
    established link ended without one.
- `send(record)` queues one record, described [next](#records-after-hello).
  It is `Refused` before the link is established or after it ends
  (`NotLinked`), above the other end's largest record (`TooLong`), when it
  breaks an order rule (`OutOfTurn`), and when it breaks a credit rule
  (`Credit`, described [below](#credit)). Hello and Close are not records a
  caller sends: the link code sends them itself.
- `close(reason)` ends an established link with Close. A relay's reasons are
  `RelayClose` and a hub monitor's `HubClose`, each with its code on the
  wire.
- `records()` takes the records that have arrived since the last call, in
  the order they ended.
- `violations()` takes the session streams the other end has broken a rule
  of since the last call, described [below](#violations).
- `quiet()` gives how long an established link had heard no unit at its
  last step, and nothing while it is not established. Only a test build's
  hook reads it, to say when the link last heard a unit (#807).
- `lapses()` takes the silences that were too long and have ended since the
  last call, described [below](#keepalive-and-a-lost-link).

Every framing, Hello or Close rule broken is a protocol violation: the end
sends Close with "protocol violation" and closes. A unit that does not
decrypt, because it was altered, dropped, repeated, reordered or injected,
ends the connection without a Close, as a lost link once established.

Two points go beyond the letter of the protocol pages, each the stricter
reading:

- The relay allows 30 seconds from accepting the connection to the hub
  monitor's Hello. The hub monitor allows the same 30 seconds from dialling
  to the relay's Hello or Close, so a relay that holds a dial open after the
  opening exchange cannot hold it for ever.
- Bytes that arrive with a whole handshake message, behind it, end the
  connection with no reply, as the opening messages do.

## Records after Hello

Once the link is established, the hub monitor sends a `HubRecord` and the
relay a `RelayRecord`; each end's `records()` gives the other's. The layouts
are those of the
[record pages](../../docs/for-humans/protocol/monitor-link/README.md#contents).

- `RelayRecord::Advertisement` is stream 0: `Session`, `Withdrawn` with a
  `SessionId`, or `SnapshotComplete`.
- `RelayRecord::Stream { stream, record }` is a `RelayStream` on a session
  stream: `Opened`, `Refused`, `Ended`, `RequestRefused` or a client
  interface `Event`.
- `HubRecord { stream, record }` is a `HubStream`: `Open`, `Close` or a
  client interface `Request`.
- The `client` module holds `Request` and `Event` and the groups they are
  made of. Each mirrors its structure in the
  [client interface header](../../docs/for-humans/protocol/monitor-client/client-v1.h),
  with reserved fields left out, and carries every number as the library
  gave it.

`src/layout.rs` states the one mechanical rule once, as two macros: a
`layout!` struct crosses as its fields in the order written, and a
`tagged!` enum as its tag, then its active variant's fields. Every record
type is declared with them, so a type's field order and its layout cannot
drift apart. Because the codecs are generated, the CRAP and mutation tools
score none of them; `tests/encoding.rs` checks every record against bytes
written by hand from the pages.

Each end judges every record, either way, by one model of the order rules
(`src/rules.rs`):

- Streams are numbered from 1, each the previous plus one, and never
  reused. A reconnect is a new end and starts from 1 again.
- The relay answers Open stream with Stream opened or Stream refused before
  anything else, and sends nothing after Stream ended or Stream refused.
- The hub monitor sends requests only after Stream opened and before its
  own Close stream, and nothing after Close stream.
- A request or Close stream on a stream that has ended may have crossed the
  ending on the wire: the relay ignores it. After Close stream, the hub
  monitor discards what the relay sends on that stream, except the Stream
  ended or Stream refused that ends it.
- The relay holds at most 128 advertised sessions, withdraws only one it
  holds, and sends Snapshot complete once.

An end asked to send a record out of turn refuses it. A record that arrives
out of turn is a violation, described [below](#violations); one with a tag
its receiver does not know or with a body that breaks its layout is a
protocol violation and ends the link.

Units go out stream 0 first, then one unit for each session stream in turn,
so a control record overtakes a large event. An established end sends at
most 8 units in one step. When it has more, it names the present moment as
its deadline: its caller steps it again once those are sent, and a record
queued meanwhile goes ahead of the rest.

Three points go beyond the letter of the protocol pages, each the stricter
or simpler reading:

- Any request or Close stream on a stream that has ended is ignored, even
  one that could not have crossed the ending, such as a request on a
  refused stream. Telling them apart would mean remembering every ended
  stream for the life of the link.
- An Open stream for a client interface revision other than 1, and a Stream
  refused cause or Stream ended reason the pages do not list, break the
  layout. `OpenStream` has no revision field: it is always 1.
- The relay answers Open stream with Stream opened or Stream refused even
  after Close stream, so Stream ended always follows Stream opened.

## Credit

A session stream's [credit](../../docs/for-humans/protocol/monitor-link/credit.md)
is the bytes of events the hub monitor is ready to receive on it. Each end's
order rules keep it for every live stream: the first credit of Open stream,
plus each `HubStream::Credit`, less the length, tag included, of each Event.
No other record uses credit, so Stream ended and Request refused are always
sendable.

- The relay takes an Event into its queue only when its stream's credit
  covers all of it, and spends the credit then. Otherwise `send` refuses it
  with `Credit`: the caller keeps the event in the client library, stops
  draining that client and tries again when a Credit record comes out of
  `records()`. The relay therefore never holds more for a stream than its
  credit.
- The hub monitor refuses to send a Credit of zero, or one that would take
  the stream past 4,294,967,295 bytes, with `Credit`. It spends the credit
  as Events arrive, so it never thinks a stream holds less than the relay
  does.

## Keepalive and a lost link

Once the link is established, an end that has sent no unit for 5 seconds
sends a [keepalive](../../docs/for-humans/protocol/monitor-link/keepalive.md),
an empty unit on stream 0. It never sends one while it has units queued, so
never between the fragments of a record. An end that has received no unit
that decrypts for 15 seconds declares the link `Lost`: it closes the byte
stream at once and sends nothing more, not even Close. Every unit that
decrypts resets that time, so a long record that arrives slowly keeps the
link; bytes that have not formed a whole unit do not. Each output names the
earlier of the two moments as its deadline, unless it has units queued.

A caller whose thread is busy elsewhere steps its end late, and its
keepalive goes out late (#740). An end tells its caller of each silence that
was longer than keepalives allow, once, when it ends, through `lapses()`:
`Lapse::Sent` when it had sent nothing for 6 seconds or more, and
`Lapse::Heard` when it had heard nothing for 7.5 seconds or more. A link
that ends ends its silences. The caller's thread tells a `Doing` each time it
turns to something else, and `Noted` does so for sending, waiting and
stepping. `Doing::lapsed` then words the caller's log record: which silence,
how long, and the slowest thing the thread did meanwhile that took a second
or more, or "nothing slow" when the silence was not this thread's doing.

## Violations

A breach of one live session stream's own rules, its order or its credit,
ends only that stream as a
[stream violation](../../docs/for-humans/protocol/monitor-link/README.md#protocol-violations).
The link carries on, and the end tells its caller once, through
`violations()`. From then on the stream is treated as if the hub monitor had
sent Close stream:

- The hub monitor sends Close stream itself, unless it already had. It
  sends nothing more on the stream and discards what the relay sends there,
  except the Stream ended or Stream refused that ends it.
- The relay sends nothing itself and ignores what the hub monitor sends on
  the stream. Its caller shuts the stream's client down, answers the stream
  if it has not yet, and sends Stream ended with the reason "stream
  violation", because the run report it carries is the client's.

Every other breach closes the link with "protocol violation": a tag not
known, a body that breaks its layout, a unit or record past its limit, a
stream number skipped or reused, a record on a stream that has not begun or
has ended, an advertisement out of turn or past 128 sessions, and more than
1,024 records or 1,048,576 bytes, tags included, of stream-0 records that
the caller has not yet taken with `records()`. Only a hub monitor receives
stream-0 records after Hello, so only it can reach that bound.

Four points go beyond the letter of the protocol pages, each the stricter
or simpler reading:

- Only the order and credit rules of a live stream make a stream
  violation. Anything the pages do not clearly tie to one stream's own
  records ends the link, including a record past the receiver's ceiling on a
  session stream and Open stream on a stream already live, which breaks the
  numbering rule.
- A Credit before the relay has answered the stream breaks its order:
  until then the hub monitor sends nothing but Close stream there.
- Neither timing runs before the link is established, where the 30-second
  wait for Hello governs. A unit that arrives at the very moment the 15
  seconds run out is in time, as a Hello at its deadline is.
- The relay's link does not check that the caller's Stream ended for a
  violated stream gives the reason "stream violation".

## The Link-layer harness

`tests/support/mod.rs` is the harness of the Link layer of the
[monitor-link acceptance criteria](../../docs/for-humans/behaviour/monitor-link/acceptance.md#evidence-policy).
`Harness::new(hub, relay)` joins a hub monitor's end and a relay's end by two
in-memory byte streams, starting at time zero.

- `run()` steps each end once with `Tick`, the hub monitor's first, then
  carries bytes and closes between them until both are quiet. An end that
  sent bytes and named the present moment as its deadline is stepped again.
- `advance(duration)` moves the supplied time on and runs the ends. On the
  way it stops at every deadline an end has named and runs the ends there.
- `hub_deadline()` and `relay_deadline()` show the deadline each end named
  last.
- `fragment(n)` hands bytes over at most `n` at a time, because a byte stream
  keeps no message boundaries.
- `with_seeds` gives each end its own `Seeded` randomness; the same seed
  always gives the same bytes.
- `sent_by_hub()`, `sent_by_relay()`, `hub_closed()` and `relay_closed()`
  show what each end did to its byte stream.

`tests/wire/mod.rs` holds the two test tools of the Fault layer, in memory:

- `OnPath` is the on-path proxy. It wraps the relay's end, so every batch of
  bytes either way passes through its `edit`, which may change, drop, hold or
  add bytes.
- `StandIn` is the link peer stand-in. It runs the opening exchange and the
  handshake against one real end, as a hub monitor or as a relay, then seals
  and opens whatever units a test asks for.

## Protocol transcripts

`tests/transcripts/revision-1/` holds link revision 1's
[protocol transcripts](../../GLOSSARY.md#testing), one text file each: an
opening that chooses revision 1 and one with no shared revision, pairing
with a correct and with a wrong PIN and with a full relay, the handshake with both Hellos, a
refusal by Close alone for each of "not paired", "on hold", "busy",
"replaced" and "relay full" (#708), and a short link. The six that hold a Hello were recorded again
when Hello gained its Monitor instance field (#707), which link revision 1
allowed only because no release had shipped it. The short link was recorded
again for the same reason when Stream opened gained its Largest input (#1281).
Each file lists, in order, the moments of its
script, each caller's acts, each batch of bytes one end handed the other, in
hex, and each close. `tests/transcripts.rs` holds the scenario that made
each: the two ends, their randomness and the script.

`tests/transcript/mod.rs` replays a transcript to one end alone: the end is
handed the other end's recorded bytes and closes where they were recorded,
and must send exactly its own recorded bytes and close when it was recorded
to. Every test run replays every transcript to both ends. Recording and
replay step an end by one rule, so it sees the same steps in both: at each
moment of the script, after its own caller's act, when bytes or a close
arrive, and again at once while it sends with a deadline of the present
moment.

Once a link revision ships its transcripts are never refreshed: a changed
byte is a failure, not a reason to record again. A new link revision adds a
folder `revision-<n>` with transcripts of its own, and a scenario list in
`REVISIONS`; `rev_07_every_published_revision_has_its_transcripts` fails
until every published revision has one. `cargo test -p climon2-link --test
transcripts -- --ignored` records only the transcripts that have no file,
and fails if recording again would change one that exists.

The handshake, refusal and link transcripts use the keys and the draws of
climon2's frozen whole-connection vector, and the pairing transcripts the frozen
pairing seeds, so their handshake and pairing bytes were computed by the
reference scripts in `tests/vectors/`, which share no code with this crate.
The opening bytes are the protocol pages' examples.

## Content fixtures

`tests/content/<platform>/` holds the
[content fixtures](../../GLOSSARY.md#testing) recorded on that operating
system, one text file per script: paths and titles, a full-screen program,
reports, a clipboard copy and an ending. Each file lists, in order, the
records a stand-in hub monitor sent a packaged relay, each client interface
event the relay's client instance delivered (its `cm1_record` as JSON), and
the records the relay sent, each record as its stream and its plaintext in
hex: the bytes before framing and encryption, which `HubRecord::plaintext`
and `RelayRecord::plaintext` give. `tests/content/mod.rs` reads and writes
the format, and its documentation describes it field by field.

Every fixture is replayed in every platform's test job, Windows included,
three ways:

- `tests/content_fixtures.rs`, here: every record reads back as itself,
  byte for byte, and crosses a link to both ends exactly, in units of at
  most 16,384 bytes that each carry one fragment of one record (STR-03,
  ONE-04);
- `climon2-relay`'s `src/records/tests/content.rs`: each event is built as
  the native record a client library delivers, on that platform's layout,
  and the relay's reader makes it the recorded record;
- `climon2-e2e`'s `tests/content.rs`, on macOS and Linux until the hub
  monitor's links run on Windows: a link peer stand-in relay replays the
  records to a packaged hub monitor, whose terminal is held to expectations
  written by hand from each script.

`cargo run -p climon2-e2e --example capture_content`, after `cargo build
--workspace`, records the scripts this operating system has no file for yet
and never rewrites one. Recording is additive: a new script or a new
operating system adds files. A changed byte in a recorded file is a failure
to explain, not a reason to record again. When Stream opened gained its
Largest input (#1281), the field's four bytes, 65,536 as the default limits
give, were added to that one record of each file, and nothing was recorded
again. When a clipboard copy stopped crossing by value (ADR 0023, #1273),
the one Clipboard event of the Windows `clipboard` file, and its record, were
rewritten by hand as the notice of copy 1, five bytes long. The Linux and
macOS files hold no Clipboard event, and nothing was recorded again.

## Arbitrary bytes

`tests/decoders.rs` feeds arbitrary bytes, from seed `0x0498`, to every
place where an end decodes what the other end sent, 96 cases each: the
opening messages, the pairing messages, the handshake messages, units, and,
in units the link peer stand-in seals, both Hellos, Close and every record
either way. Half the cases are random bytes behind a prefix that reaches the
decoder, half a valid message cut short, with a byte changed, with four
bytes overwritten as a length or count is, or with bytes added. No case may
panic, and none may make an end hold more than four units beyond what a
valid message of the same place holds: the test binary's global allocator
measures it. The box inside a pairing confirmation opens only under the
run's keys, so `src/pairing/mod.rs` feeds its decoder arbitrary plaintext
directly.

These tests make about a thousand connections, so the workspace's dev
profile builds `curve25519-dalek` at `opt-level = 3`. Unoptimised, its
curve arithmetic made them take half a minute.

## Specification mapping

| Scenario | Evidence |
|---|---|
| ONE-01: the guard rejects a dependency outside the allowlist, a `cfg` naming a platform, the platform modules of `std` and the standard clocks | `xtask/tests/architecture.rs`: `link_code_keeps_its_rules`, `link_guard_rejects_each_sample_crate_for_its_own_rule`, `link_guard_accepts_a_sample_crate_that_keeps_every_rule`, `link_source_scan_sees_through_every_spelling` |
| ONE-02: time and randomness reach the link code only as inputs | the ONE-01 tests above, which reject every other source, and `tests/harness.rs`: `one_02_the_test_supplies_the_time_of_every_step`, `one_02_the_test_supplies_each_end_its_randomness` |
| REV-01: the opening request is 26 bytes and the reply 20, in the published layout; the ends use the highest revision they share; every connection negotiates from scratch | `tests/opening.rs`: the `rev_01_` tests |
| REV-03, as far as the opening exchange goes: edited revision lists leave the two ends with different transcripts or a failed dial, and neither end tries another revision. That the key exchange then fails is proven with each key exchange: for pairing, by the PAIR-06 row. | `tests/opening.rs`: the `rev_03_` tests |
| REV-03 on a link connection: the key exchange that follows an edit fails | `tests/handshake.rs`: `rev_03_an_edited_revision_list_fails_the_key_exchange`. A pairing connection is proven by the PAIR-06 row. |
| PAIR-01, the Link layer: four messages on a connection of their own, each end handed the other's key and name, the invitation consumed, a PIN typed with or without hyphens and spaces | `tests/pairing.rs`: the `pair_01_` tests |
| PAIR-02, the Link layer: one live invitation, expiry at 5 minutes with supplied time, cancelling, one hub monitor per invitation | `tests/invitation.rs`: the `pair_02_` tests |
| PAIR-03, the Link layer: three counted failures use the invitation up; nothing before the relay's share counts; a concurrent run is refused and does not count; the 30-second deadline with supplied time; oversized messages | `tests/invitation.rs`: the `pair_03_` tests |
| PAIR-05: a party without the PIN gets one guess a run and never the PIN's digits | `tests/pairing.rs`: the `pair_05_` tests |
| PAIR-06 and REV-03 on a pairing connection: edited openings, reflected and spliced messages and flipped bits fail the key exchange, count and pin nothing | `tests/pairing.rs`: the `pair_06_` tests |
| PAIR-07: a hub monitor that stops after the relay checked its confirmation leaves the relay paired and itself not | `tests/pairing.rs`: `pair_07_a_hub_monitor_that_stops_at_the_end_leaves_the_relay_paired` |
| PAIR-08, the Link layer: an invitation changes nothing for a connection opened to link until a second hub monitor pairs | `tests/pairing.rs`: `pair_08_an_invitation_leaves_link_connections_alone_until_a_second_pairing` |
| SEC-01: Noise `IK` over X25519, ChaCha20-Poly1305 and SHA-256, with ML-KEM-768 added to every connection's keys; fresh ephemeral keys, so two connections share no ciphertext | `tests/handshake.rs`: the `sec_01_` tests and `sec_08_a_link_connection_gives_climon2s_frozen_bytes` |
| SEC-02: no altered, repeated or out-of-order unit is delivered, and the link ends | `tests/attacks.rs`: the `sec_02_` tests |
| SEC-03: a replayed initiation or connection links nothing and delivers nothing | `tests/attacks.rs`: the `sec_03_` tests |
| SEC-04, the opening half: a malformed, partial or late opening request is closed without a byte in reply, at 10 seconds at the latest | `tests/opening.rs`: the `sec_04_` tests |
| SEC-04, the rest: an unknown key gets only Close with "not paired", and a wrong relay learns nothing that identifies the hub monitor | `tests/attacks.rs`: the `sec_04_` tests |
| STR-02, the Link-layer parts: stream numbers rise from 1 and are never reused, a reconnect starts again from 1, the relay answers first and Stream ended is last and carries the run report | `tests/streams.rs`: the `str_02_` tests and the tests of crossing and discarding |
| STR-03: every unit is at most 16,384 bytes and one fragment of one record, control records overtake a large event, records arrive complete and in order, and each client interface record has the layout of its structure | `tests/encoding.rs` and `tests/streams.rs`: the `str_03_` tests; `tests/content_fixtures.rs`: every content fixture crosses a link to both ends exactly. |
| ADV-02, the Link-layer part: a Session carries the ID, command, arguments, working directory, depth, creation time and release, and nothing more | `tests/advertisement.rs`: the `adv_02_` tests |
| ADV-05, the Link-layer part: a remote session is the relay's pinned key and the session ID | `tests/advertisement.rs`: `adv_05_a_remote_session_is_the_relays_key_and_the_session_id` |
| REV-04: an unknown record tag ends the link and is never skipped; unknown capability tokens are ignored, and a record of a capability not in use is an unknown tag | `tests/encoding.rs`: `rev_04_an_unknown_record_tag_ends_the_link`; `tests/records.rs`: `rev_04_unknown_capability_tokens_are_ignored`; `tests/yielding.rs` |
| LIM-10, the Link-layer parts: credit counts the bytes of Event records and nothing else, the relay holds no Event past its credit, and advertisement never waits for it | `tests/credit.rs`: the `lim_10_` tests |
| LIM-12, the Link-layer parts: a per-stream breach ends only that stream; an oversized unit, a record past the ceiling, an advertisement flood and too many unprocessed stream-0 records close the link with "protocol violation" | `tests/violations.rs`: the `lim_12_` tests |
| LOSS-01: a keepalive after 5 seconds of sending nothing, a lost link after 15 seconds of receiving no unit, each unit resetting that time and unauthenticated bytes not, with the time supplied | `tests/liveness.rs`: the `loss_01_` tests |
| LOSS-01: each silence longer than keepalives allow told once, with its length, and what the thread did meanwhile | `tests/liveness.rs`: `a_keepalive_a_second_late_is_told_once_with_the_time_nothing_was_sent`, `a_long_quiet_is_told_once_when_the_next_unit_comes`, `a_link_that_ends_tells_the_silence_it_ended_in`, `a_healthy_link_tells_no_silence`; the tests of `src/doing.rs` |
| SEC-08: climon2's frozen vectors for the hybrid handshake, computed by an independent reference, and the frozen vector binding the opening exchange into the handshake | `src/noise.rs`: `sec_08_the_handshake_gives_the_module_level_frozen_vector`, `sec_08_both_ends_finish_with_the_vectors_handshake_hash`; `tests/handshake.rs`: `sec_08_a_link_connection_gives_climon2s_frozen_bytes`, `sec_08_a_bad_encapsulation_key_ends_the_connection_with_no_reply`, `sec_08_an_altered_ciphertext_fails_the_dial_on_the_payloads_tag`; `tests/ml_kem_acvp.rs`: the `sec_08_` tests, `ml-kem` against NIST's ML-KEM-768 cases; `crates/climon2-link-peers/tests/handshake_vectors.rs`: the `sec_08_` tests, the peers' handshake against the same vectors |
| SEC-08, for pairing: the published CPace vectors and climon2's frozen key schedule and pairing connection | `src/pairing/cpace.rs` and `src/pairing/keys.rs`: the `sec_08_` tests; `tests/pairing_vectors.rs` |
| REV-07: every protocol transcript of every published link revision, replayed to each end, which reproduces its recorded bytes exactly | `tests/transcripts.rs`: the `rev_07_` tests; `tests/handshake.rs` and `tests/pairing_vectors.rs`: the `rev_07_` tests, which check the transcripts hold the frozen vectors' bytes |
| LIM-14, the Link-layer parts: every Hello ceiling and every Open stream's first credit is at least 16,384 bytes, room for the largest annotations record; a Hello or Open below it is a protocol violation, and a link at the least carries a record of 16,384 bytes | `tests/credit.rs`: `lim_14_an_open_stream_gives_at_least_16384_bytes_of_credit`; `tests/records.rs` and `tests/handshake.rs`: the ceiling tests at 16,383 and 16,384 |
| HOS-06, the Link-layer part: the hub monitor may end one stream whose content breaks a rule, with Close stream, and the link carries on | `tests/violations.rs`: `hos_06_the_hub_monitor_may_end_a_stream_whose_content_breaks_a_rule` |
| HOS-05: arbitrary bytes from a recorded seed, a bounded number of cases, to every decoder; none panics or holds more than its bound | `tests/decoders.rs`: the `hos_05_` tests; `src/pairing/mod.rs`: `hos_05_a_box_of_arbitrary_bytes_never_panics` |
| ONE-04: the Link layer and every fixture in every platform's test job, Windows included | the Windows Test job's `cargo test --locked -p climon2-link` step in `.github/workflows/check.yml`, checked by `xtask/tests/workflows.rs`: `the_windows_test_job_runs_the_link_code`, which also runs `tests/content_fixtures.rs` over every content fixture; the step that runs `climon2-relay`'s tests replays every fixture's events through the relay's reader. |
| HOME-03, the Link-layer part: Hello ends with 16 bytes of monitor instance behind no length, as the documented example; the relay states zeros, which the hub monitor ignores; a Hello without the field is a protocol violation | `tests/records.rs`: the `home_03_` tests; the handshake, refusal and link transcripts, recorded again with the field |
| AUTH-04, the Link-layer part of a refusal: Close alone, with the reason the relay's admission gives, "relay full" (10) among them, and no Hello. HOME-04, the Link-layer part: the admission is asked of the key and the monitor instance the Hello states | `tests/attacks.rs`: `auth_04_a_remembered_key_is_refused_with_the_admissions_reason` and `the_admission_is_asked_once_when_the_hello_arrives`; the refusal transcripts |
