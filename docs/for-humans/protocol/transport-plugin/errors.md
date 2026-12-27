# Errors

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code reads and sends every code and has every sentence below (#2391 to #2394). The relay shows them for its plugin (#2408), and `c2 plugin list` shows those of a plugin's files.**

How the host and a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) report
a failure to each other, and what the user reads of it. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

A failure is not a protocol violation. A plugin that answers with an error, or
reports one, keeps running, except at [`hello`](hello.md) and
[`start`](start.md), where the host does not go on with it.

## An error

An error is a [JSON-RPC](../TERMS.md#json-rpc) answer whose `error` field is an
object:

| Field | Type | Required | Meaning |
|---|---|---|---|
| `code` | Integer | Yes | The number JSON-RPC requires. Neither side acts on it. See [The numbers](#the-numbers). |
| `message` | String | Yes | Text for the user. It may be empty, and is then not shown. |
| `data.code` | String | Yes | The code from the closed list below. Without one the host reads `internal`. |

```json
{"jsonrpc":"2.0","id":7,"error":{"code":-32000,"message":"service returned 503","data":{"code":"provider-error"}}}
```

The host acts only on `data.code`. A [`state`](state.md) of `retrying` or
`failed` carries the same `code` and `message` as fields of its own, and the
host reads them the same way.

## The codes

The list is closed. The host reads a code that is not on it as `internal`. It
has one sentence of its own for each:

| Code | Sent when | The host's sentence |
|---|---|---|
| `unsupported-version` | A plugin knows none of the versions in `hello`. | `it speaks no contract version this climon2 speaks` |
| `unsupported` | A plugin cannot use the address in [`resolve`](resolve.md). Either side does not know a request. The host has nowhere to show a [prompt](show.md). | `it does not support this` |
| `bad-options` | A plugin does not accept its options in `start`. | `its options in transport-<name>.toml were not accepted` |
| `not-signed-in` | A login that one `resolve` needs for itself was refused. A sign-in the whole plugin needs is the state `sign-in-needed`, never this code. | `sign-in was refused for this relay` |
| `provider-missing` | The provider's program is missing or too old. | `the program it drives is missing or too old` |
| `provider-error` | The provider reported a fault. | `its provider reported a fault` |
| `not-ready` | A plugin cannot answer `resolve` yet. The host refuses a second prompt while one is open. | `not ready yet` |
| `cancelled` | Only the host sends it: the user backed out of a prompt, or the plugin withdrew it. | None. From a plugin it shows as `internal` does. |
| `internal` | Anything else went wrong in the sender. The host refuses a prompt outside its form. | `the plugin failed` |

## The numbers

| `code` | Use |
|---|---|
| `-32601` | "Method not found": the request is one this side does not know. `data.code` is `unsupported`. |
| `-32602` | From the host only: a prompt is outside its form. `data.code` is `internal`, and the message names the field. |
| `-32000` | Every other error. |

```json
{"jsonrpc":"2.0","id":4,"error":{"code":-32601,"message":"Method not found","data":{"code":"unsupported"}}}
{"jsonrpc":"2.0","id":14,"error":{"code":-32602,"message":"hidden must be true or false","data":{"code":"internal"}}}
```

## What the user reads

The user reads the host's sentence, and after it the plugin's message in
quotes:

```text
its provider reported a fault; the plugin says "service returned 503"
```

Before it shows a message the host makes it [plain](README.md#plain-text),
turns each quotation mark into `'` and keeps its first 500 characters. That
holds for the quotation marks of every script, such as `“`, `»` and `「`, and
for the marks drawn like `"`, not only for `"` itself. The message can so
hold no quotation mark of its own and nothing that hides one, and never
passes for climon2's words.

Write the message for the user, as the end of that sentence: what is wrong, and
what to do about it. The host's sentence already names the kind of fault.

## Why a plugin is not loaded

A plugin the host does not start, or does not go on with, is shown as
[`Not loaded`](starting-and-stopping.md#what-the-user-sees) with one of these
sentences. A plugin that sent an error has its message in quotes after it.

| The host's sentence | What is wrong |
|---|---|
| `not installed` | There is no program at the [one place](files.md#where-they-go) for the name. |
| `not a regular executable file` | The program is a folder or another kind of file, or the user has no permission to run it. |
| `owned by another user` | The program belongs to neither the user nor root. |
| `writable by group or others` | Someone else may change the program. |
| `its metadata file is missing` | There is no [metadata file](metadata-file.md) beside the program. |
| `its metadata file cannot be read` | It is no regular file, cannot be opened, is over 16,384 bytes, is not valid TOML, or has a `web` or `link` of the wrong type. |
| `its metadata file is owned by another user` | It belongs to neither the user nor root. |
| `its metadata file is writable by group or others` | Someone else may change it. |
| `in a directory owned by another user` | The folder of one of the two files belongs to neither the user nor root. |
| `in a directory writable by group or others` | Someone else may change that folder. |
| `its files cannot be checked` | The operating system gave no answer about one of them. |
| `<path> is owned by <account>: its owner must be you or Administrators` | On Windows, the program, the metadata file or their folder belongs to someone else. SYSTEM and TrustedInstaller may own it too. |
| `<path> can be changed by <account>: only you and Administrators may change it` | On Windows, its access list gives that account more than read and execute. SYSTEM and TrustedInstaller may have more too. |
| `<path> has no access list, so any account can change it` | On Windows, it says nothing of who may use it, as on a drive that keeps no access lists, such as one formatted as FAT32 or exFAT. |
| `<path> is a link or an online-only file: put the file or folder itself there` | On Windows, it is a symbolic link, a junction, or a file that a cloud storage program keeps in step. |
| `it has no web role` | It is wanted for the web role, and its metadata file does not state it. Or its reply to `hello` lacks it where the file states it. |
| `it has no link role for a hub` | The same, for the hub end. |
| `it has no link role for a relay` | The same, for the relay end. |
| `its options in transport-<name>.toml were not accepted` | The host [cannot hand the file over](options-file.md#a-file-the-host-refuses), or the plugin answered `bad-options`. |
| `it did not answer within 10 seconds` | It did not reply to `hello`, or did not acknowledge `start`, in time. |
| `it answered under another name` | Its reply to `hello` has no `name`, or not the one it was started under. |
| `it speaks no contract version this climon2 speaks` | It answered `unsupported-version`, or picked a version the host did not offer. |
| `the plugin failed` | It answered `hello` with any other error, or `start` with `internal`. |
| `it exited unexpectedly` | It exited or stopped reading its stdin before it acknowledged `start`, or its process could not be started. |
| `it broke the contract` | A protocol violation before it acknowledged `start`. |

An answer to `start` with another code shows the sentence for that code.

## Two sentences while a plugin runs

- `it exited unexpectedly` and `it broke the contract` also stand beside the
  state `Restarting`, after a
  [crash](starting-and-stopping.md#a-crash-and-the-restart).
- `it reported an address climon2 cannot use` stands beside a state, for an
  [address outside its shape](state.md#addresses).

## Related

- [`state`](state.md#the-states) says which states carry a code.
- The [rules on states and codes](rules.md#states-and-codes) say which to use
  when.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios WIRE-01, WIRE-09, PLG-03 and PLG-04.
