# pair

Starts a pairing for `c2 web pair`, and tells the command what becomes of
it. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).
What the new browser sends meanwhile is in
[web-view](../web-view/README.md).

**Status: implemented
([#1332](https://github.com/jackgeek/climon2/issues/1332),
[#1350](https://github.com/jackgeek/climon2/issues/1350)), and for a listed
[public address](../../../../GLOSSARY.md#web-monitor) with
[#1351](https://github.com/jackgeek/climon2/issues/1351). `c2 web pair`
chooses the address and draws the QR code of `link` with
[#1354](https://github.com/jackgeek/climon2/issues/1354). The result `full`
with [#1362](https://github.com/jackgeek/climon2/issues/1362).**

## The command sends

Allowed once, after [hello](hello.md), when the builds are the same.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `pair` |
| `address` | text | The address the pairing is for: `http://localhost:<port>`, or a public address the web monitor is served at, as the `web.addresses` setting would hold it, such as `https://buildbox.example.net`. `localhost` is one address on every port; `c2 web pair` sends the web monitor's own. The code is good at this address alone. |

An `address` the web monitor is not served at closes the connection, and
nothing is started.

## The web monitor answers

Three messages, in this order. The second and third come when their event
happens, which may be minutes later or never. With 32 browsers paired
already, nothing is started: the only message is [ended](#ended) with
`full`, sent at once.

### code

Sent at once.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `code` |
| `code` | text | The [pairing code](../../../../GLOSSARY.md#web-monitor): 8 characters, without the space it is shown with. |
| `expires_ms` | number | How long the code is good for, in milliseconds from now: 120000. |
| `link` | text or null | The text of a QR code: `address`, then `/#pair=`, then `code`, such as `https://buildbox.example.net/#pair=7KQ2MZ4T`. Null at `localhost`, which has none. |
| `replaced` | true or false | True when this pairing took the place of one that was under way. That one's code is good no longer, and its place was sent `ended` with `replaced`. |

### check

Sent when a browser has entered the code. The pairing now waits for
[approve](approve.md) or [cancel](cancel.md), for five minutes at most. The
code's own two minutes no longer count.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `check` |
| `check_number` | text | The [check number](../../../../GLOSSARY.md#web-monitor) of the browser's key: six digits, without the space it is shown with. |
| `suggested_name` | text | The name the browser gave itself, without control characters and at most 64 [bytes](../TERMS.md#byte). `Browser` when it gave none. |
| `address` | text | The address the browser's request came to: the one the pairing was started for, or `localhost` with the port the browser used. The browser is paired at this address and can sign in at no other. |

`suggested_name` and `address` come from the browser. The web monitor cleans
them, and a command should still show them as data, never as part of its own
text.

### ended

Sent once, when the pairing is over. The web monitor then ends the
connection.

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `ended` |
| `result` | text | See below. |
| `browser` | text | The new [browser ID](../../../../GLOSSARY.md#web-monitor). Present only with `paired`. |

| `result` | Meaning |
|---|---|
| `paired` | The browser was approved and saved. It can sign in from now on. |
| `expired` | Nobody entered the code within its two minutes. |
| `cancelled` | The command sent `cancel`. |
| `replaced` | A newer pairing was started. Only one code is outstanding at a time. |
| `wrong_codes` | Five wrong codes were entered. |
| `unanswered` | A browser entered the code, and neither `approve` nor `cancel` came within five minutes of `check`. Nobody was paired. |
| `failed` | The browser was approved and could not be saved, so it was not paired. The web monitor's log says why. |
| `full` | 32 browsers are paired already, so nobody was paired: when `pair` came, in place of `code`, or when the browser was approved, because another pairing took the last place meanwhile. Nothing is removed to make room. One must be revoked first. |

## Rules

- A browser is paired only by `approve`. Entering the code admits nobody.
- Only one pairing is under way at a time. A `pair` while another is under
  way replaces it, whether or not a browser entered its code, and both
  places are told: the older one with `ended`, the newer one with `replaced`
  in its `code`.
- A connection that closes before `ended` cancels its pairing, so a command
  that ends leaves no code behind.
- The code is in this message and on the user's terminal, and nowhere else:
  the web monitor writes it to no file and no log. `link` holds the code
  too, and is kept as the code is: the command draws it as a QR code on the
  terminal and writes it nowhere.
- `c2 web pair` reads the public addresses it may name from the web
  monitor's state file, `web/state.json`, whose `addresses` member lists
  them for the run. `--address` names one of them, or `localhost`. Without
  it, with none it names `localhost`, with one that one, and
  with several the one its user chooses. The web
  monitor checks the address whatever the command read.
- The code after the `#` of `link` is no part of any request: a browser
  sends nothing after a `#`. The page takes it out of its address before it
  does anything else ([web-view](../web-view/README.md)).

## Example

```text
-> {"type":"pair","address":"http://localhost:7280"}
<- {"type":"code","code":"7KQ2MZ4T","expires_ms":120000,"link":null,
    "replaced":false}
<- {"type":"check","check_number":"041977","suggested_name":"Safari, iPhone",
    "address":"http://localhost:7280"}
-> {"type":"approve","name":"My phone"}
<- {"type":"ended","result":"paired","browser":"5f2c91ab"}
```
