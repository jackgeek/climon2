# c2 web commands to web monitor

How the commands `c2 web pair`, `status`, `list`, `edit` and `revoke` reach
the [web monitor](../../../../GLOSSARY.md#web-monitor) already running for the
same [climon2 home](../../../../GLOSSARY.md#sessions).

**Status: agreed in
[#1143](https://github.com/jackgeek/climon2/issues/1143), not implemented.**
The commands themselves are decided on
[Define c2 web's commands, flags and config.toml settings](https://github.com/jackgeek/climon2/issues/1142#issuecomment-7805274425).

**Audience:** Integrators and Contributors.

## Shared terms

Use the [overview](../README.md), the
[domain glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md). The **build** is the hash that tells one
version of the web monitor from another.

## Contents

This folder has no other file.

## The socket

- The web monitor listens on a Unix domain socket in the private
  [runtime directory](../../../../GLOSSARY.md#sessions). Its state file names
  the path.
- Only the OS user can open it. On macOS and Linux the web monitor also checks
  that the peer has its own [UID](../TERMS.md#uid), as a session daemon does.
  On Windows the socket is of the same kind and in the same directory.
  Windows reports no peer for it, so the web monitor checks none there, and
  the directory's access control is the only barrier
  ([ADR 0025](../../../adr/0025-web-monitor-windows-security.md)). There is no
  other credential.
- It is never reachable over the network, and no browser can reach it.
- One connection carries one command. Messages are lines of
  [JSON](../TERMS.md#json), each an object with a `type` field and at most
  65,536 [bytes](../TERMS.md#byte).

## Opening

The command sends `{"type":"hello","build":…}`. The web monitor answers
`{"type":"hello","build":…,"version":…}`.

When the builds differ, every command but one is refused by `c2`, which names
the version still running. The exception is `reread`. It and `hello` never
change between versions, so a new `c2` can still revoke browsers of an older
web monitor.

## Messages

| Command sends | Web monitor answers | Purpose |
|---|---|---|
| `status` | `status`: the transport's state, push hosts refused, web views and paired browsers counted | The live part of `c2 web status`. |
| `list` | `list`: the rows of the `browsers` message in [web-view](../web-view/README.md) | `c2 web list`, with who is connected now. |
| `reread` | `reread_done` | The files of paired browsers changed. The web monitor reads them again, and closes every web view whose pairing is gone before it answers. |
| `pair` with `address` | `code`, then `check`, then `ended` | Pair a browser. |
| `approve` with `name` | `ended` | Approve the pairing under way on this connection. |
| `cancel` | `ended` | Cancel it. |

The messages of a pairing:

| Type | Fields |
|---|---|
| `code` | `code`, `expires_ms`, `link` (the text of the QR code, null at `localhost`) |
| `check` | `check_number`, `suggested_name`, `address` (the one the new browser used) |
| `ended` | `result`: `paired`, `expired`, `cancelled`, `replaced`, `wrong_codes` or `full`; `browser`, the new browser ID, when paired |

## Rules

- `edit` and `revoke` change the files themselves, so they work with no web
  monitor running, and then send `reread`.
- `revoke --all` waits 5 seconds for `reread_done`. With no answer it stops
  the process. The other commands never do.
- A connection that closes during a pairing cancels it, so ending
  `c2 web pair` leaves no code behind.
- An unknown message, or one out of order, closes the connection.

## Example

```text
-> {"type":"hello","build":"9f31c2…"}
<- {"type":"hello","build":"9f31c2…","version":"0.4.0"}
-> {"type":"pair","address":"https://buildbox.example.net"}
<- {"type":"code","code":"7KQ2MZ4T","expires_ms":120000,
    "link":"https://buildbox.example.net/#pair=7KQ2MZ4T"}
<- {"type":"check","check_number":"041977","suggested_name":"Safari, iPhone",
    "address":"https://buildbox.example.net"}
-> {"type":"approve","name":"My phone"}
<- {"type":"ended","result":"paired","browser":"5f2c91ab"}
```
