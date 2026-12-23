# pong

The answer to a [`ping`](ping.md), in either direction. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337)).**

## Either side sends

One text message that holds a [JSON](../TERMS.md#json) object with one field,
`type`, which is `pong`.

## Rules

- It has no answer.
- Like any other message, it shows that its sender is there, whether or not a
  `ping` asked for it.
- It does not say which `ping` it answers.
- A field besides `type`, or a `pong` before [`hello`](hello.md), closes the
  socket with code 4007.

## Example

```text
<- {"type":"ping"}
-> {"type":"pong"}
```
