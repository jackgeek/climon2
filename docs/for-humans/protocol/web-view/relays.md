# relays

The [relays](../../../../GLOSSARY.md#monitor-links) that the serving machine
is paired with, how the link to each stands, and which relay commands apply
to it. A [web view](../../../../GLOSSARY.md#web-monitor) draws from it where
its selected session comes from, and its links dialog. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1408](https://github.com/jackgeek/climon2/issues/1408),
[#1409](https://github.com/jackgeek/climon2/issues/1409)).**

## The web monitor sends

Once after [`hello`](hello.md), and again whenever a field changes. It is one
text message that holds a [JSON](../TERMS.md#json) object with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `relays` |
| `rows` | list | Every relay, in the order of the links dialog. At most 64. |
| `notice` | true or false | True while the web monitor cannot follow changes to the relays: `rows` may then be out of date. |

A row has exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `relay` | text | The relay's key, as 64 hexadecimal digits. It is the first half of the session reference of each of that relay's sessions. |
| `name` | text | The name that this web monitor remembers the relay by. It is plain text of at most 64 [bytes](../TERMS.md#byte). |
| `down` | true or false | True while the link is down. |
| `state` | text | How the link stands, as one word: `linked`, or a word of the closed set of `state` of a row of [`sessions`](sessions.md), such as `link_lost`, `link_disconnected`, `dialling`, `pair_again`, `relay_full` or `upgrade`. |
| `label` | text | The same in the monitor library's words, to show. |
| `version` | text or null | The version of the relay's program, of at most 24 bytes. Null until a link told it. |
| `address` | text | The address that reaches the relay, of at most 256 bytes. |
| `last_linked` | text | The day the link was last up, or the monitor library's word for never. |
| `fingerprint` | text | The relay's [key fingerprint](../../../../GLOSSARY.md#monitor-links). |
| `paired` | text | The day the relay was paired with. |
| `reason` | text or null | Why the link is down and what to do next, of at most 120 bytes. Null while there is nothing to say. |
| `commands` | list of text | The relay commands that apply to the relay now, in the order of the links dialog's buttons: `pair` or `pair_again`, `edit`, `disconnect`, `reconnect`, `forget`. |

## Rules

- Each message holds the whole list and replaces the one before it. A web view
  that is behind gets the newest alone.
- A link is down when it is not established and the user did not disconnect
  it. A link that is being dialled for the first time is not down, and neither
  is one that the user disconnected.
- The web monitor decides `down`. A web view never works it out from the
  states of the relay's sessions.
- A web view tells which relay a session is of by the first half of its
  session reference, and never by a name. Two relays never have the same
  key. A relay may have any name, `local` too.
- `name` comes from the serving machine's own record of the relay. Nothing
  that a session or a relay sends changes it. A web view draws it apart from
  session text, as it draws `machine` of [`sessions`](sessions.md).
- When a link goes down by itself, every web view is also sent a
  [`toast`](toast.md) of the kind `link`.
- `commands` is the web monitor's to say. `pair_again` stands in place of
  `pair` for a relay that forgot this monitor: it is paired with again by
  [`relay_pair`](relay-pair.md) with its key. `disconnect` and `reconnect`
  are there only while they apply. The other requests are
  [`relay_edit`](relay-edit.md), [`relay_disconnect`](relay-disconnect.md),
  [`relay_reconnect`](relay-reconnect.md) and
  [`relay_forget`](relay-forget.md).
- A text that is longer than its limit is cut, so that 64 relays always fit
  one message.
- A relay that a web view pairs with, edits or forgets is told to every web
  view by this message alone. No toast is raised for it.
- `notice` says only that changes are not followed. Why is in the web
  monitor's log.
- It has no answer.

## Example

Two relays. The link to the second goes down:

```text
<- {"type":"relays","rows":[
    {"relay":"9f3a…","name":"desk","down":false,"state":"linked",
     "label":"linked","version":"0.4.1","address":"desk.lan:7222",
     "last_linked":"2026-12-24","fingerprint":"1a2b-3c4d-5e6f-7a8b",
     "paired":"2026-11-27","reason":null,
     "commands":["pair","edit","disconnect","forget"]},
    {"relay":"41c0…","name":"laptop","down":false,"state":"linked", …}],
    "notice":false}
<- {"type":"relays","rows":[
    {"relay":"9f3a…","name":"desk","down":false,"state":"linked", …},
    {"relay":"41c0…","name":"laptop","down":true,"state":"link_lost",
     "label":"link lost","reason":"connection refused", …}],
    "notice":false}
```
