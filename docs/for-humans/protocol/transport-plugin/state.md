# state

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code reads it (#2392). A hub monitor starts the plugin a relay's record names (#2399), and a relay the one its user names (#2408); no web monitor starts one yet. The relay shows its plugin's state on its dashboard (#2408), and a monitor in its links dialog and in `c2 monitor list` (#2404). `c2 plugin check --live` prints each one (#2436). The host's code reads the two facts of a web address (#2420), and only that command shows them yet (#2412).**

A [transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)'s
notice of how its transport is doing: a [JSON-RPC](../TERMS.md#json-rpc)
notification to the host. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

## When

A plugin sends `state` whenever its transport's state or addresses change,
from the moment it has acknowledged [`start`](start.md). A `state` before
that acknowledgement is a protocol violation.

Each notice replaces the last one whole: the host keeps one, whatever number a
plugin sends. A plugin that has sent none yet is shown as `Starting`. When a
plugin exits or is [stopped](stop.md), what it last said goes with it,
addresses included. A plugin [restarted after a crash](starting-and-stopping.md#a-crash-and-the-restart)
starts again from `Starting`.

## Fields

| Field | Type | Required | Meaning |
|---|---|---|---|
| `state` | String | Yes | `starting`, `sign-in-needed`, `up`, `retrying` or `failed`. |
| `addresses` | Array of objects | No | With `up`, in the web role and at the relay end: where the transport is reachable. At most 4. Absent means none. |
| `code` | String | With `failed` | A code from the [closed list](errors.md#the-codes). Optional with `retrying`. |
| `message` | String | No | With `failed` or `retrying`, beside a `code`: text for the user, treated as an [error's message](errors.md#what-the-user-reads) is. |

```json
{"jsonrpc":"2.0","method":"state","params":{"state":"up","addresses":[{"origin":"https://my-pc.tail1234.ts.net","reads":"devices","reach":"gated"}]}}
{"jsonrpc":"2.0","method":"state","params":{"state":"retrying","code":"provider-error","message":"service returned 503"}}
```

## The states

| State | Meaning | What the host shows |
|---|---|---|
| `starting` | Started, and the transport is not yet up. | `Starting` |
| `sign-in-needed` | The whole plugin waits for the user to sign in to its provider. | `Sign-in needed` |
| `up` | The transport works. | `Up` |
| `retrying` | The transport is not up, and the plugin goes on trying. | `Retrying`, and with a `code` the [sentence for it](errors.md#the-codes). |
| `failed` | The transport is not up, and the plugin has given up. | `Failed`, and the sentence for its `code`. |

Two [rules for authors](rules.md#states-and-codes) decide which to report:

- A sign-in the whole plugin needs is the state `sign-in-needed`, never an
  error code. The plugin stays in it until the sign-in exists.
- A provider program that is missing or too old is `retrying` with the code
  `provider-missing`. The plugin checks again by itself, so that installing
  the program needs no restart.

How the host reads the rest:

- A `failed` without a `code`, or with one the host does not know, reads as
  `internal`.
- A `retrying` without a `code` shows no sentence, and its `message` is not
  shown.
- With any other state, `code` and `message` are ignored. A plugin may
  still send a `message` with `sign-in-needed`, as climon2's own `tailscale`
  plugin does while a machine waits to be approved. The user does not read it
  there: a plugin that wants them to know why it waits says so in a
  [`show`](show.md).
- A notice whose `state` is missing, not a string or not one of the five is
  ignored whole, as a notification the host does not know is. What the plugin
  said last stays.

## Addresses

Each entry of `addresses` is an object in the one shape its role has.

| Role or end | Fields | Meaning |
|---|---|---|
| Web role | `origin`, and beside it `reads`, `provider` and `reach` | A web address: where a browser reaches the web monitor, and [two facts](#the-two-facts-of-a-web-address) about it. |
| Relay end | `host` and `port` | Somewhere a [hub monitor](../../../../GLOSSARY.md#monitor-links) can dial as it is. |
| Relay end | `transport` | A [transport address](../../../../GLOSSARY.md#protocol-and-plugin-concepts), which only the same plugin at the hub end can turn into somewhere to dial. |
| Hub end | None | A hub-end plugin reports no addresses. The host never reads `addresses` there. |

```json
{"jsonrpc":"2.0","method":"state","params":{"state":"up","addresses":[{"host":"relay.example","port":7420},{"transport":"tunnel-7f3a.euw"}]}}
```

The shapes the host accepts:

| Value | Shape |
|---|---|
| `origin` | An `https` [origin](../TERMS.md#origin) with a host name and an optional port, and nothing more: `https://`, a host name, and optionally `:` and a port from 1 to 65535. No path, not even `/`, no query and no user information. The host keeps the name in lower case and leaves out port 443. |
| `host` | A DNS name or an [IP](../TERMS.md#tcpip) literal, at most 253 characters. A name is labels of 1 to 63 [ASCII](../TERMS.md#ascii) letters, digits and hyphens, with a dot between them and none at either end. An IPv6 literal is written without brackets and without a zone. Loopback is allowed. |
| `port` | An integer from 1 to 65535, written as a JSON number without a fraction. |
| `transport` | 1 to 255 printable ASCII characters, none of them a space. |

A host name in `origin` has the shape of a DNS name in `host`.

- The host reads the first 4 entries, in the plugin's order, and nothing
  after them.
- An entry outside its shape is dropped, and the host shows
  `it reported an address climon2 cannot use` beside the state until the next
  notice. It is not a protocol violation: the plugin keeps running, and the
  other addresses of the notice stay.
- An entry with a `transport` field is read as a transport address, and its
  `host` and `port` are not looked at.
- An entry of another role's shape is outside the shape.
- `addresses` that is not an array reads as absent.

### The two facts of a web address

A web address says who can read the traffic and who can reach the address, so
that the user is told before they rely on it. Each address has facts of its
own.

| Field | Type | Required | Value | Meaning |
|---|---|---|---|---|
| `reads` | String | No | `devices` | Only the user's own devices can read the traffic. |
| | | | `provider` | The provider can read and change everything sent through the address. |
| `provider` | String | With `reads` as `provider` | A name | The provider's name, for the user to read. |
| `reach` | String | No | `gated` | The provider lets in only the people the user allowed. |
| | | | `open` | Anyone who knows the address can reach it. |

```json
{"jsonrpc":"2.0","method":"state","params":{"state":"up","addresses":[{"origin":"https://my-pc.example.net","reads":"provider","provider":"Example Tunnels","reach":"open"}]}}
```

- Report what is in force, not what an option asked for.
- A fact that is missing, is not a string or has a value the host does not
  know is not known, and the host never guesses it from the other fact. The
  user is to be told the worst of it: that a third party can read and change
  the traffic, or that anyone who knows the address can reach it.
- No fact makes an address unusable, and one that is not known leaves the
  other as it is.
- The host makes `provider` [plain](README.md#plain-text) and keeps its first
  40 characters. With `reads` as `provider` and no name that can be shown, the
  provider reads the traffic and is unnamed. With any other `reads` the field
  is ignored.
- The facts are the plugin's word. The host does not test them, and nothing
  it protects depends on them: whoever reaches the web monitor still needs a
  paired browser.
- At the relay end the host reads none of these fields.

Agreed for the web role, and coming with
[#2411](https://github.com/jackgeek/climon2/issues/2411): while a plugin is
`retrying`, the web monitor goes on accepting browsers at the addresses it
last reported. It stops when a new `up` leaves an address out, and when the
plugin reports `failed` or exits.

An address in `up` tells the host where the transport leads. It proves
nothing about who can reach it, and the host does not test it.

## Related

- [`start`](start.md) comes before the first `state`.
- The [shared rules](README.md) cover the lines, the envelope and how the
  contract grows, and [errors](errors.md) the codes.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios WIRE-06, WIRE-08 and WIRE-10.
