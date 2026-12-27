# POST /pair

A new browser enters a [pairing code](../../../../GLOSSARY.md#web-monitor). See
the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).
[Signing in and pairing](sign-in.md) holds the whole exchange, and
[HTTP paths](http.md) the checks every request passes first.

**Status: implemented for a pairing that `c2 web pair` starts at `localhost`
([#1332](https://github.com/jackgeek/climon2/issues/1332),
[#1350](https://github.com/jackgeek/climon2/issues/1350)), and for one that a
paired [web view](../../../../GLOSSARY.md#web-monitor) starts with
[`pairing_start`](pairing-start.md)
([#1359](https://github.com/jackgeek/climon2/issues/1359)).**

## Request

`POST /pair?build=<build>`, sent by the page with its own `Origin`. The body
is one [JSON](../TERMS.md#json) object with exactly these fields, each once
and each text:

| Field | Meaning |
|---|---|
| `code` | The pairing code as the user typed it. Case, spaces and hyphens are ignored. |
| `key` | The browser's [public key](sign-in.md): 65 [bytes](../TERMS.md#byte), as [base64url](../TERMS.md#base64url) without padding. |
| `name` | What the browser calls itself, such as `Safari, iPhone`. The [web monitor](../../../../GLOSSARY.md#web-monitor) removes control characters and keeps at most 64 bytes. It may be empty. |

## Answer

Status 200 with `Cache-Control: no-store` and one JSON object:

| Answer | When |
|---|---|
| `{"result":"waiting","started_by":null}` | The code is the outstanding one, and the request came to the address its pairing was started for. The browser now waits for approval. `started_by` is null for a pairing the serving machine started. For one that a paired browser started it is that browser's name, as text, so that the page can say where the approval is waited for. |
| `{"result":"refused"}` | Anything else: a wrong code, a used one, an expired one, none outstanding, or the right one at another address. The answer does not say which. |

## Rules

- `waiting` admits nobody. The browser is paired only when the place that
  started the pairing approves it, and learns of that from
  [POST /pair/status](post-pair-status.md).
- A code is good only at the address its pairing was started for
  ([#2335](https://github.com/jackgeek/climon2/issues/2335)): the same
  [public address](../../../../GLOSSARY.md#web-monitor), or `localhost` for
  a pairing at `localhost`, each on any port. The address is the one the
  request was sent to, by its `Host`. At any other address the right code is
  a wrong code in every respect: it gets the same `refused`, counts as one of
  the five, and is recorded with the address it came to.
- A code is taken by the first key that enters it. That key gets the same
  `waiting` again if it repeats the request while it waits, and the repeat
  counts as no wrong code and gives it no more time; any other key is
  refused.
- A code is good for two minutes from the moment its pairing was started, and
  for as long as the web monitor that made it runs. A newer pairing ends it
  at once. A restart ends it too: a code is kept in memory only.
- The fifth wrong code cancels the pairing. Wrong codes are counted only
  while a code is outstanding.
- Every `refused` is the same answer, in every byte of
  its headers and body, whatever was wrong. The code is compared whole: the
  comparison takes the same time wherever a wrong code differs.
- The answer comes at once and the connection then closes, as after every
  request. Nothing waits for the approval on it.
- A body that is not this object, that gives a field twice, or whose `key`
  is not a point on the curve in that exact encoding, gets the 400 of
  [HTTP paths](http.md). Such a
  request is not counted as a wrong code and cannot take the code.
- The [check number](../../../../GLOSSARY.md#web-monitor) is never in an answer. Each side works it out from the
  key.

## Example

```text
POST /pair?build=9f31c2d07a4be815
{"code":"7kq2-mz4t","key":"BGsX0fLhLEJH-Lzm5WOkQPJ3A32BLeszoPShOUXYmMKWT-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU","name":"Safari, iPhone"}

200
{"result":"waiting","started_by":null}
```
