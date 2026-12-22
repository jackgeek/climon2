# Pull clipboard

**Status: implemented
([#1273](https://github.com/jackgeek/climon2/issues/1273)), part of the
`clipboard-v1` amendment as
[ADR 0023](../../../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)
rewrote it. Its declarations are in the [header](client-v1.h).**
The [monitor](../../../../GLOSSARY.md#sessions) asks a session's
[daemon](../../../../GLOSSARY.md#sessions), through its
[client](../../../../GLOSSARY.md#sessions), for the
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) it holds. Use
the [overview](../README.md), [glossary](../../../../GLOSSARY.md) and
[terms](../TERMS.md).

## Schema and example

`CM1_PULL_CLIPBOARD` (13) has no arguments: no member of `args` is active.

```c
cm1_request request = {0};
request.tag = CM1_PULL_CLIPBOARD;
request.request_id = 12;
return api->submit(communication, &request);
```

See [values](README.md#shared-values) and
[mapping](README.md#requests-and-result-mapping).

## Admission, authority and result

`submit` checks the tag, the reserved field and the
[request ID](../TERMS.md#request-id), as for every request. Like other
commands, the request then waits for the Initial metadata. The Open must
have selected `clipboard-v1`; otherwise the library answers `CM1_REJECTED`
`unsupported_capability` and sends nothing.

No [generation](../TERMS.md#connection-generation),
[control period](../../../../GLOSSARY.md#attachment-and-control) or
[restoration ID](../../../../GLOSSARY.md#protocol-and-plugin-concepts) is
carried. A passive, background or
[revoked](../../../../GLOSSARY.md#attachment-and-control) instance may send
it as well as a [controller](../../../../GLOSSARY.md#attachment-and-control).
A pull changes nothing in the session: it is not input, viewing or an
acknowledgement.

Success is `CM1_OK` with `CM1_CLIPBOARD_RESULT` (14) and the `copy` result
member, a `cm1_copy_result`:

| Field | Value |
|---|---|
| `held` | 1 when the daemon holds a copy, 0 when it holds none. |
| `reserved` | Zero. |
| `number` | The copy number of the copy held; zero with none. |
| `size` | Its size in [bytes](../TERMS.md#byte), at least 1; zero with none. |

After a result that names a copy, its bytes arrive on this instance as
[CM1_CLIPBOARD](event-clipboard.md) records of kind `CM1_COPY_CHUNK`, in
order, their lengths adding up to `size`, and then one `CM1_COPY_END`. They
all come from the copy the daemon held when it served the request: a copy
the command makes meanwhile has its own notice and is not mixed in. After a
result that names none, nothing follows.

An instance has one pull at a time. A second Pull clipboard before the
first one's `CM1_COPY_END` is `CM1_REJECTED` with the daemon's
`invalid_state`, with no effect on the first. Local acceptance only queues
the request; a lost Response is
[indeterminate](../TERMS.md#indeterminate-outcome) and never replayed. A
connection that ends during a pull ends the pull: the bytes delivered so
far are not a copy, and a caller discards them.

Success proves which copy the daemon held. It puts nothing on any
clipboard, and the library never logs a copy's bytes.

See [wire Pull clipboard](../daemon-client/request-pull-clipboard.md) and
[ownership/errors](README.md#function-calls-and-ownership).
