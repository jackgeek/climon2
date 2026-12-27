# break

The user of a web view pressed Ctrl+Break in its session. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#2373](https://github.com/jackgeek/climon2/issues/2373)).**

## The web view sends

When the user presses Ctrl+Break while the keyboard is in the session, after
the first [`show`](show.md). Ctrl+Break has no [byte](../TERMS.md#byte), so it
cannot travel as [Terminal bytes](README.md#terminal-bytes). It is one text
message that holds a [JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `break` |
| `restoration` | whole number from 0 to 4,294,967,295 | The [restoration number](README.md#shared-terms) of the `show` whose picture the user saw. |

## The web monitor answers

Nothing. When it drops a `break` because a long paste still goes, the web view
is told as for any input ([`input_discarded`](input-discarded.md)).

## Rules

- The console of the session's program gets Ctrl+Break. Only a session on
  Windows has such a console. In any other session it does nothing, and the
  session goes on.
- A `break` keeps its place among the keys that the web view sent before and
  after it. The web monitor passes them to the session daemon in that order.
  From there Ctrl+Break and keys go to the console by different ways, as for
  every [client](../../../../GLOSSARY.md#sessions). A program may so hear of a
  key and of a Ctrl+Break pressed in the same instant in either order.
- It is taken on the same pictures as keys are: on the latest `show` once its
  [restoration](../../../../GLOSSARY.md#restoration-and-presentation) is
  acknowledged whole, and on an earlier picture, or on a new one before it is
  acknowledged, within the limits that
  [Terminal bytes](README.md#terminal-bytes) states for keys. So it reaches a
  session whose web view is [behind](README.md#the-acknowledged-window): a
  program that writes faster than the browser draws is one that a user wants
  to stop.
- It is never kept, unlike keys. While the session is being restored, as after
  a change of size, the session takes no input, and a `break` that comes then
  is dropped. The keys around it still reach the session, in order. A
  Ctrl+Break that came later than its user pressed it could stop something
  else.
- It is dropped when the session takes no input for another reason too: this
  web view does not control it, a panel covers it, or the page shows its
  history. A `break` for the `show` of another session, or of an earlier
  [control period](../../../../GLOSSARY.md#protocol-and-plugin-concepts),
  reaches no session.
- It is dropped while part of a [`paste`](paste.md) still has to go to the
  session. It would come in the middle of the paste.
- The page sends one for each press, however long the key is held. It never
  sends one again, also not after a lost connection.
- Nothing proves that a program got it. As in any Windows console, a program
  may handle Ctrl+Break, ignore it or end.
- A `break` before the first `show`, a `restoration` above that of the latest
  `show`, and a field that is missing, unknown, given twice or out of range
  close the socket with code 4007.

## Example

The user types `a`, presses Ctrl+Break and types `b`.

```text
-> binary: a key
-> {"type":"break","restoration":1}
-> binary: a key
```
