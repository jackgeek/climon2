# Web monitor to web view

What a [web monitor](../../../../GLOSSARY.md#web-monitor) and a
[web view](../../../../GLOSSARY.md#web-monitor) send each other: the HTTP
requests that load the page and pair a browser, and the messages on the one
[WebSocket](../TERMS.md#websocket) each web view keeps.

**Status: agreed in
[#1143](https://github.com/jackgeek/climon2/issues/1143). Implemented so far:
the HTTP paths and pairing with a code, as their own pages say, and the
socket up to a web view that has said `hello`, is told the state of the
monitor and its sessions, and is pinged
([#1337](https://github.com/jackgeek/climon2/issues/1337)), and the rules
that every message and every request of a web view is held to
([#1338](https://github.com/jackgeek/climon2/issues/1338)): [Framing](#framing)
and [`result`](result.md). The page holds the web monitor's messages to
the same rules, but does not see a field that is given twice
([#1387](https://github.com/jackgeek/climon2/issues/1387)). 4001 is sent on
macOS and Linux
([#1415](https://github.com/jackgeek/climon2/issues/1415)). Of the messages below, those with a page of their
own are implemented. Any other that a web view sends closes the socket with
code 4007 until its ticket builds it.**
This page names every message, field and close code. A page for each message
is written with the code that sends it. The behaviour behind the messages is
decided on the tickets of
[Chart the web monitor specification](https://github.com/jackgeek/climon2/issues/229).

**Audience:** Integrators and Contributors.

## Shared terms

Use the [overview](../README.md), the
[domain glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md) alongside every page.

- The **page** is the document, script and stylesheet a browser loads from
  the web monitor. One open page is one web view.
- The **build** is a hash of the page's files, compiled into the web monitor
  and into the page. It tells any two versions apart.
- An **address** is what the browser's address bar names without a path, such
  as `https://buildbox.example.net` or `http://localhost:7280`. It is
  `localhost` or a [public address](../../../../GLOSSARY.md#web-monitor).
- A **session reference** names one session. It is the
  [session ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts) for a
  session of the serving machine, and `<relay>/<session ID>` for a session of
  a [relay](../../../../GLOSSARY.md#monitor-links), where `<relay>` is the
  relay's public key in hexadecimal.
- A **restoration number** counts the times a web view was told to start
  drawing again. The web monitor adds one for each `show`.

## Contents

| Document | Purpose |
|---|---|
| [http.md](http.md) | Every HTTP path, what answers without a credential, and the refusals. |
| [sign-in.md](sign-in.md) | How a browser signs in, pairs with a code and pairs with a passkey: the exact bytes signed and derived. |
| [post-pair.md](post-pair.md) | `POST /pair`: a new browser enters a pairing code. |
| [post-pair-status.md](post-pair-status.md) | `POST /pair/status`: that browser asks what became of its pairing. |
| [post-passkey-challenge.md](post-passkey-challenge.md) | `POST /passkey/challenge`: a new browser asks for the challenge of a pairing with a passkey. |
| [post-passkey.md](post-passkey.md) | `POST /passkey`: that browser returns the challenge with the passkey that was used for it. |
| [challenge.md](challenge.md) | `challenge`: the web monitor asks a browser to prove its key. |
| [sign-in-message.md](sign-in-message.md) | `sign_in`: the browser's answer, and the one refusal. |
| [hello.md](hello.md) | `hello`: a signed-in web view starts. |
| [ping.md](ping.md) | `ping`: either side asks whether the other is there. |
| [pong.md](pong.md) | `pong`: the answer to a `ping`. |
| [setup.md](setup.md) | `setup`: what does not change while a web view is connected. |
| [monitor.md](monitor.md) | `monitor`: the monitor's start, its discovery error and the count of sessions that need attention. |
| [sessions.md](sessions.md) | `sessions`: the rows that changed and the sessions no longer listed. |
| [relays.md](relays.md) | `relays`: the relays, how the link to each stands, and what applies to it. |
| [relay-pair.md](relay-pair.md) | `relay_pair`: a web view has the web monitor pair with a relay. |
| [relay-edit.md](relay-edit.md) | `relay_edit`: a web view changes a relay's name, its address or both. |
| [relay-disconnect.md](relay-disconnect.md) | `relay_disconnect`: a web view closes the link to a relay. |
| [relay-reconnect.md](relay-reconnect.md) | `relay_reconnect`: a web view has the link to a relay dialled again. |
| [relay-forget.md](relay-forget.md) | `relay_forget`: a web view forgets a relay. |
| [selection.md](selection.md) | `selection`: what this web view shows. |
| [bindings.md](bindings.md) | `bindings`: the commands and their keys. |
| [binding-set.md](binding-set.md) | `binding_set`: a web view gives a command another key. |
| [binding-remove.md](binding-remove.md) | `binding_remove`: a web view takes a key from a command. |
| [binding-reset.md](binding-reset.md) | `binding_reset`: a web view gives one command its default keys again, or every command. |
| [availability.md](availability.md) | `availability`: the commands that cannot run now, and why. |
| [session-select.md](session-select.md) | `session_select`: a web view selects a session and takes it. |
| [attention-jump.md](attention-jump.md) | `attention_jump`: a web view goes to the newest session that needs attention. |
| [session-acknowledge.md](session-acknowledge.md) | `session_acknowledge`: a web view says that its user came back to its session. |
| [session-take-control.md](session-take-control.md) | `session_take_control`: a web view takes control from its take control screen. |
| [session-delete.md](session-delete.md) | `session_delete`: a web view deletes a session, as its user confirmed it. |
| [annotations-set.md](annotations-set.md) | `annotations_set`: a web view saves a session's name, colour or note. |
| [paste.md](paste.md) | `paste`: a web view begins a paste into its session. |
| [snapshot-take.md](snapshot-take.md) | `snapshot_take`: a web view asks for the screen and history of its session as plain text. |
| [clipboard-pull.md](clipboard-pull.md) | `clipboard_pull`: a web view asks for the text that a session last copied. |
| [part.md](part.md) | `part`: one part of that paste, of that snapshot, or of that copy. |
| [part-ack.md](part-ack.md) | `part_ack`: the side that takes the parts has taken these. |
| [input-discarded.md](input-discarded.md) | `input_discarded`: the session could not take some of a web view's input. |
| [break.md](break.md) | `break`: the user of a web view pressed Ctrl+Break in its session. |
| [show.md](show.md) | `show`: the web monitor tells a web view to draw a session from the start. |
| [ack.md](ack.md) | `ack`: a web view says how much it has drawn. |
| [acted.md](acted.md) | `acted`: a web view says that its user did something there. |
| [report.md](report.md) | `report`: a web view says how it presents its session. |
| [toast.md](toast.md) | `toast`: the toast that a web view is to show now. |
| [toast-shown.md](toast-shown.md) | `toast_shown`: a web view shows it in full. |
| [toast-blocked.md](toast-blocked.md) | `toast_blocked`: a web view has no clear spot for it. |
| [bell.md](bell.md) | `bell`: a web view rings once for a toast. |
| [toast-dismissed.md](toast-dismissed.md) | `toast_dismissed`: the user of a web view dismissed it. |
| [notification-tap.md](notification-tap.md) | `notification_tap`: the user of an open page tapped a notification. |
| [policy-violation.md](policy-violation.md) | `policy_violation`: a web view says that its browser refused the page something under the content security policy. |
| [preferences.md](preferences.md) | `preferences`: the web view preferences that every web view shares. |
| [preference-set.md](preference-set.md) | `preference_set`: a web view changes one of them. |
| [browsers.md](browsers.md) | `browsers`: every paired browser and passkey, and who is connected. |
| [browser-rename.md](browser-rename.md) | `browser_rename`: a web view renames one paired browser. |
| [browser-revoke.md](browser-revoke.md) | `browser_revoke`: a web view revokes one paired browser. |
| [browser-mute.md](browser-mute.md) | `browser_mute`: a web view turns one paired browser's notifications off. |
| [result.md](result.md) | `result`: the one answer to a request. |
| [pairing.md](pairing.md) | `pairing`: the pairing of another browser that this paired browser started. |
| [pairing-start.md](pairing-start.md) | `pairing_start`: a web view starts pairing another browser. |
| [pairing-approve.md](pairing-approve.md) | `pairing_approve`: a web view approves the browser that entered the code. |
| [pairing-cancel.md](pairing-cancel.md) | `pairing_cancel`: a web view cancels its paired browser's pairing. |
| [passkey-begin.md](passkey-begin.md) | `passkey_begin`: a web view asks for a challenge to make a passkey with. |
| [passkey-add.md](passkey-add.md) | `passkey_add`: a web view adds the passkey a device made. |
| [passkey-revoke.md](passkey-revoke.md) | `passkey_revoke`: a web view removes a passkey. |
| [notice.md](notice.md) | `notice`: a brief message for one web view alone. |
| [notification.md](notification.md) | The notification payload, and the request that hands it to a push service. |
| [notifications-key.md](notifications-key.md) | `notifications_key`: a web view asks for the key its browser subscribes with. |
| [notifications-on.md](notifications-on.md) | `notifications_on`: a web view turns its browser's notifications on. |
| [notifications-off.md](notifications-off.md) | `notifications_off`: a web view turns its browser's notifications off. |
| [notifications-hide-names.md](notifications-hide-names.md) | `notifications_hide_names`: a web view chooses fixed words for its browser's notifications. |

## Lifecycle

1. The browser loads the page. The page checks that it runs in a secure
   context and removes what an impostor may have left: every worker but the
   notification worker, and every cache. A page that a worker controls
   goes no further on that load. The notification worker's scope holds no
   page, so any worker that controls the page is another program's.
   - When the browser says that it removed the registration of that
     worker, and the page is not here by such a reload already, the page
     reloads. The next load is under no worker and goes on from here. A
     pairing code in the address is still there for it. Across the reload
     the page keeps a marker in the tab's session storage, which holds
     nothing else and which the next page deletes.
   - Otherwise the page stops. It opens no socket and asks for nothing,
     and goes on saying that climon2 could not start in this browser and
     to clear the site's data. A reload by the user tries again. A tab
     that allows no session storage stops too: its page could not tell
     that it had reloaded.
2. The page opens `/socket?build=<build>`. The web monitor checks the build
   before anything else ([Versions](#versions)).
3. The web monitor sends `challenge`. The page answers `sign_in`, and may send
   `hello` straight after it. A browser the web monitor does not accept is
   closed with "not paired".
4. After `hello` the web monitor sends every state message once, then a `show`
   if the web view is to draw a session. It sends nothing between `challenge`
   and `hello`.
5. Both sides send the messages below until one closes the socket.

The web monitor allows 10 seconds from accepting the connection to a valid
`sign_in`, then 10 seconds for `hello`. The page gives up an attempt that has
no accepted upgrade in 10 seconds, or no state message 10 seconds after the
socket opened.

## Versions

The page and the web monitor have no compatibility between versions: every
message may change in any release. Four things never change, so that a page of
any version can learn that it is out of date:

1. The socket is at `/socket`.
2. The page states its build in the query parameter `build`, on `/socket` and
   on every `POST`.
3. A web monitor whose build differs accepts the socket and closes it at once
   with code 4000, before sending anything.
4. A web monitor whose build differs answers a `POST` with status 409.

On code 4000 or status 409 the page reloads itself, with two exceptions:

- It holds text that its user typed and has neither inserted nor saved: in
  the composer, or in a session's name or note. It says
  `climon2 was upgraded. Reload to continue.`, shows that text to be copied,
  and waits for the user.
- It has just reloaded itself for this reason. It says
  `This page is out of date.` with a Reload button and does not try again, so
  a page can never reload in a loop.

So that the next page knows, the page leaves a marker before it reloads
itself, in the browser's session storage, which belongs to that one tab. The
marker holds the session reference of the session that the page showed last, or
nothing, and nothing else. The next page deletes it as it reads it. It then says
[`hello`](#hello) as a page that connected again `itself`, with that session,
so the web monitor takes the session from nobody for it. A page that its user
sees may then ask for control as any other does. A page that has to pair first, or that its
user reloads, says that its `user` opened it. A page counts as just reloaded until the
web monitor sends it a challenge or answers its `POST` with status 200. Where
the browser keeps no session storage, the page does not reload itself and
shows the button at once.

## Framing

- A text message is one [JSON](../TERMS.md#json) object with a `type` field.
- A binary message carries terminal [bytes](../TERMS.md#byte) and nothing
  else.
- No message in either direction is larger than 65,536 bytes. Anything larger
  is sent in parts ([Parts](#parts)).
- A message is a protocol violation when it is larger than that, is not
  JSON or not one JSON object, has an unknown `type`, an unknown or missing
  field, a field given twice or a value out of range, or is not allowed
  yet. So is a request whose `id` does not rise ([Requests](#requests)).
  Either side then closes with code 4007.
- A violation takes no effect: nothing the message asks for is done, and no
  other web view is told of it or closed for it. The web monitor knows a
  message that is too large from its start, keeps none of it, and reads no
  message from that connection afterwards. From a browser that has not
  signed in yet, such a message ends the connection without a close code.
- The web monitor writes no message larger than the limit. If it ever made
  one, it would end that connection and send none of it.
- The WebSocket's own pings and compression are not used.
- Times are whole milliseconds. A point in time is milliseconds since the Unix
  epoch, by the web monitor's clock.

Text that came from a session, a relay or another browser is sent as plain
text. The page shows it as text and never as markup.

### Terminal bytes

Implemented ([#1339](https://github.com/jackgeek/climon2/issues/1339)).

| Direction | Layout | Meaning |
|---|---|---|
| Web monitor -> web view | The bytes alone | They belong to the latest [`show`](show.md). |
| Web view -> web monitor | Restoration number (`u32`, [big endian](../TERMS.md#big-endian)), then one byte for the kind, then at least one byte of input | Input made on the `show` with that number. Kind 0 is keys, exactly as xterm.js encoded them. Kind 1 is a mouse report. |

What the web monitor sends is text and cell control only. Before a byte of
a session reaches a browser, the web monitor removes every
[C1](../TERMS.md#c1-and-del) control, in its one-byte form and as a
character, every [OSC](../TERMS.md#osc) sequence and every other string
sequence with its content, and every byte that is not well-formed
[UTF-8](../TERMS.md#unicode-and-utf-8). A page must still treat the bytes as
untrusted: this is one of two checks, and the page's own is the other.

The web monitor decides which input reaches a session:

- Input for the latest `show` is taken once the web view has acknowledged
  the whole of that
  [restoration](../../../../GLOSSARY.md#restoration-and-presentation)
  ([`ack`](ack.md)). Until then it is dropped.
- A change of size restores the session again and brings a new `show`. Keys
  typed on the picture before it, or on the new one before it is
  acknowledged, are kept and reach the session in order and once when the
  new restoration is ready. At most 64 KiB is kept. A `size` of null and then
  the size of before is a change of size too. This holds only when the
  picture before was acknowledged whole, and only within one
  [control period](../../../../GLOSSARY.md#protocol-and-plugin-concepts).
- A mouse report is never kept. It is dropped unless it was made on the
  latest `show`, that restoration is acknowledged whole, and the web view
  still reports the size of that `show`.
- A web view that [falls behind](#the-acknowledged-window) may still type.
  Keys typed on the picture it has, or on the new one before it is
  acknowledged, reach the session at once, so that a user can stop a program
  that writes faster than their browser draws. This holds within the same
  limits as over a change of size. A mouse report or a [`paste`](paste.md)
  made meanwhile reaches no session.
- The web monitor may [fall behind](../daemon-client/README.md#falling-behind)
  its session's output itself. The session daemon then restores the session
  for it again, which brings a new `show` at the same size. Keys typed
  meanwhile are taken as over a change of size
  ([#2548](https://github.com/jackgeek/climon2/issues/2548)).
- After any other new `show`, of another session, of a session chosen again
  or after control was lost and gained again, input for an older restoration
  number is dropped and reaches no session.
- Ctrl+Break is a message of its own, [`break`](break.md). It keeps its place
  among the keys, and is never kept for later.
- Dropped input is not an error and gets no answer.
- There is no limit on how fast input may come. What the session cannot take
  is discarded, is not sent later, and the web view is told with
  [`input_discarded`](input-discarded.md).
- A binary message is a protocol violation when it is shorter than six
  bytes, has another kind, comes before the first `show`, or names a
  restoration number above that of the latest `show`.

### The acknowledged window

Implemented ([#1382](https://github.com/jackgeek/climon2/issues/1382)).

A page cannot hold back what a [WebSocket](../TERMS.md#websocket) brings it.
So the web view says with [`ack`](ack.md) how many bytes of its session it has
drawn, and the web monitor sends no more than the web view keeps up with:

- **512 KiB unacknowledged.** The web monitor sends a binary message only
  when that message and every byte the web view has not acknowledged are
  524,288 bytes together at most. The bytes of an older `show` count too,
  until an `ack` names the latest one.
- **A restoration larger than that** is sent like any other bytes: a part, and
  more as the web view acknowledges. It is never cut short for the window.
- **1 MiB queued.** What the session writes meanwhile waits behind the
  restoration, 1,048,576 bytes at most. What is left of the restoration waits
  too and does not count toward that number.
- **Falling behind.** When more would wait, the web monitor discards
  everything that waits, what is left of the restoration too. Nothing of the
  session is sent until acknowledgements resume: the first `ack` that says
  that more was drawn, or at once when nothing is unacknowledged. Then one new
  [`show`](show.md) comes, of the session as it is by then.
- **Input while behind:** keys reach the session, and nothing else does
  ([Terminal bytes](#terminal-bytes)). The session does not count as viewed.
- **Text messages do not wait for the window.** Pings, answers, state messages
  and `show` itself are sent as the connection takes them. For a web view
  whose connection takes nothing, only the newest of each state message
  waits.

A web view is never closed for being slow. It is closed for silence: 15
seconds in which nothing at all came from it ([`ping`](ping.md)). A ping
arrives behind the bytes that were sent before it, so on a slow connection the
acknowledgements are what shows that the web view is there. One that sends an
`ack` for each message it drew stays as long as a message of 64 KiB takes less
than 15 seconds to reach it and be drawn.

One web view that is behind slows neither its session nor another web view.

### Parts

Content that may not fit one message is sent as a run of `part` messages,
numbered from 0. At most 8 parts of one run are unacknowledged. Session bytes,
pings and other messages pass between parts.

| Content | Direction | Total limit |
|---|---|---|
| Paste | Web view -> web monitor | 1 MiB of text, refused whole in the page before anything is sent |
| [Clipboard copy](../../../../GLOSSARY.md#status-and-attention) | Web monitor -> web view | `monitor.limits.payload.clipboard_kib` |
| Snapshot for the copy panel | Web monitor -> web view | `web.limits.show_bytes` |

Text is cut between [Unicode scalar values](../TERMS.md#unicode-scalar-value).
Nothing of a run is used until its last part has arrived. A lost connection
ends every run, and none is resumed.

The side that takes a run acknowledges its parts with
[`part_ack`](part-ack.md), and one of them stands for every part before it
too. The last part has none: what completes the run follows it. A part that
is not the last holds text.

A paste ([`paste`](paste.md)), a snapshot
([`snapshot_take`](snapshot-take.md)) and a clipboard copy
([`clipboard_pull`](clipboard-pull.md)) travel so.

Lists have no such run. `sessions` sends each changed row on its own, many
to a message, and `relays` sends its whole list each time.

## Messages from the web monitor

### Opening and liveness

| Type | Fields | Purpose |
|---|---|---|
| [`challenge`](challenge.md) | `nonce` | Ask the browser to prove its credential. See [sign-in](sign-in.md). |
| [`ping`](ping.md) | | Sent every 5 seconds. The web view answers `pong`. |
| [`pong`](pong.md) | | Answers the web view's own `ping`. |

Each side counts the other lost after 15 seconds of receiving nothing.

### State

Each state message replaces the one before it. For a web view that is behind,
the web monitor keeps only the newest of each.

| Type | Fields | Purpose |
|---|---|---|
| [`setup`](setup.md) | `browser` ([browser ID](../../../../GLOSSARY.md#web-monitor)), `address`, `wide_from_px`, `header_items`, `strip_items`, `show_key_hints`, `limits`, `notifications` | What does not change while connected. `limits` holds the clipboard limit. `notifications` is true when a browser can turn notifications on here, and false otherwise; the key to subscribe with comes from [`notifications_key`](notifications-key.md). An items list is null for the defaults. |
| [`monitor`](monitor.md) | `starting`, `discovery_error`, `attention` | The monitor as a whole. `starting` is null or `{total, ready}`. `attention` is how many connected sessions need attention, for the count in the page title. |
| [`sessions`](sessions.md) | `rows`, `gone`, `complete` | Rows that are new or changed, and session references no longer listed. `complete` is false until the first full list has been sent. |
| [`selection`](selection.md) | `session`, `view`, `control`, `message`, `older_omitted` | What this web view shows. See [Selection](#selection). |
| [`relays`](relays.md) | `rows`, `notice` | The links dialog and the links slot. It holds the whole list each time. `notice` is set while changes are not followed. |
| [`toast`](toast.md) | `toast` | The [toast](../../../../GLOSSARY.md#status-and-attention) showing now, or null: `{id, kind, state, session, machine, text, detail, remaining_ms}`. Not sent before the web view's first toast. |
| [`bindings`](bindings.md) | `prefix`, `take_control`, `commands`, `notice` | The key table: for each command its ID, its group, where its keys act (`scope`), whether its saved entry is ignored, keys, each key's source and warnings. `notice` names a problem with the saved file. |
| [`availability`](availability.md) | `commands` | For the selected session, each command that cannot run now and why. |
| [`preferences`](preferences.md) | one field for each [web view preference](../../behaviour/web-monitor/preferences.md) | Sent to every web view when any of them changes. |
| [`browsers`](browsers.md) | `browsers`, `passkeys` | Every paired browser (`id`, `name`, `address`, `paired`, `last_used`, `views`, `since`, `notifications`, `hide_names`) and every passkey (`id`, `name`, `added`, `last_used`). The last two fields of a browser are not sent yet. |
| [`pairing`](pairing.md) | `pairing` | The browser pairing this paired browser started, or null. See [Pairing another browser](#pairing-another-browser). |

A row of `sessions` is `{session, machine, name, title, command, colour,
note, state, letter, status, changed, order, history, copy, delete,
delete_label, delete_error, annotate}`:

- `machine` is the name of the session's relay, or null for a session of the
  serving machine.
- `name`, `title`, `colour` and `note` are null when unset. A long title or
  command is cut with `…`, so that a row always fits a message.
- `state` is the status as a closed set of words, `letter` the letter that
  stands for it on a session shown as a circle, and `status` its text.
- `changed` is when the status changed. The page sorts by `order`, a number,
  then by `changed` with the newest first, then by session ID. That is the
  monitor's order.
- `copy` is null or `{number, size}`: the session's latest clipboard copy.
- `delete` is `terminate`, `remove` or `pending`: what Delete offers.
  `delete_label` is the same in words, or null while one is under way.
- `delete_error` is null, or why the latest Delete did not end the session.
- `annotate` is null, or why annotations cannot be changed now.

A row of `relays` is `{relay, name, down, state, label, version, address,
last_linked, fingerprint, paired, reason, commands}`
([`relays`](relays.md)). A session's relay is the first half of its session
reference.

### Events

| Type | Fields | Purpose |
|---|---|---|
| [`show`](show.md) | `restoration`, `session`, `columns`, `rows` | Discard everything drawn, take exactly this size, and draw the binary messages that follow. |
| [`part`](part.md) | `id`, `number`, `text` or `rows`, `last` | One part of the answer to request `id`. A snapshot sends `rows`, each `{text, wrapped}`. A copy sends `text`. |
| [`part_ack`](part-ack.md) | `id`, `number` | The web monitor has taken this part of a paste, and every one before it. |
| [`result`](result.md) | `id`, `error`, and fields of the request | The one answer to a request. `error` is null when it succeeded. |
| [`bell`](bell.md) | `toast` | Ring once for this toast. Dropped for a web view that is behind. |
| [`notice`](notice.md) | `text` | A brief message for this web view alone. |
| [`input_discarded`](input-discarded.md) | | The session could not take some of the web view's input. |

## Messages from the web view

### Reports

Reports have no answer.

| Type | Fields | Purpose |
|---|---|---|
| [`sign_in`](sign-in-message.md) | `key`, `signature` | Answers `challenge`. See [sign-in](sign-in.md). |
| [`hello`](hello.md) | `opened`, `session`, `notification`, `report` | Start. See [Hello](#hello). |
| [`pong`](pong.md) | | Answers `ping`. |
| [`ping`](ping.md) | | Asks whether a connection that reads as open still works. |
| [`ack`](ack.md) | `restoration`, `bytes` | Bytes drawn since that `show`. |
| [`break`](break.md) | `restoration` | The user pressed Ctrl+Break on the picture of that `show`. |
| [`part_ack`](part-ack.md) | `id`, `number` | The page has taken this part of a snapshot or of a clipboard copy, and every one before it. |
| [`report`](report.md) | `visible`, `focused`, `presence`, `size`, `scrolled`, `highlighted` | How the web view presents its session. `presence` is `covered`, `glanced` or `viewed`. `size` is `{columns, rows}`, a size a session can have, or null with no room. |
| [`acted`](acted.md) | | The user did something that sends nothing else. At most one every 10 seconds. |
| [`toast_shown`](toast-shown.md) | `toast` | The toast is fully drawn and visible. |
| [`toast_blocked`](toast-blocked.md) | `toast`, `held` | The toast has no room or no clear spot, or is held back. |
| [`toast_dismissed`](toast-dismissed.md) | `toast` | The user dismissed it. |
| [`notification_tap`](notification-tap.md) | `notification` | The user of a page that is open tapped a notification that carried this number. |
| [`policy_violation`](policy-violation.md) | `directive`, `blocked` | The browser refused something under the content security policy. |

### Requests

Every request carries `id`, a whole number from 0 that rises by at least one
with each request on a connection. Each is answered by exactly one
[`result`](result.md). A request whose `id` is not above the one before it is
a protocol violation. A request in flight when the connection is lost is
never sent again.

| Type | Fields | Purpose |
|---|---|---|
| [`session_select`](session-select.md) | `session` | Select a session and take it. Every deliberate choice is this one message: a row, Next, Previous, a toast or a swipe. |
| [`attention_jump`](attention-jump.md) | | Select the newest session needing attention, and take it. |
| [`session_take_control`](session-take-control.md) | `session` | Take control from the placeholder. |
| [`session_acknowledge`](session-acknowledge.md) | `session` | Acknowledge attention once the session is viewed, after an explicit return to it. |
| [`session_delete`](session-delete.md) | `session`, `offer` | A confirmed Delete. `offer` is what the dialog offered, `terminate` or `remove`. A changed offer is refused. |
| [`annotations_set`](annotations-set.md) | `session`, one of `name`, `colour`, `note` | Save one field. Null unsets it. |
| [`paste`](paste.md) | `session`, `restoration` | Begin a paste. Its [`part`](part.md) messages follow. |
| [`clipboard_pull`](clipboard-pull.md) | `session` | Fetch the session's clipboard copy, as parts. A later one takes the place of an earlier one, in any web view. |
| [`snapshot_take`](snapshot-take.md) | `session` | Fetch the screen and history as plain text, as parts. One at a time for each web view. |
| [`binding_set`](binding-set.md) | `command`, `key`, `replace` | Bind a key. Refused with `conflict` and the other command's ID unless `replace` is true. |
| [`binding_remove`](binding-remove.md) | `command`, `key` | Remove a key. |
| [`binding_reset`](binding-reset.md) | `command` | Restore one command's keys, or all when null. |
| [`preference_set`](preference-set.md) | `name`, `value` | Change one web view preference. |
| [`relay_pair`](relay-pair.md) | `relay`, `address`, `pin` | Pair with a new relay at `address`, or again with the remembered `relay`. One at a time for the whole web monitor. Its `result` comes when the pairing has ended. |
| [`relay_edit`](relay-edit.md) | `relay`, `name`, `address` | Change a relay's name, address or both. Null leaves one as it is. |
| [`relay_disconnect`](relay-disconnect.md), [`relay_reconnect`](relay-reconnect.md), [`relay_forget`](relay-forget.md) | `relay` | The links dialog's commands. |
| [`pairing_start`](pairing-start.md) | `address` | Start pairing another browser. |
| [`pairing_approve`](pairing-approve.md) | `name` | Approve it under this name. |
| [`pairing_cancel`](pairing-cancel.md) | | Cancel it. |
| [`browser_rename`](browser-rename.md) | `browser`, `name` | Rename a paired browser. |
| [`browser_revoke`](browser-revoke.md) | `browser` | Revoke one. Its own ID means "Forget this browser". |
| [`browser_mute`](browser-mute.md) | `browser` | Turn a browser's notifications off. Nothing turns another browser's on. |
| [`passkey_begin`](passkey-begin.md) | | Ask for a challenge to make a passkey with. See [sign-in](sign-in.md#adding-a-passkey). |
| [`passkey_add`](passkey-add.md) | `name`, `credential`, `client_data`, `attestation` | Add the passkey a device made. |
| [`passkey_revoke`](passkey-revoke.md) | `passkey` | Remove a passkey, named by its [passkey ID](sign-in.md#the-passkey-id). |
| [`notifications_key`](notifications-key.md) | | Ask for the key this browser subscribes with. The home's notification key is made by the first such request. |
| [`notifications_on`](notifications-on.md) | `endpoint`, `key`, `secret` | Subscribe this browser. |
| [`notifications_off`](notifications-off.md) | | Unsubscribe this browser. |
| [`notifications_hide_names`](notifications-hide-names.md) | `hide` | Use fixed words in this browser's notifications. |

The web view's own [`part`](part.md) is `{id, number, text, last}`, for a paste.

Each action of the monitor library has exactly one message above, with two
exceptions. Scrolling happens inside the page, which reports `scrolled`. A
change of size is part of `report`. Keys and mouse reports are both the bytes
of a binary message, which says which of the two it carries
([Terminal bytes](#terminal-bytes)). Ctrl+Break has no byte, and is
[`break`](break.md).

## Rules for particular messages

### Hello

`opened` says why the page connected:

| Value | When | Effect |
|---|---|---|
| `user` | The user opened or reloaded the page, or pressed Reconnect in one that [gave way or found no room](#close-codes) | Goes to the session this paired browser showed last, and takes it from another web view. With [16 web views](#how-many-web-views) open it displaces one. |
| `notification` | The user tapped a notification, and the tap opened the page | Goes to the session of `notification`, the number after `#notification=` in the address, and takes it. With a number that stands for no session, or for one that is no longer listed, it goes nowhere and shows its sessions list. It displaces one as `user` does. |
| `itself` | The page reconnected or reloaded itself | Resumes `session` only if nobody took it meanwhile. Displaces nobody. |

`report` is the first `report`, so the web monitor knows the size before it
sends a `show`.

What a page opened by the user goes to is kept in the web monitor's record of
the paired browser, and the page neither keeps nor sends it:

- The session shown last is the last one that the user of any web view of
  that paired browser selected with [`session_select`](session-select.md),
  went to with [`attention_jump`](attention-jump.md) or took with [`session_take_control`](session-take-control.md), where the
  `result` had no error. A session that came back to a web view without a
  request changes nothing.
- Another web view that shows the session is sent the take control screen,
  as when a user selects the session elsewhere. A session that another client
  controls is not taken from it: the web view is sent the `placeholder`.
- The web view also gets the `placeholder` for a session that nobody
  controls, when this web monitor process has not controlled it before or
  another client has controlled it since. The web monitor then cannot ask for
  it without the risk of taking it from another client.
- A session that has ended or is no longer listed is not gone to, also while
  its history can still be read. When the
  web monitor has only just started, it finishes its first look for sessions
  before it decides. A session that the user selects meanwhile comes first.
- A paired browser that is revoked or expires, or is paired anew, has no
  session shown last.

A page that connects again by itself comes back to `session`:

- It has the session back at once, as its user left it, when its earlier web
  view still has it. That is so for 15 seconds after the web monitor found
  the earlier connection lost, and before it found that. Nobody sees the
  session change hands, and the earlier connection ends.
- After that it has the session back if it was the last web view to have it
  and no other client controlled it since.
- Otherwise the session is selected and the web view gets the `placeholder`.
  Nothing is taken from anybody.
- `page` says which page connects again. It counts only together with the
  paired browser that signed in: another tab, and another paired browser,
  has no part in what the page had. Of two tabs that connect again at once
  the one that had the session has it back, whichever comes first.
- The web monitor remembers in memory what the latest 64 pages had. A page
  that it does not know, as every page after the web monitor was started
  again, had nothing.
- A session that has ended is selected with its history. One that is no
  longer listed leaves the web view with no session and no error.
- The `show` starts at the newest row, and nothing that the user did during
  the loss is sent. Coming back acknowledges no attention.

### How many web views

At most 16 web views are connected to a web monitor, of all its paired
browsers together. One counts from its `hello` until its socket is closed or
its connection is found lost. One that is lost does not count, also in the 15
seconds for which its session is kept.

- With 16 connected, a web view whose `opened` is `user` or `notification`
  displaces one. A web view that is not `visible`, by its last
  [`report`](report.md), goes before one that is. Of either kind the one goes
  whose user used it longest ago.
- Opening the page is a use, and so are typing, a mouse report, every request
  and [`acted`](acted.md). A `report` is none, nor is anything else that a
  page sends by itself.
- The displaced web view is closed with code 4005. Its session goes back at
  once, as when its user selects another one: nothing is kept for 15 seconds.
- With 16 connected, a web view whose `opened` is `itself` is closed with code
  4005 before it is told anything. It displaces nobody. What the web monitor
  keeps of its page's earlier web view stays as it was.
- A page that connects again by itself before its earlier connection was found
  lost takes that one's place, so it is let in.
- The newer connection of a page is the one that got its
  [`challenge`](challenge.md) later. A `hello` that arrives on the older one
  after the newer one was let in has no effect, and that connection ends
  without a close code. A page therefore gives up a connection before it makes
  another, and says `hello` on none that it gave up.
- Coming back by itself is no use: the web view was used when its page was
  before. The web monitor remembers that in memory for the latest 64 pages. A
  page that it does not know counts as used longest ago.

### Memory for a web view

A web view also needs room in the web monitor's memory
(`monitor.limits.memory.total_bytes`). All that the web monitor may ever hold
for it is reserved at its `hello`, before it is told anything
([Web views in the total](../../behaviour/monitor/operational-limits.md#web-views-in-the-total)).
Until then the web monitor reads nothing more from it.

- When there is too little, the sessions' history is shortened first, by the
  monitor's own order.
- When that is not enough, a web view whose `opened` is `user` or
  `notification` displaces one, in the order above and with code 4005. It
  displaces one at most, and only when that makes enough room.
- Otherwise the new web view is closed with code 4006. So is one whose
  `opened` is `itself`, which displaces nobody.
- A lost web view needs no memory in the 15 seconds for which its session is
  kept. Its page needs room again when it comes back, so it can be closed with
  code 4006 then.

### Selection

`view` is what the web view draws in the session's place:

| Value | Meaning |
|---|---|
| `none` | No session is selected. |
| `live` | The live terminal. This is the [holding web view](../../../../GLOSSARY.md#web-monitor). |
| `history` | Retained history, read-only, in any number of web views at once. `message` is its banner, which says whether it reconnects. |
| `placeholder` | Controlled elsewhere, or held by another web view. No session content. |
| `empty` | No terminal content is available. `message` is how the session stands. |
| `too_large` | The screen alone is larger than the web view's limit. `message` says so. No session content. |

`control` is `controlling`, `not_controlling`, `acquiring`, `restoring`,
`history` or null. Losing a session to another web view arrives as a new
`selection`, with no separate event.

A session can come back to a web view that did not ask for it. When the web
view that holds a session selects another one, the session goes back to the
web view that held it before and still has it selected. When the holding web
view's connection is lost, the web monitor keeps control of the session for
15 seconds and sends it nothing, and then the session goes back the same
way. A web view that gets a session back is sent a `selection` and a
[`show`](show.md), as after its own
[`session_select`](session-select.md). It is never given a session that
another client controls: it stays on the take control screen until its user
takes control. With no web view to go back to, the web monitor gives up
control of the session.

### Keys

The page decides what a key does, because a browser must be told during the
key press whether to keep its own action. It uses `bindings` and the key mode
in `preferences`, under the
[routing rules](../../behaviour/monitor/keys.md#routing-a-key) every monitor
follows. It sends the bytes xterm.js made, or the request of the command.
Ctrl+Break is no key of that table: the page sends [`break`](break.md) for it
in every key mode, and a prefix that waits goes on waiting. It
also filters the sessions list and ranks the command palette itself.

A text field of the page, such as the composer, keeps the keys that edit text in
it, and no command runs by them there. The
[web monitor's README](../../../../crates/climon2-web/README.md#keys) lists
them. The session's terminal is no text field.

The monitor library still owns the table. It checks every key a user binds and
says which commands are available. Both sides are tested against one file of
cases generated from the library.

### Pairing another browser

[`pairing`](pairing.md) reaches every web view of the paired browser that
started it, and no other's:

| Field | Meaning |
|---|---|
| `state` | `code` while waiting for the new browser, `check` once it has entered the code. |
| `address` | The address the pairing is for. In `check`, the address the new browser used. |
| `code`, `expires_ms` | In `code`: the [pairing code](../../../../GLOSSARY.md#web-monitor) and the time it has left. |
| `check_number`, `suggested_name` | In `check`: what to compare, and a name to start from. |

When a browser was paired, every web view is sent a [`toast`](toast.md) of
the kind `announcement`. When nobody was paired, how it ended arrives as a
[`notice`](notice.md).

The pairing outlives the connection it was started on. It returns in any web
view of the same paired browser, and it is cancelled when that browser has
had no web view connected for five minutes.

### Clipboard copies and snapshots

- The web monitor fetches and checks the whole copy before it sends the first
  part, so a copy that fails sends no part. It sends it to the web view that
  asked and to no other, and keeps nothing of it afterwards
  ([`clipboard_pull`](clipboard-pull.md)).
- The page writes to the user's clipboard only after the last part and a
  `result` without an error.
- A snapshot holds the screen, then history from the newest row back, until
  the limit. Its `result` says in `older_omitted` whether history was left
  out. Its memory comes from the web monitor's general budget, and it is
  refused with `no_room` when there is none.

## Errors

`error` is null or `{code, text}`. `text` is null unless the reason came from
the monitor library, a relay or the serving machine.

| Code | Meaning | Sent for |
|---|---|---|
| `gone` | The session, relay, browser or passkey no longer exists. | Any request naming one |
| `unavailable` | It cannot be done now; `text` says why. | Any |
| `invalid` | The value is refused; `text` says why, except for a passkey. | Annotations, bindings, names, relays, `passkey_add` |
| `conflict` | Another command has the key, or the offer changed. | `binding_set`, `session_delete` |
| `busy` | One is already under way. | `relay_pair`, `snapshot_take` |
| `not_saved` | It applies now but could not be saved; `text` says why. | Bindings, preferences |
| `no_room` | The web monitor has no memory for it. | `snapshot_take` |
| `full` | 32 browsers or 32 passkeys already. | `pairing_start`, `pairing_approve`, `passkey_begin`, `passkey_add` |
| `push_host` | Notifications cannot be turned on in this browser. The web view is told no reason; `c2 web status` on the serving machine names the host. | `notifications_on` |
| `no_copy` | The session has no copy. | `clipboard_pull` |
| `ended` | The copy went with the session. | `clipboard_pull` |
| `unreachable` | The session or its link cannot be reached. | `clipboard_pull` |
| `not_arrived` | The session or link was lost during the fetch. | `clipboard_pull` |
| `too_large` | Larger than this monitor accepts. For a snapshot, the screen alone is over the limit. | `clipboard_pull`, `snapshot_take` |
| `not_text` | Not valid [UTF-8](../TERMS.md#unicode-and-utf-8). | `clipboard_pull` |
| `abandoned` | Another web view's fetch replaced it, or a newer one here. | `clipboard_pull` |

## Close codes

Everything definite the web monitor has to say about a connection arrives as a
close code after an accepted upgrade. The close reason text is always empty.

| Code | Reason | The page then |
|---|---|---|
| 4000 | Reload | Reloads itself, or waits for its user where it holds unsaved text ([Versions](#versions)). |
| 4001 | Restarting for an upgrade | Retries at once, then on the usual schedule. |
| 4002 | Stopped | Retries on the usual schedule. |
| 4003 | Not paired | Stops, discards everything it holds and shows the pairing page. |
| 4004 | Address withdrawn | Retries on the usual schedule. |
| 4005 | Displaced: too many web views | Stops and offers Reconnect. |
| 4006 | No room for another web view | Stops and offers Reconnect. |
| 4007 | Protocol violation | Stops, shows an error and offers Reload. |

- 4002 comes to every web view when a signal stops the web monitor, also to
  one that has not said `hello`. Nothing follows it, and nothing the web view
  sends from then on is acted on. The web monitor waits 2 seconds at most for
  its web views to answer the close. A web view that reads too slowly to have
  it by then finds an uncertain loss instead.
- The web view sends only 4007, or 1000 when the user leaves the page.
- Any other code, and a socket that ends without one, is an uncertain loss.
  The page retries on the usual schedule: 1 second doubling to 30, with no
  end.
- 4005 comes to a web view that gave way to another, and to one that connected
  by itself and found [no place](#how-many-web-views). The page keeps what it
  shows, and connects again only when its user asks.
- 4006 comes to a web view that there was
  [no memory](#memory-for-a-web-view) for, before it was told anything. The
  page does as for 4005. It does not say which setting to raise: the web
  monitor's terminal does.
- Reconnect connects as `user` ([Hello](#hello)): another web view gives way.
- 4004 comes to a web view whose public address the web monitor's transport
  withdrew. A request at that address is refused from then on. A transport
  never withdraws an address that the settings list, or `localhost`.
- 4004 comes instead of 4001 when the web monitor restarts for an upgrade and
  its settings no longer give the web view's public address: that address is
  not served after the restart.
- "Not paired" is the one answer to a key the web monitor does not know, a
  signature that does not check and a pairing that was revoked or expired.
- A refused `Host` or `Origin` is an HTTP status, which a page cannot read. It
  is an uncertain loss.

## Example

A web view that the user just opened, with one local session:

```text
<- {"type":"challenge","nonce":"q83vEjRWeJCrze8SNFZ4kKvN7xI0VniQq83vEjRWeJA"}
-> {"type":"sign_in","key":"BF…","signature":"MX…"}
-> {"type":"hello","opened":"user",
    "page":"9c1f04d27ab35e8860f1b2c3d4e5f607","session":null,"notification":null,
    "report":{"visible":true,"focused":true,"presence":"viewed",
    "size":{"columns":120,"rows":40},"scrolled":false,"highlighted":null}}
<- {"type":"setup",…}   and every other state message
<- {"type":"show","restoration":1,"session":"0b7c…","columns":120,"rows":40}
<- binary: the restoration
-> {"type":"ack","restoration":1,"bytes":18211}
-> binary: 00 00 00 01 00 6c 73 0d     the user types "ls" and Enter
```
