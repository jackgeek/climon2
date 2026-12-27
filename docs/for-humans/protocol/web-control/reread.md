# reread

A command tells the [web monitor](../../../../GLOSSARY.md#web-monitor) that
the file of [paired browsers](../../../../GLOSSARY.md#web-monitor), the file
of passkeys, or the files that send notifications changed.
See the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and
the [technical terms](../TERMS.md).

**Status: implemented
([#1355](https://github.com/jackgeek/climon2/issues/1355)). `c2 web revoke`
sends it, and so does `c2 web edit`
([#1356](https://github.com/jackgeek/climon2/issues/1356)) and
`c2 web revoke --all`
([#1357](https://github.com/jackgeek/climon2/issues/1357)).**

## The command sends

Allowed once, after the [opening](hello.md), in place of any other command.
The command has changed the file itself before it sends this.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `reread` |

## The web monitor answers

It reads the file again and closes, with code 4003, every
[web view](../../../../GLOSSARY.md#web-monitor) whose pairing is no longer in
it. Every other web view knows its browser by the name the file has from
then on. Then it sends this, and ends the connection:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `reread_done` |

## Rules

- `reread_done` proves that every web view of a pairing that is gone has been
  sent its close, and that nothing more is told to it or taken from it.
- The answer says nothing of the file. The command changed the file before it
  asked, and the web monitor reads the file at every sign-in whether or not a
  `reread` came. A removed browser is therefore refused from the moment the
  file is changed, with or without an answer.
- A pairing of another browser that such a web view's browser started is
  cancelled.
- When the file holds nobody, the pairing under way is cancelled whoever
  started it, a command included: its code is good no more.
- The web monitor also reads the file of notification subscriptions again,
  and lets go of the key that sends notifications. It sends nothing more to
  a subscription that is gone, and uses a key that was removed no more. It
  deletes the subscription of each browser that the file of paired browsers
  holds no longer.
- `c2 web edit --notifications off` deletes a browser's subscription from
  that file before it sends this, so the web monitor has let go of it when
  it answers.
- A pairing is a key at an address. A web view stays when that pairing is
  still in the file, whatever else changed.
- While the file cannot be read, nobody is paired: every web view is closed,
  as every sign-in is refused.
- It is accepted from a command of any build, unlike every other command.
  Neither it nor `reread_done` changes between versions, and neither does
  the [opening](hello.md) before it. The bytes of all four are fixed for
  good: a later version may add no field to them and take none away. Tests
  on both sides hold them.
- The web monitor reads the file again even when the command has gone before
  the answer.
- A `reread` with another field or with a field twice, and one that is not
  the first message after the opening, close the connection. Nothing is read
  again.
- A command that removed a passkey sends it too. The web monitor keeps no
  copy of the file of passkeys and reads it whenever it is asked about one,
  so a removed passkey is known to it no longer from the moment the file is
  changed, with or without an answer. No web view is closed for it.
- `c2 web revoke` and `c2 web edit` wait 5 seconds for `reread_done`. With
  no answer each stops nothing and ends with the
  [climon2 error code](../../../../GLOSSARY.md#installation).
- `c2 web revoke --all` removes the files of paired browsers, of passkeys
  and of notification subscriptions and the key that sends notifications
  before it sends this. It waits 5 seconds for `reread_done`, counted from
  its start. With no answer by then it stops the web monitor's process, as
  the [shared rules](README.md#rules) say. A web monitor of another build
  answers as one of its own does, so it is not stopped for being another
  version.

## Example

```text
-> {"type":"hello","build":"9f31c2d07a4be815"}
<- {"type":"hello","build":"0b6e55a1c93f2d47","version":"0.4.0"}
-> {"type":"reread"}
<- {"type":"reread_done"}
```
