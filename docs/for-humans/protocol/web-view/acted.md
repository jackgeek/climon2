# acted

The user of a web view did something there that sends nothing else, such as
scrolling. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1383](https://github.com/jackgeek/climon2/issues/1383),
[#2181](https://github.com/jackgeek/climon2/issues/2181)).**

## The web view sends

At any time after [`hello`](hello.md), at most once every 10 seconds: one
text message that holds a [JSON](../TERMS.md#json) object with one field,
`type`, which is `acted`.

## The web monitor answers

Nothing. It notes when the web view was last used, which decides the
[web view that gives way](README.md#how-many-web-views) when there are too
many.

## Rules

- What a user types, does with the mouse or asks for with a request counts as
  a use without it. The page sends no `acted` within 10 seconds of one, so
  the web monitor may take a web view as used up to 10 seconds earlier than
  it was.
- What the page does by itself, such as drawing output, reporting a new size
  or connecting again, is no reason to send it.
- It changes nothing of a session: it neither views one nor takes control.
- A field besides `type`, or an `acted` before `hello`, closes the socket with
  code 4007.

## Example

```text
-> {"type":"acted"}
```
