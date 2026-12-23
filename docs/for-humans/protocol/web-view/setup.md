# setup

What does not change for a web view while it is connected. See the
[shared rules](README.md), the [glossary](../../../../GLOSSARY.md) and the
[technical terms](../TERMS.md).

**Status: implemented
([#1337](https://github.com/jackgeek/climon2/issues/1337), and
`notifications` with
[#1419](https://github.com/jackgeek/climon2/issues/1419)).**

## The web monitor sends

Once, as its first answer to [`hello`](hello.md). It is one text message that
holds a [JSON](../TERMS.md#json) object with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `setup` |
| `browser` | text | The [browser ID](../../../../GLOSSARY.md#web-monitor) of the paired browser that signed in. |
| `address` | text | The address it was paired at, such as `http://localhost:7280`. |
| `wide_from_px` | whole number | The setting `web.wide_from_px`. |
| `header_items` | list or null | The setting `web.header.items`, as `config.toml` has it. Null when it is unset: the page uses its defaults. |
| `strip_items` | list or null | The setting `web.strip.items`, in the same way. |
| `show_key_hints` | true or false | The setting `tui.show_key_hints`. |
| `limits` | object | One field, `clipboard_bytes`: the most [bytes](../TERMS.md#byte) of a clipboard copy, from `monitor.limits.payload.clipboard_kib`. |
| `notifications` | true or false | Whether this web monitor [offers notifications](notifications-key.md#where-notifications-are-offered): whether a browser can turn them on. It is false in every released web monitor so far. It holds no key: [`notifications_key`](notifications-key.md) gives that. |

## Rules

- The web monitor reads `config.toml` when it starts. A later change of the
  file is not in `setup` until it starts again.
- It has no answer.

## Example

```text
<- {"type":"setup","browser":"5f2c91ab","address":"http://localhost:7280",
    "wide_from_px":700,"header_items":null,
    "strip_items":[{"item":"status"}],"show_key_hints":true,
    "limits":{"clipboard_bytes":1048576},"notifications":false}
```
