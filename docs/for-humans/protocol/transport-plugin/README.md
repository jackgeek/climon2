# Transport plugin contract

This is contract version 1: the messages climon2 and a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
exchange over the plugin's [standard streams](../TERMS.md#standard-streams).

**Status: agreed in
[#2370](https://github.com/jackgeek/climon2/issues/2370), partly implemented.**
The host's code finds and checks a plugin's files on Linux and macOS (#2388,
#2389), keeps the rules of this page, holds the `hello` exchange (#2391), sends `start` and reads `state` (#2392), at the hub end sends
`resolve` and `release` and reads `ready` (#2395), and stops, kills and
restarts a plugin (#2393). It holds a plugin's prompt, `show` or `ask`, and
answers it (#2394). It is tested against the
[transcripts](transcripts/README.md) of every message (#2397). A hub monitor
starts the plugin a relay's record names, dials the candidates it gives
(#2399) and lets its `ready` skip a wait (#2400), and a relay starts the plugin its user names (#2408). The command
`c2 monitor pair` starts one for a single pairing and draws its prompts
(#2402), a relay draws its plugin's on its screen (#2409), and a hub monitor
draws its plugins' in its links dialog (#2406). `c2 plugin check` starts an
installed plugin to test it (#2435), and with `--live` runs it with its real
provider, draws its prompts and prints what it reports (#2436); no other
program draws a prompt yet. No web monitor starts a plugin, and no release contains any
part of this. Until a release does, version 1 may still change.

**Audience:** Integrators and Contributors.

An author needs this folder, the terms it links and nothing of climon2's
source. Read this page first, then [starting and stopping](starting-and-stopping.md)
and the [rules for authors](rules.md), beside the transcript
[web.txt](transcripts/web.txt) of one whole run.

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

The ten messages of version 1 each have a page with their fields, limits,
errors and an example:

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

The other pages say what is not a message:

| Document or folder | Purpose |
|---|---|
| [files.md](files.md) | A plugin's name, its two files, the places they go and the check they must pass. |
| [metadata-file.md](metadata-file.md) | The file that says what a plugin supports, without starting it. |
| [options-file.md](options-file.md) | The user's settings for a plugin, and how they reach it. |
| [starting-and-stopping.md](starting-and-stopping.md) | How the host starts a plugin, what the user sees of it, restarts, standard error and the end. |
| [errors.md](errors.md) | The error codes, and the sentence the user sees for each and for every plugin that is not started. |
| [limits.md](limits.md) | Every limit and deadline in one place. |
| [rules.md](rules.md) | The numbered rules for authors, and which of them the host enforces. |
| [transcripts/](transcripts/README.md) | Whole exchanges between a host and a plugin, line by line, to test a plugin against. Every message shown in this folder is a line of one. |

A small example plugin with a walkthrough comes with
[#2437](https://github.com/jackgeek/climon2/issues/2437). To check a plugin you
have installed, run `c2 plugin check transport <name>`: it tests the plugin
against [some of the rules](rules.md#what-c2-plugin-check-tests). With `--live`
it then runs the plugin [with its provider](rules.md#a-live-run).

## Capabilities added since version 1

None. Each one added later is listed here with the climon2 release that first
speaks it.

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
  as they are ([standard error](starting-and-stopping.md#standard-error)).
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
- A plugin goes on reading its stdin. The host never waits for a plugin to
  read: it holds at most 1,048,576 bytes that the plugin has not yet read,
  and kills a plugin that leaves more unread, as one that
  [crashed](starting-and-stopping.md#a-crash-and-the-restart).

From a plugin, a line that breaks these rules is a protocol violation. So is
a message out of order.

## Plain text

Some of what a plugin sends is text for a person: the `message` of an
[error](errors.md) or a `state`, the `text` of a [prompt](show.md), each line
of its [stderr](starting-and-stopping.md#standard-error), and the keys,
descriptions and values of the option tables in its
[metadata file](metadata-file.md). The host makes
such text **plain** before it shows or logs it. It removes:

- every [control character](../TERMS.md#c1-and-del);
- the characters that draw nothing, such as the soft hyphen, the zero-width
  space and joiners, the Hangul fillers and the variation selectors;
- the characters that change the direction of the text around them, such as
  the [Unicode](../TERMS.md#unicode-and-utf-8) direction overrides, isolates
  and marks;
- the line and paragraph separators U+2028 and U+2029, where they are not
  [turned into a space](show.md#text).

The zero-width joiner and non-joiner, U+200D and U+200C, are removed with the
rest, although some languages are written more correctly with them. They draw
nothing themselves, and the rule has no exception so that no character a user
cannot see reaches them from a plugin. Text without them stays readable.

Each page says what else it does to its text, such as a limit on its length.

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
  request it does not have open. The one exception is before the reply to
  [`hello`](hello.md): there any line but that reply is out of order.
- From a plugin, an object that is none of the three kinds is a protocol
  violation.

A request, a notification and an answer with a result look like this. An
answer with an error is on the page about [errors](errors.md).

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
without warning, and a plugin must tolerate that. What happens when a plugin
ends without a `stop` is under
[A crash and the restart](starting-and-stopping.md#a-crash-and-the-restart).

## How the contract grows

These rules are fixed at version 1, so that a plugin written for it keeps
working:

- Both sides ignore fields they do not know.
- A request a side does not know gets the JSON-RPC error "method not found":
  the number `-32601`, with the [code](errors.md) `unsupported` in `data.code`.
  A notification it does not know is ignored.

  ```json
  {"jsonrpc":"2.0","id":4,"error":{"code":-32601,"message":"Method not found","data":{"code":"unsupported"}}}
  ```
- New behaviour is a capability. Neither side uses one that the other has not
  announced in `hello`.
- A required field that is missing is an error. It never means "any".
- The list of [error codes](errors.md) is closed, and a code a side does not
  know reads as `internal`.
- The version is a whole number, apart from climon2's release numbers. It
  rises only for a change that would break an existing plugin or host.

## Not settled here

The web role adds [two facts](state.md#the-two-facts-of-a-web-address) to each
address: who can read the traffic and who can reach the address. The sentences
the user reads for them come with the change that shows them
([#2412](https://github.com/jackgeek/climon2/issues/2412)).

The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md) say
what automated evidence shows the contract is met.
