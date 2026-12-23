# preferences

The choices the user made in web views, one set that every
[web view](../../../../GLOSSARY.md#web-monitor) of the web monitor shares.
See the [shared rules](README.md), the [glossary](../../../../GLOSSARY.md)
and the [technical terms](../TERMS.md).

**Status: implemented
([#1345](https://github.com/jackgeek/climon2/issues/1345)).**

## The web monitor sends

Once after [`hello`](hello.md), and again to every web view whenever a field
changes. It is one text message that holds a [JSON](../TERMS.md#json) object
with exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `preferences` |
| `key_mode` | text | `direct` or `prefixed`. |
| `sidebar` | text | `expanded`, `collapsed` or `closed`. |
| `sidebar_width`, `annotations_height` | whole number, 1 to 65535 | A length in CSS pixels. The page keeps it within its layout's limits each time it draws. |
| `font_size_wide`, `font_size_phone` | whole number, 8 to 40 | The size of the session's text in each layout, in CSS pixels. |
| `key_row` | list of text | The keys and buttons of the key row, in order. |
| `drawers_hidden`, `bell`, `first_run_hint_shown`, `strip_decorations`, `screen_reader_mode`, `minimum_contrast`, `phone_zoom` | true or false | |

What each is for, its default and the names a key row may hold are in the
[web view preferences](../../behaviour/web-monitor/preferences.md).

## Rules

- No field is ever null. One that the user has not chosen has its default,
  which for `key_mode` is the setting `tui.keys.mode`.
- Each message replaces the one before it. A web view that is behind gets the
  newest alone.
- `key_row` holds only names this release knows, each once, and always the
  Sessions button and the Settings button.
- The web view that changed a preference gets the message too, after the
  [`result`](preference-set.md#the-web-monitor-answers) of its request.
- It does not say whether a choice was saved. Only the `result` does.
- It has no answer.

## Example

```text
<- {"type":"preferences","key_mode":"direct","sidebar":"expanded",
    "sidebar_width":250,"annotations_height":240,"drawers_hidden":false,
    "font_size_wide":13,"font_size_phone":12,
    "key_row":["sessions.large","Esc","Tab","web.settings"],
    "bell":false,"first_run_hint_shown":false,"strip_decorations":true,
    "screen_reader_mode":false,"minimum_contrast":false,"phone_zoom":false}
```
