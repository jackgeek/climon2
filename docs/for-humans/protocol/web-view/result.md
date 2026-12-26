# result

The web monitor's one answer to a request of a
[web view](../../../../GLOSSARY.md#web-monitor): it was done, or why not. See
the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and
the [technical terms](../TERMS.md).

**Status: implemented
([#1338](https://github.com/jackgeek/climon2/issues/1338)) for every request
that is implemented. So far those are
[`attention_jump`](attention-jump.md),
[`paste`](paste.md),
[`snapshot_take`](snapshot-take.md),
[`clipboard_pull`](clipboard-pull.md),
[`session_delete`](session-delete.md),
[`annotations_set`](annotations-set.md),
[`binding_set`](binding-set.md),
[`binding_remove`](binding-remove.md),
[`binding_reset`](binding-reset.md),
[`preference_set`](preference-set.md),
[`pairing_start`](pairing-start.md),
[`pairing_approve`](pairing-approve.md),
[`pairing_cancel`](pairing-cancel.md),
[`notifications_key`](notifications-key.md),
[`notifications_on`](notifications-on.md),
[`notifications_off`](notifications-off.md),
[`notifications_hide_names`](notifications-hide-names.md),
[`relay_pair`](relay-pair.md),
[`relay_edit`](relay-edit.md),
[`relay_disconnect`](relay-disconnect.md),
[`relay_reconnect`](relay-reconnect.md) and
[`relay_forget`](relay-forget.md).**

## The web monitor sends

Once for each [request](README.md#requests) that it takes, on the connection
the request came on. It is one text message that holds a
[JSON](../TERMS.md#json) object with these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `result` |
| `id` | whole number | The request's `id`. |
| `error` | object or null | Null when the request was done. Otherwise the two fields below. |

| Field of `error` | Type | Meaning |
|---|---|---|
| `code` | text | Why not: one code of the [closed list](README.md#errors), and never another. |
| `text` | text or null | The reason in words, when the monitor, a relay or the serving machine gave one. |

The page of a request says which codes it can have, and names any field its
`result` has besides these. So far four requests have such fields, and only
when they were done: [`notifications_key`](notifications-key.md), whose
`result` holds `key`, [`snapshot_take`](snapshot-take.md), whose `result`
holds `older_omitted`, [`passkey_begin`](passkey-begin.md), whose `result`
holds `challenge`, `user` and `exclude`, and [`relay_pair`](relay-pair.md),
whose `result` holds `relay`, `name`, `suggested`, `fingerprint` and
`known`. Every other `result` holds exactly
`type`, `id` and `error`.

## Rules

- A request has exactly one `result`. A report, such as
  [`ping`](ping.md), has none.
- Results come in the order in which their requests are whole. That is the
  order of the requests, but for four. A [`paste`](paste.md) is whole with
  its last part, and the results of requests sent between come first. The
  `result` of a `snapshot_take` follows the last part that the web monitor
  sends, and other requests are answered meanwhile. The `result` of a
  [`clipboard_pull`](clipboard-pull.md) comes once its copy was fetched and
  sent, or once it is known why there is none, and other requests are
  answered meanwhile too. The `result` of a [`relay_pair`](relay-pair.md)
  comes when the pairing has ended, and other requests are answered
  meanwhile. The web monitor reads nothing more from a web view
  while any other `result` is owed.
- A `result` without an error proves what the request's page says it proves.
  One with an error says that the request was not done, unless the code's
  meaning says otherwise, as `not_saved` does.
- A request that is a [protocol violation](README.md#framing) has no
  `result`: the socket closes with code 4007 and nothing of the request is
  done. That holds for a request whose `id` is not above the `id` of the
  request before it on the connection, too.
- The first request of a connection may have any `id` from 0.

## Example

```text
-> {"type":"preference_set","id":1,"name":"sidebar","value":"closed"}
<- {"type":"result","id":1,"error":null}
-> {"type":"preference_set","id":4,"name":"bell","value":true}
<- {"type":"result","id":4,"error":{"code":"not_saved",
    "text":"Permission denied (os error 13)"}}
-> {"type":"preference_set","id":4,"name":"bell","value":false}
<- the socket closes with code 4007
```
