# ready

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code reads it (#2395). `c2 monitor pair` asks a plugin again once it is ready (#2402), and a hub monitor acts on it for the relays whose records name the plugin (#2400). `c2 plugin check --live` prints it and asks again (#2436).**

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

Its one effect is on when the
[hub monitor](../../../../GLOSSARY.md#monitor-links) dials. A relay which uses
this plugin, and is waiting to be dialled again after an ordinary failure, is
dialled at once: the plugin is asked again, and what it answers is dialled as
always. This skips that one wait. The waits after it are as long as they would
have been.

A `ready` sent while the relay is being dialled is kept: if that attempt fails,
the wait after it is the one skipped. So a sign-in that completes while the
monitor tries the stored address is not missed. It is kept from the moment the
monitor asks its `resolve` for that attempt; an earlier one asks for what that
`resolve` already does. If the attempt links, it is dropped.

`ready` does nothing:

- for a relay that uses another plugin, or none;
- while the relay is linked;
- while the relay is dialled only once a minute, because it answered that it
  is busy, on hold or otherwise refuses this monitor;
- until the moment a wait it skipped would have ended. So a plugin cannot
  have a relay dialled without end: however often it sends `ready`, the
  monitor makes at most one attempt more for each such wait.

Send `ready` once, when `resolve` would now be answered. One that did nothing
costs the relay no more than the wait it is already in, which its user's
settings bound.

## Related

- [`resolve`](resolve.md) is the question `ready` invites.
- The [shared rules](README.md) cover the lines, the envelope, the order of
  messages and how the contract grows.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios WIRE-08, TLK-06, HOST-04 and HOST-05.
