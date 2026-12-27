# prompt-done

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code reads it (#2394). `c2 monitor pair` draws a prompt in its own terminal (#2402). A relay shows one on its screen once its user asks for it (#2409). A running hub monitor draws none yet and answers every prompt with `unsupported` (#2399).**

A [transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
withdraws the prompt it has open. It is a
[JSON-RPC](../TERMS.md#json-rpc) notification to the host. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## When

A plugin sends `prompt-done` when its open [`show`](show.md) or
[`ask`](ask.md) is no longer needed. The usual case is a sign-in that was
completed somewhere else, for instance by another running copy of the plugin
or in the provider's own program.

With no prompt open it does nothing, and it is never an error.

## Fields

None. A plugin has one prompt open at most, so `prompt-done` names none. The
host ignores any `params`.

```json
{"jsonrpc":"2.0","method":"prompt-done"}
```

## What it does

- The prompt is removed from wherever it waits or is shown.
- The host answers the prompt's request with the error `cancelled`, so every
  request gets exactly one answer.

  ```json
  {"jsonrpc":"2.0","id":12,"error":{"code":-32000,"message":"the plugin withdrew the prompt","data":{"code":"cancelled"}}}
  ```
- The plugin may send its next prompt at once.

The user may answer at the moment the plugin withdraws. The plugin then gets
one of the two: the user's answer, or `cancelled`. An answer the user gives
after the host has read `prompt-done` reaches nobody, and is not carried over
to the plugin's next prompt.

## Related

- [`show`](show.md) and [`ask`](ask.md) are the prompts it withdraws.
- The [shared rules](README.md) cover the lines, the envelope, the order of
  messages and how the contract grows.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios PRM-01 and HST-05.
