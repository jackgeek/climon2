# Transport plugin contract

This is contract version 1: the messages climon2 and a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
exchange over the plugin's [standard streams](../TERMS.md#standard-streams).

**Status: agreed in
[#2370](https://github.com/jackgeek/climon2/issues/2370), partly implemented.**
The host's code keeps the rules of this page, holds the `hello` exchange
(#2391), sends `start` and reads `state` (#2392), at the hub end sends
`resolve` and `release` and reads `ready` (#2395), and stops, kills and
restarts a plugin (#2393). It holds a plugin's prompt, `show` or `ask`, and
answers it (#2394). It is tested against the
[transcripts](transcripts/README.md) of every message (#2397). No climon2 program
starts a plugin or draws a prompt yet, and no release contains any part of
this. Until a release does, version 1 may still change.

**Audience:** Integrators and Contributors.

## Shared terms

Use the [overview](../README.md), the
[domain glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md) alongside every page. The words below are used
on every page of this folder.

- The **host** is the climon2 program that starts a plugin and talks to it: a
  [monitor](../../../../GLOSSARY.md#sessions), the
  [web monitor](../../../../GLOSSARY.md#web-monitor) or a
  [relay](../../../../GLOSSARY.md#monitor-links). Elsewhere in climon2 the
  word means the user's outer terminal; it never does in this folder.
- The **provider** is the outside service a plugin drives, such as Tailscale.
- A plugin process serves one role: the
  [web role](../../../../GLOSSARY.md#protocol-and-plugin-concepts) or the
  [link role](../../../../GLOSSARY.md#protocol-and-plugin-concepts). In the
  link role it serves one **end**: the hub end, beside a
  [hub monitor](../../../../GLOSSARY.md#monitor-links), or the relay end,
  beside a relay.
- A **candidate** is a host name or [IP](../TERMS.md#tcpip) address, with a
  port, that a plugin at the hub end offers the hub monitor to dial.
- A **capability** is a named piece of behaviour that a side announces before
  the other may use it.
- A **protocol violation** is a plugin's breach of this contract that makes
  the host kill it at once and treat it as crashed.

## Contents

Each message gets a page in the change that implements it, with its fields,
limits, errors and an example. A message without a link has no page yet. The
messages of version 1 are:

| Message | Kind | Direction | Purpose |
|---|---|---|---|
| [`hello`](hello.md) | Request | Host -> plugin | Agree the contract version, the role and end, and each side's capabilities. |
| [`start`](start.md) | Request | Host -> plugin | Hand over the user's options and, except at the hub end, the port to make reachable. |
| [`state`](state.md) | Notification | Plugin -> host | Say how the transport is doing and, except at the hub end, at which addresses. |
| [`resolve`](resolve.md) | Request | Host -> plugin, hub end | Ask for candidates for one relay. |
| [`release`](release.md) | Notification | Host -> plugin, hub end | Say that one relay's path is no longer needed. |
| [`ready`](ready.md) | Notification | Plugin -> host, hub end | Say that candidates are ready, so the host may ask at once. |
| [`show`](show.md) | Request | Plugin -> host | Show the user a message, such as a sign-in address. |
| [`ask`](ask.md) | Request | Plugin -> host | Ask the user for one line of text. |
| [`prompt-done`](prompt-done.md) | Notification | Plugin -> host | Withdraw the open `show` or `ask`. |
| [`stop`](stop.md) | Notification | Host -> plugin | Take everything down and exit. |

No capability has been added since version 1 was agreed.

| Folder | Purpose |
|---|---|
| [transcripts/](transcripts/README.md) | Whole exchanges between a host and a plugin, line by line, to test a plugin against. Every example in this folder is a line of one. |

## What a plugin does and does not do

A plugin sets up a path and reports where it leads. It never carries
[session](../../../../GLOSSARY.md#sessions) traffic, and nothing it says
decides who gets in. The host keeps the web monitor's pairing and checks, and
the keys and handshake of a
[monitor link](../../../../GLOSSARY.md#monitor-links). The contract has no
message for an identity a provider reports.

A plugin is not [sandboxed](../TERMS.md#sandboxing): it runs as the user.
[ADR 0028](../../../adr/0028-transport-plugins-are-separate-programs.md)
records the trust rules and why a plugin is a separate program.

## Messages on the wire

- The plugin reads messages from stdin and writes them to stdout. stdout
  carries nothing else: a stray line of text there is a protocol violation.
  stderr is for diagnostics, which the host keeps in its log and never shows
  as they are ([Standard error](#standard-error)).
- Messages are [JSON lines](../TERMS.md#json-lines): one object in
  [UTF-8](../TERMS.md#unicode-and-utf-8) on one line, ended by a single line
  feed ([byte](../TERMS.md#byte) `0a`).
- A line is at most 65,536 bytes, its line feed included.
- No other raw byte below `20` may appear, which rules out a carriage return.
  A byte-order mark is not allowed either. This holds on Windows too, where
  some languages write a carriage return unless told not to.
- Each message is a [JSON-RPC](../TERMS.md#json-rpc) 2.0 request, response or
  notification. Ids are integers. Batches are not allowed.
- Both sides send requests. Either may have several waiting for an answer, and
  answers may come in any order.

From a plugin, a line that breaks these rules is a protocol violation. So is
a message out of order.

## The envelope

Every line is one JSON object whose field `jsonrpc` is the string `"2.0"`. Its
other fields say which of three kinds it is:

| Kind | Fields |
|---|---|
| Request | `id`, `method`, and `params` where the message carries any. |
| Notification | `method`, and `params` where the message carries any. No `id`. |
| Answer | `id`, and either `result` or `error`, never both. |

- `method` is the message's name as a string, such as `"hello"`.
- `id` is an integer from -9,223,372,036,854,775,808 to
  9,223,372,036,854,775,807, written without a fraction or an exponent. A
  string and `null` are not ids. Each side numbers its own requests. The host
  counts up from 1.
- An answer carries the `id` of its request. The host ignores an answer to a
  request it does not have open.
- From a plugin, an object that is none of the three kinds is a protocol
  violation.

A request, a notification and an answer with a result look like this. An
answer with an error is shown under [Errors](#errors).

```json
{"jsonrpc":"2.0","id":1,"method":"hello","params":{"versions":[1],"role":"web","capabilities":[]}}
{"jsonrpc":"2.0","method":"stop"}
{"jsonrpc":"2.0","id":1,"result":{"version":1,"name":"example","web":true,"link":["hub","relay"],"capabilities":[]}}
```

## Order

1. The host sends `hello`, which has no side effects. The plugin sends nothing
   before its reply.
2. The plugin picks one of the versions offered. If it knows none of them, it
   answers with the error `unsupported-version` and exits. The host stops a
   plugin that has not replied within 10 seconds.
3. The host sends `start`, which the plugin must acknowledge within 10
   seconds. Until it has, the plugin sends no `state`, `show`, `ask` or
   `ready`, and the host sends no `resolve`. The acknowledgement proves only
   that the plugin accepted its options. The transport comes up afterwards,
   with no deadline.
4. `state` says how the transport is doing from then on. Each one replaces the
   last.
5. The host sends [`stop`](stop.md) and closes stdin. After `stop` it reads
   nothing more. It waits 5 seconds for the plugin to exit, then kills it and
   everything it started.

Stdin closing alone also means stop. The host may kill a plugin at any time
without warning, and a plugin must tolerate that.

## A crash and the restart

A plugin has had a **good start** once it has acknowledged `start`. What
happens when its process ends without a `stop` depends on whether it had one.

- **A protocol violation** makes the host kill the plugin at once, with every
  process it started. It gets no `stop` and no time. The host then treats it
  as a plugin that crashed.
- **A crash** is a plugin that closes its stdout, as a process that exits
  does. The host kills whatever the plugin started and left behind.
- **After a good start** the host starts the plugin again. Meanwhile it shows
  the state `Restarting`, with `it exited unexpectedly` or
  `it broke the contract`, until the new process has acknowledged `start`.
  The new process is a fresh one: it gets `hello` and `start` again, with the
  same options, and nothing the old process said is kept. At the hub end an
  open `resolve` ends without candidates when the old process ends, and the
  new process is asked under new handles.
- **Before a good start** the plugin is `Not loaded`, with the same sentence,
  and is not started again until it is next wanted. This holds at a first
  start and at a restart alike.

The host waits before each restart. The delay is 1 second after the first
crash and doubles with each crash that follows, up to 60 seconds: 1, 2, 4, 8,
16, 32, 60, 60. It is counted from the moment the host sees the crash. Once a
plugin has stayed up for 60 seconds after a good start, the delay after its
next crash is 1 second again.

Before every restart the host makes the same checks as before a first start:
the plugin's files, its metadata file and its options. A plugin that fails
one, and a restarted plugin that the host refuses at `hello` or `start`, is
`Not loaded`, and the restarts end there.

An established [monitor link](../../../../GLOSSARY.md#monitor-links) or web
monitor session is not cut by any of this. A plugin's crash costs only what
the plugin itself contributed.

## Standard error

A plugin writes diagnostics to stderr as lines of text. The host reads them
from the first message until it kills the plugin, and keeps them only for its
own log:

- every [control character](../TERMS.md#c1-and-del) is removed, so a line
  cannot move a cursor or change a colour where the log is read;
- a line feed ends a line, and an empty line is not kept;
- the first 500 bytes of a line are kept, and bytes that are not UTF-8 read
  as U+FFFD;
- at most 65,536 bytes of lines are kept from one plugin process. What it
  writes after them is dropped.

No surface shows a plugin's stderr: not a state line, a notice or a prompt.
Text for the user goes in an error's `message`, and nothing a user must act
on belongs on stderr. A plugin must not write a secret there.

## Errors

Every error carries one code from a closed list: `unsupported-version`,
`unsupported`, `bad-options`, `not-signed-in`, `provider-missing`,
`provider-error`, `not-ready`, `cancelled` or `internal`. The host acts only
on the code, and reads one it does not know as `internal`. The error's message
is text for the user, which the host shows in quotes after a sentence of its
own.

An error is an answer whose `error` field is an object:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `code` | Integer | Yes | The number JSON-RPC requires. The host does not read it. Send `-32601` for "method not found" and `-32000` for anything else. |
| `message` | String | Yes | Text for the user. The host removes its control characters, turns each `"` into `'` and keeps its first 500 characters. An empty message is not shown. |
| `data.code` | String | Yes | The code from the closed list. Without one the host reads `internal`. |

```json
{"jsonrpc":"2.0","id":7,"error":{"code":-32000,"message":"service returned 503","data":{"code":"provider-error"}}}
```

A `code` and `message` in a [`state`](state.md) notice are read the same way.

The host has one sentence of its own for each code, and shows the plugin's
message in quotes after it:

| Code | The host's sentence |
|---|---|
| `unsupported-version` | `it speaks no contract version this climon2 speaks` |
| `unsupported` | `it does not support this` |
| `bad-options` | `its options in transport-<name>.toml were not accepted` |
| `not-signed-in` | `sign-in was refused for this relay` |
| `provider-missing` | `the program it drives is missing or too old` |
| `provider-error` | `its provider reported a fault` |
| `not-ready` | `not ready yet` |
| `internal`, or a code the host does not know | `the plugin failed` |
| `cancelled` | None: it is the host's own answer to a plugin's [prompt](show.md#errors). From a plugin it shows as `internal` does. |

```text
its provider reported a fault; the plugin says "service returned 503"
```

The plugin's message can hold no `"` of its own once the host has read it, so
it never passes for climon2's words.

## How the contract grows

These rules are fixed at version 1, so that a plugin written for it keeps
working:

- Both sides ignore fields they do not know.
- A request a side does not know gets the JSON-RPC error "method not found",
  which carries the code `unsupported`. A notification it does not know is
  ignored.

  ```json
  {"jsonrpc":"2.0","id":4,"error":{"code":-32601,"message":"Method not found","data":{"code":"unsupported"}}}
  ```
- New behaviour is a capability. Neither side uses one that the other has not
  announced in `hello`.
- A required field that is missing is an error. It never means "any".
- The version is a whole number, apart from climon2's release numbers. It
  rises only for a change that would break an existing plugin or host.

## Not settled here

The names of the fields inside each message are chosen with that message's
page. The messages with a link under [Contents](#contents) have theirs. The two facts the web role adds to an `up` notice, who can read the
traffic and who can reach the address, get their fields with the change that
shows them ([#2412](https://github.com/jackgeek/climon2/issues/2412)).

The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md) say
what automated evidence shows the contract is met.
