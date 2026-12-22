# approve

Approves the browser that entered the code of this connection's pairing. See
the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and
the [technical terms](../TERMS.md).

**Status: implemented
([#1332](https://github.com/jackgeek/climon2/issues/1332)).**

## The command sends

Allowed once, after the `check` message of [pair](pair.md).

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `approve` |
| `name` | text | The name to pair the browser under. Empty, or nothing but spaces, keeps the name the browser suggested. |

The web monitor removes control characters from `name`, trims it and keeps at
most 64 [bytes](../TERMS.md#byte).

## The web monitor answers

The `ended` message of [pair](pair.md): `paired` with the new browser ID, or
`failed` when the browser could not be saved.

## Rules

- This message is the only thing that pairs a browser. The web monitor saves
  the browser's public key first, and admits the browser only once that is
  done.
- `approve` before `check`, a second `approve`, or one from any connection but
  the one that started the pairing closes the connection that sent it and
  pairs nobody.
- A command sends it only when its user has compared the check number and
  chosen to approve. `c2 web pair` shows an Approve and a Cancel button
  with Cancel chosen, sends `approve` only when Approve is pressed, and
  takes nothing typed or clicked before the buttons were drawn, and no
  pasted text as a press.
- `approve` more than five minutes after `check` finds no pairing: the web
  monitor has sent `ended` with `unanswered` and ended the connection.

## Example

```text
-> {"type":"approve","name":"My phone"}
<- {"type":"ended","result":"paired","browser":"5f2c91ab"}
```
