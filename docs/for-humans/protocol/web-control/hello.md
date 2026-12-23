# hello

The opening of every connection to the command socket: each side states its
build. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1332](https://github.com/jackgeek/climon2/issues/1332)).**

## The command sends

The first message on a connection, once.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `hello` |
| `build` | text | The command's build. |

## The web monitor answers

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `hello` |
| `build` | text | The web monitor's build: 16 hexadecimal digits. |
| `version` | text | The climon2 version of the web monitor, to name in a refusal. |

## Rules

- The [web monitor](../../../../GLOSSARY.md#web-monitor) answers every `hello`
  that has exactly these fields, each once, whatever the build. The answer admits nothing: the socket's own checks already
  decided who may connect.
- When the builds differ, `c2` sends nothing more but a
  [`reread`](reread.md). Any other command ends with the
  [climon2 error code](../../../../GLOSSARY.md#installation) and names the version
  that is running. The web monitor in turn
  accepts no command of this release from a command of another build, and
  closes the connection if one is sent. `reread` is the exception.
- A second `hello`, a `hello` with another field or with a field twice, or
  any other first message closes the connection.

## Example

```text
-> {"type":"hello","build":"9f31c2d07a4be815"}
<- {"type":"hello","build":"9f31c2d07a4be815","version":"0.4.0"}
```

## Related

[pair](pair.md) is the one command built so far.
