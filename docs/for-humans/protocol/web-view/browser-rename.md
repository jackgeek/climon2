# browser_rename

A web view gives one
[paired browser](../../../../GLOSSARY.md#web-monitor) a new name. The browser
may be its own.
See the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and
the [technical terms](../TERMS.md).

**Status: implemented
([#1356](https://github.com/jackgeek/climon2/issues/1356)).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `browser_rename` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `browser` | text | The [browser ID](../../../../GLOSSARY.md#web-monitor) of the browser to rename. |
| `name` | text | Its new name. |

## The web monitor answers

First it changes the name in the file of paired browsers. Then it sends one
[`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the browser is renamed. Otherwise `code` and `text`, as the rules below say. |

## Rules

- A `result` without an error proves that the file holds the new name. The
  [`browsers`](browsers.md) message with that name follows it, to every
  [web view](../../../../GLOSSARY.md#web-monitor).
- The name is kept without its control characters and without the spaces
  around it, and is cut to 64 [bytes](../TERMS.md#byte) between two
  characters. The `browsers` message says the name as it is kept.
- A browser that is paired at more than one address has one browser ID, and
  is renamed at every one of them.
- Two browsers may have the same name. Their browser IDs tell them apart.
- Nothing else of the pairing changes: its key, its address, when it was
  paired and when it was last used stay. Nobody is disconnected.
- `invalid`: nothing of the name is left once it is cleaned, and `text` says
  so. Nobody is renamed.
- `gone`, with a null `text`: no paired browser has that browser ID. Any text
  that is no browser ID gets this answer too. Nobody is renamed.
- `unavailable`: the file of paired browsers could not be changed, and `text`
  says why. Nobody is renamed.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with code 4007. Nothing is
  changed.

## Example

A web view renames another browser, then asks for an empty name, then names a
browser that is not paired.

```text
-> {"type":"browser_rename","id":1,"browser":"5f2c91ab","name":"Desk"}
<- {"type":"result","id":1,"error":null}
-> {"type":"browser_rename","id":2,"browser":"5f2c91ab","name":" "}
<- {"type":"result","id":2,"error":{"code":"invalid","text":"A name needs at least one character that can be shown."}}
-> {"type":"browser_rename","id":3,"browser":"00000000","name":"Desk"}
<- {"type":"result","id":3,"error":{"code":"gone","text":null}}
```
