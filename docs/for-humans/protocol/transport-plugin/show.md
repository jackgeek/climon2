# show

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code holds the prompt and answers it (#2394). `c2 monitor pair` draws a prompt in its own terminal (#2402), and so does `c2 plugin check --live` (#2436). A relay shows one on its screen once its user asks for it (#2409). A running hub monitor shows one in its links dialog once its user asks for it (#2406).**

A [transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
asks its host to show the user a message, such as the address at which to sign
in to the provider. It is a [JSON-RPC](../TERMS.md#json-rpc) request from the
plugin, and the host answers when the user has dismissed the message. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

A `show` and an [`ask`](ask.md) are both **prompts**. The rules below that
speak of a prompt hold for both.

## When

A plugin may send a prompt at any time after it has acknowledged
[`start`](start.md), in any role and at either end. A prompt before that is a
protocol violation.

A plugin has one prompt open at a time. It is open from the request until the
host answers it. A prompt sent while another is open gets an
[error](#errors) at once, and the open one is not disturbed.

A prompt does not replace a [`state`](state.md). A plugin that needs a sign-in
reports `sign-in-needed` and prompts as well.

## Request

| Field | Type | Required | Meaning |
|---|---|---|---|
| `text` | String | Yes | What to tell the user. At most 1,000 characters as the host keeps it: see [Text](#text). |
| `url` | String | No | An address for the user to open in a browser. See [Address and code](#address-and-code). |
| `code` | String | No | A code for the user to type at that address: 1 to 64 printable [ASCII](../TERMS.md#ascii) characters, none a space. |

A `url` or `code` that is `null` reads as one left out.

```json
{"jsonrpc":"2.0","id":12,"method":"show","params":{"text":"Sign in to Tailscale to continue.","url":"https://login.tailscale.com/a/1b2c3d4e5f","code":"ABCD-1234"}}
```

## Text

The words of a prompt are the plugin's, and the host shows them as plain text
under a line of its own:

```text
From the transport plugin tailscale, not from climon2:
```

Every prompt carries that line with the plugin's name, wherever it is shown.
Nothing a plugin sends can remove it or stand before it.

Before it keeps the text, the host:

- turns each run of white space and line breaks into one space, so the text
  is one paragraph, and drops white space at either end;
- makes it [plain](README.md#plain-text): control characters go, and so do
  the characters that draw nothing or that change the direction of the text
  around them.

What is left must be 1 to 1,000 characters. The host does not cut a longer
text short: it refuses the prompt, so the user never reads half a question.

## Address and code

The host shows the address and the code as they were sent. It accepts a `url`
that:

- begins with `https://` in lower case;
- names its host as a DNS name, with an optional port, and has nothing between
  `https://` and that name;
- is printable ASCII throughout, with no space;
- is at most 2,048 characters.

The path, the query and the fragment are the plugin's and are not read.

climon2 never opens the address in a browser and draws no QR code for it. The
user opens it.

## Answer

The result is an empty object. It says that the user dismissed the message. It
does not say that they opened the address or signed in: the plugin finds that
out from its provider.

```json
{"jsonrpc":"2.0","id":12,"result":{}}
```

## Errors

| Code | When |
|---|---|
| `cancelled` | The user backed out of the prompt, or the plugin withdrew it with [`prompt-done`](prompt-done.md). |
| `unsupported` | This host has nowhere to show a prompt, such as a program run without a terminal. Every later prompt gets the same answer, so the plugin stops prompting and stays in `sign-in-needed`. |
| `not-ready` | Another prompt of this plugin is open. |
| `internal` | The prompt is outside its form: a required field is missing or of another type, or a value is outside its limits. The JSON-RPC `code` is `-32602`, and the message names the field. |

```json
{"jsonrpc":"2.0","id":13,"error":{"code":-32000,"message":"a prompt of this plugin is open","data":{"code":"not-ready"}}}
```

No error here is a protocol violation, and the plugin keeps running.

## No deadline

The host sets no deadline on a prompt. It waits until the user opens and
answers it, which may be hours later, and no surface opens a prompt by itself.
A plugin must not treat a long wait as a failure. It goes on watching its
provider meanwhile, and withdraws the prompt with `prompt-done` when the prompt
is no longer needed.

A prompt ends without an answer when the plugin exits, is stopped or is
killed. After `stop` the host answers no open prompt.

## What the host does with a prompt

- It shows a prompt only on the machine the host runs on. A
  [web view](../../../../GLOSSARY.md#web-monitor) is told only that a plugin
  waits there, never the text, the address or the code.
- It keeps one prompt for each plugin and nothing of the prompts before it.
- It keeps none of a prompt's words in its log.

## Related

- [`ask`](ask.md) asks for a line of text, and
  [`prompt-done`](prompt-done.md) withdraws the open prompt.
- The [shared rules](README.md) cover the lines, the envelope and how the
  contract grows, and [errors](errors.md) the codes.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios PRM-01, PRM-06 and HST-05.
