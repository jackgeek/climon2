# monitor

The monitor as a whole: how far its start has come, whether it can find
sessions, and how many of them need attention. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337),
[#1374](https://github.com/jackgeek/climon2/issues/1374),
[#1397](https://github.com/jackgeek/climon2/issues/1397)).**

## The web monitor sends

Once after [`hello`](hello.md), and again whenever a field changes. It is one
text message that holds a [JSON](../TERMS.md#json) object with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `monitor` |
| `starting` | object or null | While the monitor connects to the sessions it found at its start: `total`, how many there are, and `ready`, how many of them are connected. Null once that is over. |
| `discovery_error` | text or null | Why the monitor's latest look for sessions was incomplete, if it was. Text over 24,000 [bytes](../TERMS.md#byte) as JSON is cut and ends with `…`. |
| `attention` | whole number from 0 | How many connected sessions [need attention](../../../../GLOSSARY.md#status-and-attention). |

## Rules

- Each message replaces the one before it. A web view that is behind gets the
  newest alone, so it may never see a value that lasted a short time.
- `attention` counts the sessions whose `state` in [`sessions`](sessions.md)
  is `needs_attention`. A session that is not connected is not counted.
- The title of the page is `🔗 climon2 (2)` while `attention` is 2, and
  `🔗 climon2` while it is 0. The title holds nothing else.
- While no session is selected the web view shows, in the place of one, how far
  the start has come: `Connecting to 3 sessions (1 ready)`. Its sessions list
  says so too, because the list may cover that place.
- A web view shows `discovery_error` after the words `Discovery incomplete: `.
- It has no answer.

## Example

```text
<- {"type":"monitor","starting":{"total":3,"ready":1},
    "discovery_error":null,"attention":0}
<- {"type":"monitor","starting":null,"discovery_error":null,"attention":2}
```
