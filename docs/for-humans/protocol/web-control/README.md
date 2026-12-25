# c2 web commands to web monitor

How the commands `c2 web pair`, `status`, `list`, `edit` and `revoke` reach
the [web monitor](../../../../GLOSSARY.md#web-monitor) already running for the
same [climon2 home](../../../../GLOSSARY.md#sessions).

**Status: agreed in
[#1143](https://github.com/jackgeek/climon2/issues/1143). Implemented so far
([#1332](https://github.com/jackgeek/climon2/issues/1332)), on macOS and
Linux: the socket, the opening, and `pair`, `approve` and `cancel` for a
pairing at `localhost` or, with
[#1351](https://github.com/jackgeek/climon2/issues/1351), at a listed public
address, whose QR code `c2 web pair` draws
([#1354](https://github.com/jackgeek/climon2/issues/1354)), and `reread`
([#1355](https://github.com/jackgeek/climon2/issues/1355)), which
`c2 web revoke` and `c2 web edit` send, and `list`
([#1356](https://github.com/jackgeek/climon2/issues/1356)), which
`c2 web list` sends, and `c2 web revoke --all`
([#1357](https://github.com/jackgeek/climon2/issues/1357)), which sends
`reread` and stops a web monitor that does not answer it, and `status`
([#1413](https://github.com/jackgeek/climon2/issues/1413)), which
`c2 web status` sends, without the push hosts refused and a transport's
state. Nothing more of this page is implemented.**
The commands themselves are decided on
[Define c2 web's commands, flags and config.toml settings](https://github.com/jackgeek/climon2/issues/1142#issuecomment-7805274425).

**Audience:** Integrators and Contributors.

## Shared terms

Use the [overview](../README.md), the
[domain glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md). The **build** is the hash that tells one
version of the web monitor from another.

## Contents

A page for each message is written with the code that sends it.

| Document | Purpose |
|---|---|
| [hello.md](hello.md) | The opening: each side states its build. |
| [pair.md](pair.md) | Start a pairing, and the `code`, `check` and `ended` messages that answer it. |
| [approve.md](approve.md) | Approve the browser that entered the code. |
| [cancel.md](cancel.md) | Cancel the pairing. |
| [reread.md](reread.md) | The file of paired browsers changed: read it again. |
| [list.md](list.md) | Which paired browsers are connected now. |
| [status.md](status.md) | Where the web monitor runs, how its notifications stand, and how full it is. |

## The socket

- The web monitor listens on a Unix domain socket in the private
  [runtime directory](../../../../GLOSSARY.md#sessions). Its state file,
  `web/state.json` in the climon2 home, names the path in its `socket`
  member, and in `addresses` the public addresses the web monitor serves
  for this run. The socket is there while the web monitor runs and is removed when
  it stops.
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
  65,536 [bytes](../TERMS.md#byte), its line end included.
- The web monitor holds at most 16 connections. One more is closed unread.

## Opening

The command sends `{"type":"hello","build":…}`. The web monitor answers
`{"type":"hello","build":…,"version":…}`.

When the builds differ, every command but one is refused by `c2`, which names
the version still running. The exception is `reread`. It and `hello` never
change between versions, so a new `c2` can still revoke browsers of an older
web monitor. Their bytes, and those of `reread_done`, are fixed for good:
no later version adds a field to them or takes one away.

## Messages

| Command sends | Web monitor answers | Purpose |
|---|---|---|
| [`status`](status.md) | `status`: its process, port and addresses, how notifications stand with the push hosts refused, and web views and paired browsers counted. Still to come: a transport's state | All that `c2 web status` shows. |
| [`list`](list.md) | `list`: the rows of the `browsers` message in [web-view](../web-view/README.md) | `c2 web list`, with who is connected now. |
| [`reread`](reread.md) | `reread_done` | The files of paired browsers changed. The web monitor reads them again, and closes every web view whose pairing is gone before it answers. |
| `pair` with `address` | `code`, then `check`, then `ended` | Pair a browser. |
| `approve` with `name` | `ended` | Approve the pairing under way on this connection. |
| `cancel` | `ended` | Cancel it. |

The messages of a pairing:

| Type | Fields |
|---|---|
| `code` | `code`, `expires_ms`, `link` (the text of the QR code, null at `localhost`), `replaced` (whether it took the place of a pairing under way) |
| `check` | `check_number`, `suggested_name`, `address` (the one the new browser used) |
| `ended` | `result`: `paired`, `expired`, `cancelled`, `replaced`, `wrong_codes`, `unanswered`, `failed` or `full`; `browser`, the new browser ID, when paired |

## Rules

- `edit` and `revoke` change the files themselves, so they work with no web
  monitor running, and then send `reread`.
- They change a file only under the lock that whoever changes it holds, and
  wait at most 5 seconds for it. Without the lock they change nothing and
  end with the
  [climon2 error code](../../../../GLOSSARY.md#installation): `revoke` still
  sends `reread`, and `edit` sends nothing.
- `revoke --all` removes its files first, and then waits 5 seconds, counted
  from its start, for `reread_done`. With no answer it stops the process.
  The other commands never do.
- It stops a process only when that process is known to be this home's web
  monitor: the home's web monitor lock is held and names the process, and
  the system reports that process, running as the same OS user, at the
  other end of this socket. Otherwise it stops nothing and ends with the
  [climon2 error code](../../../../GLOSSARY.md#installation). Windows
  reports no peer for the socket, so nothing is ever stopped there.
- After `reread_done`, and after it stopped the process, `revoke --all`
  removes again whatever was written to its files in between, under the
  locks that whoever changes them holds. The first removal waits for no
  lock, so a web monitor that hangs holding one keeps no file. When
  something was, and the web monitor runs, it sends `reread` once more on a
  new connection, within the same 5 seconds.
- A connection that closes during a pairing cancels it, so ending
  `c2 web pair` leaves no code behind.
- An unknown message, one out of order, and one with a field it should not
  have, with a field twice or without one it needs each close the
  connection. Nothing else is affected.

## Example

```text
-> {"type":"hello","build":"9f31c2d07a4be815"}
<- {"type":"hello","build":"9f31c2d07a4be815","version":"0.4.0"}
-> {"type":"pair","address":"https://buildbox.example.net"}
<- {"type":"code","code":"7KQ2MZ4T","expires_ms":120000,
    "link":"https://buildbox.example.net/#pair=7KQ2MZ4T","replaced":false}
<- {"type":"check","check_number":"041977","suggested_name":"Safari, iPhone",
    "address":"https://buildbox.example.net"}
-> {"type":"approve","name":"My phone"}
<- {"type":"ended","result":"paired","browser":"5f2c91ab"}
```
