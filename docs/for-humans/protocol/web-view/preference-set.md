# preference_set

A web view changes one of the [preferences](preferences.md) that every
[web view](../../../../GLOSSARY.md#web-monitor) shares. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1345](https://github.com/jackgeek/climon2/issues/1345)).**

## The web view sends

At any time after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `preference_set` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `name` | text | The preference: a field of [`preferences`](preferences.md) other than `type`. |
| `value` | as that field | Its new value. |

## The web monitor answers

One [`result`](result.md), a text message with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the choice is saved. Otherwise `code`, which is `not_saved`, and `text`, which says why. |

Then every web view, this one too, gets the new
[`preferences`](preferences.md), unless the value was already so.

## Rules

- With `not_saved` the choice applies all the same, in every web view, until
  the web monitor stops. Sending the same value again tries to save it again.
  The web view that sent it is also shown a [`toast`](toast.md) that says so.
- A `result` without an error proves that the choice is in the file. A choice
  that was saved already is not written again.
- `key_row` must name each of its keys and buttons once, and hold the
  Sessions button and the Settings button.
- A `name` that is no preference, a `value` its field may not have, an `id`
  that does not rise, and a field that is missing, unknown or given twice
  close the socket with code 4007. Nothing is changed or written.
- The web monitor reads nothing more from a web view until it has taken the
  `result` of its last request. Requests may still be sent without waiting:
  they are answered in order.

## Example

```text
-> {"type":"preference_set","id":1,"name":"sidebar","value":"closed"}
<- {"type":"result","id":1,"error":null}
<- {"type":"preferences","sidebar":"closed",…}
-> {"type":"preference_set","id":2,"name":"bell","value":true}
<- {"type":"result","id":2,"error":{"code":"not_saved",
    "text":"Permission denied (os error 13)"}}
<- {"type":"preferences","bell":true,"sidebar":"closed",…}
```
