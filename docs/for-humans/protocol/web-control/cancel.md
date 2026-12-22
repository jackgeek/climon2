# cancel

Cancels this connection's pairing. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1332](https://github.com/jackgeek/climon2/issues/1332)).**

## The command sends

Allowed once, after the `code` message of [pair](pair.md) and before `ended`.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `cancel` |

## The web monitor answers

The `ended` message of [pair](pair.md) with `result` `cancelled`, and ends the
connection.

## Rules

- The code is worth nothing from then on, and a browser that waits for
  approval is told that its pairing ended.
- Closing the connection has the same effect. `cancel` only lets the command
  hear that it was done.

## Example

```text
-> {"type":"cancel"}
<- {"type":"ended","result":"cancelled"}
```
