# stop

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code sends it and keeps its deadline (#2393). A hub monitor starts the plugin a relay's record names (#2399), and a relay the one its user names (#2408); no web monitor starts one yet. `c2 monitor pair` starts one for a single pairing (#2402), and `c2 plugin check` an installed one to test it (#2435).**

The host's last message to a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts): a
[JSON-RPC](../TERMS.md#json-rpc) notification that tells it to take
everything down and exit. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

## When

The host sends `stop` at most once to a plugin process, at any point after
[`hello`](hello.md):

- when the transport is no longer wanted, or the host itself exits;
- when the host does not go on with the plugin: it refused the reply to
  `hello` or the answer to [`start`](start.md), or one of them did not come in
  time.

Straight after `stop` the host closes the plugin's
[stdin](../TERMS.md#standard-streams). It writes nothing after `stop`.

A plugin that [breaks the contract or crashes](starting-and-stopping.md#a-crash-and-the-restart)
gets no `stop`: the host kills it at once.

## Fields

`stop` carries nothing. It has no `params` and, as a notification, no answer.

```json
{"jsonrpc":"2.0","method":"stop"}
```

## What the plugin does

On `stop` a plugin takes down everything it started, such as a provider's
program or a tunnel, and exits. A transport the provider itself owns, which
the plugin never started, stays up.

Stdin closing means the same as `stop`, with or without the message before
it. A host that is killed sends no `stop`, so the closing of stdin is the
only notice a plugin can count on. A plugin must act on it wherever it is,
even before it has replied to `hello`.

## What the host does next

- **It reads nothing more.** From `stop` on the host acts on nothing the
  plugin writes to stdout. A [`state`](state.md) is not kept, a `show` or an
  `ask` is not answered, an answer to an open request is dropped, and a line
  that would have been a protocol violation is dropped too. What the plugin
  last reported goes at once, addresses included. At the hub end every open
  [`resolve`](resolve.md) ends without candidates, and the host sends no
  [`release`](release.md): `stop` covers every path.
- **It waits 5 seconds** for the plugin to
  [exit](starting-and-stopping.md#a-crash-and-the-restart). A plugin that
  closes its stdout counts as one that exited.
- **It then ends everything the plugin started.** When the plugin has exited,
  or at 5 seconds if it has not, the host kills the plugin and every process
  it started and left behind. A plugin that exits in time is not made to wait
  for the 5 seconds.

The plugin's stderr is still read for the host's log until the kill.

Being sent `stop` proves nothing to a plugin about why. The host does not say
whether the user turned the transport off or the host is exiting.

## A kill without warning

The host may kill a plugin and everything it started at any time, with no
`stop` and no closed stdin first. A plugin must tolerate that: it keeps no
state that a kill leaves broken for its next start.

## Related

- [`hello`](hello.md) and [`start`](start.md) say when the host does not go
  on with a plugin.
- [Starting and stopping](starting-and-stopping.md) covers what happens after
  a crash, and stderr.
- The [shared rules](README.md) cover the lines and the envelope.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios WIRE-08, WIRE-11 and HST-04.
