# toast

The [toast](../../../../GLOSSARY.md#status-and-attention) that a
[web view](../../../../GLOSSARY.md#web-monitor) is to show now. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1399](https://github.com/jackgeek/climon2/issues/1399),
[#1408](https://github.com/jackgeek/climon2/issues/1408),
[#1400](https://github.com/jackgeek/climon2/issues/1400)).**

## The web monitor sends

When the toast that this web view is to show is another one, and when there is
none any more. A web view begins with none, so none is said after
[`hello`](hello.md) before its first toast, and that one follows everything
that `hello` lists as told once. It is one text message that holds a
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
| `machine` | text or null | The name of a relay, as this web monitor remembers it: the session's relay for a toast that says what became of a session or that it made a copy, and the relay itself for the kind `link`. Null for a session of the serving machine. |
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
| `unconfirmed` | Keys typed into the session, or text pasted, may not have arrived: `Some keys may not have reached build. Check before typing them again.` |
| `hint` | A hint about climon2 itself. It is not sent: the page makes the first-run hint by itself, and saves [`first_run_hint_shown`](preferences.md) once it was drawn. |
| `announcement` | Who can get in changed: see [Announcements](#announcements). |

## The web view answers

[`toast_shown`](toast-shown.md) once the toast is fully drawn and visible,
[`toast_blocked`](toast-blocked.md) when it has no room or no clear spot for
it, and [`toast_dismissed`](toast-dismissed.md) when its user dismissed it.

A toast waits three seconds in all, on the web monitor's clock, for a web
view that was sent it and gives none of these answers. The time in which
that web view is not `visible`, or has said `toast_blocked` and not reported
itself since, does not count. An `announcement` waits its three seconds also
for a web view that said `toast_blocked` of another toast. Nothing else gives
any of that time back: no [`report`](report.md), no other request, and no
later toast. Then:

- The toast is over for that web view, as if it had answered
  `toast_dismissed`. It is not sent that toast again.
- That web view is treated as one with no room. No later toast waits for
  it, and it is sent no other `toast` message.
- One of the three answers, for the toast it was sent last, gives it room
  again. It is then sent the toast that is for it now. An `announcement`
  that was raised meanwhile is kept for it, as for a web view that is not
  `visible`.
- It has three seconds again whenever a toast is over for it.

So a web view that says nothing keeps a toast from the others for at most
three seconds, once for each toast that is for it, and a web view that
never answers does so once. Three seconds is the time a toast shows: the
others wait no longer for a web view that says nothing than for one that
shows the toast.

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
- An `unconfirmed` toast is for the web view that shows the session, whether or
  not its user views it at that moment. `text` names the session by its name, or
  its title without one, written without any character that changes the
  direction of text: the name stands inside a sentence, where a web view
  cannot keep its direction apart. The web monitor never sends that input again, because
  it may have arrived, and says nothing of a session whose command has ended.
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

## Announcements

An `announcement` says that who can get in changed. The web monitor raises
one for each of these, in the turn in which it happens:

| What happened | `text` |
|---|---|
| A browser was paired with a pairing code. | `Paired "Phone" (9ce2277e) at http://localhost:7280, with a pairing code` |
| A browser was paired with a passkey. | `Paired "Phone" (9ce2277e) at https://host.example, with the passkey "Keys" (1fe5bd18)` |
| A web view revoked a paired browser. | `Revoked "Phone" (9ce2277e) at http://localhost:7280, in "Laptop" (93f48a3c)` |
| A command on the serving machine revoked it. | `Revoked "Phone" (9ce2277e) at http://localhost:7280, on this machine` |
| A pairing ended because it was not used. | `Pairing expired: "Phone" (9ce2277e) at http://localhost:7280 was not used` |
| A web view added a passkey. | `Passkey added: "Keys" (1fe5bd18) for https://host.example, in "Laptop" (93f48a3c)` |
| A passkey was removed. | `Passkey removed: "Keys" (1fe5bd18), in "Laptop" (93f48a3c)`, or `…, on this machine` |
| Several were revoked on the serving machine at once, and nobody is left. | `Revoked all on this machine. Paired browsers: 3. Passkeys: 1.` No web view is left to be sent it. |

- A paired browser is named by its name and its
  [browser ID](../../../../GLOSSARY.md#web-monitor), and a passkey by its name
  and its passkey ID. The address is the one the pairing or the passkey is
  for. After `in` comes the paired browser whose web view made the change.
- A name is text that a browser supplied. It stands in double quotes. A
  double quote or a backslash in it is written with a backslash before it,
  and a character that would not be seen is written as `\u{…}`. So a name
  never ends its quotes, and the words outside the quotes are the web
  monitor's own.
- `session`, `machine`, `state` and `detail` are null.
- An `announcement` is for every web view that is connected when it is raised.
  It is sent ahead of every other toast and of a full queue, takes the place
  of the toast that shows, and is never replaced by an `overflow` toast. The
  toast it interrupted is sent again afterwards, under a new `id`, for a full
  3,000 ms.
- An `announcement` is over as any toast is: three seconds after a web view
  first answered [`toast_shown`](toast-shown.md) for it, or when a web view
  answers [`toast_dismissed`](toast-dismissed.md). It is then over in the
  web views that have shown it, and in the one that dismissed it. A web view
  it is for that has not answered `toast_shown` yet keeps being sent it, and
  it has three seconds there once that web view shows it. So no web view
  dismisses it for one that has yet to show it. A web view that was sent it
  and answered nothing for three seconds has passed it up itself
  ([The web view answers](#the-web-view-answers)).
- One `announcement` shows at a time. The next is sent once the one before
  it is over, or waits only for web views that cannot show it now.
- A web view that is not `visible` is sent the `announcement` once it can be
  seen again, however much later that is, as long as its connection lasts.
- Nothing is kept for a web view that connects later, or for one whose
  connection was lost. With no web view connected no `announcement` is
  raised. The same words are always printed on the serving machine's
  terminal and recorded in its log.
- A browser that is revoked is closed, and is sent no `announcement` of it.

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
