# hello

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code sends it and judges the reply (#2391). A hub monitor starts the plugin a relay's record names (#2399), and a relay the one its user names (#2408); no web monitor starts one yet. `c2 monitor pair` starts one for a single pairing (#2402), and `c2 plugin check` an installed one to test it (#2435).**

The host's first message to a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts): a
[JSON-RPC](../TERMS.md#json-rpc) request that agrees the contract version, the
role and end, and each side's capabilities. See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

## When

The host sends `hello` once, first, to every plugin it starts. It has no side
effects: a plugin starts nothing and contacts nobody because of it.

Until it has replied, the plugin sends nothing else. Any other message from it
before the reply is a protocol violation.

## Request

| Field | Type | Required | Meaning |
|---|---|---|---|
| `versions` | Array of integers | Yes | The contract versions the host speaks: `[1]` today. |
| `role` | String | Yes | `web` or `link`. |
| `end` | String | With `link` | `hub` or `relay`. Absent with `web`. |
| `capabilities` | Array of strings | Yes | The capabilities the host announces. Version 1 has none, so it is empty. |

```json
{"jsonrpc":"2.0","id":1,"method":"hello","params":{"versions":[1],"role":"link","end":"hub","capabilities":[]}}
```

A plugin treats a request that lacks a required field as an error. It never
reads a missing field as "any".

## Reply

| Field | Type | Required | Meaning |
|---|---|---|---|
| `version` | Integer | Yes | The one version the plugin picked from `versions`. |
| `name` | String | Yes | The name the plugin was started under. |
| `web` | Boolean | No | `true` if the plugin supports the web role. Absent means `false`. |
| `link` | Array of strings | No | The ends the plugin supports: `hub`, `relay`, both or neither. Absent means neither. The host ignores any other word. |
| `capabilities` | Array of strings | No | The capabilities the plugin announces. Absent means none. The host ignores a name it does not know. |

```json
{"jsonrpc":"2.0","id":1,"result":{"version":1,"name":"example","web":true,"link":["hub","relay"],"capabilities":[]}}
```

Every plugin has a [metadata file](metadata-file.md) beside its executable,
which states its roles and ends so that climon2 can list the plugin without
starting it. `web` and
`link` say the same as that file, in the same words. A reply may offer more
than the file does. The host never uses the extra.

A plugin that knows none of the versions answers with the error
`unsupported-version` and exits:

```json
{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"this plugin speaks versions 2 and 3","data":{"code":"unsupported-version"}}}
```

## What the host does with the reply

The host goes on to `start` only after a reply it accepts. Otherwise it
[stops](stop.md) the plugin and shows it as `Not loaded`, with a warning and
one sentence of its own. It does not try again until the plugin is next
wanted.

| The reply | The host's sentence |
|---|---|
| Has not come within 10 seconds. | `it did not answer within 10 seconds` |
| Is the error `unsupported-version`, or has no `version` that the host offered. | `it speaks no contract version this climon2 speaks` |
| Is any other error. | `the plugin failed` |
| Has no `name`, or another name than the plugin was started under. | `it answered under another name` |
| Lacks the role or end the plugin was started for, or one its metadata file states. | `it has no web role`, `it has no link role for a hub` or `it has no link role for a relay` |

A field of the wrong type counts as missing. A plugin that exits before it
replies is `Not loaded` too, with `it exited unexpectedly`. When the reply is
an error with a message, the host adds it in quotes after its own sentence.

An accepted reply proves that the plugin speaks version 1 under its own name
and claims the roles and ends its file states. It does not prove that the
transport works: nothing has been started yet.

## Related

- The [shared rules](README.md) cover the lines, the envelope and how the
  contract grows, and [errors](errors.md) the codes.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenario WIRE-01.
