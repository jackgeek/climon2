# toast

The [toast](../../../../GLOSSARY.md#status-and-attention) that a
[web view](../../../../GLOSSARY.md#web-monitor) is to show now. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1399](https://github.com/jackgeek/climon2/issues/1399),
[#1408](https://github.com/jackgeek/climon2/issues/1408)).**

## The web monitor sends

When the toast that this web view is to show is another one, and when there is
none any more. A web view begins with none, so none is said after
[`hello`](hello.md) before its first toast. It is one text message that holds a
[JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `toast` |
| `toast` | object or null | The toast, or null for none. |

`toast` has exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `id` | whole number from 1 | The toast's number. Every web view has the same one for it. No other toast of this run of the web monitor has it. |
| `kind` | text | One of the kinds below. |
| `state` | text or null | For the kind `link`, the state of the link as a word of `state` in [`sessions`](sessions.md), such as `link_lost` or `pair_again`. Null for every other kind. |
| `session` | text or null | The session reference of the session it is about. Null for the kind `link`. |
| `machine` | text or null | The name of a relay, as this web monitor remembers it: the session's relay for a toast that says what became of a session, and the relay itself for the kind `link`. Null for a session of the serving machine. |
| `text` | text | What it says. |
| `detail` | text or null | A second line. |
| `remaining_ms` | whole number from 0 | How much of its time was left when the message was made: 3,000 while no web view has shown it in full. |

| `kind` | The toast says |
|---|---|
| `attention` | A session needs attention. |
| `failed`, `succeeded` | A session ended. |
| `link` | The link to a relay went down by itself, or the relay asks to be paired again. `text` is the label that the relay's sessions now show, such as `Link lost`. |
| `copy` | A program in a session copied to the clipboard. |
| `overflow` | `More events occurred. Check sessions list`: it stands for those that found the queue full. |
| `notice` | Something about what the user of this web view did, such as a preference that could not be saved. |
| `hint` | The first-run hint. It is not sent yet. |
| `announcement` | Somebody was paired or revoked. It is not sent yet ([#1400](https://github.com/jackgeek/climon2/issues/1400)). |

## The web view answers

[`toast_shown`](toast-shown.md) once the toast is fully drawn and visible,
[`toast_blocked`](toast-blocked.md) when it has no room or no clear spot for
it, and [`toast_dismissed`](toast-dismissed.md) when its user dismissed it. A
web view that shows it and says nothing leaves the toast without an end, for
itself and for every other.

## Rules

- There is one queue for all web views, and one toast shows at a time. The
  queue holds three, the one that shows among them, and then one `overflow`
  toast.
- A toast shows for three seconds from the first `toast_shown` of any web view.
  Then each web view is sent the next toast, or null.
- A toast is for the web views that were connected when it was raised. One
  that connects later, or comes back after its connection was lost, is sent
  none of the earlier ones, whether they still show or not.
- Attention, and the end of a session, are no toast for the web view that
  viewed the session at that moment. A `notice` is for one web view alone.
- A `link` toast is for every web view, whatever each one shows. A link that
  comes back raises none, and neither does one that the user disconnected.
  A web view draws it in the colour of its `state`, with `machine` as the
  relay's name apart from `text`.
- A web view whose last [`report`](report.md) says that it is not `visible` is
  sent null. When it can be seen again while the toast still shows elsewhere,
  it is sent the toast, for what is left of its time.
- `text` for `attention`, `failed` and `succeeded` is the session's title or
  command, after its name and ` • ` when it has a name. The web view draws the
  machine from `machine` alone and never looks for one in `text`. `text` and
  `detail` are plain text, cut with `…` when they are long.
- When the user of any web view chooses the toast's session, the toast is over
  in all of them.
- When the connection is lost, no further toast is shown for it. One that
  shows goes when its time is over by the page's own clock.
- What changes in a session's row while its toast shows changes nothing of the
  toast.

## Example

A session of a relay needs attention, the toast shows for its three seconds,
and nothing follows it:

```text
<- {"type":"toast","toast":{"id":7,"kind":"attention","session":"9f3a…/0b7c…",
    "machine":"desk","text":"api • cargo build","detail":null,
    "remaining_ms":3000}}
-> {"type":"toast_shown","toast":7}
<- {"type":"toast","toast":null}
```
