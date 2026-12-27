# resolve

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code sends it and reads the answer (#2395). A hub monitor asks the plugin a relay's record names at every redial pass and dials its candidates (#2399). `c2 monitor pair --transport` asks the plugin the user names, for the one pairing, and writes its name into the relay's record (#2402). `c2 plugin check --live --address` asks about one address and prints the answer (#2436).**

The host's question to a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) at
the hub end: where can this [relay](../../../../GLOSSARY.md#monitor-links) be
dialled? It is a [JSON-RPC](../TERMS.md#json-rpc) request, and the plugin
answers with candidates. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

## When

The host sends `resolve` only at the hub end, and only once the plugin has
acknowledged [`start`](start.md). It sends it whatever the plugin's last
[`state`](state.md) said.

The host keeps no candidates. It asks again each time it is about to dial the
relay.

The host never has two `resolve` requests open for one relay. Requests for
different relays may be open together, and the plugin may answer them in any
order.

## Request

| Field | Type | Required | Meaning |
|---|---|---|---|
| `relay` | String | Yes | The relay's handle: 16 lower-case hexadecimal digits today. Compare it whole and read nothing into it. |
| `address` | String | Yes | The relay's address as the [hub monitor](../../../../GLOSSARY.md#monitor-links) has it stored, unchanged: a host and port such as `my-pc:7420`, a [transport address](../../../../GLOSSARY.md#protocol-and-plugin-concepts), or whatever form the plugin's own guide asks its user to type, such as `me@buildbox:7222`. |
| `label` | String | Yes | The user's name for the relay, or its `address` while it has no name yet, as when it is first paired with. It is for messages to the user. It can change between two requests and is not unique to one relay over time. |

```json
{"jsonrpc":"2.0","id":3,"method":"resolve","params":{"relay":"5f0c9a3e71d2b846","address":"tunnel-7f3a.euw","label":"build box"}}
```

`resolve` carries nothing else of the relay. The plugin is never given the
relay's key, a link's identifier, a PIN, an invitation or anything a
[monitor link](../../../../GLOSSARY.md#monitor-links) carries.

## The handle and the path

What a plugin sets up to reach one relay, such as a tunnel process, is that
relay's **path**.

- The host draws the handle at random. It is not derived from the relay's key
  and says nothing about the relay.
- A handle belongs to one plugin process. The same relay has another handle in
  another process, so a plugin never stores one.
- The path is held from the first `resolve` that names a handle until the
  [`release`](release.md) that names it. Every `resolve` for the relay in
  between carries the same handle. After `release` the host never uses that
  handle again.
- A path is for one stored address. When the user edits the relay's address,
  the host releases the path before it asks again, under a new handle.
- A plugin keeps the path up in between, with no further request, while the
  relay is linked too. It may start a path again when the next `resolve` finds
  it down.

## Answer

| Field | Type | Required | Meaning |
|---|---|---|---|
| `candidates` | Array of objects | Yes | Where the relay can be dialled, best first. At most 4. Empty means nowhere. |

Each candidate has a `host` and a `port`, in the
[shapes `state` describes](state.md#addresses): a DNS name or an
[IP](../TERMS.md#tcpip) literal, loopback included, and a port from 1 to
65535.

```json
{"jsonrpc":"2.0","id":3,"result":{"candidates":[{"host":"100.64.0.7","port":7420},{"host":"my-pc.tail1234.ts.net","port":7420}]}}
```

How the host reads them:

- It reads the first 4 entries, in the plugin's order, and nothing after them.
- An entry outside its shape is dropped, and the good ones stay. This is not a
  protocol violation. The agreed sentence for the user is
  `it reported an address climon2 cannot use`, as for an address in
  [`state`](state.md#addresses).
- A result with no `candidates`, or one that is not an array, reads as the
  error `internal`.

A candidate is only somewhere to dial. Whatever answers there must still
complete the monitor link's handshake with the key the hub monitor has pinned
for the relay. Nothing in an answer can replace that.

## Errors

A plugin that cannot answer yet says so at once with `not-ready`, and sends
[`ready`](ready.md) when it can. It does not hold the request open.

| Code | When |
|---|---|
| `not-ready` | The provider is not up, the user has not signed in, or this relay's path is still coming up. |
| `not-signed-in` | A login of this one relay's own was refused. A sign-in the whole plugin needs is the state `sign-in-needed`, and `resolve` answers `not-ready` meanwhile. |
| `unsupported` | The address is not one this plugin can use. |
| Any other | As the [closed list](errors.md#the-codes) says. |

```json
{"jsonrpc":"2.0","id":3,"error":{"code":-32000,"message":"","data":{"code":"not-ready"}}}
```

An error never counts against the plugin, which keeps running.

## The 30 seconds

The plugin has 30 seconds to answer. After that the host counts the plugin as
offering nothing this time.

- The host discards an answer that comes later. It does not keep its
  candidates for the next request.
- The path stays held until `release`. Being late does not release it.
- There is no message that cancels a `resolve`. Once the 30 seconds are over,
  that request is no longer open, and the host may send another for the same
  relay. The new one replaces it, and the plugin need not answer the old one.
- The host may stop waiting sooner by sending `release`. It ignores an answer
  that comes after that.

An answer proves only what the plugin says. The host does not test a candidate
before it dials it.

## Related

- [`release`](release.md) ends a relay's path, and [`ready`](ready.md) asks
  the host to try again.
- The [shared rules](README.md) cover the lines, the envelope and how the
  contract grows, and [errors](errors.md) the codes.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios WIRE-07, WIRE-10 and TLK-01.
