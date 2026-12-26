# toast_dismissed

The user of a [web view](../../../../GLOSSARY.md#web-monitor) dismissed its
[toast](../../../../GLOSSARY.md#status-and-attention). See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1399](https://github.com/jackgeek/climon2/issues/1399)).**

## The web view sends

When the user closes the toast, or taps it. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `toast_dismissed` |
| `toast` | whole number from 0 | The `id` of the [`toast`](toast.md). |

## The web monitor answers

The next `toast`, or one that is null, for every web view that had it.

## Rules

- A dismissal removes the toast in every web view. It acknowledges nothing: a
  session that needs attention still does. A
  [notification](notification.md) of the same event that is still held is
  not sent.
- A tap on a toast about a session goes to that session. The web view sends
  [`session_select`](session-select.md) after this message.
- It counts as a use of the web view, as a request does.
- About a toast that is not the one this web view is to show now, it changes
  nothing. That toast can be over by the time the message arrives.
- A field that is missing, unknown, given twice or of another type, and a
  message before [`hello`](hello.md), close the socket with code 4007.

## Example

```text
-> {"type":"toast_dismissed","toast":7}
-> {"type":"session_select","id":9,"session":"0b7c…"}
<- {"type":"result","id":9,"error":null}
<- {"type":"toast","toast":null}
```
