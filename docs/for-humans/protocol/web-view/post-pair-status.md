# POST /pair/status

A browser that entered a [pairing code](../../../../GLOSSARY.md#web-monitor)
asks what became of its pairing. See
the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and
the [technical terms](../TERMS.md). [Signing in and pairing](sign-in.md)
holds the whole exchange, and [HTTP paths](http.md) the checks every request
passes first.

**Status: implemented
([#1332](https://github.com/jackgeek/climon2/issues/1332)).**

## Request

`POST /pair/status?build=<build>`, sent by the page with its own `Origin`
every 2 seconds while it waits. The body is one [JSON](../TERMS.md#json)
object with exactly one field, once:

| Field | Meaning |
|---|---|
| `key` | The [public key](sign-in.md) the browser sent with [POST /pair](post-pair.md), encoded the same way. |

## Answer

Status 200 with `Cache-Control: no-store` and one JSON object,
`{"result":…}`:

| `result` | When |
|---|---|
| `waiting` | This key entered the code and waits for approval. |
| `paired` | This key was approved, by the latest approval since the [web monitor](../../../../GLOSSARY.md#web-monitor) started. The browser can open the socket and sign in. |
| `unanswered` | This key entered the code and nobody approved it or cancelled within five minutes. It is not paired. The answer lasts until another pairing starts or the web monitor restarts; then it is `ended`. |
| `ended` | Anything else: the pairing was cancelled or replaced, the key never entered a code, or the web monitor restarted. |

## Rules

- The answer says nothing of any other key. In particular it does not say
  whether a key is one of the
  [paired browsers](../../../../GLOSSARY.md#web-monitor): only the key of the latest
  approval is told `paired`, and a paired browser proves itself by signing in.
- The request changes nothing. It can be repeated and lost freely.
- The answer comes at once and the connection then closes. The web monitor
  holds nothing open for a browser that waits, and keeps no count of its
  requests: a browser that stops asking and comes back is answered as if it
  had never stopped.
- A body that is not this object, that gives a field twice, or whose `key`
  is not a public key, gets the 400 of [HTTP paths](http.md).

## Example

```text
POST /pair/status?build=9f31c2d07a4be815
{"key":"BGsX0fLhLEJH-Lzm5WOkQPJ3A32BLeszoPShOUXYmMKWT-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU"}

200
{"result":"paired"}
```
