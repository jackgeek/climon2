# policy_violation

A web view says that its browser refused the page something under the
content security policy of
[every answer](http.md#headers-of-every-answer). See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1367](https://github.com/jackgeek/climon2/issues/1367)).**

The policy names no address that takes reports, and no path of the web
monitor takes one ([HTTP paths](http.md)). This message is the only way a
violation is reported, and only a web view that has signed in can send it.

## The web view sends

At any time after [`hello`](hello.md), once for each violation the browser
tells the page of. A violation from before the page signed in waits until
then. It is one text message that holds a [JSON](../TERMS.md#json) object with
exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `policy_violation` |
| `directive` | text | The rule of the policy that was broken, as the browser names it, such as `img-src`. |
| `blocked` | text | Where what the browser refused would have come from: an address's scheme, host and port, such as `https://other.example`, or one word of the browser's, such as `inline`. |

## The web monitor answers

Nothing. No web view is told of a report, the one that sent it included, and
nothing is printed on the web monitor's terminal.

## Rules

- **What the page sends.** Of the blocked address the page sends the scheme,
  host and port, and nothing after them. Of an address that has none of
  these it sends the scheme, and of anything else the word `other`. It sends
  no more of a violation than these two fields.
- **How much the page sends.** At most 16 violations wait for a connection,
  and later ones are dropped. At most 64 are sent on one connection.
- **What the web monitor keeps.** It trusts neither field. It removes
  control characters and cuts each text to 64
  [bytes](../TERMS.md#byte). Of `directive` it keeps a word of lower-case
  letters and hyphens. Of `blocked` it keeps such a word, or a scheme, host
  and port without what follows them. Any other text is recorded as the word
  `other`, and nothing of it is kept.
- **What is recorded.** A connection's first report of each distinct pair of
  `directive` and `blocked` is one record of the web monitor's log, with the
  [browser ID](../../../../GLOSSARY.md#web-monitor) of the paired browser. A
  connection has such a record for 8 pairs at most, and all connections
  together have 16 such records a minute. Every other report is counted, and
  the count is one record at each whole minute that the web monitor has run.
  So reports never decide how much the log holds.
- A report proves nothing about the page: it is what a browser said. It
  changes nothing that the web monitor does, for the web view that sent it or
  for any other.
- Before `hello`, and with a field that is missing, unknown, given twice or
  not text, the message closes the socket with code 4007 and nothing is
  recorded. A text of any length that fits a message is taken.

## Example

The page's browser refused an image from another address, twice. The first
report is a record of the log, and the second is counted.

```text
-> {"type":"policy_violation","directive":"img-src","blocked":"https://other.example"}
-> {"type":"policy_violation","directive":"img-src","blocked":"https://other.example"}
```
