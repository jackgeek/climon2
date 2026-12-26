# start

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code sends it and judges the answer (#2392). No climon2 program starts a plugin yet.**

The host's second message to a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts): a
[JSON-RPC](../TERMS.md#json-rpc) request that hands over the user's options
and, except at the hub end, the port to make reachable. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## When

The host sends `start` once, as soon as it has accepted the reply to
[`hello`](hello.md). It sends it in every role and at both ends.

Until the plugin has acknowledged `start`, it sends no
[`state`](state.md), `show`, `ask` or `ready`. Any of them before the
acknowledgement is a protocol violation. The host sends no `resolve` before
it either.

## Request

| Field | Type | Required | Meaning |
|---|---|---|---|
| `port` | Integer | In the web role and at the relay end | The [TCP](../TERMS.md#tcpip) port to make reachable, from 1 to 65535. In the web role it is the port the [web monitor](../../../../GLOSSARY.md#web-monitor) listens on, on this machine only. At the relay end it is the port the [relay](../../../../GLOSSARY.md#monitor-links) listens on. Absent at the hub end. |
| `options` | Object | Yes | The user's [options file](../../../../GLOSSARY.md#protocol-and-plugin-concepts) for this plugin, whole, as one [JSON](../TERMS.md#json) object. Empty when there is no file. |

```json
{"jsonrpc":"2.0","id":2,"method":"start","params":{"port":8080,"options":{"allow_emails":["ada@example.com"],"public":false}}}
```

At the hub end the request carries the options and nothing else:

```json
{"jsonrpc":"2.0","id":2,"method":"start","params":{"options":{}}}
```

`start` carries nothing else of the host: no setting of climon2's own, no
key, and nothing of any session.

## The options

The options file is `transport-<name>.toml` in the
[climon2 home](../../../../GLOSSARY.md#installation), written by the user in
[TOML](../TERMS.md#toml). climon2 never creates or changes it. A plugin never
reads the file itself: `options` is its only source.

- Each table becomes an object, each array an array, and each string, boolean
  and number the same value in JSON. Keys are in no promised order.
- The host does not read into the options and checks them against nothing.
  The plugin is their only judge.
- The host reads every options file once, when the host itself starts. Every
  `start` it sends afterwards, to a restarted plugin too, carries what it read
  then. An edit takes effect when the monitor, web monitor or relay is next
  started.
- A file within its size limit always fits in the one line of `start`.

The host does not start the plugin at all, and shows it as `Not loaded` with
`its options in transport-<name>.toml were not accepted`, when the file:

- is larger than 16,384 bytes;
- cannot be read, or is not valid TOML;
- holds a value JSON cannot carry exactly: a date or a time, `nan`, `inf`, or
  a whole number beyond 9,007,199,254,740,992 either side of zero.

The host shows the same when it cannot list the climon2 home to look for
options files.

## Answer

The plugin acknowledges with any result. The host reads nothing in it; send
an empty object.

```json
{"jsonrpc":"2.0","id":2,"result":{}}
```

The plugin acknowledges within 10 seconds. It does not wait for its transport:
the acknowledgement says only that the plugin accepted its options. The
transport comes up afterwards, with no deadline, and the plugin reports it in
`state`.

A plugin that does not accept its options answers with the error
`bad-options`. These rules bind every plugin's options:

- An option the plugin does not know is refused with `bad-options`, and the
  message names the key. An option can widen who reaches the transport, so a
  mistyped one must not be ignored.
- An option's name, type and meaning never change.
- An option is never dropped. One the plugin stops using is still accepted and
  ignored, unless ignoring it could leave the transport more open than the
  user wrote. Such an option keeps working, or the plugin refuses to start
  while it is set.

```json
{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"unknown option allow_emials","data":{"code":"bad-options"}}}
```

## What the host does with the answer

After an acknowledgement the plugin is loaded. The host shows its state as
`Starting` until a `state` says otherwise, and sets no deadline.

Otherwise the host [stops](stop.md) the plugin and shows it as `Not loaded`,
with a warning and one sentence of its own. It does not try again until the
plugin is next wanted.

| The answer | The host's sentence |
|---|---|
| Has not come within 10 seconds of `start`. | `it did not answer within 10 seconds` |
| Is the error `bad-options`. | `its options in transport-<name>.toml were not accepted` |
| Is any other error. | The [sentence for its code](README.md#errors). |

A plugin that exits before it acknowledges is `Not loaded` too, with
`it exited unexpectedly`. When the error has a message, the host adds it in
quotes after its own sentence:

```text
its options in transport-ngrok.toml were not accepted; the plugin says "unknown option allow_emials"
```

An acknowledgement proves that the plugin took its options. It does not prove
that the transport is up, or that it ever will be.

## Related

- [`hello`](hello.md) comes before `start`, and [`state`](state.md) after it.
- The [shared rules](README.md) cover the lines, the envelope, the errors and
  how the contract grows.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios WIRE-05, WIRE-08 and PLG-08.
