# toast_blocked

A [web view](../../../../GLOSSARY.md#web-monitor) has no clear spot for its
[toast](../../../../GLOSSARY.md#status-and-attention). See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1399](https://github.com/jackgeek/climon2/issues/1399)).**

## The web view sends

When every place a toast may go covers a confirmation, a field in use or the
control under a finger, and when a toast that shows has no such place any more.
While [Snapshot mode](../../../../crates/climon2-web/README.md#snapshot-mode)
is on, for every toast but an [announcement](toast.md#announcements).
It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `toast_blocked` |
| `toast` | whole number from 0 | The `id` of the [`toast`](toast.md). |

## The web monitor answers

Nothing at once. When no other web view has room for the toast either, a
`toast` that is null follows.

## Rules

- The toast goes on in every other web view. One web view without room delays
  nobody else.
- While the toast is still the one of the last `toast` message, this web view
  may show what is left of it as soon as it has room, and says so with
  [`toast_shown`](toast-shown.md).
- Once no web view it is for has room, the toast goes back to the front of the
  queue and later shows for its whole time, with another `id`.
- This web view is sent no new toast on its own account until its next
  [`report`](report.md), but for an [announcement](toast.md#announcements).
  One that had no spot for an announcement is sent neither. When it has room
  again and nothing else to report, it sends its last report once more.
- About a toast that is not the one this web view is to show now, it changes
  nothing. That toast can be over by the time the message arrives.
- A field that is missing, unknown, given twice or of another type, and a
  message before [`hello`](hello.md), close the socket with code 4007.

## Example

```text
<- {"type":"toast","toast":{"id":7,"kind":"notice",…,"remaining_ms":3000}}
-> {"type":"toast_blocked","toast":7}
<- {"type":"toast","toast":null}
-> {"type":"report",…}
<- {"type":"toast","toast":{"id":8,"kind":"notice",…,"remaining_ms":3000}}
```
