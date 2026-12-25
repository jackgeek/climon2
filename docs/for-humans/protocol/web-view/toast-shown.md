# toast_shown

A [web view](../../../../GLOSSARY.md#web-monitor) shows its
[toast](../../../../GLOSSARY.md#status-and-attention) in full. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1399](https://github.com/jackgeek/climon2/issues/1399)).**

## The web view sends

Once the toast is fully drawn where its user can see it, also when only a part
of its time is left. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `toast_shown` |
| `toast` | whole number from 0 | The `id` of the [`toast`](toast.md). |

## The web monitor answers

Nothing.

## Rules

- The first `toast_shown` of any web view starts the toast's three seconds, for
  every web view.
- From then until it is over, dismissed or blocked, the toast is in the way of
  the session that this web view shows: the session does not count as viewed.
- About a toast that is not the one this web view is to show now, it changes
  nothing. That toast can be over by the time the message arrives.
- A field that is missing, unknown, given twice or of another type, and a
  message before [`hello`](hello.md), close the socket with code 4007.

## Example

```text
<- {"type":"toast","toast":{"id":7,"kind":"notice",…,"remaining_ms":3000}}
-> {"type":"toast_shown","toast":7}
```
