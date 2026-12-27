# ask

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code holds the prompt and hands its answer to the plugin (#2394). `c2 monitor pair` draws a prompt in its own terminal (#2402), and so does `c2 plugin check --live` (#2436). A relay shows one on its screen once its user asks for it (#2409). A running hub monitor shows one in its links dialog once its user asks for it (#2406).**

A [transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
asks its host to get one line of text from the user, such as a token for the
provider. It is a [JSON-RPC](../TERMS.md#json-rpc) request from the plugin, and
the host answers with the line. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

An `ask` is a prompt, as a [`show`](show.md) is. The page for `show` says
[when a prompt may be sent](show.md#when), how the host
[treats its text](show.md#text), that it has
[no deadline](show.md#no-deadline) and
[what the host does with it](show.md#what-the-host-does-with-a-prompt). All of
that holds for `ask`.

## Request

| Field | Type | Required | Meaning |
|---|---|---|---|
| `text` | String | Yes | The question. At most 1,000 characters as the host keeps it. |
| `hidden` | Boolean | Yes | `true` when the line is a secret: the host then shows a dot for each character typed. `false` when the user should see what they type. |

`hidden` has no default. An `ask` without it is refused, so that a secret is
never shown because a field was forgotten.

An `ask` carries no address and no code. A plugin that needs to show one sends
a `show`.

```json
{"jsonrpc":"2.0","id":14,"method":"ask","params":{"text":"Paste your ngrok authtoken.","hidden":true}}
```

## Answer

| Field | Type | Required | Meaning |
|---|---|---|---|
| `answer` | String | Yes | The line the user gave, without a line ending. It may be empty. At most 4,096 characters. |

```json
{"jsonrpc":"2.0","id":14,"result":{"answer":"2abcDEF_example"}}
```

The line is the user's and is passed on as typed. The plugin checks it as it
would any input.

## What the host does with the answer

The answer is treated as a secret, whether or not the `ask` was hidden:

- The host writes it to the plugin that asked, and to nothing else: no other
  plugin, no log and no file.
- The host does not keep it once it is written.
- It never leaves the machine the host runs on by climon2's doing.

A plugin keeps to the same care. It does not print the answer to stderr, which
the host does keep in its log, and it stores a credential only where
[the credential rule](rules.md#trust) allows.

## Errors

The errors are [those of `show`](show.md#errors): `cancelled` when the user
backs out or the plugin withdraws the prompt, `unsupported` where the host
cannot prompt, `not-ready` while another prompt of this plugin is open, and
`internal` for a prompt outside its form.

```json
{"jsonrpc":"2.0","id":14,"error":{"code":-32000,"message":"the user backed out","data":{"code":"cancelled"}}}
```

After `cancelled` the plugin decides what follows. It does not ask again at
once: the user has just said no.

## Related

- [`show`](show.md) shows a message, and [`prompt-done`](prompt-done.md)
  withdraws the open prompt.
- The [shared rules](README.md) cover the lines, the envelope and how the
  contract grows, and [errors](errors.md) the codes.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios PRM-01, PRM-06 and HST-05.
