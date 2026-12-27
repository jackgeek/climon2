# Technical terms

This reference explains protocol vocabulary. The [domain glossary](../../../GLOSSARY.md)
owns climon2 concepts such as [sessions](../../../GLOSSARY.md),
[controllers](../../../GLOSSARY.md), [restoration](../../../GLOSSARY.md), and
[readiness](../../../GLOSSARY.md).
The [protocol overview](README.md) owns wire rules and limits; definitions here
do not add protocol requirements.

## ADR

An architecture decision record: a document explaining a design decision and
the alternatives considered.

## AEAD

Authenticated encryption with associated data: encryption that also proves
the message, and some unencrypted data sent with it, were not altered.
ChaCha20-Poly1305 is one such scheme. It adds a 16-byte authentication tag to
each message.

## API

An application programming interface: the operations and data contract exposed
to a caller. A public native API also requires an agreed binary interface.

## ASCII

American Standard Code for Information Interchange, a seven-bit character encoding.

## Backpressure

Slowing a sender when the receiver cannot keep up, so pending data stays bounded.
It is not permission to silently drop required messages.

## base64url

A way to write [bytes](#byte) as letters, digits, `-` and `_`, defined in
RFC 4648. climon2 writes it without the trailing `=` padding.

## Baseline

The required common protocol behavior that compatible participants agree to
support. Optional [extensions](../../../GLOSSARY.md#protocol-and-plugin-concepts)
add behavior without redefining that common contract.

## BEL

The terminal bell control [byte](#byte), hexadecimal `07`. A future
[attention](../../../GLOSSARY.md#status-and-attention) [plugin](../../../GLOSSARY.md#protocol-and-plugin-concepts)
could observe it; that plugin strategy is not specified by this reference.
The monitor emits its own [toast bell](monitor-host/bell.md) ([#115](https://github.com/jackgeek/climon2/issues/115)),
independently of session-output forwarding.

## Big endian

An integer encoding that puts its most significant byte first.
For example, the four bytes `00 00 00 0f` encode the decimal number 15.

## Bracketed paste

A terminal mode that a program asks for, so that it can tell pasted text from
typed text. While it is on, each paste comes between two markers:
`ESC [ 200 ~` before it and `ESC [ 201 ~` after it.

## Byte

A unit of eight bits, with a value from 0 through 255.
A byte count is not a character count.

## C ABI

The C application binary interface: the calling convention and binary data
layout used to call functions across a native-library seam.

## C0

The control-byte range `00` through `1f`. Several key chords can have the same
encoding in a legacy terminal; their spelling does not make them distinguishable.

## C1 and DEL

DEL is the control character U+007F. C1 is the control range U+0080 through
U+009F. With [C0](#c0) they make up Unicode's control characters.

## Canonical decimal string

An [unsigned integer](#unsigned-integer) written as decimal digits in one unambiguous form:
`"0"` or a nonzero digit followed by digits, without a sign, spaces, or leading
zeros. Each interface specifies its permitted range separately.

## Communication handle

An [opaque](#opaque-handle) per-instance library handle through which the
[monitor](../../../GLOSSARY.md#sessions) submits work
and drains deliveries. It is distinct from the independent shutdown control
handle; thread safety does not allow concurrent instance destruction.

## Connection generation

The identity distinguishing successive [daemon](../../../GLOSSARY.md#sessions)
connection attempts for a [session](../../../GLOSSARY.md#sessions), including fresh
[client](../../../GLOSSARY.md#sessions) instances during passive recovery.
It is separate from [request IDs](#request-id),
[control periods](../../../GLOSSARY.md#attachment-and-control),
[restoration IDs](../../../GLOSSARY.md#protocol-and-plugin-concepts),
and attention-episode identities.

## Discriminator

A field or code identifying which message variant is being sent.

## CPace

A key exchange in which two ends that share only a short password, such as a
PIN, agree on a strong secret key. The password never crosses the wire, and
an eavesdropper gets nothing to test guesses against: each guess needs a new
live attempt. CPace is the balanced password-authenticated key exchange
selected by the Crypto Forum Research Group. ristretto255 is the
mathematical group this project runs it in.

## Display cell

One column position in a terminal grid. Wide characters span cells; combining
characters can share a cell. Byte or character offsets are not cell offsets.

## Dynamic loader

The operating-system component that maps a shared library into a running
process and connects its symbols: [glibc](#glibc)'s on Linux, dyld on macOS,
the Windows loader on Windows. `dlopen` asks it to load a library on Unix,
`LoadLibraryExW` on Windows.

## Counter

An increasing identifier or sequence value. Its range, representation and
scope belong to the owning interface; it is not a timestamp or a retry key.

## Geometry

A terminal's size in columns and rows, distinct from pixel dimensions.
Representable values do not determine operational sizing or clamping policy.

## Availability

Whether an interface can supply a value, distinct from a supported value being
unset or empty. The owning interface specifies its explicit representation.

## ECDSA

A digital signature scheme on an elliptic curve. The holder of a private key
signs, and anyone with the matching public key can check the signature but not
make one.

## ELF

Executable and Linkable Format: the binary format of Linux executables and
shared libraries. Its header records the target architecture.

## Envelope

The outer structure that identifies a message and carries shared fields.
It is distinct from the message-specific [payload](#payload) and the client
[startup envelope](../../../GLOSSARY.md#sessions).

## Event

A message that reports information without asking for a [response](#response).

## EOF

End of file: the end of a byte stream. EOF alone does not explain whether
a client [detached](../../../GLOSSARY.md#attachment-and-control) successfully or completed cleanup.

## FIFO

First in, first out: records leave a queue in the order they entered it.

## Frame

A length-delimited unit on a communication channel.
A logical message can use several frames, and a read can contain part of a frame.

## Function table

An agreed layout of function pointers through which a caller uses one revision
of a native-library interface.

## FSM

A finite state machine: a set of states and the event-driven transitions
between them.

## glibc

The GNU C Library: the standard C library and [dynamic loader](#dynamic-loader)
of Ubuntu and most other Linux distributions.

## GUID

A globally unique identifier. A climon2 [session ID](../../../GLOSSARY.md#protocol-and-plugin-concepts)
is a GUID, not a process ID.

## HKDF

A standard way to derive several independent keys from one secret, defined in
RFC 5869. Each derived key is named by an info string.

## HMAC

A keyed checksum, defined in RFC 2104. Only a holder of the key can produce
or check it, so a correct HMAC proves the sender knows the key.

## High-water mark

The greatest locally accepted request ID in one instance's lifetime for the
monitor-client contract. Rejected submissions do not advance it. Strictly
increasing IDs detect reuse without storing all past IDs.

## Idempotency key

An identifier that an explicitly defined retry mechanism uses to recognize
the same logical operation. A request ID alone does not supply that mechanism
or promise exactly-once execution.

## Indeterminate outcome

An outcome that cannot be established after communication fails.
It is neither confirmed success nor proof that nothing happened.

## Interception seam

A defined place where a plugin can observe or transform terminal traffic or
structured messages. It is not an unchecked bypass of protocol validation.

## I/O

Input/output: reading or writing data to another resource, such as a socket.

## JSON

JavaScript Object Notation, a text format for objects, arrays, strings, numbers,
booleans, and null. JSON wire examples in this reference show message bodies,
not their length prefixes or type bytes.

## TOML

[Tom's Obvious Minimal Language](https://toml.io/en/v1.0.0), a text format of
tables and key-value pairs with `#` comments. It is used for local startup
configuration and the monitor's saved files, not daemon wire bodies.

## Kitty keyboard protocol

A terminal keyboard encoding, first from the kitty terminal, that reports keys
legacy encoding cannot tell apart, such as `Ctrl+Shift+S` from `Ctrl+S` or
Escape from Alt. A program asks for it with `CSI ? u`, switches it on by
pushing flags with `CSI > <flags> u` and off by popping them with `CSI < u`;
flag 1 is "disambiguate". See the
[specification](https://sw.kovidgoyal.net/kitty/keyboard-protocol/).

## Mach-O and slices

Mach-O is the binary format of macOS executables and libraries. A universal
file holds one Mach-O slice per architecture, and the
[dynamic loader](#dynamic-loader) uses the slice for the running process's
architecture.

## MiB

A mebibyte: 1,048,576 bytes. This unit is distinct from a decimal megabyte.

## ML-KEM

The Module-Lattice-Based Key-Encapsulation Mechanism of FIPS 203: a way for
two ends to agree a secret that is believed to resist a quantum computer. One
end makes a key pair and sends its encapsulation key. The other end uses that
key to make a shared secret and a ciphertext, and sends the ciphertext. The
first end recovers the same secret from the ciphertext. ML-KEM-768 is the
middle of its three parameter sets.

## Monotonic clock

A clock for measuring elapsed time that does not go backwards when wall-clock
time is corrected. Inactivity deadlines use this clock, not [UTC](#utc) timestamps.

## Namespaced name

A name scoped to avoid collisions with names owned by other extensions.
`org.example.attention` illustrates an extension name; the exact naming
grammar and registration policy are still unspecified.

## Native path

A filesystem path represented without losing platform-native data, including
non-[UTF-8](#unicode-and-utf-8) bytes on Unix or native code units on Windows.

## Noise

The Noise Protocol Framework: a family of key-exchange handshakes followed by
an encrypted transport. A pattern name such as `IK` says which long-term keys
each end knows beforehand and when each key is sent. X25519 is the
Diffie-Hellman function used here, with 32-byte public keys. The hybrid
forward secrecy extension adds a key encapsulation mechanism to a pattern,
marked by `hfs` after the pattern name, so that the keys depend on both
exchanges.

## NUL

The zero-valued byte. It terminates traditional C strings but is ordinary data
in a length-delimited binary buffer.

## Opaque handle

An identifier for library-owned state whose internal representation a caller
must not inspect. Its interface specifies validity, permitted uses, and release.

## OSC

Operating System Command, a terminal escape-sequence family.
An OSC terminal sequence is not itself a structured plugin protocol message.
OSC 7501 is the Program Status Protocol; OSC 133 marks shell prompts and
commands. The core interpretation and notification/progress relay, which the
session daemon and client library implement ([#92](https://github.com/jackgeek/climon2/issues/92), [#98](https://github.com/jackgeek/climon2/issues/98)), are
specified by the [session-status revision](../behaviour/session-status.md), not a plugin
decoder contract.

## Passkey

A sign-in key kept by a device or password manager and used through the
browser's WebAuthn interface, after the device has checked its user, for
example by fingerprint. It works only at the host name it was made for.

## Passkey structures

What a browser's WebAuthn interface returns when a device makes a
[passkey](#passkey), as the Web Authentication standard of the W3C names
them:

- The **relying party** is the site a passkey is made for, named by its host
  name alone, such as `localhost` or `buildbox.example.net`.
- The **credential ID** is the bytes a device knows one passkey by. It is not
  a secret.
- The **client data** is a [JSON](#json) object the browser writes: what was
  done, the challenge it was done for, and the address of the page.
- The **authenticator data** is a fixed layout of bytes the device writes: a
  hash of the relying party, a byte of flags, and for a new passkey its
  credential ID and public key. Two of the flags say that the device's user
  was present and that the device **verified its user**, for example by a
  fingerprint or the device's PIN.
- The **attestation object** wraps the authenticator data, with a statement
  of which make of device wrote it, or none. It is written in **CBOR**, a
  binary form of the kind of data JSON holds (RFC 8949).
- A **COSE key** is a public key written as a CBOR map (RFC 9052). **ES256**
  is its name for [ECDSA](#ecdsa) on the curve P-256 with SHA-256.

## Payload

The content carried by a message or operation, distinct from its routing and
correlation metadata.

## PE

Portable Executable: the binary format of Windows executables and DLLs. Its
header records the target machine.

## Pollable notification descriptor

A library-owned operating-system notification resource that the monitor can
include in its event wait. Readiness signals possible drain progress or stream
closure, not the number of records. The interface drain operation, not direct
descriptor [I/O](#io), consumes deliveries and manages notification state.

## Primary device attributes

The query `CSI c`, which every terminal answers. Sent after other queries, its
reply shows that the terminal has answered everything before it that it is
going to answer.

## Pseudo-terminal (PTY)

An operating-system terminal pair connecting a session daemon to its command.
It is distinct from the user's [host](../../../GLOSSARY.md#sessions) terminal and a daemon socket.

## QUIC

A secure transport with multiple streams. It provides ordered bytes within a
stream, but not ordering between streams. It is outside the current monitor plan.
See [RFC 9000](https://www.rfc-editor.org/rfc/rfc9000.html#section-2).

## Request

A message asking another participant to perform an operation.

## RDP

Remote Desktop Protocol. “RDP-like” describes interactive remote presentation
and input, not use of that protocol or a compatibility claim.

## RPATH and RUNPATH

Directory lists stored in a Linux shared library that tell the
[dynamic loader](#dynamic-loader) where to search for the libraries it depends on.

## Request ID

An identifier matching a [request](#request) with its response in a conversation.
It is distinct from a control period, restoration ID, and [idempotency key](#idempotency-key).

## Response

A message reporting the outcome of a request.

## Sandboxing

Restricting what executing code can access or change.
The future plugin system's isolation model is not specified by this reference.

## Schema

The permitted structure, fields, types, and values of a message.

## SHA-256 and SHA-512

Standard cryptographic hash functions with 32-byte and 64-byte outputs.

## Soname

A name stored in a Linux shared library that identifies it to the
[dynamic loader](#dynamic-loader). The loader can treat libraries with the same
soname as one library.

## Standard streams

Stdin, stdout, and stderr are a process's standard input, output, and diagnostic
streams.

## Synchronized update

A span of terminal output that an application brackets with the
synchronized-output mode (DEC private mode 2026) so the terminal shows it as
one coherent frame: output inside the span is held until the application ends
it.

## Title stack

A host terminal's stack of saved window and icon titles. `ESC [ 22 ; 0 t`
pushes the current titles on it and `ESC [ 23 ; 0 t` pops them back; these
are xterm's window-manipulation sequences, and a host without the stack
ignores both. The monitor uses it to give the host its own
[title](monitor-host/title.md) back at exit.

## Toast

A brief on-screen notification. The monitor's
[attention mechanics](../behaviour/session-status.md#titles-and-notifications) specify
when notifications occur, and the
[selector specification](../behaviour/monitor/selector.md#toasts-and-bell) how they
look; the monitor shows them ([#115](https://github.com/jackgeek/climon2/issues/115)).

## TCP/IP

Transmission Control Protocol / Internet Protocol: networking protocols that
can carry an ordered byte stream between hosts. Selecting this carrier alone
does not specify routing, authentication, or application multiplexing.

## TUI

A terminal user interface, drawn as terminal text and cells rather than native
graphical widgets. A [TUI fixture](../../../GLOSSARY.md#testing) is a test program,
not the monitor itself.

## UID

A user identifier assigned by the operating system. Same-UID peer checks are
part of the current local socket deployment, not a remote authentication scheme.

## Web Push

The standard by which a server sends a message to a browser that is not
running a page: the server hands the message, encrypted to the browser, to a
relay that the browser's vendor runs, and the relay delivers it. Defined in
RFC 8030, with the encryption in RFC 8291 and the sender's identification in
RFC 8292.

## WebSocket

A browser-compatible bidirectional transport over a network connection.
It can carry forwarded terminal traffic without loading a native client
library in the browser.

## UI

User interface: a program's user-facing presentation and controls.

## Unicode and UTF-8

Unicode represents text, including non-Latin writing and emoji.
UTF-8 encodes Unicode text as bytes; one character may require several bytes.
Arbitrary terminal bytes need not be valid UTF-8.

## Unicode scalar value

One Unicode character number other than a surrogate: the unit
[UTF-8](#unicode-and-utf-8) encodes, in one to four bytes. Counting scalar
values counts characters, not bytes or display cells.

## Unsigned integer

A whole number that cannot be negative. Its bit width determines the largest
representable value.

## UTC

Coordinated Universal Time, used for externally reported status-change
timestamps. A UTC timestamp is not an implicit unique identifier or a
monotonic elapsed-time measurement.
