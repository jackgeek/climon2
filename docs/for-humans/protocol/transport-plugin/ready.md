# ready

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code reads it (#2395). `c2 monitor pair` asks a plugin again once it is ready (#2402). A hub monitor starts the plugin a relay's record names (#2399), but does not act on `ready` yet.**

A [transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) at
the hub end says that candidates are ready, so that asking again is worth it.
It is a [JSON-RPC](../TERMS.md#json-rpc) notification to the host. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## When

A plugin sends `ready` when something changed that lets it answer a
[`resolve`](resolve.md) it could not answer before: a sign-in completed, or a
path came up. It may send it at any time after it has acknowledged
[`start`](start.md). A `ready` before that is a protocol violation.

Only the hub end has this message. From a plugin in the web role or at the
relay end the host ignores it once `start` is acknowledged, as it does any
notification it does not know.

## Fields

None. `ready` names no relay and offers no address. The host ignores any
`params`.

```json
{"jsonrpc":"2.0","method":"ready"}
```

## What it does

`ready` is a hint, not an answer. It ends no open `resolve`: the plugin still
answers each one. It promises the plugin no `resolve` in return.

The agreed effect is that a relay which uses this plugin, and is waiting to be
dialled again after an ordinary failure, is dialled at once. It skips that one
wait and does not shorten the waits after it. The
[hub monitor](../../../../GLOSSARY.md#monitor-links) does this with
[#2400](https://github.com/jackgeek/climon2/issues/2400).

## Related

- [`resolve`](resolve.md) is the question `ready` invites.
- The [shared rules](README.md) cover the lines, the envelope, the order of
  messages and how the contract grows.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios WIRE-08 and HOST-05.
