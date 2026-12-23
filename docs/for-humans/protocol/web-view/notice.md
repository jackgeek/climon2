# notice

A brief message for one [web view](../../../../GLOSSARY.md#web-monitor)
alone. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1359](https://github.com/jackgeek/climon2/issues/1359)).**
So far it is sent only for the pairing of another browser.

## The web monitor sends

It is one text message that holds a [JSON](../TERMS.md#json) object with
exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `notice` |
| `text` | text | What to tell the user, as plain text. |

It is sent:

| When | To |
|---|---|
| A pairing ended with nobody paired: its code expired, nobody approved the browser within five minutes, it was cancelled, a newer pairing took its place, five wrong codes were entered, or the approved browser could not be saved. | Each web view that was shown that pairing in a [`pairing`](pairing.md), after the `pairing` that is null. |
| A [`pairing_start`](pairing-start.md) ended a pairing that was under way. | The web view that sent it, after its `result`. |

## Rules

- `text` is for a person. Its words may change in any release, and a page
  must not act on them.
- A web view that is behind gets the newest notice alone.
- A web view that connects after a pairing ended is told nothing of how it
  ended.
- A pairing that paired a browser has no notice.
- It has no answer.

## Example

```text
<- {"type":"pairing","pairing":null}
<- {"type":"notice","text":"No browser was paired: the code expired."}
```
