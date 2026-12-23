# ping

Either side asks the other to show that the connection still works. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337)).**

## Either side sends

At any time after [`hello`](hello.md): one text message that holds a
[JSON](../TERMS.md#json) object with one field, `type`, which is `ping`. The
web monitor sends one every 5 seconds. A web view may send one whenever it
wants to know.

## The other side answers

[`pong`](pong.md). The web monitor may answer several with one.

## Rules

- A side that has received nothing for 15 seconds counts the other as lost
  and ends the connection, without a close code. Anything received counts,
  not only a `pong`.
- The web monitor measures both times on its own clock, from the moment it
  read the web view's `hello`. If it was stopped for longer than that itself,
  it first reads what arrived meanwhile.
- The [WebSocket](../TERMS.md#websocket)'s own pings are never sent. The web
  monitor does answer one, as the WebSocket standard requires.
- An answer proves that the other side's program runs and the connection
  carries messages. It proves nothing about a session.
- A field besides `type`, or a `ping` before `hello`, closes the socket with
  code 4007.

## Example

```text
<- {"type":"ping"}
-> {"type":"pong"}
```
