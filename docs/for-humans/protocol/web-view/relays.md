# relays

The [relays](../../../../GLOSSARY.md#monitor-links) that the serving machine
is paired with, and whether the link to each is down. A
[web view](../../../../GLOSSARY.md#web-monitor) draws from it where its
selected session comes from. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented in part
([#1408](https://github.com/jackgeek/climon2/issues/1408)).** What the links
dialog needs of a relay, and pairing with one, are not sent yet
([#1409](https://github.com/jackgeek/climon2/issues/1409)): see
[What is not sent yet](#what-is-not-sent-yet).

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
- It has no answer.

## What is not sent yet

The messages page of the shared rules lists more for this message: rows that
are sent one by one with `gone` and `complete`, a row's `state`, `version`,
`address`, `last_linked`, `fingerprint`, `paired`, `reason`, `next` and
`commands`, and `pairing`. None of these is sent yet, and a web view takes no
message that has one. The web monitor and its page are of one build, so a
field comes to both at once.

## Example

Two relays. The link to the second goes down:

```text
<- {"type":"relays","rows":[{"relay":"9f3a…","name":"desk","down":false},
    {"relay":"41c0…","name":"laptop","down":false}],"notice":false}
<- {"type":"relays","rows":[{"relay":"9f3a…","name":"desk","down":false},
    {"relay":"41c0…","name":"laptop","down":true}],"notice":false}
```
