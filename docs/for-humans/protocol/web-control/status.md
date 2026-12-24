# status

A command asks the [web monitor](../../../../GLOSSARY.md#web-monitor) where
it runs and how full it is. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1413](https://github.com/jackgeek/climon2/issues/1413)), without two parts:
whether notifications are on and which push hosts were refused
([#1420](https://github.com/jackgeek/climon2/issues/1420)), and whether a
transport is up, which comes with the transport plugins
([#895](https://github.com/jackgeek/climon2/issues/895)). `c2 web status`
sends it.**

## The command sends

Allowed once, after the [opening](hello.md), in place of any other command,
from a command of the web monitor's own build.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `status` |

## The web monitor answers

One message, and ends the connection:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `status` |
| `pid` | number | The web monitor's process ID. |
| `since` | number | When it started, in seconds since the Unix epoch. |
| `port` | number | The port it listens on. |
| `addresses` | list of objects | Each address it is served at: `localhost` first, then the listed ones, then those the transport reported. |
| `transport` | text | The transport it was started with: `none`, or a plugin's name. |
| `web_views` | number | The [web views](../../../../GLOSSARY.md#web-monitor) that are open now. |
| `web_views_most` | number | The most there can be: 16. |
| `paired_browsers` | number or null | The [paired browsers](../../../../GLOSSARY.md#web-monitor). Null when their file cannot be read. |
| `paired_browsers_most` | number | The most there can be: 32. |

An object of `addresses`:

| Field | Type | Meaning |
|---|---|---|
| `address` | text | The address. |
| `transport` | text or null | The transport that reported it. Null for `localhost` and for a listed address. |
| `reads` | text, object or null | Who can read its traffic, as the transport reported it: `"devices"` for the user's own devices only, or `{"provider":"…"}` with the provider's name. Null when it is not known. |
| `reach` | text or null | Who can reach it, as the transport reported it: `gated` when the provider lets in only whom the user allowed, `open` when anyone who knows it can. Null when it is not known. |

## Rules

- A web view counts from its `hello` until its socket is closed. A pairing
  counts until it is revoked or its days without use are over.
- The answer changes nothing, and nobody is disconnected.
- What `reads` and `reach` say is the transport's word. The web monitor
  cannot check it.
- `c2 web status` finds the socket through `web/state.json`. When that file
  is missing, or nobody listens at the socket, no web monitor runs. The same
  holds when the answer has another `pid` or `since` than the file: it is
  then the web monitor of another climon2 home that shares the
  [runtime directory](../../../../GLOSSARY.md#sessions).
- It waits 5 seconds for the answer. With no answer, one that is not as
  described here, a web monitor of another build, or a `web/state.json` that
  cannot be read, it is not known whether a web monitor runs. The command
  then prints no status, stops nothing and ends with the
  [climon2 error code](../../../../GLOSSARY.md#installation).
- `c2 web status -j` prints the fields of the answer, with `running` in the
  place of `type`.
- A `status` from a command of another build, one with another field or with
  a field twice, and one that is not the first message after the opening
  close the connection.

## Example

```text
-> {"type":"hello","build":"9f31c2d07a4be815"}
<- {"type":"hello","build":"9f31c2d07a4be815","version":"0.4.0"}
-> {"type":"status"}
<- {"addresses":[{"address":"http://localhost:7280","reach":null,"reads":null,"transport":null}],"paired_browsers":1,"paired_browsers_most":32,"pid":41873,"port":7280,"since":1797980585,"transport":"none","type":"status","web_views":2,"web_views_most":16}
```
