# acted

The user of a web view did something there that sends nothing else, such as
scrolling. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: the web monitor reads it
([#1383](https://github.com/jackgeek/climon2/issues/1383)). The page does not
send it yet.**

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
  a use without it.
- It changes nothing of a session: it neither views one nor takes control.
- A field besides `type`, or an `acted` before `hello`, closes the socket with
  code 4007.

## Example

```text
-> {"type":"acted"}
```
