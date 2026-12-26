# report

A web view says how it presents its session. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1339](https://github.com/jackgeek/climon2/issues/1339)) for `visible`,
`focused`, `presence`, `size` and `scrolled`. `highlighted` is checked and
not acted on yet.**

## The web view sends

At any time after [`hello`](hello.md), whenever one of the fields changes. The
`report` field of `hello` is the first one. It is one text message that holds
a [JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `report` |
| `visible` | true or false | Whether the page can be seen. |
| `focused` | true or false | Whether the page has the keyboard focus. |
| `presence` | text | How much of the session shows: `covered`, `glanced` or `viewed`. |
| `size` | object or null | `columns`, from 2 to 500, and `rows`, from 1 to 200. Null when there is no room for a terminal. |
| `scrolled` | true or false | Whether the page is scrolled back from the newest output. |
| `highlighted` | text or null | The session reference of the highlighted row, if one is. |

A field that may be null must still be there.

## The web monitor answers

Nothing. A changed `size` is followed by a [`show`](show.md) at that size when
the web view shows a session that the web monitor controls.

## Rules

- Each report replaces the one before it.
- The sizes are those a session can have. A web view with room for more
  reports the largest size, and one with room for less reports null.
- With a null `size` the web view gets no `show`.
- A page that is not `visible` covers its session whatever `presence` says,
  and has no focus. A page that is `scrolled` back shows its session as
  `glanced` at most.
- A page is `covered` by a panel, whatever of the session can still be seen
  beside it. It is `glanced` while its keyboard is in the sidebar or in
  the annotations drawer, or while something small, such as a notice, lies over the session's cells.
- Only a session that is `visible`, `focused`, `viewed` and not `scrolled`
  counts as viewed. Its program is told that it has the focus then alone,
  and its attention can be acknowledged then alone
  ([`session_acknowledge`](session-acknowledge.md)). None of it changes who
  controls the session.
- A report is what the page says of itself. The web monitor counts a session
  as seen by a web view only after that web view acknowledged its
  restoration whole ([`ack`](ack.md)), and as `glanced` at most while a
  change of size is being drawn.
- When `size` changes, the session is given the new size and restored again.
  Keys the user types meanwhile are kept for it
  ([Terminal bytes](README.md#terminal-bytes)).
- A field that is missing, unknown, given twice or out of range closes the
  socket with code 4007, and nothing of the report is used.

## Example

```text
-> {"type":"report","visible":true,"focused":true,"presence":"viewed",
    "size":{"columns":90,"rows":20},"scrolled":false,"highlighted":null}
<- {"type":"show","restoration":2,"session":"0b7c…","columns":90,"rows":20}
```
