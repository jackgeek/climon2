# POST /passkey/challenge

A browser that holds no pairing asks for the challenge of a pairing with a
[passkey](../TERMS.md#passkey). See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).
[Signing in and pairing](sign-in.md#pairing-with-a-passkey) holds the whole
exchange and the challenge's bytes, and [HTTP paths](http.md) the checks
every request passes first.

**Status: implemented
([#1362](https://github.com/jackgeek/climon2/issues/1362)) in the
[web monitor](../../../../GLOSSARY.md#web-monitor). The page's side is not
([#1363](https://github.com/jackgeek/climon2/issues/1363)).**

## Request

`POST /passkey/challenge?build=<build>`, sent by the page with its own
`Origin`. The body is one [JSON](../TERMS.md#json) object with exactly one
field, once:

| Field | Meaning |
|---|---|
| `key` | The new browser's [public key](sign-in.md): 65 [bytes](../TERMS.md#byte), as [base64url](../TERMS.md#base64url) without padding. |

## Answer

Status 200 with `Cache-Control: no-store` and one JSON object:

| Answer | When |
|---|---|
| `{"result":"challenge","challenge":…}` | Always, but for the case below. `challenge` is 40 bytes as base64url without padding. |
| `{"result":"refused"}` | The serving machine gave the web monitor no random bytes. Its log says so. |

## Rules

- Whoever asks is given a challenge. The answer says nothing about the web
  monitor: not whether a passkey is listed, nor how many browsers are
  [paired](../../../../GLOSSARY.md#web-monitor).
- The web monitor keeps nothing for a challenge. The request changes no file
  and holds no memory, however often it is sent.
- A challenge is good for 2 minutes from this answer, on the web monitor's
  [monotonic clock](../TERMS.md#monotonic-clock): at 120,000 milliseconds it
  is good, and at 120,001 it is not.
- It is good for `key` alone, at the address this request came to alone, and
  only for as long as the web monitor that gave it runs.
- A challenge is not a secret and admits nobody. What pairs a browser is the
  passkey that is used for it ([POST /passkey](post-passkey.md)).
- The answer comes at once and the connection then closes.
- A body that is not this object, that gives a field twice, or whose `key`
  is not a point on the curve in that exact encoding, gets the 400 of
  [HTTP paths](http.md).

## Example

```text
POST /passkey/challenge?build=9f31c2d07a4be815
{"key":"BGsX0fLhLEJH-Lzm5WOkQPJ3A32BLeszoPShOUXYmMKWT-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU"}

200
{"result":"challenge","challenge":"AAAAAAACmBC0pusZ_n8mp3ff6p7rtxTips_mW2uiGdCldFb4eY1VpQ"}
```
