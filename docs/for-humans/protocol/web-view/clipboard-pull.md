# clipboard_pull

A web view asks for the
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) of a session:
the text that a program in the session last copied. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented in the web monitor
([#1411](https://github.com/jackgeek/climon2/issues/1411)) and in the page
([#1412](https://github.com/jackgeek/climon2/issues/1412)), whose command
sends it and writes the device's clipboard.**

## The web view sends

When the user of a [web view](../../../../GLOSSARY.md#web-monitor) runs the
command **Copy session clipboard**, and at no other time. It is one text
message that holds a [JSON](../TERMS.md#json) object with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `clipboard_pull` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `session` | text | The session reference of any session that is listed. The web view need not show it or control it. |

## The web monitor answers

The whole copy as text, in one or more [`part`](part.md) messages with the
same `id`, and then one [`result`](result.md). When there is no copy for the
web view there is no part, and the `result` says why. The `result` holds
exactly `type`, `id` and `error`.

## Rules

- The session's daemon holds the copy
  ([ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)).
  Before this request no [byte](../TERMS.md#byte) of it is in the web monitor
  or in any browser: [`sessions`](sessions.md) tells every web view its
  number and size, and a [`toast`](toast.md) says that there is one.
- Every request fetches the copy again, as the session holds it then. The
  web monitor fetches all of it and checks it before the first part, so a
  fetch that fails sends no part.
- The copy goes to the web view that asked, and to no other.
- Nothing of it is used before a `result` without an error. The text of the
  parts, joined in their order, is then exactly the copy.
- The web monitor has room for one copy. It drops the copy with its last
  part, and when the fetch or the sending ends in any other way.
- A web view has one `clipboard_pull` at a time. A later one takes the place
  of the one before it: that one gets a `result` with `abandoned`, before
  the web monitor reads anything more from the web view, and no further
  part. When both name the same session, and its copy is still being
  fetched, the session is asked once.
- A `clipboard_pull` of another web view does the same to this one's, also
  while its parts go: no further part comes, and its `result` has
  `abandoned`.
- Other requests are answered while a copy is fetched and sent. Its `result`
  follows its last part.
- A lost connection ends it. No other connection goes on with it, and the
  page does not ask again by itself.
- The page acknowledges the parts of its latest `clipboard_pull` only. It
  hands the copy to the browser's clipboard after a `result` without an
  error, and discards the parts after any other.
- The request takes nothing: it does not select the session, take control
  of it, or acknowledge its attention.
- An `id` that does not rise, and a field that is missing, unknown, given
  twice or of another type close the socket with code 4007.

`error` has one of these codes. `text` is the reason in the words of the
monitor, or null:

| `code` | When | `text` |
|---|---|---|
| `gone` | `session` is not listed, or was removed while its copy was fetched. Text that is no session reference gets this answer too. | null |
| `no_copy` | The session has made no copy. | `This session has no copy` |
| `ended` | The session has ended, and its copy with it. | `The copy went with the session` |
| `unreachable` | The session, or the link to its relay, cannot be reached now. | `Cannot reach the session` |
| `not_arrived` | The connection to the session was lost during the fetch, or the copy did not come whole. | `The copy did not arrive` |
| `too_large` | The copy is larger than `monitor.limits.payload.clipboard_kib` of this web monitor. It is refused from its announced size, and nothing of it is fetched. | The copy's size and the limit, such as `Copy too large for this monitor (1024.1 KiB, limit 1024 KiB)` |
| `not_text` | The copy is not valid [UTF-8](../TERMS.md#unicode-and-utf-8). It is never changed to make it so. | `This copy is not text a browser can take` |
| `abandoned` | A later `clipboard_pull`, of this web view or another, took its place. | null |

## Example

```text
-> {"type":"clipboard_pull","id":8,"session":"0b7c…"}
<- {"type":"part","id":8,"number":0,"text":"…","last":false}
-> {"type":"part_ack","id":8,"number":0}
<- {"type":"part","id":8,"number":1,"text":"the end","last":true}
<- {"type":"result","id":8,"error":null}
-> {"type":"clipboard_pull","id":9,"session":"51d0…"}
<- {"type":"result","id":9,"error":{"code":"no_copy",
    "text":"This session has no copy"}}
```
