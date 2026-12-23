# pairing_approve

A [web view](../../../../GLOSSARY.md#web-monitor) approves the browser that
entered the code of its
[paired browser](../../../../GLOSSARY.md#web-monitor)'s pairing. The user
sends it after comparing the
[check number](../../../../GLOSSARY.md#web-monitor) in
[`pairing`](pairing.md) with the one the new browser shows. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1359](https://github.com/jackgeek/climon2/issues/1359)).**

## The web view sends

While its `pairing` has the state `check`. It is one text message that holds
a [JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `pairing_approve` |
| `id` | whole number from 0 | The [request's](README.md#requests) number, above that of every earlier request on the connection. |
| `name` | text | The name to pair the new browser under. |

## The web monitor answers

One [`result`](result.md). Its `error` is null when the browser is paired.
Otherwise nobody was paired. Its `code` is `full`, with a null `text`, when
32 browsers were paired by then: another pairing took the last place since
this one was started. The pairing has ended, and one must be revoked before
another is started. Or its `code` is `unavailable`:

| `text` says | When |
|---|---|
| That no browser is waiting for approval here. | No browser waits for the approval of this paired browser: none has entered the code, the pairing has ended, or it is another's. |
| That the browser could not be saved. | The serving machine could not write its file of paired browsers. The web monitor's log says why. The pairing has ended. |

Then every web view of this paired browser gets a `pairing` that is null.

## Rules

- A `result` without an error proves that the browser is paired and saved,
  and that its next [POST /pair/status](post-pair-status.md) says `paired`.
- The browser approved is the one whose check number the last `pairing`
  held. Only the first key that entered the code can wait for approval.
- `name` is cleaned as every name from a browser is: it is plain text, cut
  to its limit. One with nothing left pairs the browser under the name it
  suggested.
- Only a web view of the paired browser that started the pairing can approve
  it. A web view of another paired browser gets the first `unavailable`
  above, which is the same whether or not a pairing is under way.
- An `id` that does not rise, and a field that is missing, unknown or given
  twice, close the socket with code 4007. Nobody is paired.

## Example

```text
<- {"type":"pairing","pairing":{"state":"check",
    "address":"http://localhost:7280","check_number":"249807",
    "suggested_name":"Safari, iPhone"}}
-> {"type":"pairing_approve","id":2,"name":"My phone"}
<- {"type":"result","id":2,"error":null}
<- {"type":"pairing","pairing":null}
-> {"type":"pairing_approve","id":3,"name":"My phone"}
<- {"type":"result","id":3,"error":{"code":"unavailable",
    "text":"No browser is waiting for approval here."}}
```
