# release

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code sends it (#2395). A hub monitor starts the plugin a relay's record names (#2399); no relay or web monitor starts one yet.**

The host tells a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) at
the hub end that one [relay](../../../../GLOSSARY.md#monitor-links)'s path is
no longer needed. It is a [JSON-RPC](../TERMS.md#json-rpc) notification. See
the [overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## When

The host sends `release` once for each path, at any time after the
[`resolve`](resolve.md) that began it. The path was held until then, while the
relay was linked and after late answers and errors too. The relay may have been
disconnected, forgotten or given another transport. The host does not say
which.

A `resolve` for the relay may still be open. The host then ignores its answer,
and the plugin need not send one.

When that was the last relay to use the plugin, [`stop`](stop.md) may follow at
once. A host that ends does not send `release` for each path first. When it is
told to stop, or its stdin closes, a plugin takes down every path.

## Fields

| Field | Type | Required | Meaning |
|---|---|---|---|
| `relay` | String | Yes | The handle the `resolve` requests for this relay carried. |

```json
{"jsonrpc":"2.0","method":"release","params":{"relay":"5f0c9a3e71d2b846"}}
```

The plugin takes down what it started for that relay alone, and forgets the
handle. A plugin that started nothing for it has nothing to do. If the relay is
wanted again, the next `resolve` carries a new handle.

As a notification it has no answer, so the host does not learn whether the
path is down.

## Related

- [`resolve`](resolve.md) begins a path and describes the handle.
- The [shared rules](README.md) cover the lines, the envelope and how the
  contract grows.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenario WIRE-07.
