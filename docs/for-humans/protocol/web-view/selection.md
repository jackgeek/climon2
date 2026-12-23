# selection

What a web view shows. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337)) for a web view
that shows no session, the only kind there is so far. The other values come
from [#1339](https://github.com/jackgeek/climon2/issues/1339) on.**

## The web monitor sends

Once after [`hello`](hello.md). It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning | So far |
|---|---|---|---|
| `type` | text | `selection` | |
| `session` | text or null | The session reference of the selected session. | null |
| `view` | text | What the web view draws in the session's place. See [Selection](README.md#selection). | `none` |
| `control` | text or null | The control state of the session. | null |
| `message` | text or null | What to say in the session's place. | null |
| `older_omitted` | true or false | Whether older output was left out. | false |

## Rules

- Each message replaces the one before it.
- It has no answer.

## Example

```text
<- {"type":"selection","session":null,"view":"none","control":null,
    "message":null,"older_omitted":false}
```
