# bell

A [web view](../../../../GLOSSARY.md#web-monitor) is to ring once for a
[toast](../../../../GLOSSARY.md#status-and-attention). See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1401](https://github.com/jackgeek/climon2/issues/1401)).**

## The web monitor sends

When a toast of the kind `attention`, `failed` or `succeeded` is first shown in
full in any web view, to each web view that has room for it then. Also when
such a toast comes to wait for a web view whose last answer about a toast was
[`toast_blocked`](toast-blocked.md) with `held` true. It is one text message
that holds a [JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `bell` |
| `toast` | whole number from 1, or null | The `id` of the [`toast`](toast.md) that this web view was told of last. Null when it is told of none, and the toast that rings waits. |

## The web view answers

Nothing.

## Rules

- A toast rings at most once in a web view. One that comes back under another
  `id` does not ring again.
- A web view that had no room as the toast first showed is sent no `bell` for
  it, also when it shows the toast later.
- It is sent whatever the [preference](preferences.md) `bell` says. The web
  view makes a sound only when that is true, it can be seen and it has the
  browser's focus. It makes no sound later for one it left out.
- A `toast` message that is due goes first.
- Several that are due at once are one message.
- A web view that is behind
  ([The acknowledged window](README.md#the-acknowledged-window)) is sent none,
  and gets none for that time later.

## Example

```text
<- {"type":"toast","toast":{"id":7,"kind":"attention",…,"remaining_ms":3000}}
-> {"type":"toast_shown","toast":7}
<- {"type":"bell","toast":7}
```
