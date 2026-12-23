# pairing_cancel

A [web view](../../../../GLOSSARY.md#web-monitor) cancels the pairing that
its [paired browser](../../../../GLOSSARY.md#web-monitor) started. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1359](https://github.com/jackgeek/climon2/issues/1359)).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `pairing_cancel` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |

## The web monitor answers

One [`result`](result.md), whose `error` is always null.

If a pairing was cancelled, every web view of this paired browser that was
shown it then gets a [`pairing`](pairing.md) that is null and a
[`notice`](notice.md) that says it was cancelled.

## Rules

- A `result` proves that this paired browser has no pairing under way: its
  code is refused, and a browser that waited for approval is told that the
  pairing ended.
- It cancels only the pairing this paired browser started. With none of its
  own under way it does nothing, and the answer is the same. A pairing that
  another paired browser or `c2 web pair` started goes on.
- An `id` that does not rise, and a field that is missing, unknown or given
  twice, close the socket with code 4007. Nothing is cancelled.

## Example

```text
-> {"type":"pairing_cancel","id":3}
<- {"type":"result","id":3,"error":null}
<- {"type":"pairing","pairing":null}
<- {"type":"notice","text":"No browser was paired: it was cancelled."}
```
