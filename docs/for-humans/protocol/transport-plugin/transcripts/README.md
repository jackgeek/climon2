# Transcripts of contract version 1

Each file here is a [protocol transcript](../../../../../GLOSSARY.md#testing):
one whole exchange between a host and a
[transport plugin](../../../../../GLOSSARY.md#protocol-and-plugin-concepts),
from `hello` to the plugin's exit, with every line each side writes. Use them
to see a conversation from end to end, and to test a plugin without climon2.

**Status: recorded and replayed to the host's code
([#2397](https://github.com/jackgeek/climon2/issues/2397)). The replay of an
example plugin is
[#2437](https://github.com/jackgeek/climon2/issues/2437).** No release
contains contract version 1 yet, so these files may still change. From the
first release that does, they never change: a later contract version adds
files of its own.

**Audience:** Integrators and Contributors.

The [shared rules](../README.md) introduce the words used here, and the
[technical terms](../../TERMS.md) define the rest.

## The files

Start with the first three: each is a whole, ordinary run. The plugin in
every file is called `example` and supports both roles and both ends.

| File | What it shows |
|---|---|
| [web.txt](web.txt) | A whole run in the web role. |
| [hub.txt](hub.txt) | A whole run at the hub end, with one `resolve` and its `release`. |
| [relay.txt](relay.txt) | A whole run at the relay end. |
| [hello-unsupported-version.txt](hello-unsupported-version.txt) | A plugin that knows none of the versions offered. |
| [start-bad-options.txt](start-bad-options.txt) | A plugin that refuses an option it does not know. |
| [states.txt](states.txt) | Each of the five states, and options of several types. |
| [relay-addresses.txt](relay-addresses.txt) | Both kinds of address from the relay end. |
| [resolve-candidates.txt](resolve-candidates.txt) | Two relays asked about together and answered out of order, a new handle after `release`, and an answer with no candidates. |
| [resolve-not-ready.txt](resolve-not-ready.txt) | `not-ready`, then `ready`, then candidates under the same handle. |
| [resolve-errors.txt](resolve-errors.txt) | The other errors a plugin answers `resolve` with. |
| [show-answered.txt](show-answered.txt) | A `show` the user dismisses. |
| [show-cancelled.txt](show-cancelled.txt) | A `show` the user backs out of. |
| [show-withdrawn.txt](show-withdrawn.txt) | A `show` the plugin withdraws with `prompt-done`. |
| [ask-answered.txt](ask-answered.txt) | An `ask` the user answers. |
| [ask-cancelled.txt](ask-cancelled.txt) | An `ask` the user backs out of. |
| [ask-withdrawn.txt](ask-withdrawn.txt) | An `ask` the plugin withdraws with `prompt-done`. |
| [prompt-second.txt](prompt-second.txt) | A second prompt while one is open. |
| [prompt-unsupported.txt](prompt-unsupported.txt) | A prompt to a host with nowhere to show one. |
| [prompt-invalid.txt](prompt-invalid.txt) | An `ask` without a field it must have. |
| [unknown-messages.txt](unknown-messages.txt) | A notification and a request that the contract does not define. |

## The form of a file

A file is [UTF-8](../../TERMS.md#unicode-and-utf-8) text in lines that end
with one line feed. The first line is `# Contract version 1: ` and the file's
name without `.txt`. Each line is one of these, and the lines are in the order
in which things happen:

| Line | Meaning |
|---|---|
| `# <text>` | A remark for the reader. |
| `handle <value>` | A value the host draws at random. See [The handle](#the-handle). |
| `host sends <message>` | The host writes the message, and a line feed, to the plugin's [stdin](../../TERMS.md#standard-streams). |
| `plugin sends <message>` | The plugin writes the message, and a line feed, to its stdout. |
| `host does <act>` | Something happens in climon2 that the plugin did not cause. The plugin sees only the lines that follow. |
| `host closes` | The host closes the plugin's stdin. |
| `plugin closes` | The plugin exits, which closes its stdout. |

`<message>` is everything after `sends ` and one space, to the end of the
line. It is the [JSON](../../TERMS.md#json) object to the byte.

The acts are:

| Act | What happens |
|---|---|
| `resolve` | climon2 is about to dial the relay whose address and label the next line carries. |
| `release` | The relay whose handle the next line carries needs its path no longer. |
| `dismiss` | The user dismisses the open `show`. |
| `answer` | The user gives the open `ask` the line that the next line carries. |
| `back-out` | The user backs out of the open prompt. |
| `cannot-prompt` | This host has nowhere to show a prompt. |
| `stop` | The transport is no longer wanted. |

A `host sends` line with no act before it is the host's own next step, or its
answer to what the plugin sent. No file shows a deadline: a replay needs no
clock.

## Replaying a file to a plugin

1. Start the plugin with the role and options you find in the file's `hello`
   and `start`. They reach it only as those two messages.
2. Take the lines in order. For `host sends`, write the message and a line
   feed to the plugin. For `plugin sends`, read one line from the plugin and
   compare it. For `host closes`, close the plugin's stdin. For
   `plugin closes`, check that the plugin exits.
3. Skip every other line.

A plugin that is right can still differ from a file. The contract does not fix
the order of an object's fields, the spacing, or what a plugin reports and
when. A plugin of your own therefore compares the meaning of a line, not its
bytes, and only where it would do what the file shows. climon2's own host is
held to its lines byte for byte.

No plugin may count on the order of fields it receives, which holds for the
keys of `options` too.

## The handle

The `relay` value in [`resolve`](../resolve.md) and
[`release`](../release.md) is drawn by the host at random, so no two runs have
the same one. A file writes a value recorded once, and lists each in a
`handle` line, in the order the host first uses them.

- **Replaying to a plugin** needs nothing special: send the recorded value.
- **Replaying to a host**, put the first handle it draws in place of the first
  one listed, and so on. From then on the host must use that one wherever the
  file has the recorded one, and nowhere else.

## The ids

The host's ids are fixed by [the envelope](../README.md#the-envelope): it
counts up from 1, so a replay compares them as they are. A plugin chooses the
ids of its own requests. A file's are examples, and the host answers under
whatever id it was sent.
