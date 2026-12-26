# Limits and deadlines

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code keeps every one, except the shown length of an option's description, which comes with [#2390](https://github.com/jackgeek/climon2/issues/2390).**

Every size, count and time of contract version 1, and what happens past it. A
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
cannot change one, and neither can the user. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md), which introduce the
words used here.

## Deadlines

| What | Time | When it is over |
|---|---|---|
| Reply to [`hello`](hello.md) | 10 seconds | The host stops the plugin, which is `Not loaded`. |
| Acknowledge [`start`](start.md) | 10 seconds | The same. |
| Answer a [`resolve`](resolve.md#the-30-seconds) | 30 seconds | The plugin offers nothing this time. A later answer is discarded, and the path stays held. |
| Exit after [`stop`](stop.md) | 5 seconds | The host kills the plugin and everything it started. |
| First [restart](starting-and-stopping.md#a-crash-and-the-restart) after a crash | 1 second | The host starts the plugin again. Each further delay is twice the last. |
| Longest delay before a restart | 60 seconds | The delay grows no further. |
| Time up after which the delay starts over | 60 seconds | The next crash is again followed by the first delay. |

The host sets no deadline for the transport to come up, and none for the user
to answer a [prompt](show.md#no-deadline).

## Messages

| What | Limit | Past it |
|---|---|---|
| One line, its line feed included | 65,536 [bytes](../TERMS.md#byte) | Protocol violation. |
| What the host has written and the plugin has [not yet read](README.md#messages-on-the-wire) | 1,048,576 bytes | The host kills the plugin, as one that crashed. |
| What the host takes from stdout or stderr in one read | 32,768 bytes | The rest stays in the pipe until the host reads again. |
| An `id` | A signed 64-bit integer | Protocol violation. |
| `message` of an [error](errors.md#what-the-user-reads) or a `state` | 500 characters | The rest is cut. |
| [Addresses](state.md#addresses) in one `state` | 4 | The rest are not read. |
| [Candidates](resolve.md#answer) in one answer | 4 | The rest are not read. |
| A `host` | 253 characters | The entry is dropped. |
| One label of a DNS name in it | 63 characters | The entry is dropped. |
| A `port` | 1 to 65535 | The entry is dropped. |
| A transport address | 255 characters | The entry is dropped. |

A side may have any number of requests open, with two exceptions: one prompt
for each plugin, and one `resolve` for each relay.

## Prompts

| What | Limit | Past it |
|---|---|---|
| Prompts open at once | 1 | The second gets the error `not-ready`. |
| `text`, as the host keeps it | 1,000 characters | The prompt is refused with `internal`. |
| `url` of a [`show`](show.md) | 2,048 characters | The same. |
| `code` of a `show` | 64 characters | The same. |
| `answer` to an [`ask`](ask.md) | 4,096 characters | The host takes no longer line from the user. |

## Files

| What | Limit | Past it |
|---|---|---|
| A plugin's [name](files.md#the-name) | 32 characters | It is no plugin's name. |
| The [metadata file](metadata-file.md) | 16,384 bytes | The plugin is `Not loaded`. |
| The [options file](options-file.md) | 16,384 bytes | The plugin is `Not loaded`. |
| A whole number in the options file, either side of zero | 9,007,199,254,740,992 | The plugin is `Not loaded`. |
| An option's `description` | 500 characters | The rest is not shown. |

## Standard error

| What | Limit | Past it |
|---|---|---|
| One line of [stderr](starting-and-stopping.md#standard-error) | 500 bytes | The rest of the line is dropped. |
| Lines kept from one plugin process | 65,536 bytes | Nothing more is kept. |

A plugin that is [restarted after a crash](starting-and-stopping.md#standard-error)
does not get the 65,536 bytes anew: its new process has what the last one
left of them. It has all of them again once one of its processes has stayed
up 60 seconds after a good start and has then crashed. So what is kept from
a plugin that keeps crashing grows by at most 65,536 bytes for every 60
seconds that one of its processes stayed up.

## Related

- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios WIRE-02, WIRE-05 to WIRE-07, WIRE-10 to WIRE-13
  and PRM-01.
